//! The account and provider a session runs on: which ones are free, and the moves between them.

use super::{SessionBackend, object};
use crate::{fallback, provider};
use serde_json::{Value, json};
use std::path::Path;
use std::rc::Rc;
use vcx_agents::protocol::usage_limit;
use vcx_config::{Account, Provider, Settings, SettingsFile};

/// What `/account model <id>` takes to set a login back to its provider's own default model.
const ACCOUNT_DEFAULT_MODEL: &str = "default";

/// What `/account add` refuses with.
/// The `/account` words that change his settings; any other argument names the account to use.
pub(super) const ACCOUNT_OPERATIONS: [&str; 6] = ["enable", "disable", "rename", "remove", "add", "model"];

fn unknown_account() -> String {
    let removable = Provider::any_of(|provider| provider.built_in(), |provider| format!("/account add {provider}"));
    let added = Provider::any_of(|provider| !provider.built_in(), |provider| provider.label().to_owned());
    format!("Use {removable} for one you removed; /login adds a {added} account.")
}

impl SessionBackend {
    /// Whether the usage last read for `id` shows a window used up whose reset has not come.
    pub(super) fn spent(&self, id: &str, now: f64) -> bool {
        let state = self.session.borrow().state_directory.clone();
        vcx_config::usage::read(Path::new(&state), id).is_some_and(|(rate, _)| rate.as_object().is_some_and(|rate| crate::usage::spent_until(rate, now).is_some()))
    }

    /// Moves the conversation to `account`'s agent on a new thread, handed the recent messages;
    /// `reason` is told when one is given.
    pub(super) async fn activate(self: &Rc<Self>, account: &Account, resume: Option<String>, reason: Option<&str>) -> Result<(), String> {
        self.activate_rows(account, resume, reason, true).await
    }

    /// `activate`, or with `keep_rows` false a conversation that starts over, as `/new` opens one.
    pub(super) async fn activate_rows(self: &Rc<Self>, account: &Account, resume: Option<String>, reason: Option<&str>, keep_rows: bool) -> Result<(), String> {
        if self.session.borrow().changing {
            return Err("A connection change is already in progress.".into());
        }
        self.before_activation(account, resume.as_deref())?;
        // A restored conversation keeps the model it ran on; a new one, or one moved to another login, takes the login's.
        let previous = self.session.borrow().account["id"].clone();
        let moved = previous != json!(account.id) && (resume.is_none() || !previous.is_null());
        self.session.borrow_mut().changing = true;
        self.schedule();
        let result = async {
            self.recover_incomplete_archive().await?;
            self.switch_to(account, resume.clone(), reason, keep_rows).await
        };
        let result = result.await;
        self.session.borrow_mut().changing = false;
        match &result {
            Ok(()) => {
                *self.pending_activation.borrow_mut() = None;
                self.activated();
                self.session.borrow_mut().lost_connection = false;
                if moved {
                    self.apply_account_model(account).await;
                }
            }
            Err(error) => self.activation_failed(account, resume, error),
        }
        self.schedule();
        result
    }

    /// The model he set for `account` (`/account model`), taken by a window that moved onto it: an agent starts on its
    /// provider's default, so a fallback away and back would otherwise lose the model he runs that login on.
    pub(super) async fn apply_account_model(self: &Rc<Self>, account: &Account) {
        let Some(model) = self.settings().account_model(&account.id) else { return };
        let running = |session: &crate::session::Session| session.model == model || session.model_aliases.get(&model).and_then(Value::as_str) == Some(session.model.as_str());
        if running(&self.session.borrow()) {
            return;
        }
        if !self.session.borrow().models.contains(&model) {
            self.refresh_catalog().await;
        }
        let effort = self.session.borrow().effort.clone().filter(|effort| self.efforts(&model).contains(effort));
        if let Err(error) = self.change_model(&model, effort).await {
            self.session.borrow_mut().notice(&format!("{} stays on its current model; its default {model} did not open: {error}", account.name));
        }
    }

    /// When an activation fails and the session has no working agent left, the target is kept for `/reconnect`, and a failure that is not a usage limit has the network probed.
    pub(super) fn activation_failed(self: &Rc<Self>, account: &Account, resume: Option<String>, error: &str) {
        if self.session.borrow().ready {
            return;
        }
        *self.pending_activation.borrow_mut() = Some((account.clone(), resume));
        if !usage_limit(&object(json!({"error": error}))) {
            self.session.borrow_mut().lost_connection = true;
            self.config.connectivity.lost("a failed connection", false);
        }
    }

    async fn switch_to(self: &Rc<Self>, account: &Account, resume: Option<String>, reason: Option<&str>, keep_rows: bool) -> Result<(), String> {
        let settings = self.settings();
        let (agent, incoming, version) = self.start_agent(account, &settings).await?;
        let previous = self.session.borrow().account["id"].clone();
        self.session.borrow_mut().flush();
        // A resumed provider thread already holds the conversation; Qwen keeps none of its own.
        let handoff = if keep_rows && (resume.is_none() || !account.provider.facts().features.resume) { fallback::handoff_context(&self.session.borrow()) } else { String::new() };
        self.install(account, agent, incoming, version, self.preferred_mode(&settings));
        self.session.borrow_mut().injected_context = handoff;
        if let Err(error) = self.open(resume.as_deref(), keep_rows).await {
            self.session.borrow_mut().ready = false;
            return Err(error);
        }
        // A session whose first agent never started had no account to switch from.
        let switched = !previous.is_null() && previous != json!(account.id);
        let mut session = self.session.borrow_mut();
        if switched {
            session.effort = None;
        }
        if let Some(reason) = reason {
            let kept = if !session.injected_context.is_empty() { " Recent messages are passed to it as context." } else if resume.is_some() { " Context kept." } else { "" };
            let message = format!("{} {}: {reason}.{kept}", if switched { "Connected to" } else { "Reconnected to" }, session.provider_label);
            session.notice(&message);
        }
        Ok(())
    }

    /// His accounts of the session's provider that are not resting, the one `/account` chose first.
    pub(super) fn available(&self, settings: &Settings) -> Vec<Account> {
        let choice = self.provider_choice.borrow().clone().unwrap_or_else(|| settings.default_provider());
        let mut accounts = settings.available(Provider::named(&choice), fallback::now());
        if let Some(chosen) = self.account_choice.borrow().as_ref() {
            if let Some(index) = accounts.iter().position(|account| &account.id == chosen) {
                let account = accounts.remove(index);
                accounts.insert(0, account);
            }
        }
        accounts
    }

    /// The account is not tried again before `reset` (seconds since 1970); his other sessions read it too.
    pub(super) fn rest(&self, account: &str, reset: f64) {
        let rested = SettingsFile::new(&self.config.settings).update(|settings| {
            let _ = settings.set_limit(account, reset);
        });
        if let Err(error) = rested {
            self.session.borrow_mut().notice(&format!("Could not record the usage limit: {error}"));
        }
    }

    /// The first available account of the session's provider choice takes over. One that fails is passed over, rested
    /// when at its own usage limit; when none takes over, what each tried account said, by account id.
    pub(super) async fn activate_available(self: &Rc<Self>) -> Result<(), Vec<(String, String)>> {
        let settings = self.settings();
        let mut failures = Vec::new();
        for next in self.available(&settings) {
            match self.activate(&next, None, None).await {
                Ok(()) => return Ok(()),
                Err(error) => {
                    if usage_limit(&object(json!({"error": error}))) {
                        self.rest(&next.id, fallback::now() + fallback::LIMIT_PAUSE);
                    }
                    failures.push((next.id, error));
                }
            }
        }
        Err(failures)
    }

    pub(super) fn current_account(&self) -> Account {
        let session = self.session.borrow();
        let id = session.account["id"].as_str().unwrap_or_default().to_owned();
        let provider = session.provider;
        drop(session);
        self.settings().candidates(Some(provider)).into_iter().find(|account| account.id == id).unwrap_or_else(|| provider::choose(&Settings::default(), Some(provider), None, fallback::now()))
    }

    /// `/account <id or name>` uses it; `/account enable|disable|remove <id>`, `/account rename <id> <name>` and
    /// `/account model <id> <model|default>` change his settings, and `/account add <id>` brings back a built-in one he removed.
    pub(super) async fn change_account(self: &Rc<Self>, argument: &str) -> Result<(), String> {
        let args: Vec<&str> = argument.splitn(3, ' ').collect();
        let operation = if ACCOUNT_OPERATIONS.contains(&args[0]) { args[0] } else { "use" };
        let id = if operation == "use" { argument } else { args.get(1).copied().unwrap_or_default() };
        if operation == "add" {
            let mut restored = false;
            SettingsFile::new(&self.config.settings).update(|settings| restored = settings.restore_account(id))?;
            if restored && self.session.borrow().ready {
                return Ok(());
            }
            return if restored { self.reconnect("account settings changed").await } else { Err(unknown_account()) };
        }
        let settings = self.settings();
        // Qwen, agy and his Qwen servers are changed like a login, but only a login is used by its id.
        let known = if operation == "use" { settings.accounts() } else { settings.connections() };
        let account = known.into_iter().find(|account| account.id == id || account.name.eq_ignore_ascii_case(id)).ok_or("Choose an account from /account.")?;
        let changed = match operation {
            "use" => {
                *self.provider_choice.borrow_mut() = Some(account.provider.name().to_owned());
                *self.account_choice.borrow_mut() = Some(account.id.clone());
                return self.reconnect("account changed").await;
            }
            "rename" => {
                let name = args.get(2).filter(|name| !name.is_empty()).ok_or("Use /account rename <id> <name>.")?.to_string();
                SettingsFile::new(&self.config.settings).update(|settings| {
                    settings.set_account_name(&account.id, &name);
                })?;
                // A name changes no connection: the window in use only shows the new one.
                let mut session = self.session.borrow_mut();
                if session.account["id"] == json!(account.id) {
                    session.account["name"] = json!(name);
                }
                return Ok(());
            }
            "model" => {
                let model = args.get(2).map(|model| model.trim()).filter(|model| !model.is_empty()).ok_or("Use /account model <id> <model|default>.")?;
                let model = (model != ACCOUNT_DEFAULT_MODEL).then_some(model);
                SettingsFile::new(&self.config.settings).update(|settings| {
                    settings.set_account_model(&account.id, model);
                })?;
                // The window on that login takes it now; the others take it when they next move onto it.
                if self.session.borrow().account["id"] == json!(account.id) {
                    self.apply_account_model(&account).await;
                }
                return Ok(());
            }
            "remove" => {
                let removed = SettingsFile::new(&self.config.settings).update(|settings| {
                    settings.remove_account(&account.id);
                });
                if removed.is_ok() {
                    vcx_agents::token::forget(&account.id);
                    // A window set to it goes back to what its provider offers.
                    self.account_choice.borrow_mut().take_if(|chosen| *chosen == account.id);
                }
                removed
            }
            _ => SettingsFile::new(&self.config.settings).update(|settings| {
                settings.set_account_enabled(&account.id, operation == "enable");
            }),
        };
        let after = changed?;
        // Another account's state leaves a connected window on the one it runs; a Qwen lists its servers' models.
        let reached = {
            let session = self.session.borrow();
            let restarts = session.provider.facts().start_settings.is_some_and(|start| start(&after) != start(&settings));
            !session.ready || session.account["id"] == json!(account.id) || restarts
        };
        if !reached {
            return Ok(());
        }
        self.reconnect("account settings changed").await
    }
}
