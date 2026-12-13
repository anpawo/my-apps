//! Which provider a session runs and how its connection starts, as the Swift `Session` picks them: the checkpoint's
//! account, else the first available one for his default provider, each started with the environment
//! `agentEnvironment` gives it.

use crate::fleet;
use std::path::{Path, PathBuf};
use tokio::sync::mpsc::UnboundedReceiver;
use vcx_agents::{Connection, Incoming};
use vcx_config::provider::{Token, withheld};
use vcx_config::{Account, Provider, Settings};

const UNSET: [&str; 3] = ["PWD", "OLDPWD", "SHLVL"];
const FIXED_PATH: [&str; 6] = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"];
const BUILD_QUEUE: &str = ".local/lib/build-stack/bin";

pub fn built_in(provider: Provider) -> Account {
    Account { id: format!("{provider}-default"), name: format!("Default {}", provider.label()), provider, home: None, enabled: true }
}

/// `forced` is a test's provider; `saved` the account a checkpoint names; `now` in seconds since 1970.
pub fn choose(settings: &Settings, forced: Option<Provider>, saved: Option<&str>, now: f64) -> Account {
    if let Some(provider) = forced {
        return settings.candidates(Some(provider)).into_iter().find(|account| account.provider == provider).unwrap_or_else(|| built_in(provider));
    }
    let mut restorable = settings.accounts().into_iter().chain(settings.enabled().into_iter().filter(|account| account.provider.built_in()));
    if let Some(account) = saved.and_then(|id| restorable.find(|account| account.id == id)) {
        return account;
    }
    settings.available(Provider::named(&settings.default_provider()), now).into_iter().next().unwrap_or_else(|| built_in(Provider::default()))
}

/// The variable naming the account's profile folder and the folder, unless its provider is not passed its default
/// one (`Login::passes_default`).
pub(crate) fn profile(account: &Account, home: &Path) -> Option<(&'static str, String)> {
    let login = account.provider.facts().login.as_ref()?;
    let default = home.join(account.provider.facts().home);
    account.home.clone().filter(|profile| login.passes_default || Path::new(profile) != default).map(|profile| (login.variable, profile))
}

/// The agent's environment; `fleet` is its session's Fleet file.
pub fn environment(account: &Account, home: &Path, fleet: &str) -> Vec<(String, String)> {
    let mut environment = environment_from(std::env::vars().collect(), account, home, fleet);
    if let Some(kind) = default_login_token(account, home) {
        environment.extend(vcx_agents::token::read(kind, &account.id).map(|token| (kind.variable.to_owned(), token)));
    }
    environment
}

/// An account added with a token has no login of its own: the provider takes the token over the default login's. A
/// resumed conversation names the default home outright (07/12: Basile's window then ran on his own login and its limit).
fn default_login_token(account: &Account, home: &Path) -> Option<&'static Token> {
    account.provider.token().filter(|_| profile(account, home).is_none())
}

pub(crate) fn has_token(account: &Account, environment: &[(String, String)]) -> bool {
    account.provider.token().is_some_and(|token| environment.iter().any(|(key, _)| key == token.variable))
}

/// `inherited` is the worker's own environment: a Fleet file there belongs to another session.
fn environment_from(inherited: Vec<(String, String)>, account: &Account, home: &Path, fleet: &str) -> Vec<(String, String)> {
    let inherited_path: String = inherited.iter().find(|(key, _)| key == "PATH").map(|(_, value)| value.clone()).unwrap_or_default();
    let mut environment: Vec<(String, String)> = inherited
        .into_iter()
        .filter(|(key, _)| !withheld(key) && !UNSET.contains(&key.as_str()))
        .filter(|(key, _)| key != "PATH" && !fleet::VARIABLES.contains(&key.as_str()))
        .collect();
    let queue = home.join(BUILD_QUEUE);
    let fixed = std::iter::once(home.join(".local/bin").to_string_lossy().into_owned()).chain(FIXED_PATH.map(str::to_owned));
    let mut path: Vec<String> = Vec::new();
    for entry in queue.is_dir().then(|| queue.to_string_lossy().into_owned()).into_iter().chain(inherited_path.split(':').map(str::to_owned)).chain(fixed) {
        if !entry.is_empty() && !path.contains(&entry) {
            path.push(entry);
        }
    }
    environment.push(("PATH".into(), path.join(":")));
    if let Some((variable, profile)) = profile(account, home) {
        environment.push((variable.into(), profile));
    }
    environment.extend(fleet::variables(fleet));
    environment
}

/// The provider's own folder: the account's, else its default one in his home.
pub fn folder(account: &Account, home: &Path) -> PathBuf {
    account.home.as_ref().map_or_else(|| home.join(account.provider.facts().home), PathBuf::from)
}

pub struct Start<'a> {
    pub account: &'a Account,
    pub settings: &'a Settings,
    /// `bypass`, or a mode that asks first: his settings' unless the session chose another.
    pub mode: &'a str,
    /// Where the agent's stderr goes, kept per conversation.
    pub log: PathBuf,
    /// VCX's settings folder.
    pub settings_folder: &'a Path,
    /// A test's agent in place of the provider's command, with no sign-in check.
    pub fixture: Option<Vec<String>>,
    pub cwd: &'a str,
    /// The session's Fleet file, beside which its progress and task files sit.
    pub fleet: &'a str,
}

pub type Started = (Connection, UnboundedReceiver<Incoming>);

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: f64 = 1_000_000.0;

    fn settings(text: &str) -> Settings {
        Settings::parse(text.as_bytes()).unwrap()
    }

    #[test]
    fn takes_the_first_account_of_his_default_provider() {
        let chosen = choose(&settings(r#"{"defaultProvider": "codex"}"#), None, None, NOW);

        assert_eq!(chosen.id, "codex-default");
    }

    #[test]
    fn skips_an_account_still_limited_and_tries_the_next() {
        let chosen = choose(&settings(r#"{"defaultProvider": "claude", "limits": {"claude-default": 2000000}}"#), None, None, NOW);

        assert_eq!(chosen.id, "codex-default");
    }

    #[test]
    fn reopens_the_account_a_checkpoint_names_even_a_built_in_one() {
        let chosen = choose(&settings(r#"{"defaultProvider": "codex"}"#), None, Some("qwen"), NOW);

        assert_eq!((chosen.id.as_str(), chosen.provider), ("qwen", Provider::Qwen));
    }

    #[test]
    fn a_tests_provider_wins_over_his_settings() {
        let chosen = choose(&settings(r#"{"defaultProvider": "codex"}"#), Some(Provider::Agy), Some("codex-default"), NOW);

        assert_eq!(chosen.provider, Provider::Agy);
    }

    #[test]
    fn never_passes_a_metered_key_or_the_default_claude_home() {
        let home = Path::new("/Users/fixture");
        let account = Account { id: "claude-default".into(), name: "Default Claude".into(), provider: Provider::Claude, home: Some("/Users/fixture/.claude".into()), enabled: true };

        let environment = environment(&account, home, "");

        assert!(environment.iter().all(|(key, _)| !withheld(key)));
        assert!(environment.iter().any(|(key, value)| key == "PATH" && value.split(':').any(|entry| entry == "/usr/bin")));
    }

    #[test]
    fn a_token_account_resumed_on_the_default_claude_home_still_takes_its_token() {
        let home = Path::new("/Users/fixture");
        let resumed = Account { id: "T1".into(), name: "Basile's Claude".into(), provider: Provider::Claude, home: Some("/Users/fixture/.claude".into()), enabled: true };
        let profiled = Account { home: Some("/Users/fixture/.claude-work".into()), ..resumed.clone() };

        let takes = [&resumed, &profiled].map(|account| default_login_token(account, home).is_some());

        assert_eq!(takes, [true, false]);
    }

    #[test]
    fn gives_a_codex_profile_its_own_home() {
        let account = Account { id: "codex-work".into(), name: "Work".into(), provider: Provider::Codex, home: Some("/tmp/codex-work".into()), enabled: true };

        let environment = environment(&account, Path::new("/Users/fixture"), "");

        assert!(environment.contains(&("CODEX_HOME".into(), "/tmp/codex-work".into())));
    }

    fn codex_account() -> Account {
        Account { id: "codex-default".into(), name: "Default Codex".into(), provider: Provider::Codex, home: None, enabled: true }
    }

    fn named<'a>(environment: &'a [(String, String)], key: &str) -> Vec<&'a str> {
        environment.iter().filter(|(name, _)| name == key).map(|(_, value)| value.as_str()).collect()
    }

    #[test]
    fn an_agents_fleet_progress_and_task_files_are_its_own_sessions_never_inherited_ones() {
        let inherited = [("FLEET_CONTEXT_FILE", "/tmp/other/task.context"), ("VCX_PROGRESS_FILE", "/tmp/other/task.progress"), ("VCX_TASK_FILE", "/tmp/other/task.goal"), ("PATH", "/usr/bin")].map(|(key, value)| (key.to_owned(), value.to_owned()));

        let own = environment_from(inherited.to_vec(), &codex_account(), Path::new("/Users/fixture"), "/tmp/fleet-a/task.context");
        let none = environment_from(inherited.to_vec(), &codex_account(), Path::new("/Users/fixture"), "");

        assert_eq!(fleet::VARIABLES.map(|key| named(&own, key)), [vec!["/tmp/fleet-a/task.context"], vec!["/tmp/fleet-a/task.progress"], vec!["/tmp/fleet-a/task.goal"]]);
        assert!(fleet::VARIABLES.iter().all(|key| named(&none, key).is_empty()));
    }

    #[test]
    fn names_each_provider_as_the_swift_app_does() {
        assert_eq!([Provider::Codex, Provider::Claude, Provider::Agy, Provider::Qwen].map(Provider::label), ["Codex", "Claude", "Antigravity", "Qwen"]);
    }
}
