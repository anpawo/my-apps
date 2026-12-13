use crate::quota::{Line, Quota, Sources, account_name, line};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use vcx_config::Provider;

pub(crate) struct Own;

/// Codex writes its plan windows into each turn's token_count event; the newest rollout holds the latest, read with
/// the time that rollout was last written.
fn rate_limits(home: &Path) -> Option<(Value, f64)> {
    let mut folder = home.join("sessions");
    for _ in 0..3 {
        let newest = fs::read_dir(&folder).ok()?.filter_map(|entry| entry.ok()?.file_name().into_string().ok()).filter(|name| !name.starts_with('.')).max()?;
        folder.push(newest);
    }
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(&folder).ok()?.filter_map(|entry| {
        let path = entry.ok()?.path();
        (path.extension()? == "jsonl").then(|| (fs::metadata(&path).and_then(|meta| meta.modified()).unwrap_or(std::time::UNIX_EPOCH), path))
    }).collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.iter().find_map(|(modified, path)| {
        let text = fs::read_to_string(path).ok()?;
        text.lines().rev().filter(|line| line.contains("\"rate_limits\"")).find_map(|line| {
            let event: Value = serde_json::from_str(line).ok()?;
            let limits = event.pointer("/payload/rate_limits")?;
            let mut rate = serde_json::Map::new();
            for key in ["primary", "secondary"] {
                let Some(used) = limits[key]["used_percent"].as_f64() else { continue };
                rate.insert(key.into(), json!({"usedPercent": used, "windowDurationMins": limits[key]["window_minutes"].as_i64().unwrap_or(0), "resetsAt": limits[key]["resets_at"].as_f64()}));
            }
            let at = modified.duration_since(std::time::UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64());
            (!rate.is_empty()).then_some((Value::Object(rate), at))
        })
    })
}

impl Quota for Own {
    /// Each home's newest turn, from its rollouts or the sessions' shared read.
    fn quick(&self, sources: &Sources) -> Vec<Line> {
        sources.accounts.iter().filter(|account| account.provider == Provider::Codex).map(|account| {
            let folder = account.home.as_ref().map_or_else(|| sources.home.join(account.provider.facts().home), PathBuf::from);
            let name = account_name(account);
            let newest = [rate_limits(&folder), vcx_config::usage::read(sources.state, &account.id)].into_iter().flatten().max_by(|a, b| a.1.total_cmp(&b.1));
            newest.map_or_else(|| Line::new(&name, "No Codex turn yet", ""), |(rate, _)| line(&name, &rate, sources.now)).of(&account.id)
        }).collect()
    }

    fn read(&self, sources: &Sources) -> Vec<Line> {
        self.quick(sources)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_its_limits_from_the_newest_rollout() {
        let home = std::env::temp_dir().join(format!("vcx-app-quota-{}", std::process::id()));
        let (old, new) = (home.join("sessions/2026/11/24"), home.join("sessions/2026/11/25"));
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::write(old.join("a.jsonl"), r#"{"payload":{"rate_limits":{"primary":{"used_percent":99,"window_minutes":300}}}}"#).unwrap();
        let event = r#"{"payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":22.0,"window_minutes":300,"resets_at":5000000000},"secondary":null}}}"#;
        fs::write(new.join("b.jsonl"), format!("{event}\n{{\"payload\":{{}}}}\n")).unwrap();

        let rate = rate_limits(&home);

        fs::remove_dir_all(&home).unwrap();
        assert_eq!(rate.map(|(rate, _)| rate), Some(json!({"primary": {"usedPercent": 22.0, "windowDurationMins": 300, "resetsAt": 5_000_000_000.0}})));
        assert_eq!(rate_limits(Path::new("/nonexistent")), None);
    }
}
