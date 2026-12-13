//! A session's runtime: it owns the agent process, feeds its events to the
//! session, runs the frontend's actions, publishes patches and keeps the checkpoint.

mod accounts;
mod actions;
pub mod carry;
mod catalog;
pub(crate) mod commands;
mod events;
mod launch;
mod limits;
mod records;
mod recovery;
mod refresh;
mod route;
mod sending;
mod upkeep;

use crate::fleet;
use crate::checkpoint::Store;
use crate::connectivity::Connectivity;
use crate::server::{Action, Backend};
use crate::session::Session;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;
use tokio::sync::watch;
use vcx_agents::{Connection, Inbound};
use vcx_config::{Account, Provider, Settings, SettingsFile};

pub type Object = serde_json::Map<String, Value>;

/// Patches are gathered this long, so a streamed answer goes out a few times a second rather than per word.
const PUBLISH_DELAY: Duration = Duration::from_millis(80);
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
const TURNS_PAGE: u64 = 50;
const IDLE_ONLY: &str = "Stop the current response before changing session settings.";

/// How sessions start their agent.
pub struct Config {
    /// A test's agent in place of the provider's command: no sign-in check and no usage read.
    pub fixture: Option<Vec<String>>,
    /// A test's provider; a fixture without one speaks Codex.
    pub provider: Option<Provider>,
    /// His settings folder: the default provider, the accounts, the mode and Qwen's endpoint.
    pub settings: PathBuf,
    pub store: Store,
    pub state_directory: PathBuf,
    /// The rate-limit waits are multiplied by this: 1, or a test's fraction.
    pub retry_scale: f64,
    /// His home, with GateGuard and the `~/.claude/ERRORS*.md` its rules come from: a test run's own folder.
    pub errors_home: PathBuf,
    /// The process's watch on the network, which every session of it hears.
    pub connectivity: Rc<Connectivity>,
    /// cleanup.py, run when it exists: the bundle's, or a test's own in its runtime home.
    pub cleanup: Option<PathBuf>,
    /// Where saved conversations keep their native history, and for a test worker whether they keep any.
    pub native: crate::archive::Native,
    /// Where each agent's provider version is read, for the archive to prune only the history of a verified one.
    pub versions: crate::archive::Versions,
}

pub struct SessionBackend {
    id: String,
    pub(crate) config: Rc<Config>,
    pub(crate) session: RefCell<Session>,
    agent: RefCell<Option<Connection>>,
    /// What the agent sent and `pump` has not taken yet, within reach of `frozen`: nothing may wait there at an exec.
    incoming: RefCell<Option<carry::Stream>>,
    on_change: RefCell<Option<Rc<dyn Fn(Object)>>>,
    scheduled: Cell<bool>,
    closed: Cell<bool>,
    started: watch::Sender<bool>,
    loading: Cell<bool>,
    buffered: RefCell<Vec<Inbound>>,
    window_state: RefCell<Value>,
    consumed_generation: Cell<i64>,
    recovery: RefCell<Option<Object>>,
    persisted: RefCell<Option<Object>>,
    /// Counts the agents this session started: events of one it replaced no longer count.
    generation: Cell<u64>,
    /// Where the running agent's part of the log starts.
    log_start: Cell<u64>,
    /// The provider the session follows: a test's, his default's, then the one `/provider` names.
    provider_choice: RefCell<Option<String>>,
    /// The mode `/perms` chose for this session over his settings'.
    mode_choice: RefCell<Option<String>>,
    /// A usage limit is moving the conversation to another account.
    transferring: Cell<bool>,
    /// A `/provider` asked during a turn, run once it ends.
    pending_command: RefCell<Option<String>>,
    /// The account `/account` chose, tried first among its provider's.
    account_choice: RefCell<Option<String>>,
    /// When the agent last stopped on its own, in seconds since 1970.
    last_crash: Cell<Option<f64>>,
    /// The account and thread a connection failed to open, which `/reconnect` and the network coming back try again.
    pending_activation: RefCell<Option<(Account, Option<String>)>>,
    /// Work `apply` started on its own (a stop, a fallback, a retry) and that has not ended: an exec would lose it.
    detached: Cell<usize>,
    /// The agent `generation` whose usage was read on connecting: Claude's is read once per agent.
    usage_read: Cell<u64>,
    /// Counts the repository reads started: one that ends after a later one began is dropped as stale.
    repository_reads: Cell<u64>,
    /// The saved record: its lock, its native leases and its archive.
    records: RefCell<records::Records>,
}

fn text<'a>(object: &'a Object, key: &str) -> Option<&'a str> {
    object.get(key).and_then(Value::as_str)
}

fn object(value: Value) -> Object {
    match value {
        Value::Object(object) => object,
        _ => Object::new(),
    }
}

impl SessionBackend {
    /// Makes the runtime of a new or cold-reopened session and starts its agent in the background.
    pub fn start(params: &Object, config: Rc<Config>) -> Result<Rc<Self>, String> {
        let id = text(params, "sessionId").ok_or("Attach requires a session id.")?.to_owned();
        let saved = config.store.read(&id).map_err(|error| error.to_string())?;
        let recovery = params.get("recovery").and_then(Value::as_object).cloned().or(saved);
        let cwd = recovery.as_ref().and_then(|state| text(state, "conversationDirectory")).or_else(|| text(params, "cwd")).unwrap_or("/").to_owned();
        let mut session = Session::new(&cwd, &config.state_directory.to_string_lossy());
        let prompt = text(params, "prompt").filter(|prompt| !prompt.trim().is_empty()).map(str::to_owned);
        session.opening_prompt = prompt.is_some();
        let opening_generation = (recovery.is_none() && text(params, "resume").is_none()).then_some(session.draft_generation);
        session.fleet_context_file = fleet::create();
        session.tracing = true;
        let mut window_state = json!({});
        let mut consumed = -1;
        if let Some(state) = &recovery {
            window_state = state.get("windowState").cloned().filter(Value::is_object).unwrap_or(window_state);
            consumed = state.get("consumedGeneration").and_then(Value::as_i64).unwrap_or(-1);
            if let Some(record) = text(state, "recordID").filter(|record| !record.is_empty()) {
                session.record_id = record.to_owned();
            }
            if let Some(Value::Array(draft)) = state.get("draft") {
                session.set_draft(draft.clone(), state.get("draftGeneration").and_then(Value::as_i64).unwrap_or(0));
            }
        }
        let native = config.native.enabled();
        let backend = Rc::new(Self {
            id,
            config,
            session: RefCell::new(session),
            agent: RefCell::default(),
            incoming: RefCell::default(),
            on_change: RefCell::default(),
            scheduled: Cell::new(false),
            closed: Cell::new(false),
            started: watch::channel(false).0,
            loading: Cell::new(true),
            buffered: RefCell::default(),
            window_state: RefCell::new(window_state),
            consumed_generation: Cell::new(consumed),
            recovery: RefCell::new(recovery),
            persisted: RefCell::default(),
            generation: Cell::new(0),
            log_start: Cell::new(0),
            provider_choice: RefCell::default(),
            mode_choice: RefCell::default(),
            transferring: Cell::new(false),
            pending_command: RefCell::default(),
            account_choice: RefCell::default(),
            last_crash: Cell::new(None),
            pending_activation: RefCell::default(),
            detached: Cell::new(0),
            usage_read: Cell::new(0),
            repository_reads: Cell::new(0),
            records: RefCell::new(records::Records::new(native)),
        });
        backend.config.connectivity.watch(&backend);
        backend.refresh_periodically();
        let (starting, params) = (Rc::clone(&backend), params.clone());
        tokio::task::spawn_local(async move {
            starting.connect(&params).await;
            starting.loading.set(false);
            let pending = std::mem::take(&mut *starting.buffered.borrow_mut());
            for message in pending {
                starting.apply(message);
            }
            starting.schedule();
            if let Some(prompt) = prompt {
                let draft = opening_generation.map(|_| vec![json!({"type": "text", "text": prompt})]);
                if let Err(error) = Rc::clone(&starting).send(&prompt, &[], draft, opening_generation, false).await {
                    starting.session.borrow_mut().notice(&error);
                }
                starting.session.borrow_mut().opening_prompt = false;
                starting.schedule();
            }
            starting.started.send_replace(true);
        });
        Ok(backend)
    }

    pub(crate) fn agent(&self) -> Result<Connection, String> {
        self.agent.borrow().clone().filter(|agent| !agent.is_closed()).ok_or_else(|| "The agent is not running.".to_owned())
    }

    async fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        self.agent()?.request(method, params, timeout).await.map_err(|error| error.message)
    }

    pub(crate) fn settings(&self) -> Settings {
        SettingsFile::new(&self.config.settings).load().unwrap_or_else(|error| {
            self.session.borrow_mut().notice(&format!("Could not read the settings ({error}); the defaults are used."));
            Settings::default()
        })
    }

    fn preferred_mode(&self, settings: &Settings) -> String {
        self.mode_choice.borrow().clone().unwrap_or_else(|| settings.mode())
    }

    fn notice_linked(self: &Rc<Self>, message: &str, link: Option<&str>) {
        self.session.borrow_mut().notice_linked(message, link);
        self.schedule();
    }

    pub(crate) fn idle(&self) -> Result<(), String> {
        let session = self.session.borrow();
        if session.busy || session.changing { Err(IDLE_ONLY.into()) } else { Ok(()) }
    }

    fn schedule(self: &Rc<Self>) {
        if self.closed.get() || self.scheduled.replace(true) {
            return;
        }
        let backend = Rc::clone(self);
        tokio::task::spawn_local(async move {
            tokio::time::sleep(PUBLISH_DELAY).await;
            backend.scheduled.set(false);
            backend.publish();
        });
    }

    fn publish(&self) {
        if self.closed.get() {
            return;
        }
        self.save_checkpoint_noticing();
        self.save_if_changed();
        self.hand_out();
    }

    /// Sends the page what changed, with nothing saved first.
    fn hand_out(&self) {
        let patch = self.session.borrow_mut().take_patch();
        let on_change = self.on_change.borrow().clone();
        if let (Some(patch), Some(on_change)) = (patch, on_change) {
            on_change(patch);
        }
    }

    fn checkpoint_state(&self) -> Object {
        let session = self.session.borrow();
        let mut state = object(json!({
            "cwd": session.cwd, "conversationDirectory": session.conversation_directory, "recordID": session.record_id,
            "stateDirectory": session.state_directory, "draft": session.draft, "draftGeneration": session.draft_generation,
            "windowState": *self.window_state.borrow(), "consumedGeneration": self.consumed_generation.get(), "interrupted": session.busy,
            "accountID": session.account["id"], "threadID": session.thread_id,
        }));
        // Until the reopened agent is ready, the conversation to recover stays the one the checkpoint named.
        if let Some(recovery) = self.recovery.borrow().as_ref().filter(|_| !session.ready) {
            for key in ["cwd", "conversationDirectory", "recordID", "threadID", "stateDirectory", "accountID", "interrupted"] {
                if let Some(value) = recovery.get(key) {
                    state.insert(key.into(), value.clone());
                }
            }
        }
        state
    }

    fn save_checkpoint(&self) -> Result<(), String> {
        let state = self.checkpoint_state();
        if self.persisted.borrow().as_ref() == Some(&state) {
            return Ok(());
        }
        self.config.store.save(&self.id, &state).map_err(|error| error.to_string())?;
        *self.persisted.borrow_mut() = Some(state);
        Ok(())
    }

    fn save_checkpoint_noticing(&self) {
        if let Err(error) = self.save_checkpoint() {
            let message = format!("Could not checkpoint recovery state: {error}");
            let mut session = self.session.borrow_mut();
            if session.status != message {
                session.status = message;
            }
        }
    }
}

impl Backend for SessionBackend {
    fn snapshot(&self) -> Object {
        let mut value = self.session.borrow_mut().snapshot();
        value.insert("windowState".into(), self.window_state.borrow().clone());
        value
    }

    fn perform(self: Rc<Self>, action: String, params: Object) -> Action {
        Box::pin(async move { self.run(&action, params).await })
    }

    fn close(&self) {
        if self.closed.get() {
            return;
        }
        self.release_records();
        self.closed.set(true);
        self.on_change.borrow_mut().take();
        if let Some(agent) = self.agent.borrow_mut().take() {
            agent.close();
        }
        fleet::remove(&self.session.borrow().fleet_context_file);
        self.upkeep_on_close();
        self.started.send_replace(true);
    }

    fn set_on_change(&self, on_change: Option<Rc<dyn Fn(Object)>>) {
        *self.on_change.borrow_mut() = on_change;
    }

    fn freeze(&self) -> Option<Value> {
        self.frozen()
    }
}
