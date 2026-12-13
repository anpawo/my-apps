//! What the agent offers, its models, skills and commands, and the model chosen among them.

use super::{Object, REQUEST_TIMEOUT, SessionBackend, object};
use crate::{fallback, instructions, provider};
use crate::capabilities::{self, Skill};
use crate::providers::{self, ListSkills, Sources};
use crate::session as model;
use serde_json::{Value, json};
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;
use vcx_config::Provider;

const CATALOG_LIMIT: u64 = 100;
const SKILLS_TIMEOUT: Duration = Duration::from_secs(15);

impl SessionBackend {
    pub(super) fn model_unavailable(&self) -> String {
        format!("{} session is busy or the model is unavailable.", self.session.borrow().provider_label)
    }

    /// The model lists of the providers this window does not run, read once for the Settings sheet's default models: an
    /// entry that already names its provider's default is left alone, so each provider starts one throwaway agent a time.
    pub(super) async fn refresh_provider_catalogs(self: &Rc<Self>) {
        let (current, cwd, state) = {
            let session = self.session.borrow();
            (session.provider, session.cwd.clone(), session.state_directory.clone())
        };
        let known = self.session.borrow().provider_models();
        for provider in Provider::ALL.into_iter().filter(|provider| provider.facts().probe_models) {
            if provider == current || known.get(provider.name()).is_some_and(|entry| entry.get("defaultModel").is_some_and(|model| !model.is_null())) {
                continue;
            }
            let settings = self.settings();
            let Some(account) = settings.available(Some(provider), fallback::now()).into_iter().find(|account| account.provider == provider) else { continue };
            let Ok((agent, _incoming, _)) = self.start_agent(&account, &settings).await else { continue };
            // Antigravity lists its models in the answer to a new conversation; Codex lists them without one.
            let _ = agent.request("thread/start", json!({"cwd": cwd, "approvalPolicy": "never", "sandbox": "dangerFullAccess"}), REQUEST_TIMEOUT).await;
            if let Ok(catalog) = agent.request("model/list", json!({"limit": CATALOG_LIMIT}), REQUEST_TIMEOUT).await {
                let mut scratch = crate::session::Session::new(&cwd, &state);
                scratch.provider = provider;
                scratch.apply_catalog(&object(catalog));
            }
            agent.close();
        }
        self.schedule();
    }

    pub(super) async fn refresh_catalog(self: &Rc<Self>) {
        let Ok(catalog) = self.request("model/list", json!({"limit": CATALOG_LIMIT}), REQUEST_TIMEOUT).await else { return };
        self.session.borrow_mut().apply_catalog(&object(catalog));
        self.refresh_recent().await;
        if self.session.borrow().context_limit.is_none() {
            self.refresh_context_limit().await;
        }
        Rc::clone(self).refresh_repository().await;
        self.schedule();
        // Not awaited: Claude's catalog can take its whole timeout, the plan's usage is a network read, and a model
        // switch or a prompt resent after it waits on neither.
        let backend = Rc::clone(self);
        tokio::task::spawn_local(async move { backend.refresh_connection_usage().await });
        let backend = Rc::clone(self);
        tokio::task::spawn_local(async move { backend.refresh_capabilities().await });
    }

    /// The lists the agent reports, and what its provider's module reads from his
    /// folders; a reply from an agent since replaced is dropped.
    pub(super) async fn refresh_capabilities(self: &Rc<Self>) {
        let Ok(agent) = self.agent() else { return };
        let generation = self.generation.get();
        let (kind, cwd, thread) = {
            let session = self.session.borrow();
            (session.provider, session.cwd.clone(), session.thread_id.clone().unwrap_or_default())
        };
        let own = providers::of(kind);
        if let Some(list) = own.list_skills() {
            let _ = self.refresh_skills(list).await;
            if self.generation.get() != generation {
                return;
            }
        }
        let folder = provider::folder(&self.current_account(), &self.config.errors_home);
        let sources = Sources {
            agent: &agent, thread: &thread, folder: &folder, home: &self.config.errors_home, cwd: Path::new(&cwd), settings_folder: &self.config.settings, recorded: self.config.fixture.is_some(),
        };
        let update = own.refresh(sources).await.filter(|_| self.generation.get() == generation);
        if let Some(update) = update {
            let mut session = self.session.borrow_mut();
            if let Some(mode) = update(&mut session.capabilities) {
                session.active_mode = mode;
            }
        }
        self.schedule();
    }

    pub(super) async fn refresh_skills(self: &Rc<Self>, list: ListSkills) -> Result<(), String> {
        let generation = self.generation.get();
        let cwd = self.session.borrow().cwd.clone();
        let listed = self.request("skills/list", json!({"cwds": [cwd], "forceReload": true}), SKILLS_TIMEOUT).await;
        if self.generation.get() != generation || self.session.borrow().cwd != cwd {
            return Err("The conversation changed while loading skills.".into());
        }
        let mut session = self.session.borrow_mut();
        let result = listed.map(|listed| {
            list(&mut session.capabilities, &listed, &self.config.errors_home, Path::new(&cwd));
        });
        if let Err(error) = &result {
            if session.capabilities.skills.is_empty() {
                session.capabilities.skills = capabilities::unavailable(error);
            }
        }
        drop(session);
        self.schedule();
        result
    }

    /// The skill or Claude command `text` names, as the agent takes it.
    pub(super) fn skill(&self, text: &str) -> Option<Skill> {
        let session = self.session.borrow();
        session.capabilities.skill(session.provider, text)
    }

    /// Codex only, between turns, with the effort the next turn would run at unless
    /// one is named.
    pub(super) async fn set_model(&self, model: &str, effort: Option<&str>) -> Result<(), String> {
        let usable = {
            let session = self.session.borrow();
            session.provider.facts().features.model_switch && session.ready && !session.busy && !session.changing && session.models.iter().any(|known| known == model)
        };
        if !usable {
            return Err(self.model_unavailable());
        }
        let effort = effort.map(str::to_owned).or_else(|| self.session.borrow().effective_effort());
        if let Err(error) = self.change_model(model, effort.clone()).await {
            self.session.borrow_mut().notice(&error);
        }
        let session = self.session.borrow();
        if session.model != model || session.effective_effort() != effort {
            return Err("Model change did not complete.".into());
        }
        Ok(())
    }

    /// Changes the model: the thread is reopened on `model` in the session's mode and with its instructions; no
    /// `effort` is the model's default.
    pub(super) async fn change_model(&self, model: &str, effort: Option<String>) -> Result<(), String> {
        if !self.session.borrow().models.iter().any(|known| known == model) {
            return Err("Unknown model. Choose one from the model menu.".into());
        }
        let allowed = effort.as_ref().is_none_or(|effort| self.session.borrow().model_efforts.get(model).and_then(Value::as_array).is_some_and(|efforts| efforts.iter().any(|known| known == effort)));
        if !allowed {
            return Err("Reasoning effort is unavailable for this model.".into());
        }
        let (thread, cwd, mode, previous_limit, switched) = {
            let mut session = self.session.borrow_mut();
            let thread = session.thread_id.clone().ok_or("No conversation is open.")?;
            let previous_limit = session.context_limit;
            let switched = session.provider.facts().features.model_switch;
            if switched && session.model != model {
                session.context_limit = None;
            }
            session.changing = true;
            (thread, session.cwd.clone(), session.active_mode.clone(), previous_limit, switched)
        };
        let instructions = instructions::developer_instructions(&self.current_account(), &cwd, &vcx_config::homes::home_directory());
        let params = json!({"threadId": thread, "model": model, "excludeTurns": true, "approvalPolicy": model::approval_policy(&mode), "sandbox": model::sandbox(&mode), "developerInstructions": instructions, "effort": effort});
        let result = self.request("thread/resume", params, REQUEST_TIMEOUT).await;
        self.session.borrow_mut().changing = false;
        match result {
            Ok(result) => self.session.borrow_mut().model_changed(&object(result), model, effort),
            // Before the first turn, Codex has a live thread but no rollout to reopen. The next turn applies the model.
            Err(error) if switched && error.contains("no rollout found for thread id") => {
                self.session.borrow_mut().model_changed(&Object::new(), model, effort);
            }
            Err(error) => {
                let mut session = self.session.borrow_mut();
                session.context_limit = session.context_limit.or(previous_limit);
                return Err(error);
            }
        }
        if self.session.borrow().context_limit.is_none() {
            self.refresh_context_limit().await;
        }
        Ok(())
    }
}
