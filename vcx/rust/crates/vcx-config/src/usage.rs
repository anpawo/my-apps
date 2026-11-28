//! The plan usage last read for each account, by any session or the quota popover, shared through the worker's state
//! folder: every window shows the newest read, whoever made it.

use serde_json::{Map, Value, json};
use std::path::Path;

const FILE: &str = "usage.json";

/// The newest read of `account`'s windows and when it was made (seconds since 1970).
pub fn read(state: &Path, account: &str) -> Option<(Value, f64)> {
    let entry = all(state).remove(account)?;
    Some((entry.get("rate")?.clone(), entry.get("at")?.as_f64()?))
}

/// Keeps `rate` for `account` unless a newer read is already there. A window `rate` leaves out keeps its last read:
/// Claude's turns report only the windows the server sends, often the weekly one alone.
pub fn record(state: &Path, account: &str, rate: &Value, at: f64) {
    if account.is_empty() || !rate.is_object() {
        return;
    }
    let mut entries = all(state);
    if entries.get(account).and_then(|entry| entry.get("at")).and_then(Value::as_f64).is_some_and(|newest| newest >= at) {
        return;
    }
    let mut merged = entries.get(account).and_then(|entry| entry.get("rate")).and_then(Value::as_object).cloned().unwrap_or_default();
    merged.extend(rate.as_object().into_iter().flatten().map(|(key, value)| (key.clone(), value.clone())));
    entries.insert(account.to_owned(), json!({"rate": merged, "at": at}));
    let _ = crate::private_folder(state);
    if let Ok(data) = serde_json::to_vec(&entries) {
        let _ = crate::write_private(&state.join(FILE), &data);
    }
}

fn all(state: &Path) -> Map<String, Value> {
    std::fs::read(state.join(FILE)).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_window_a_newer_read_leaves_out() {
        let state = std::env::temp_dir().join(format!("vcx-usage-{}", uuid::Uuid::new_v4().simple()));

        record(&state, "claude-a", &json!({"primary": {"usedPercent": 3}, "secondary": {"usedPercent": 70}}), 100.0);
        record(&state, "claude-a", &json!({"secondary": {"usedPercent": 71}}), 200.0);

        let read = read(&state, "claude-a");
        let _ = std::fs::remove_dir_all(&state);
        assert_eq!(read, Some((json!({"primary": {"usedPercent": 3}, "secondary": {"usedPercent": 71}}), 200.0)));
    }

    #[test]
    fn keeps_the_newest_read_of_each_account() {
        let state = std::env::temp_dir().join(format!("vcx-usage-{}", uuid::Uuid::new_v4().simple()));

        record(&state, "claude-a", &json!({"primary": {"usedPercent": 10}}), 200.0);
        record(&state, "claude-a", &json!({"primary": {"usedPercent": 5}}), 100.0);
        record(&state, "codex-b", &json!({"primary": {"usedPercent": 40}}), 150.0);

        let read = (read(&state, "claude-a"), read(&state, "codex-b"), read(&state, "missing"));
        let _ = std::fs::remove_dir_all(&state);
        assert_eq!(read, (Some((json!({"primary": {"usedPercent": 10}}), 200.0)), Some((json!({"primary": {"usedPercent": 40}}), 150.0)), None));
    }
}
