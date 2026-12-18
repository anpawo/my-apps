//! The quota popover: the 5-hour and weekly quota of every agent on this Mac, read by each
//! provider's module, and the deep skill's daily web prompts.

use crate::providers;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;
use vcx_config::{Account, Provider, Settings};

/// A usage endpoint can answer HTTP 429 when polled, so a reopened popover within a minute shows the last read.
pub const CACHE_LIFE: Duration = Duration::from_secs(60);
/// MAX_PROMPTS_PER_DAY in ~/.claude/skills/deep/ask-web.mjs.
const WEB_DAILY_CAP: u32 = 25;

/// A chat website only the deep skill asks, within its daily cap; `key` names its prompt counter.
struct WebSite {
    key: &'static str,
    label: &'static str,
}

const WEB_SITES: [WebSite; 4] = [
    WebSite { key: "gemini", label: "Gemini" },
    WebSite { key: "grok", label: "Grok" },
    WebSite { key: "muse", label: "Muse" },
    WebSite { key: "meta", label: "Meta AI" },
];
const FIVE_HOURS_MINUTES: i64 = 300;
const WEEK_MINUTES: i64 = 10_080;
pub(crate) const NO_WINDOW: &str = "–";
pub(crate) const READING: &str = "Reading…";
const WEEKLY_ZONE: &str = "Europe/Paris";

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub agent: String,
    pub five_hour: String,
    pub week: String,
    /// The id of the settings account the line reads, for its block in the sheet; empty for what is no account.
    pub account: String,
}

impl Line {
    pub(crate) fn new(agent: impl Into<String>, five_hour: impl Into<String>, week: impl Into<String>) -> Self {
        Line { agent: agent.into(), five_hour: five_hour.into(), week: week.into(), account: String::new() }
    }

    pub(crate) fn of(mut self, account: &str) -> Self {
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

/// What each provider's quota is read from. `state` is the worker's folder, where each account's newest read is shared
/// with the sessions.
#[derive(Clone, Copy)]
pub(crate) struct Sources<'a> {
    pub settings: &'a Settings,
    pub accounts: &'a [Account],
    pub home: &'a Path,
    pub state: &'a Path,
    pub now: f64,
}

/// A provider's lines of the popover.
pub(crate) trait Quota: Sync {
    /// What reads at once, with no network and no process run, shown while `read` runs.
    fn quick(&self, sources: &Sources) -> Vec<Line>;
    fn read(&self, sources: &Sources) -> Vec<Line>;
}

/// Reads every line; it blocks for as long as the slowest source.
pub fn read(settings: &Settings, home: &Path, state: &Path, now: f64) -> Vec<Line> {
    let sources = Sources { settings, accounts: &settings.candidates(None), home, state, now };
    let mut lines: Vec<Line> = thread::scope(|scope| {
        let running = Provider::ALL.map(|provider| scope.spawn(move || providers::of(provider).read(&sources)));
        running.into_iter().flat_map(|lines| lines.join().unwrap_or_default()).collect()
    });
    lines.extend(web_lines(home));
    lines
}

pub fn quick(settings: &Settings, home: &Path, state: &Path, now: f64) -> Vec<Line> {
    let sources = Sources { settings, accounts: &settings.candidates(None), home, state, now };
    let mut lines: Vec<Line> = Provider::ALL.into_iter().flat_map(|provider| providers::of(provider).quick(&sources)).collect();
    lines.extend(web_lines(home));
    lines
}

fn web_lines(home: &Path) -> [Line; WEB_SITES.len()] {
    let today = jiff::Zoned::now().date().to_string();
    WEB_SITES.map(|site| web(&site, web_count(home, site.key, &today)))
}

pub(crate) fn account_name(account: &Account) -> String {
    let agent = account.provider.label();
    if account.name.is_empty() || account.name.starts_with("Default ") { agent.to_owned() } else { format!("{agent} · {}", account.name) }
}

/// `primary`/`secondary` windows as the worker reports them: `usedPercent`, `windowDurationMins`, `resetsAt`.
pub(crate) fn line(agent: &str, rate: &Value, now: f64) -> Line {
    let text = |minutes: i64| {
        let window = ["primary", "secondary"].iter().filter_map(|key| rate.get(key)).find(|window| window["windowDurationMins"].as_i64() == Some(minutes));
        match window.and_then(|window| window["usedPercent"].as_f64().map(|used| (used, window["resetsAt"].as_f64()))) {
            Some((used, reset)) => quota(used, reset, minutes == WEEK_MINUTES, now),
            None => NO_WINDOW.to_owned(),
        }
    };
    Line::new(agent, text(FIVE_HOURS_MINUTES), text(WEEK_MINUTES))
}

pub(crate) fn quota(used: f64, reset: Option<f64>, weekly: bool, now: f64) -> String {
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

/// The deep skill counts its own prompts per site and day, apart from the websites' quotas.
fn web_count(home: &Path, site: &str, day: &str) -> u32 {
    fs::read_to_string(home.join(".local/state").join(format!("{site}-web")).join(day)).ok().and_then(|text| text.trim().parse().ok()).unwrap_or(0)
}

fn web(site: &WebSite, count: u32) -> Line {
    Line::new(format!("{} web", site.label), NO_WINDOW, format!("{count}/{WEB_DAILY_CAP} today - reset 00h00"))
}

/// The day's messages to a website a session chats with (`uncapped` in ask-web.mjs).
pub(crate) fn site_line(home: &Path, provider: Provider) -> Line {
    site_line_on(home, provider, &jiff::Zoned::now().date().to_string())
}

fn site_line_on(home: &Path, provider: Provider, day: &str) -> Line {
    Line::new(format!("{} web", provider.label()), NO_WINDOW, format!("{} today, no cap", web_count(home, provider.name(), day)))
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
    fn counts_the_web_prompts_of_the_day_against_the_daily_cap_unless_the_site_has_none() {
        let home = std::env::temp_dir().join(format!("vcx-app-quota-web-{}", std::process::id()));
        fs::create_dir_all(home.join(".local/state/grok-web")).unwrap();
        fs::write(home.join(".local/state/grok-web/2026-11-26"), "7\n").unwrap();
        fs::create_dir_all(home.join(".local/state/kimi-web")).unwrap();
        fs::write(home.join(".local/state/kimi-web/2026-11-26"), "40\n").unwrap();
        let site = |key: &str| WEB_SITES.iter().find(|site| site.key == key).unwrap();

        let mut lines = ["grok", "meta"].map(|key| web(site(key), web_count(&home, key, "2026-11-26"))).to_vec();
        lines.push(site_line_on(&home, Provider::Kimi, "2026-11-26"));

        fs::remove_dir_all(&home).unwrap();
        assert_eq!(lines, [Line::new("Grok web", NO_WINDOW, "7/25 today - reset 00h00"), Line::new("Meta AI web", NO_WINDOW, "0/25 today - reset 00h00"), Line::new("Kimi web", NO_WINDOW, "40 today, no cap")]);
    }

    #[test]
    fn reads_at_once_the_shared_claude_read_and_the_last_antigravity_run() {
        let home = std::env::temp_dir().join(format!("vcx-app-quota-quick-{}", std::process::id()));
        let state = home.join("state");
        fs::create_dir_all(&state).unwrap();
        let settings = Settings::parse(br#"{"accounts": [{"id": "work", "name": "Default Claude", "provider": "claude", "enabled": true}]}"#).unwrap();
        vcx_config::usage::record(&state, "work", &json!({"primary": {"usedPercent": 4.0, "windowDurationMins": 300}}), NOW - 3_600.0);
        fs::write(state.join(providers::agy::LAST_OUTPUT), "Gemini Models\tWeekly Limit Remaining\t12%\t2100-01-03T08:05:00Z\n").unwrap();

        let lines = quick(&settings, &home, &state, NOW);

        fs::remove_dir_all(&home).unwrap();
        assert_eq!(lines[..2], [Line::new("Claude", "4%", NO_WINDOW).of("work"), Line::new("Antigravity · Gemini", NO_WINDOW, "88% - reset Sun 09h05").of("agy")]);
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

        assert_eq!([account_name(&account("Default Claude")), account_name(&account("Work"))], ["Claude", "Claude · Work"]);
    }
}
