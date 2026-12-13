//! Which accounts a turn may run on, in what order, and in which environment.

use crate::background_providers;
use crate::options::Options;
use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use vcx_agents::background::{Background, Environment, Failure, object, read_json, text, truthy};
use vcx_agents::token;
use vcx_config::homes::home_directory;
use vcx_config::{Json, Provider, SettingsFile, provider};

const ANY: &str = "auto";
/// How long an account rests when its provider does not say until when.
const LIMIT_PAUSE: Duration = Duration::from_secs(300);
const SPENT: f64 = 100.0;
/// Told by an agent session around VCX to its own processes.
const SESSION_PREFIX: &str = "FLEET_";
const SESSION_FORMAT: &str = "VCX_SESSION_FORMAT";
const SEARCHED: &str = ":/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin";

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

pub struct Candidate {
    pub provider: Provider,
    pub background: &'static Background,
    pub id: String,
    pub account: Json,
}

/// The accounts that can take a turn now, the best first; `current` is the one the conversation is on.
pub fn candidates(settings: &Json, state: &Path, options: &Options, current: Option<&str>) -> Vec<Candidate> {
    let preferred = options.preferred.clone().unwrap_or_else(|| text(settings, "defaultProvider").unwrap_or_default().to_owned());
    let automatic = |provider: &Provider| provider.facts().fallback && provider.name() != preferred;
    let mut accounts = settings.get("accounts").and_then(Json::as_array).unwrap_or_default().to_vec();
    accounts.extend(background_providers().filter(|(provider, _)| provider.built_in()).map(|(provider, _)| object([("id", provider.name().into()), ("provider", provider.name().into())])));

    let order = background_providers().filter(|(provider, _)| provider.name() == preferred).chain(background_providers().filter(|(provider, _)| automatic(provider)));
    let mut found: Vec<Candidate> = order.flat_map(|(provider, background)| {
        let own = accounts.iter().filter(move |account| text(account, "provider") == Some(provider.name()) && account.get("enabled").is_none_or(|enabled| truthy(Some(enabled))));
        own.map(move |account| Candidate { provider, background, id: text(account, "id").unwrap_or_default().to_owned(), account: account.clone() })
    }).collect();
    if options.subscription_only {
        found.retain(|candidate| candidate.background.signed_in.is_some());
    }
    let ranks: Vec<&str> = settings.get("fallbackOrder").and_then(Json::as_array).unwrap_or_default().iter().filter_map(Json::as_str).collect();
    found.sort_by_key(|candidate| (preferred != ANY && candidate.provider.name() != preferred, ranks.iter().rposition(|id| *id == candidate.id).unwrap_or(ranks.len())));
    if preferred == ANY {
        found.sort_by_key(|candidate| Some(candidate.id.as_str()) != current);
    }
    let (usage, now) = (read_json(&state.join("usage.json")), now());
    let rested = |id: &str| settings.get("limits").and_then(|limits| limits.get(id)).and_then(Json::as_f64).is_none_or(|until| until <= now);
    found.retain(|candidate| rested(&candidate.id) && !spent(candidate, &usage, now));
    found
}

/// Whether the usage the windows last read, or a limit the provider keeps itself, stops this account.
fn spent(candidate: &Candidate, usage: &Json, now: f64) -> bool {
    let windows = usage.get(&candidate.id).and_then(|account| account.get("rate")).cloned().unwrap_or_default();
    let figure = |window: &Json, key: &str| window.get(key).and_then(Json::as_f64).unwrap_or_default();
    windows.entries().any(|(_, window)| figure(window, "usedPercent") >= SPENT && figure(window, "resetsAt") > now)
        || candidate.background.limited_elsewhere.is_some_and(|limited| limited(&candidate.id, &windows, now))
}

/// Rests an account until `reset` for his windows too. A settings file that cannot be written leaves it unrested.
pub fn rest(folder: &Path, id: &str, reset: Option<f64>) {
    let now = now();
    let until = reset.filter(|reset| *reset > now).unwrap_or(now + LIMIT_PAUSE.as_secs_f64());
    let _ = SettingsFile::new(folder).update(|settings| {
        let _ = settings.set_limit(id, settings.limit(id).unwrap_or_default().max(until));
    });
}

/// What an account's command inherits: no metered key, nothing of an agent session around VCX, and the folders of
/// `homes`.
pub fn environment(candidate: &Candidate, homes: &[(&'static str, &Path)]) -> Environment {
    let own = |name: &str| background_providers().filter_map(|(_, background)| background.environment_prefix).any(|prefix| name.starts_with(prefix));
    let set = |name: &str| name == "PATH" || homes.iter().any(|(home, _)| *home == name);
    let kept = |name: &str| !(provider::withheld(name) || own(name) || name.starts_with(SESSION_PREFIX) || name == SESSION_FORMAT || set(name));
    let mut environment: Environment = std::env::vars_os().filter(|(name, _)| kept(&name.to_string_lossy())).collect();
    environment.extend(homes.iter().map(|(name, folder)| ((*name).into(), folder.into())));
    let mut path = home_directory().join(".local/bin").into_os_string();
    path.push(SEARCHED);
    let mut add = |name: &str, value: OsString| environment.push((name.into(), value));
    add("PATH", path);
    if let Some(login) = &candidate.provider.facts().login {
        if let Some(home) = text(&candidate.account, "home").filter(|home| !home.is_empty()) {
            add(login.variable, home.into());
        }
        let kind = login.token.as_ref().filter(|_| truthy(candidate.account.get("tokenEnding")));
        if let Some((kind, token)) = kind.and_then(|kind| Some((kind, token::read(kind, &candidate.id)?))) {
            add(kind.variable, token.into());
        }
    }
    environment
}

/// Refuses an account whose command holds no subscription sign-in.
pub fn require_subscription(candidate: &Candidate, environment: &Environment) -> Result<(), Failure> {
    match candidate.background.signed_in.map(|signed_in| signed_in(environment)) {
        Some(Ok(true)) => Ok(()),
        Some(Err(Failure::Cancelled(status))) => Err(Failure::Cancelled(status)),
        _ => Err(Failure::Unavailable("configured subscription sign-in unavailable".into())),
    }
}
