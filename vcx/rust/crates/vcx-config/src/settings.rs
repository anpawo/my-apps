//! His `settings.json`, the one the Swift app (`Settings.swift`) and `background.py` (`preferences()`) read and write.
//! Typed accessors read over the file as it stands, so a key this code does not know survives a write, and a write
//! takes `settings.lock` the way both of them do: re-read under the lock, change, write in one move.

use crate::homes::{private_folder, write_private, PRIVATE_FILE};
use crate::json::{Document, Json, Style};
use crate::provider::Provider;
use std::fs;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

pub const DEFAULT_PROVIDER: &str = "auto";
pub const DEFAULT_MODE: &str = "bypass";
const TOKEN_ENDING: &str = "tokenEnding";
/// The model a login's windows open on; none (or empty) is the provider's own default.
const ACCOUNT_MODEL: &str = "model";
/// What he changed on a connection that is no login, by id (`qwen`, `agy`, or the URL of a Qwen server he added):
/// `{"name": "Work Gemini", "enabled": false, "removed": true}`, each key only once he set it. `accounts` holds his
/// logins alone.
const CONNECTIONS: &str = "connections";
pub const QWEN_URL: &str = "http://100.100.151.8:8087/v1/chat/completions";
pub const QWEN_PROXY: &str = "socks5h://127.0.0.1:1056";
pub const QWEN_MODEL: &str = "qwen4-35b-a3b";
/// The PC's models and the server each is on: Qwen4 35B A3B NVFP4 on extensa (`qwen4 start`, the default: it is the
/// one worth the PC's GPU), Qwen3.6 with MTP on llama-server, and the weaker 9B abliterated one on Ollama.
pub const QWEN_PC_MODELS: [(&str, &str); 3] =
    [(QWEN_MODEL, QWEN_URL), ("qwen3.6-35b-a3b", "http://100.100.151.8:8080/v1/chat/completions"), ("qwen3.5-9b-abl", "http://100.100.151.8:11434/api/chat")];
/// The PC's model servers, in the order the model menu lists them: name, base URL, and the shape it answers in
/// (`openai` `/v1/models` and `/v1/chat/completions`, or `ollama` `/api/tags` and `/api/chat`). What each one serves is
/// asked of it, never kept here.
pub const QWEN_PC_SERVICES: [(&str, &str, &str); 4] = [
    ("extensa", "http://100.100.151.8:8087", "openai"),
    ("llama-server", "http://100.100.151.8:8080", "openai"),
    ("gemma", "http://100.100.151.8:8090", "openai"),
    ("ollama", "http://100.100.151.8:11434", "ollama"),
];
/// The `/qwen` host: the PC through the tailnet's SOCKS (on the server of its model); the Mac runs no model.
pub const QWEN_HOSTS: [(&str, &str, &str); 1] = [("pc", QWEN_URL, QWEN_PROXY)];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub provider: Provider,
    /// The provider's home (`CLAUDE_CONFIG_DIR` or `CODEX_HOME`); none for the default one.
    pub home: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Qwen {
    pub url: String,
    pub proxy: String,
    pub model: String,
    pub wake: bool,
    /// His own endpoints (`/qwen server add`), asked beside the PC's services for the models they serve.
    pub servers: Vec<String>,
}

impl Qwen {
    /// `pc`, or `custom` for any other endpoint.
    pub fn host(&self) -> &'static str {
        let on_pc = |name: &str| name == "pc" && QWEN_PC_MODELS.iter().any(|(_, url)| *url == self.url);
        QWEN_HOSTS.iter().find(|(name, url, proxy)| (*url == self.url || on_pc(name)) && *proxy == self.proxy).map_or("custom", |host| host.0)
    }
}

/// The PC server `model` is on, or the default one for a model it does not serve.
fn pc_url(model: &str) -> &'static str {
    QWEN_PC_MODELS.iter().find(|(name, _)| *name == model).map_or(QWEN_URL, |(_, url)| url)
}

impl Account {
    fn new(id: &str, name: &str, provider: Provider) -> Self {
        Account { id: id.into(), name: name.into(), provider, home: None, enabled: true }
    }

    fn from_json(value: &Json) -> Option<Self> {
        Some(Account {
            id: value.get("id")?.as_str()?.to_owned(),
            name: value.get("name").and_then(Json::as_str).unwrap_or_default().to_owned(),
            provider: Provider::named(value.get("provider")?.as_str()?)?,
            home: value.get("home").and_then(Json::as_str).map(str::to_owned),
            enabled: value.get("enabled").and_then(Json::as_bool).unwrap_or(true),
        })
    }

    fn to_json(&self) -> Json {
        let mut value = Json::default();
        value.set("id", Json::from(self.id.as_str()));
        value.set("name", Json::from(self.name.as_str()));
        value.set("provider", Json::from(self.provider.name()));
        if let Some(home) = &self.home {
            value.set("home", Json::from(home.as_str()));
        }
        value.set("enabled", Json::from(self.enabled));
        value
    }
}

/// The accounts a file without any holds, as the Swift app's `Preferences` declares them.
pub fn default_accounts() -> Vec<Account> {
    Provider::ALL.into_iter().filter(|provider| !provider.built_in()).map(|provider| Account::new(&format!("{provider}-default"), &format!("Default {}", provider.label()), provider)).collect()
}

#[derive(Debug, Clone, Default)]
pub struct Settings {
    document: Document,
}

impl Settings {
    /// An object, or an empty file read as no settings at all.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.iter().all(u8::is_ascii_whitespace) {
            return Ok(Settings::default());
        }
        let document = Document::parse(bytes)?;
        if !matches!(document.root, Json::Object(_)) {
            return Err("The settings are not a JSON object.".into());
        }
        Ok(Settings { document })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        self.document.to_bytes()
    }

    /// Who wrote the file last; a new value is written the same way.
    pub fn style(&self) -> Style {
        self.document.style
    }

    /// Any key, typed or not.
    pub fn get(&self, key: &str) -> Option<&Json> {
        self.document.root.get(key)
    }

    pub fn set(&mut self, key: &str, value: Json) {
        self.document.root.set(key, value);
    }

    fn text(&self, key: &str, default: &str) -> String {
        self.get(key).and_then(Json::as_str).unwrap_or(default).to_owned()
    }

    /// `auto` or a provider; the key is `defaultProvider`, since workers of older builds wrote a session's pick
    /// into `provider`.
    pub fn default_provider(&self) -> String {
        self.text("defaultProvider", DEFAULT_PROVIDER)
    }

    pub fn set_default_provider(&mut self, provider: &str) {
        self.set("defaultProvider", Json::from(provider));
    }

    /// `bypass` or `default`: whether agents ask before acting.
    pub fn mode(&self) -> String {
        self.text("mode", DEFAULT_MODE)
    }

    pub fn set_mode(&mut self, mode: &str) {
        self.set("mode", Json::from(mode));
    }

    pub fn accounts(&self) -> Vec<Account> {
        match self.get("accounts").and_then(Json::as_array) {
            Some(items) => items.iter().filter_map(Account::from_json).collect(),
            None => default_accounts(),
        }
    }

    pub fn account(&self, id: &str) -> Option<Account> {
        self.accounts().into_iter().find(|account| account.id == id)
    }

    /// The account objects as they stand, the defaults written out first when the file has none.
    fn account_values(&mut self) -> &mut Vec<Json> {
        if self.get("accounts").and_then(Json::as_array).is_none() {
            self.set("accounts", Json::Array(default_accounts().iter().map(Account::to_json).collect()));
        }
        self.document.root.get_mut("accounts").and_then(Json::as_array_mut).expect("accounts was just made an array")
    }

    fn change_account(&mut self, id: &str, key: &str, value: Json) -> bool {
        let found = self.account_values().iter_mut().find(|item| item.get("id").and_then(Json::as_str) == Some(id));
        match found {
            Some(item) => {
                item.set(key, value);
                true
            }
            None => false,
        }
    }

    /// Adds the account unless one has its id already; returns whether it was added.
    pub fn add_account(&mut self, account: &Account) -> bool {
        let values = self.account_values();
        if values.iter().any(|item| item.get("id").and_then(Json::as_str) == Some(account.id.as_str())) {
            return false;
        }
        values.push(account.to_json());
        true
    }

    /// Takes the account or connection out of his settings; returns whether it was there. A Qwen server leaves his
    /// list; a built-in one has nothing to leave, so it is kept as removed, without what he had changed on it.
    pub fn remove_account(&mut self, id: &str) -> bool {
        if self.connects(id) {
            let mut left = Json::default();
            if !self.remove_qwen_server(id) {
                left.set("removed", Json::from(true));
            }
            self.connection_values().set(id, left);
            return true;
        }
        let values = self.account_values();
        let before = values.len();
        values.retain(|item| item.get("id").and_then(Json::as_str) != Some(id));
        values.len() != before
    }

    pub fn set_account_enabled(&mut self, id: &str, enabled: bool) -> bool {
        self.change_connection(id, "enabled", Json::from(enabled)) || self.change_account(id, "enabled", Json::from(enabled))
    }

    pub fn set_account_name(&mut self, id: &str, name: &str) -> bool {
        self.change_connection(id, "name", Json::from(name)) || self.change_account(id, "name", Json::from(name))
    }

    /// Brings back a built-in connection he deleted, as it first was; returns whether it was deleted.
    pub fn restore_account(&mut self, id: &str) -> bool {
        let removed = self.kept(id, "removed").and_then(Json::as_bool) == Some(true);
        if removed {
            self.connection_values().set(id, Json::default());
        }
        removed
    }

    /// Whether `id` is a connection that is no login: Qwen, agy, or a Qwen server he added.
    fn connects(&self, id: &str) -> bool {
        Provider::named(id).is_some_and(Provider::built_in) || self.qwen().servers.iter().any(|url| url == id)
    }

    fn kept(&self, id: &str, key: &str) -> Option<&Json> {
        self.get(CONNECTIONS)?.get(id)?.get(key)
    }

    fn kept_enabled(&self, id: &str) -> bool {
        self.kept(id, "enabled").and_then(Json::as_bool).unwrap_or(true)
    }

    fn connection_values(&mut self) -> &mut Json {
        if !matches!(self.get(CONNECTIONS), Some(Json::Object(_))) {
            self.set(CONNECTIONS, Json::default());
        }
        self.document.root.get_mut(CONNECTIONS).expect("connections was just made an object")
    }

    fn change_connection(&mut self, id: &str, key: &str, value: Json) -> bool {
        if !self.connects(id) {
            return false;
        }
        let all = self.connection_values();
        if !matches!(all.get(id), Some(Json::Object(_))) {
            all.set(id, Json::default());
        }
        all.get_mut(id).expect("the connection was just made an object").set(key, value);
        true
    }

    /// Qwen or agy: one account each unless he deleted it, under the name and state he gave it or its own.
    fn built_in(&self, provider: Provider) -> Vec<Account> {
        let id = provider.name();
        if self.kept(id, "removed").and_then(Json::as_bool) == Some(true) {
            return Vec::new();
        }
        let given = self.kept(id, "name").and_then(Json::as_str);
        vec![Account { enabled: self.kept_enabled(id), ..Account::new(id, given.unwrap_or(provider.label()), provider) }]
    }

    /// Everything the Accounts tab has a block for: his logins, Qwen and agy, then his Qwen servers, each under its URL.
    pub fn connections(&self) -> Vec<Account> {
        let servers = self.qwen().servers;
        let named = |url: &String| Account { enabled: self.kept_enabled(url), ..Account::new(url, self.kept(url, "name").and_then(Json::as_str).unwrap_or(url), Provider::Qwen) };
        self.ordered().into_iter().chain(servers.iter().map(named)).collect()
    }

    /// His Qwen servers left enabled: the ones asked for the models they serve.
    pub fn enabled_qwen_servers(&self) -> Vec<String> {
        self.qwen().servers.into_iter().filter(|url| self.kept_enabled(url)).collect()
    }

    /// The end of the token an account was added with, shown in place of a login's email; the token itself is in
    /// his keychain.
    pub fn set_account_token_ending(&mut self, id: &str, ending: &str) -> bool {
        self.change_account(id, TOKEN_ENDING, Json::from(ending))
    }

    pub fn account_token_ending(&self, id: &str) -> Option<String> {
        let accounts = self.get("accounts")?.as_array()?;
        let account = accounts.iter().find(|item| item.get("id").and_then(Json::as_str) == Some(id))?;
        account.get(TOKEN_ENDING)?.as_str().map(str::to_owned)
    }

    /// `model`, or none for the provider's own default, is what a window moved onto the login opens on.
    pub fn set_account_model(&mut self, id: &str, model: Option<&str>) -> bool {
        let value = Json::from(model.unwrap_or_default());
        self.change_connection(id, ACCOUNT_MODEL, value.clone()) || self.change_account(id, ACCOUNT_MODEL, value)
    }

    pub fn account_model(&self, id: &str) -> Option<String> {
        if self.connects(id) {
            return self.kept(id, ACCOUNT_MODEL)?.as_str().filter(|model| !model.is_empty()).map(str::to_owned);
        }
        let accounts = self.get("accounts")?.as_array()?;
        let account = accounts.iter().find(|item| item.get("id").and_then(Json::as_str) == Some(id))?;
        account.get(ACCOUNT_MODEL)?.as_str().filter(|model| !model.is_empty()).map(str::to_owned)
    }

    /// Each account's limit: the time, in seconds since 1970, before which it is not tried.
    pub fn limits(&self) -> Vec<(String, f64)> {
        let Some(limits) = self.get("limits") else { return Vec::new() };
        limits.entries().filter_map(|(id, reset)| Some((id.to_owned(), reset.as_f64()?))).collect()
    }

    pub fn limit(&self, account: &str) -> Option<f64> {
        self.get("limits")?.get(account)?.as_f64()
    }

    pub fn set_limit(&mut self, account: &str, reset: f64) -> Result<(), String> {
        let reset = Json::number(reset).ok_or("A limit is a finite time.")?;
        if !matches!(self.get("limits"), Some(Json::Object(_))) {
            self.set("limits", Json::default());
        }
        self.document.root.get_mut("limits").expect("limits was just made an object").set(account, reset);
        Ok(())
    }

    pub fn qwen(&self) -> Qwen {
        Qwen {
            url: self.text("qwenURL", QWEN_URL),
            proxy: self.text("qwenProxy", QWEN_PROXY),
            model: self.text("qwenModel", QWEN_MODEL),
            wake: self.get("qwenWake").and_then(Json::as_bool).unwrap_or(false),
            servers: self.get("qwenServers").and_then(Json::as_array).map(|list| list.iter().filter_map(Json::as_str).map(str::to_owned).collect()).unwrap_or_default(),
        }
    }

    /// Writes only the fields that differ, so an untouched field keeps its bytes.
    pub fn set_qwen(&mut self, qwen: &Qwen) {
        let current = self.qwen();
        if qwen.url != current.url {
            self.set("qwenURL", Json::from(qwen.url.as_str()));
        }
        if qwen.proxy != current.proxy {
            self.set("qwenProxy", Json::from(qwen.proxy.as_str()));
        }
        if qwen.model != current.model {
            self.set("qwenModel", Json::from(qwen.model.as_str()));
        }
        if qwen.wake != current.wake {
            self.set("qwenWake", Json::from(qwen.wake));
        }
        if qwen.servers != current.servers {
            self.set("qwenServers", Json::Array(qwen.servers.iter().map(|url| Json::from(url.as_str())).collect()));
        }
    }

    /// Adds `url` to his own Qwen servers; false when it is already one, so `/qwen server add` can say so.
    pub fn add_qwen_server(&mut self, url: &str) -> bool {
        let current = self.qwen();
        if current.servers.iter().any(|server| server == url) {
            return false;
        }
        let servers = current.servers.iter().cloned().chain([url.to_owned()]).collect();
        self.set_qwen(&Qwen { servers, ..current });
        true
    }

    /// Takes `url` out of his own Qwen servers; false when it is not one.
    pub fn remove_qwen_server(&mut self, url: &str) -> bool {
        let current = self.qwen();
        if !current.servers.iter().any(|server| server == url) {
            return false;
        }
        let servers = current.servers.iter().filter(|server| *server != url).cloned().collect();
        self.set_qwen(&Qwen { servers, ..current });
        true
    }

    /// Points Qwen at `pc`; returns whether the host is known.
    pub fn set_qwen_host(&mut self, host: &str) -> bool {
        let Some((_, url, proxy)) = QWEN_HOSTS.iter().find(|(name, _, _)| *name == host) else { return false };
        let current = self.qwen();
        let url = if host == "pc" { pc_url(&current.model) } else { url };
        self.set_qwen(&Qwen { url: url.into(), proxy: (*proxy).into(), ..current });
        true
    }

    /// Picks `model`; on the PC, Qwen moves to the server that model is on.
    pub fn set_qwen_model(&mut self, model: &str) {
        let current = self.qwen();
        let url = if current.host() == "pc" && QWEN_PC_MODELS.iter().any(|(name, _)| *name == model) { pc_url(model).to_owned() } else { current.url.clone() };
        self.set_qwen(&Qwen { url, model: model.to_owned(), ..current });
    }

    /// His fallback order, as account ids (`fallbackOrder`); none until he reorders them in Settings.
    pub fn fallback_order(&self) -> Vec<String> {
        let Some(ids) = self.get("fallbackOrder").and_then(Json::as_array) else { return Vec::new() };
        ids.iter().filter_map(Json::as_str).map(str::to_owned).collect()
    }

    pub fn set_fallback_order(&mut self, ids: &[String]) {
        self.set("fallbackOrder", Json::Array(ids.iter().map(|id| Json::from(id.as_str())).collect()));
    }

    /// Every account, disabled ones and the built-in Qwen and agy he kept included, in his fallback order; one the order
    /// does not name comes after those it names, in the Swift app's order (`Provider::ALL`, then the file's).
    pub fn ordered(&self) -> Vec<Account> {
        let accounts = self.accounts();
        let mut all: Vec<Account> = Provider::ALL.into_iter().flat_map(|provider| match provider.built_in() {
            true => self.built_in(provider),
            false => accounts.iter().filter(|account| account.provider == provider).cloned().collect(),
        }).collect();
        let order = self.fallback_order();
        all.sort_by_key(|account| order.iter().position(|id| *id == account.id).unwrap_or(order.len()));
        all
    }

    /// The enabled accounts to try for `provider` (none for `auto`, his order alone): the provider's own first, then the
    /// Claude and Codex ones, each in his fallback order.
    pub fn candidates(&self, provider: Option<Provider>) -> Vec<Account> {
        let (mut first, others): (Vec<Account>, Vec<Account>) = self.enabled().into_iter().partition(|account| Some(account.provider) == provider);
        first.extend(others.into_iter().filter(|account| account.provider.facts().fallback));
        first
    }

    /// Every enabled account, the built-in Qwen and agy included, in his fallback order.
    pub fn enabled(&self) -> Vec<Account> {
        self.ordered().into_iter().filter(|account| account.enabled).collect()
    }

    /// The shortcuts he changed in the Keys panel, by id: `{"keys": "cmd+j", "name": "Search"}`, either one alone.
    pub fn shortcuts(&self) -> serde_json::Value {
        self.get("shortcuts").map(Json::to_value).filter(serde_json::Value::is_object).unwrap_or_else(|| serde_json::json!({}))
    }

    /// `keys` and `name` change only when given; an empty one brings the shortcut's own back.
    pub fn set_shortcut(&mut self, id: &str, keys: Option<&str>, name: Option<&str>) {
        let mut shortcuts = self.shortcuts();
        let mut changed = shortcuts[id].as_object().cloned().unwrap_or_default();
        for (field, value) in [("keys", keys), ("name", name)] {
            match value {
                Some("") => drop(changed.remove(field)),
                Some(value) => drop(changed.insert(field.to_owned(), value.into())),
                None => {}
            }
        }
        if let Some(all) = shortcuts.as_object_mut() {
            if changed.is_empty() { all.remove(id); } else { all.insert(id.to_owned(), changed.into()); }
        }
        self.set("shortcuts", Json::from_value(&shortcuts));
    }

    /// What the Settings sheet draws, as one page message: an account still limited at `now` carries the time it
    /// comes back (seconds since 1970).
    pub fn page(&self, now: f64) -> serde_json::Value {
        let accounts: Vec<serde_json::Value> = self.accounts().into_iter().map(|account| {
            let after = self.limit(&account.id).filter(|reset| *reset > now);
            serde_json::json!({"id": account.id, "name": account.name, "provider": account.provider.name(), "enabled": account.enabled, "home": account.home, "availableAfter": after, "tokenEnding": self.account_token_ending(&account.id), "model": self.account_model(&account.id)})
        }).collect();
        let order: Vec<serde_json::Value> = self.ordered().into_iter().map(|account| {
            let after = self.limit(&account.id).filter(|reset| *reset > now);
            serde_json::json!({"id": account.id, "name": account.name, "provider": account.provider.name(), "enabled": account.enabled, "availableAfter": after})
        }).collect();
        let qwen = self.qwen();
        let connections = self.get(CONNECTIONS).map(Json::to_value).filter(serde_json::Value::is_object).unwrap_or_else(|| serde_json::json!({}));
        serde_json::json!({
            "type": "settings",
            "provider": self.default_provider(),
            "mode": self.mode(),
            "accounts": accounts,
            "fallbackOrder": order,
            "connections": connections,
            "qwen": {"host": qwen.host(), "url": qwen.url, "proxy": qwen.proxy, "model": qwen.model, "wake": qwen.wake, "servers": qwen.servers},
        })
    }

    /// The candidates whose limit has passed at `now` (seconds since 1970).
    pub fn available(&self, provider: Option<Provider>, now: f64) -> Vec<Account> {
        self.candidates(provider).into_iter().filter(|account| self.limit(&account.id).is_none_or(|reset| reset <= now)).collect()
    }
}

/// The file, its folder and its lock.
#[derive(Debug, Clone)]
pub struct SettingsFile {
    folder: PathBuf,
}

impl SettingsFile {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        SettingsFile { folder: folder.into() }
    }

    pub fn path(&self) -> PathBuf {
        self.folder.join("settings.json")
    }

    pub fn lock_path(&self) -> PathBuf {
        self.folder.join("settings.lock")
    }

    /// No file reads as no settings; a file that is not a JSON object is an error, never the defaults.
    pub fn load(&self) -> Result<Settings, String> {
        read(&self.path())
    }

    /// Re-reads the file under the shared lock, applies `change`, writes it in one move and returns what it wrote.
    /// A file that cannot be read is left as it is: the Swift app would replace it with its defaults. One that
    /// `change` leaves equal is not written either, so a layout no VCX writer makes (an indented file) stays.
    pub fn update(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
        private_folder(&self.folder)?;
        let _lock = Lock::take(&self.lock_path())?;
        let mut settings = self.load()?;
        let before = settings.to_bytes();
        change(&mut settings);
        let after = settings.to_bytes();
        if after != before || !self.path().exists() {
            write_private(&self.path(), &after)?;
        }
        Ok(settings)
    }
}

fn read(file: &Path) -> Result<Settings, String> {
    match fs::read(file) {
        Ok(bytes) => Settings::parse(&bytes).map_err(|error| format!("{}: {error}", file.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(error) => Err(format!("Cannot read {}: {error}.", file.display())),
    }
}

/// `flock(LOCK_EX)` on `settings.lock`, the same lock the Swift app and `background.py` take; let go on drop.
pub struct Lock {
    file: fs::File,
}

impl Lock {
    pub fn take(path: &Path) -> Result<Lock, String> {
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(PRIVATE_FILE)
            .custom_flags(libc::O_CLOEXEC)
            .open(path)
            .map_err(|error| format!("Could not lock shared settings: {error}."))?;
        loop {
            // SAFETY: the descriptor stays open for the whole call.
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
                return Ok(Lock { file });
            }
            let error = std::io::Error::last_os_error();
            if error.kind() != std::io::ErrorKind::Interrupted {
                return Err(format!("Could not lock shared settings: {error}."));
            }
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: the descriptor is still open; closing it would release the lock as well.
        unsafe { libc::flock(self.file.as_raw_fd(), libc::LOCK_UN) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_changed_shortcut_until_its_own_keys_and_name_come_back() {
        let mut settings = Settings::default();

        settings.set_shortcut("find", Some("cmd+j"), None);
        settings.set_shortcut("find", None, Some("Search"));
        let changed = settings.shortcuts();
        settings.set_shortcut("find", Some(""), Some(""));

        assert_eq!(changed, serde_json::json!({"find": {"keys": "cmd+j", "name": "Search"}}));
        assert_eq!(settings.shortcuts(), serde_json::json!({}));
    }

    #[test]
    fn gives_the_settings_sheet_its_accounts_with_the_time_a_limited_one_comes_back() {
        let mut settings = Settings::parse(br#"{"defaultProvider":"claude","qwenURL":"http:\/\/localhost:11434\/api\/chat","qwenProxy":""}"#).unwrap();
        settings.set_limit("claude-default", 2000.0).unwrap();
        settings.set_limit("codex-default", 500.0).unwrap();

        let page = settings.page(1000.0);

        assert_eq!(page["type"], "settings");
        assert_eq!((page["provider"].as_str(), page["mode"].as_str()), (Some("claude"), Some("bypass")));
        assert_eq!(page["accounts"][0]["availableAfter"], 2000.0);
        assert!(page["accounts"][1]["availableAfter"].is_null());
        assert_eq!((page["accounts"][1]["provider"].as_str(), page["accounts"][1]["enabled"].as_bool()), (Some("codex"), Some(true)));
        assert_eq!(page["qwen"], serde_json::json!({"host": "custom", "url": "http://localhost:11434/api/chat", "proxy": "", "model": QWEN_MODEL, "wake": false, "servers": []}));
    }

    #[test]
    fn keeps_the_end_of_a_token_on_the_account_added_with_it() {
        let mut settings = Settings::parse(b"").unwrap();
        settings.add_account(&Account { id: "T1".into(), name: "Claude account 2".into(), provider: Provider::Claude, home: None, enabled: true });

        let (set, missing) = (settings.set_account_token_ending("T1", "-123"), settings.set_account_token_ending("T2", "-456"));
        let page = settings.page(0.0);

        assert_eq!((set, missing), (true, false));
        assert_eq!((settings.account_token_ending("T1").as_deref(), settings.account_token_ending("claude-default")), (Some("-123"), None));
        assert_eq!((&page["accounts"][2]["tokenEnding"], &page["accounts"][0]["tokenEnding"]), (&serde_json::json!("-123"), &serde_json::Value::Null));
    }

    #[test]
    fn keeps_a_default_model_per_login_until_it_is_set_back_to_the_provider_default() {
        let mut settings = Settings::parse(b"").unwrap();

        let set = settings.set_account_model("claude-default", Some("claude-fable-5-2"));
        let page = settings.page(0.0);
        settings.set_account_model("claude-default", None);

        assert!(set);
        assert_eq!((&page["accounts"][0]["model"], &page["accounts"][1]["model"]), (&serde_json::json!("claude-fable-5-2"), &serde_json::Value::Null));
        assert_eq!(settings.account_model("claude-default"), None);
    }

    #[test]
    fn moves_qwen_to_the_pc_server_of_the_model_picked() {
        let mut settings = Settings::parse(b"").unwrap();

        settings.set_qwen_model("qwen3.5-9b-abl");
        let small = settings.qwen();
        settings.set_qwen_model(QWEN_MODEL);

        assert_eq!((small.url.as_str(), small.host()), ("http://100.100.151.8:11434/api/chat", "pc"));
        assert_eq!((settings.qwen().url.as_str(), settings.qwen().model.as_str()), (QWEN_URL, QWEN_MODEL));
    }

    #[test]
    fn keeps_a_custom_endpoint_when_a_model_is_picked() {
        let mut settings = Settings::parse(br#"{"qwenURL":"http:\/\/box:9000\/api\/chat"}"#).unwrap();

        settings.set_qwen_model("qwen3.5-9b-abl");

        assert_eq!((settings.qwen().url.as_str(), settings.qwen().host()), ("http://box:9000/api/chat", "custom"));
    }

    #[test]
    fn points_the_pc_host_at_the_server_of_the_current_model() {
        let mut settings = Settings::parse(br#"{"qwenURL":"http:\/\/localhost:11434\/api\/chat","qwenProxy":"","qwenModel":"qwen3.5-9b-abl"}"#).unwrap();

        settings.set_qwen_host("pc");

        assert_eq!((settings.qwen().url.as_str(), settings.qwen().proxy.as_str()), ("http://100.100.151.8:11434/api/chat", QWEN_PROXY));
    }

    #[test]
    fn gives_the_swift_defaults_for_an_empty_file() {
        let settings = Settings::parse(b"").unwrap();

        assert_eq!((settings.default_provider().as_str(), settings.mode().as_str()), ("auto", "bypass"));
        assert_eq!(settings.accounts(), default_accounts());
        assert_eq!(settings.qwen(), Qwen { url: QWEN_URL.into(), proxy: QWEN_PROXY.into(), model: QWEN_MODEL.into(), wake: false, servers: Vec::new() });
        assert_eq!(settings.qwen().host(), "pc");
        assert!(settings.limits().is_empty());
    }

    #[test]
    fn orders_candidates_with_the_chosen_provider_first_and_falls_back_to_claude_or_codex_only() {
        let mut settings = Settings::default();
        settings.add_account(&Account { id: "c2".into(), name: "Second".into(), provider: Provider::Claude, home: Some("/p".into()), enabled: false });

        let ids = |accounts: Vec<Account>| accounts.into_iter().map(|account| account.id).collect::<Vec<_>>();

        assert_eq!(ids(settings.candidates(None)), ["claude-default", "codex-default"]);
        assert_eq!(ids(settings.candidates(Some(Provider::Qwen))), ["qwen", "claude-default", "codex-default"]);
    }

    #[test]
    fn follows_his_fallback_order_and_keeps_the_accounts_it_does_not_name_after_it() {
        let mut settings = Settings::default();
        settings.add_account(&Account { id: "c2".into(), name: "Second".into(), provider: Provider::Claude, home: Some("/p".into()), enabled: false });
        settings.set_fallback_order(&["agy".into(), "c2".into(), "codex-default".into()]);

        let ids = |accounts: Vec<Account>| accounts.into_iter().map(|account| account.id).collect::<Vec<_>>();

        assert_eq!(ids(settings.ordered()), ["agy", "c2", "codex-default", "claude-default", "qwen"]);
        assert_eq!(ids(settings.candidates(None)), ["codex-default", "claude-default"]);
        assert_eq!(ids(settings.candidates(Some(Provider::Claude))), ["claude-default", "codex-default"]);
        assert_eq!(ids(settings.enabled()), ["agy", "codex-default", "claude-default", "qwen"]);
        assert_eq!(settings.page(0.0)["fallbackOrder"][1], serde_json::json!({"id": "c2", "name": "Second", "provider": "claude", "enabled": false, "availableAfter": null}));
    }

    #[test]
    fn leaves_out_an_account_until_its_limit_passes() {
        let mut settings = Settings::default();
        settings.set_limit("claude-default", 100.0).unwrap();

        let at = |now| settings.available(Some(Provider::Claude), now).into_iter().map(|account| account.id).collect::<Vec<_>>();

        assert_eq!(at(99.0), ["codex-default"]);
        assert_eq!(at(100.0), ["claude-default", "codex-default"]);
    }

    #[test]
    fn writes_the_default_accounts_out_before_changing_one() {
        let mut settings = Settings::parse(br#"{"mode":"bypass"}"#).unwrap();

        assert!(settings.set_account_enabled("codex-default", false));

        assert_eq!(settings.accounts()[1], Account { enabled: false, ..default_accounts()[1].clone() });
        assert!(!settings.set_account_enabled("missing", false));
    }

    #[test]
    fn names_a_built_in_account_as_he_renamed_it_and_keeps_it_out_of_the_logins() {
        let mut settings = Settings::parse(br#"{"mode":"bypass"}"#).unwrap();

        let renamed = (settings.set_account_name("agy", "Work Gemini"), settings.set_account_name("missing", "Nobody"));

        let names: Vec<String> = settings.ordered().into_iter().filter(|account| ["qwen", "agy"].contains(&account.id.as_str())).map(|account| account.name).collect();
        assert_eq!(renamed, (true, false));
        assert_eq!(names, ["Qwen", "Work Gemini"]);
        assert_eq!(settings.accounts(), default_accounts());
    }

    #[test]
    fn disables_and_deletes_a_built_in_account_until_he_brings_it_back() {
        let mut settings = Settings::parse(br#"{"mode":"bypass"}"#).unwrap();
        let built_in = |settings: &Settings| -> Vec<(String, bool)> { settings.ordered().into_iter().filter(|account| ["qwen", "agy"].contains(&account.id.as_str())).map(|account| (account.name, account.enabled)).collect() };

        let changed = (settings.set_account_name("agy", "Work Gemini"), settings.set_account_enabled("agy", false), settings.set_account_enabled("qwen", false), settings.remove_account("qwen"));
        let left = built_in(&settings);
        let restored = (settings.restore_account("qwen"), settings.restore_account("agy"));

        assert_eq!(changed, (true, true, true, true));
        assert_eq!(left, [("Work Gemini".to_owned(), false)]);
        assert!(settings.enabled().iter().all(|account| account.id != "agy"));
        assert_eq!(restored, (true, false));
        assert_eq!(built_in(&settings), [("Qwen".to_owned(), true), ("Work Gemini".to_owned(), false)]);
        assert_eq!(settings.page(0.0)["connections"], serde_json::json!({"agy": {"name": "Work Gemini", "enabled": false}, "qwen": {}}));
    }

    #[test]
    fn renames_disables_and_deletes_a_qwen_server_he_added_like_an_account() {
        const SERVER: &str = "http://10.0.0.5:9000";
        let mut settings = Settings::parse(br#"{"mode":"bypass"}"#).unwrap();
        assert!(settings.add_qwen_server(SERVER));

        let changed = (settings.set_account_name(SERVER, "Lab"), settings.set_account_enabled(SERVER, false));
        let (shown, asked) = (settings.connections().pop(), settings.enabled_qwen_servers());
        let removed = (settings.remove_account(SERVER), settings.remove_account(SERVER));

        assert_eq!(changed, (true, true));
        assert_eq!(shown, Some(Account { enabled: false, ..Account::new(SERVER, "Lab", Provider::Qwen) }));
        assert!(asked.is_empty());
        assert_eq!(removed, (true, false));
        assert!(settings.qwen().servers.is_empty());
        assert_eq!(settings.page(0.0)["connections"][SERVER], serde_json::json!({}));
    }

    #[test]
    fn removes_an_account_and_leaves_the_others_as_they_were() {
        let mut settings = Settings::parse(br#"{"mode":"bypass"}"#).unwrap();

        let removed = (settings.remove_account("claude-default"), settings.remove_account("missing"));

        assert_eq!(removed, (true, false));
        assert_eq!(settings.accounts(), [default_accounts()[1].clone()]);
        assert!(settings.ordered().iter().all(|account| account.id != "claude-default"));
    }

    #[test]
    fn names_a_qwen_endpoint_off_the_pc_custom_and_refuses_a_mac_host() {
        let mut settings = Settings::default();

        assert!(settings.set_qwen_host("pc"));
        let pc = settings.qwen().host();
        settings.set_qwen(&Qwen { url: "http://localhost:11434/api/chat".into(), ..settings.qwen() });

        assert_eq!((pc, settings.qwen().host(), settings.set_qwen_host("mac")), ("pc", "custom", false));
    }

    #[test]
    fn refuses_settings_that_are_not_an_object_or_a_limit_that_is_not_a_time() {
        assert!(Settings::parse(b"[1]").is_err());
        assert!(Settings::default().set_limit("a", f64::NAN).is_err());
    }
}
