//! The agent process of a session: its start, the thread it opens, and the swap for another.

use super::{Object, REQUEST_TIMEOUT, SessionBackend, TURNS_PAGE, records, text};
use crate::{fallback, fleet, instructions, provider, question};
use crate::providers;
use crate::session as model;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use tokio::sync::mpsc;
use vcx_agents::{Connection, Incoming};
use vcx_config::{Account, Provider, Settings};

impl SessionBackend {
    pub(super) async fn connect(self: &Rc<Self>, params: &Object) {
        Rc::clone(self).refresh_repository().await;
        if let Err(error) = self.open_agent(params).await {
            let mut session = self.session.borrow_mut();
            session.ready = false;
            session.usage_loading = false;
            session.status = "Connection failed".into();
            session.notice(&error);
            return;
        }
        let recovery = self.recovery.borrow().clone();
        if let Some(mut state) = recovery {
            let session = &mut *self.session.borrow_mut();
            state.insert("draft".into(), Value::Array(session.draft.clone()));
            state.insert("draftGeneration".into(), json!(session.draft_generation));
            session.recovered(&state);
        }
        let backend = Rc::clone(self);
        tokio::task::spawn_local(async move { backend.refresh_catalog().await });
    }

    /// The agent's stderr, one file per conversation.
    pub(super) fn log_path(&self) -> PathBuf {
        let session = self.session.borrow();
        Path::new(&session.state_directory).join("logs").join(format!("{}.log", session.record_id))
    }

    async fn open_agent(self: &Rc<Self>, params: &Object) -> Result<(), String> {
        if let Some(named) = self.named_resume(params) {
            return self.resume_named(&named).await;
        }
        let settings = self.settings();
        let saved = self.recovery.borrow().as_ref().and_then(|state| text(state, "accountID")).map(str::to_owned);
        let now = fallback::now();
        let mut account = provider::choose(&settings, self.config.provider, saved.as_deref(), now);
        let preferred = settings.candidates(Provider::named(&settings.default_provider())).into_iter().next().map(|first| first.id);
        if saved.is_none() && self.config.provider.is_none() && self.spent(&account.id, now) {
            let working = settings.available(Provider::named(&settings.default_provider()), now).into_iter().find(|next| !self.spent(&next.id, now));
            account = working.unwrap_or(account);
        }
        let fell_over = saved.is_none() && self.config.provider.is_none() && preferred.is_some_and(|first| first != account.id);
        *self.provider_choice.borrow_mut() = Some(self.config.provider.map_or_else(|| settings.default_provider(), |provider| provider.name().to_owned()));
        self.session.borrow_mut().status = format!("Connecting to {}…", account.provider.label());
        let resume = self.resume_target(params);
        let opened = async {
            let (agent, incoming, version) = self.start_agent(&account, &settings).await?;
            self.install(&account, agent, incoming, version, self.preferred_mode(&settings));
            self.open(resume.as_deref(), false).await
        };
        let result = opened.await;
        if let Err(error) = &result {
            self.activation_failed(&account, resume, error);
        } else if fell_over && resume.is_none() {
            self.apply_account_model(&account).await;
        }
        result
    }

    /// Starts `account`'s agent, with its provider's version; the running one is left alone
    /// until this succeeds.
    pub(super) async fn start_agent(&self, account: &Account, settings: &Settings) -> Result<(Connection, mpsc::UnboundedReceiver<Incoming>, Option<String>), String> {
        let (cwd, fleet) = {
            let session = self.session.borrow();
            (session.cwd.clone(), session.fleet_context_file.clone())
        };
        let environment = provider::environment(account, &vcx_config::homes::home_directory(), &fleet);
        let version = self.config.versions.read(account.provider, &environment).await;
        let log = self.log_path();
        self.log_start.set(std::fs::metadata(&log).map_or(0, |meta| meta.len()));
        let mode = self.preferred_mode(settings);
        let start = provider::Start { account, settings, mode: &mode, log, settings_folder: &self.config.settings, fixture: self.config.fixture.clone(), cwd: &cwd, fleet: &fleet };
        let (agent, incoming) = providers::of(account.provider).connect(start).await?;
        Ok((agent, incoming, version))
    }

    /// Makes `agent` the session's: the one before is closed and its events no longer count. `version` is its
    /// provider's, which the record's archive is told.
    pub(super) fn install(self: &Rc<Self>, account: &Account, agent: Connection, incoming: mpsc::UnboundedReceiver<Incoming>, version: Option<String>, mode: String) {
        self.records.borrow_mut().group = records::agent_group(&agent);
        if let Some(previous) = self.agent.replace(Some(agent)) {
            previous.close();
        }
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        let incoming = Rc::new(RefCell::new(incoming));
        *self.incoming.borrow_mut() = Some(Rc::clone(&incoming));
        tokio::task::spawn_local(Rc::clone(self).pump(incoming, generation));
        let mut session = self.session.borrow_mut();
        session.provider = account.provider;
        match &version {
            Some(version) => session.archive_client_versions.insert(account.provider.name().to_owned(), json!(version)),
            None => session.archive_client_versions.remove(account.provider.name()),
        };
        session.client_version = version;
        session.provider_label = account.provider.label().to_owned();
        session.model = session.provider_label.clone();
        if session.account["id"] != json!(account.id) {
            // Usage windows are merged report after report, so another account's never carry over.
            (session.last_rate, session.last_rate_at) = (Object::new(), 0.0);
        }
        session.account = json!({"id": account.id, "name": account.name, "provider": account.provider});
        if let Some(home) = &account.home {
            session.account["home"] = json!(home);
        }
        session.active_mode = mode;
        session.mode_override = false;
        session.ready = false;
        session.busy = false;
        session.turn_id = None;
        session.permissions.clear();
        session.active_actions.clear();
        session.capabilities = Default::default();
        let now = fallback::now();
        session.redraw_usage(now);
        session.begin_usage_refresh(false, now);
        session.status = format!("Connecting to {}…", session.provider_label);
    }

    /// The provider thread to reopen: the checkpoint's, or a bare thread id the frontend named.
    fn resume_target(&self, params: &Object) -> Option<String> {
        let saved = self.recovery.borrow().as_ref().and_then(|state| text(state, "threadID")).map(str::to_owned);
        let named = text(params, "resume").filter(|resume| !resume.is_empty() && !resume.starts_with("native:") && *resume != "last").map(str::to_owned);
        saved.or(named)
    }

    pub(super) async fn open(&self, resume: Option<&str>, keep_rows: bool) -> Result<(), String> {
        let (cwd, mode) = {
            let session = self.session.borrow();
            (session.cwd.clone(), session.active_mode.clone())
        };
        let mut params = json!({"cwd": cwd, "approvalPolicy": model::approval_policy(&mode), "sandbox": model::sandbox(&mode)});
        let account = self.current_account();
        params["developerInstructions"] = json!(instructions::developer_instructions(&account, &cwd, &vcx_config::homes::home_directory()));
        if account.provider.facts().features.question_tool && resume.is_none() {
            params["dynamicTools"] = json!([question::tool()]);
        }
        if let Some(thread) = resume {
            params["threadId"] = json!(thread);
            params["excludeTurns"] = json!(true);
        }
        let method = if resume.is_some() { "thread/resume" } else { "thread/start" };
        let result = self.open_thread(method, params).await?;
        let id = result.get("thread").and_then(|thread| thread.get("id")).and_then(Value::as_str).ok_or_else(|| format!("{} did not return a conversation.", self.session.borrow().provider_label))?.to_owned();
        if resume.is_some_and(|thread| thread.rsplit(':').next().map(str::to_lowercase) != id.rsplit(':').next().map(str::to_lowercase)) {
            return Err("The agent did not resume the exact requested native conversation.".into());
        }
        let mut history = Vec::new();
        if resume.is_some() && !keep_rows {
            let mut cursor: Option<String> = None;
            loop {
                let mut page = json!({"threadId": id, "limit": TURNS_PAGE, "sortDirection": "asc", "itemsView": "full"});
                if let Some(cursor) = &cursor {
                    page["cursor"] = json!(cursor);
                }
                let page = self.request("thread/turns/list", page, REQUEST_TIMEOUT).await?;
                history.extend(page["data"].as_array().cloned().unwrap_or_default());
                cursor = page["nextCursor"].as_str().map(str::to_owned);
                if cursor.is_none() {
                    break;
                }
            }
        }
        if !keep_rows {
            fleet::clear(&self.session.borrow().fleet_context_file);
        }
        self.session.borrow_mut().opened(&result, &history, keep_rows);
        self.thread_opened(resume)
    }
}
