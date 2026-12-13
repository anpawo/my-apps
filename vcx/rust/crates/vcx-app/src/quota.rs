//! The quota popover (Swift `QuotaOverview.read`): the 5-hour and weekly quota of every agent on this Mac, each
//! Claude account from its usage endpoint, each Codex home from its newest turn, Antigravity from `agy -p /quota`,
//! and the deep skill's daily web prompts.

use serde_json::{Value, json};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use vcx_config::{Account, Provider, Settings};

/// Claude's usage endpoint answers HTTP 429 when polled, so a reopened popover within a minute shows the last read.
pub const CACHE_LIFE: Duration = Duration::from_secs(60);
/// MAX_PROMPTS_PER_DAY in ~/.claude/skills/deep/ask-web.mjs.
const WEB_DAILY_CAP: u32 = 25;
const WEB_SITES: [&str; 4] = ["gemini", "grok", "muse", "meta"];
const AGY_TIMEOUT: Duration = Duration::from_secs(30);
const FIVE_HOURS_MINUTES: i64 = 300;
const WEEK_MINUTES: i64 = 10_080;
const NO_WINDOW: &str = "–";
/// The id his settings give the built-in Antigravity.
const AGY_ACCOUNT: &str = Provider::Agy.name();
const READING: &str = "Reading…";
/// `agy -p /quota`'s last output, in the worker's state folder: it takes seconds to run.
const AGY_FILE: &str = "antigravity-quota.txt";
const WEEKLY_ZONE: &str = "Europe/Paris";
const FIXED_PATH: [&str; 6] = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"];

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub agent: String,
    pub five_hour: String,
    pub week: String,
    /// The id of the settings account the line reads, for its block in the sheet; empty for what is no account.
    pub account: String,
}

impl Line {
    fn new(agent: impl Into<String>, five_hour: impl Into<String>, week: impl Into<String>) -> Self {
        Line { agent: agent.into(), five_hour: five_hour.into(), week: week.into(), account: String::new() }
    }

    fn of(mut self, account: &str) -> Self {
        self.account = account.to_owned();
        self
    }
}

pub fn message(lines: &[Line]) -> Value {
    let lines: Vec<Value> = lines.iter().map(|line| json!({"agent": line.agent, "fiveHour": line.five_hour, "week": line.week, "account": line.account})).collect();
    json!({"type": "quota", "lines": lines})
}

/// The quota `message` as one window gets it: with the id of the account it runs on (`account`, the worker's
/// `meta.account`), the only one its popover lists.
pub fn for_window(message: &Value, account: Option<&Value>) -> Value {
    let mut message = message.clone();
    message["accountId"] = account.and_then(|account| account.get("id")).cloned().unwrap_or(Value::Null);
    message
}

/// Reads every line; it blocks for as long as the slowest source, up to Antigravity's timeout. `state` is the worker's
/// folder, where each account's newest read is shared with the sessions and the last Antigravity read is kept.
pub fn read(settings: &Settings, home: &Path, state: &Path, now: f64) -> Vec<Line> {
    let agy = thread::spawn({
        let (home, state) = (home.to_owned(), state.to_owned());
        move || {
            let output = run_agy(&home);
            let lines: Vec<Line> = antigravity(&output, now).into_iter().map(|line| line.of(AGY_ACCOUNT)).collect();
            // A run that reported nothing leaves the last good one for the next quick read.
            if lines.iter().any(|line| line.agent != "Antigravity") {
                let _ = vcx_config::write_private(&state.join(AGY_FILE), output.as_bytes());
            }
            lines
        }
    });
    let accounts = settings.candidates(None);
    let mut lines = claude_lines(settings, &accounts, home, state, now, true);
    lines.extend(codex_lines(&accounts, home, state, now));
    lines.extend(agy.join().unwrap_or_default());
    lines.extend(web_lines(home));
    lines
}

/// What reads at once, with no network and no agy run: the sessions' shared reads, Codex's rollouts, the last
/// Antigravity read and the web counts, shown while `read` runs.
pub fn quick(settings: &Settings, home: &Path, state: &Path, now: f64) -> Vec<Line> {
    let accounts = settings.candidates(None);
    let mut lines = claude_lines(settings, &accounts, home, state, now, false);
    lines.extend(codex_lines(&accounts, home, state, now));
    let agy: Vec<Line> = fs::read_to_string(state.join(AGY_FILE)).map(|output| antigravity(&output, now)).unwrap_or_default().into_iter().map(|line| line.of(AGY_ACCOUNT)).collect();
    lines.extend(if agy.is_empty() { vec![Line::new("Antigravity", READING, "")] } else { agy });
    lines.extend(web_lines(home));
    lines
}

fn codex_lines(accounts: &[Account], home: &Path, state: &Path, now: f64) -> Vec<Line> {
    let mut lines = Vec::new();
    for account in accounts.iter().filter(|account| account.provider == Provider::Codex) {
        let codex_home = account.home.as_ref().map_or_else(|| home.join(account.provider.facts().home), PathBuf::from);
        let name = account_name("Codex", account);
        let newest = [codex_rate_limits(&codex_home), vcx_config::usage::read(state, &account.id)].into_iter().flatten().max_by(|a, b| a.1.total_cmp(&b.1));
        lines.push(newest.map_or_else(|| Line::new(&name, "No Codex turn yet", ""), |(rate, _)| line(&name, &rate, now)).of(&account.id));
    }
    lines
}

fn web_lines(home: &Path) -> [Line; 4] {
    let today = jiff::Zoned::now().date().to_string();
    WEB_SITES.map(|site| web(site, web_count(home, site, &today)))
}

/// A session's read younger than `CACHE_LIFE` and holding both windows stands for the endpoint, which answers HTTP 429
/// when polled; a fresh read is shared back, and a failed one falls back on the last shared read.
fn claude_lines(settings: &Settings, accounts: &[Account], home: &Path, state: &Path, now: f64, ask: bool) -> Vec<Line> {
    let claude: Vec<&Account> = accounts.iter().filter(|account| account.provider == Provider::Claude).collect();
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return Vec::new() };
    runtime.block_on(async {
        let mut lines = Vec::new();
        for account in claude {
            let name = account_name("Claude", account);
            let shared = vcx_config::usage::read(state, &account.id);
            // The usage the keychain login reports is another account's: only what its own turns reported is shown.
            if settings.account_token_ending(&account.id).is_some() {
                lines.push(shared.map_or_else(|| Line::new(&name, NO_WINDOW, NO_WINDOW), |(rate, _)| line(&name, &rate, now)).of(&account.id));
                continue;
            }
            let whole = |rate: &Value| ["primary", "secondary"].iter().all(|key| rate.get(*key).is_some());
            if let Some((rate, _)) = shared.as_ref().filter(|(rate, at)| !ask || now - at < CACHE_LIFE.as_secs_f64() && whole(rate)) {
                lines.push(line(&name, rate, now).of(&account.id));
                continue;
            }
            if !ask {
                lines.push(Line::new(&name, READING, "").of(&account.id));
                continue;
            }
            let usage = vcx_agents::claude::usage::read_usage(account.home.as_deref().map(Path::new), &home.join(".claude")).await;
            lines.push(match (usage.and_then(|usage| vcx_agents::claude::usage::rate_limits(&usage)), shared) {
                (Ok(rate), _) => {
                    vcx_config::usage::record(state, &account.id, &rate, now);
                    line(&name, &rate, now)
                }
                (Err(_), Some((rate, _))) => line(&name, &rate, now),
                (Err(problem), None) => Line::new(&name, problem.replace("Usage unavailable: ", ""), ""),
            }.of(&account.id));
        }
        lines
    })
}

fn account_name(agent: &str, account: &Account) -> String {
    if account.name.is_empty() || account.name.starts_with("Default ") { agent.to_owned() } else { format!("{agent} · {}", account.name) }
}

/// `primary`/`secondary` windows as the worker reports them: `usedPercent`, `windowDurationMins`, `resetsAt`.
fn line(agent: &str, rate: &Value, now: f64) -> Line {
    let text = |minutes: i64| {
        let window = ["primary", "secondary"].iter().filter_map(|key| rate.get(key)).find(|window| window["windowDurationMins"].as_i64() == Some(minutes));
        match window.and_then(|window| window["usedPercent"].as_f64().map(|used| (used, window["resetsAt"].as_f64()))) {
            Some((used, reset)) => quota(used, reset, minutes == WEEK_MINUTES, now),
            None => NO_WINDOW.to_owned(),
        }
    };
    Line::new(agent, text(FIVE_HOURS_MINUTES), text(WEEK_MINUTES))
}

fn quota(used: f64, reset: Option<f64>, weekly: bool, now: f64) -> String {
    let percent = used.round() as i64;
    let Some(reset) = reset else { return format!("{percent}%") };
    // A window whose reset has passed starts again from zero.
    if reset <= now {
        return "0%".into();
    }
    let countdown = if weekly {
        jiff::Timestamp::from_second(reset as i64).ok().and_then(|at| at.in_tz(WEEKLY_ZONE).ok()).map(|at| at.strftime("%a %Hh%M").to_string()).unwrap_or_default()
    } else {
        let minutes = ((reset - now) / 60.0) as i64;
        [(minutes / 60, "h"), (minutes % 60, "m")].iter().filter(|(count, _)| *count > 0).map(|(count, unit)| format!("{count}{unit}")).collect()
    };
    format!("{percent}% - reset {}", if countdown.is_empty() { "0m" } else { &countdown })
}

/// Codex writes its plan windows into each turn's token_count event; the newest rollout holds the latest, read with
/// the time that rollout was last written.
fn codex_rate_limits(home: &Path) -> Option<(Value, f64)> {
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

/// `agy -p /quota`'s output, empty when it cannot run or outlives its timeout.
fn run_agy(home: &Path) -> String {
    let inherited = std::env::var("PATH").unwrap_or_default();
    let local = home.join(".local/bin").to_string_lossy().into_owned();
    let path: Vec<&str> = inherited.split(':').chain([local.as_str()]).chain(FIXED_PATH).filter(|entry| !entry.is_empty()).collect();
    let mut command = Command::new("/usr/bin/env");
    command.args(["agy", "-p", "/quota"]).env("PATH", path.join(":")).current_dir(std::env::temp_dir()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else { return String::new() };
    let (finished, timed_out) = mpsc::channel::<()>();
    let pid = child.id() as i32;
    let watchdog = thread::spawn(move || {
        if timed_out.recv_timeout(AGY_TIMEOUT) == Err(mpsc::RecvTimeoutError::Timeout) {
            // SAFETY: kill has no memory preconditions; the child is not reaped before the wait below.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    });
    let mut output = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut output);
    }
    let _ = finished.send(());
    let _ = watchdog.join();
    let _ = child.wait();
    output
}

/// One tab-separated row per model group: name, window, percent remaining, reset (ISO 8601). Only Gemini's: the
/// Claude and GPT models it also serves have their own lines.
fn antigravity(output: &str, now: f64) -> Vec<Line> {
    let lines: Vec<Line> = output.lines().filter_map(|row| {
        let fields: Vec<&str> = row.split('\t').map(str::trim).collect();
        if !fields[0].to_lowercase().starts_with("gemini") {
            return None;
        }
        let remaining: f64 = fields.get(2)?.replace('%', "").parse().ok()?;
        let reset = fields.get(3)?.parse::<jiff::Timestamp>().ok().map(|at| at.as_second() as f64);
        let text = quota(100.0 - remaining, reset, true, now);
        let weekly = fields[1].to_lowercase().contains("week");
        let agent = format!("Antigravity · {}", fields[0].replace(" models", "").replace(" Models", ""));
        Some(if weekly { Line::new(agent, NO_WINDOW, text) } else { Line::new(agent, text, NO_WINDOW) })
    }).collect();
    if lines.is_empty() { vec![Line::new("Antigravity", "Not reported", "")] } else { lines }
}

/// The deep skill counts its own prompts per site and day, apart from the websites' quotas.
fn web_count(home: &Path, site: &str, day: &str) -> u32 {
    fs::read_to_string(home.join(".local/state").join(format!("{site}-web")).join(day)).ok().and_then(|text| text.trim().parse().ok()).unwrap_or(0)
}

fn web(site: &str, count: u32) -> Line {
    let mut name = if site == "meta" { "Meta AI".to_owned() } else { site[..1].to_uppercase() + &site[1..] };
    name.push_str(" web");
    Line::new(name, NO_WINDOW, format!("{count}/{WEB_DAILY_CAP} today - reset 00h00"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: f64 = 4_102_444_800.0; // 2100-01-01T00:00:00Z

    #[test]
    fn writes_each_window_as_used_percent_and_its_reset() {
        let rate = json!({"primary": {"usedPercent": 31.4, "windowDurationMins": 300, "resetsAt": NOW + 7_500.0}, "secondary": {"usedPercent": 22.5, "windowDurationMins": 10080, "resetsAt": NOW + 3.0 * 86_400.0}});

        let written = line("Claude", &rate, NOW);

        assert_eq!(written, Line::new("Claude", "31% - reset 2h5m", "23% - reset Mon 01h00"));
    }

    #[test]
    fn starts_a_passed_window_from_zero_and_shows_a_missing_one_as_a_dash() {
        let rate = json!({"primary": {"usedPercent": 80, "windowDurationMins": 300, "resetsAt": NOW - 1.0}});

        assert_eq!(line("Codex", &rate, NOW), Line::new("Codex", "0%", NO_WINDOW));
        assert_eq!(quota(12.0, None, false, NOW), "12%");
        assert_eq!(quota(12.0, Some(NOW + 30.0), false, NOW), "12% - reset 0m");
    }

    #[test]
    fn reads_codex_limits_from_the_newest_rollout() {
        let home = std::env::temp_dir().join(format!("vcx-app-quota-{}", std::process::id()));
        let (old, new) = (home.join("sessions/2026/11/24"), home.join("sessions/2026/11/25"));
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::write(old.join("a.jsonl"), r#"{"payload":{"rate_limits":{"primary":{"used_percent":99,"window_minutes":300}}}}"#).unwrap();
        let event = r#"{"payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":22.0,"window_minutes":300,"resets_at":5000000000},"secondary":null}}}"#;
        fs::write(new.join("b.jsonl"), format!("{event}\n{{\"payload\":{{}}}}\n")).unwrap();

        let rate = codex_rate_limits(&home);

        fs::remove_dir_all(&home).unwrap();
        assert_eq!(rate.map(|(rate, _)| rate), Some(json!({"primary": {"usedPercent": 22.0, "windowDurationMins": 300, "resetsAt": 5_000_000_000.0}})));
        assert_eq!(codex_rate_limits(Path::new("/nonexistent")), None);
    }

    #[test]
    fn reads_only_antigravitys_gemini_groups_and_says_when_it_reported_nothing() {
        let output = "Gemini Models\tWeekly Limit Remaining\t12%\t2100-01-03T08:05:00Z\nClaude and GPT models\t5 Hour Limit\t40%\t2100-01-01T02:00:00Z\nnoise\n";

        let lines = antigravity(output, NOW);

        assert_eq!(lines, [Line::new("Antigravity · Gemini", NO_WINDOW, "88% - reset Sun 09h05")]);
        assert_eq!(antigravity("", NOW), [Line::new("Antigravity", "Not reported", "")]);
    }

    #[test]
    fn counts_the_web_prompts_of_the_day_against_the_daily_cap() {
        let home = std::env::temp_dir().join(format!("vcx-app-quota-web-{}", std::process::id()));
        fs::create_dir_all(home.join(".local/state/grok-web")).unwrap();
        fs::write(home.join(".local/state/grok-web/2026-11-26"), "7\n").unwrap();

        let lines = [web("grok", web_count(&home, "grok", "2026-11-26")), web("meta", web_count(&home, "meta", "2026-11-26"))];

        fs::remove_dir_all(&home).unwrap();
        assert_eq!(lines, [Line::new("Grok web", NO_WINDOW, "7/25 today - reset 00h00"), Line::new("Meta AI web", NO_WINDOW, "0/25 today - reset 00h00")]);
    }

    #[test]
    fn reads_at_once_the_shared_claude_read_and_the_last_antigravity_run() {
        let home = std::env::temp_dir().join(format!("vcx-app-quota-quick-{}", std::process::id()));
        let state = home.join("state");
        fs::create_dir_all(&state).unwrap();
        let settings = Settings::parse(br#"{"accounts": [{"id": "work", "name": "Default Claude", "provider": "claude", "enabled": true}]}"#).unwrap();
        vcx_config::usage::record(&state, "work", &json!({"primary": {"usedPercent": 4.0, "windowDurationMins": 300}}), NOW - 3_600.0);
        fs::write(state.join(AGY_FILE), "Gemini Models\tWeekly Limit Remaining\t12%\t2100-01-03T08:05:00Z\n").unwrap();

        let lines = quick(&settings, &home, &state, NOW);

        fs::remove_dir_all(&home).unwrap();
        assert_eq!(lines[..2], [Line::new("Claude", "4%", NO_WINDOW).of("work"), Line::new("Antigravity · Gemini", NO_WINDOW, "88% - reset Sun 09h05").of(AGY_ACCOUNT)]);
    }

    #[test]
    fn shows_an_account_on_a_token_the_week_its_own_turns_reported_under_its_id() {
        let home = std::env::temp_dir().join(format!("vcx-app-quota-token-{}", std::process::id()));
        let state = home.join("state");
        fs::create_dir_all(&state).unwrap();
        let mut settings = Settings::parse(br#"{"accounts": [{"id": "token", "name": "Claude account 2", "provider": "claude", "enabled": true}, {"id": "unused", "name": "Claude account 3", "provider": "claude", "enabled": true}]}"#).unwrap();
        assert!(settings.set_account_token_ending("token", "-123") && settings.set_account_token_ending("unused", "-456"));
        vcx_config::usage::record(&state, "token", &json!({"secondary": {"usedPercent": 37.0, "windowDurationMins": 10080}}), NOW - 3_600.0);

        let sent = message(&quick(&settings, &home, &state, NOW));

        fs::remove_dir_all(&home).unwrap();
        assert_eq!(sent["lines"][0], json!({"agent": "Claude · Claude account 2", "fiveHour": NO_WINDOW, "week": "37%", "account": "token"}));
        assert_eq!(sent["lines"][1], json!({"agent": "Claude · Claude account 3", "fiveHour": NO_WINDOW, "week": NO_WINDOW, "account": "unused"}));
    }

    #[test]
    fn names_an_account_unless_it_is_the_default_one() {
        let account = |name: &str| Account { id: "a".into(), name: name.into(), provider: Provider::Claude, home: None, enabled: true };

        assert_eq!([account_name("Claude", &account("Default Claude")), account_name("Claude", &account("Work"))], ["Claude", "Claude · Work"]);
    }
}
