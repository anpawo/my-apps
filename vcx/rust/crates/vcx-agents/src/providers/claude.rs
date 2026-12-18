//! `claude -p` in stream-json, answering the requests a session sends `codex app-server`. `ClaudeStream`
//! reads its lines; this owns the process, the control requests and the watches.

pub mod catalog;
mod background;
mod history;
mod hooks;
mod identity;
mod image;
mod models;
mod requests;
pub mod stream;
mod subscription;
mod transcripts;
pub mod usage;

use self::stream::{ClaudePaths, ClaudeStream};
use crate::background::Background;
use crate::connection::{AgentConnection, Plan, SignedIn};
use crate::process::{Launch, Line, Lines};
use crate::rpc::{AgentError, Incoming};
use crate::shape::{Effect, obj, object, text};
use crate::{Object, notes, protocol};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

/// claude -p can wait forever on an API request that never answers (2026-11-09: 204 of ~270 KB sent, then only
/// keep-alives for 40 min), so a prompt with no event by then is sent again to a new process.
pub const FIRST_EVENT_TIMEOUT: Duration = Duration::from_secs(120);
/// A claude hung on an API request ignores the interrupt too, so a stop unanswered by then ends its process.
pub const STOP_TIMEOUT: Duration = Duration::from_secs(10);
const CONTROL_TIMEOUT: Duration = Duration::from_secs(15);
const INITIALIZE_TIMEOUT: Duration = Duration::from_secs(20);
const REMOTE_CONTROL_TIMEOUT: Duration = Duration::from_secs(60);
/// Remote Control's "Session creation failed" is now and then a one-off on Anthropic's side, so it is tried again.
const REMOTE_CONTROL_WAITS: [u64; 3] = [0, 5, 20];
/// An idle claude holds 200 to 300 MB (28 windows: 6.1 GB, 30/11/2026), so one quiet this long is stopped and the
/// next prompt starts it again with `--resume`, as Docker's resource saver stops an idle VM.
pub const SLEEP_AFTER: Duration = Duration::from_secs(20 * 60);
/// How often a quiet process that still has something running (a background task, a pending wakeup) is looked at again.
const SLEEP_RECHECK: Duration = Duration::from_secs(60);

pub struct ClaudeOptions {
    /// A fixed command (a fixture agent) replaces `claude` and skips the sign-in check and Remote Control.
    pub command: Option<Vec<String>>,
    pub cwd: String,
    pub mode: String,
    pub environment: Option<Vec<(String, String)>>,
    pub log: Option<PathBuf>,
    /// VCX's own Claude settings (`claude-settings.json`), passed when the file exists.
    pub settings: Option<PathBuf>,
    pub paths: ClaudePaths,
    /// The profile's `CLAUDE_CONFIG_DIR` when it is not `~/.claude`: its keychain item and transcripts differ.
    pub profile: Option<PathBuf>,
}

type Reading = Rc<RefCell<mpsc::UnboundedReceiver<Line>>>;

pub struct ClaudeConnection {
    stream: RefCell<ClaudeStream>,
    options: ClaudeOptions,
    process: RefCell<Option<Lines>>,
    /// What the process printed and `read` has not taken yet. Here and not in the reader task, so a freeze sees it.
    lines: RefCell<Option<Reading>>,
    /// Which process a reader belongs to: the lines and the end of a replaced process are dropped.
    generation: Cell<u64>,
    waiting: RefCell<HashMap<String, oneshot::Sender<Result<Object, String>>>>,
    events: mpsc::UnboundedSender<Incoming>,
    closed: Cell<bool>,
    resumed: Cell<bool>,
    /// Each relaunch (idle sleep, reconnect) retries Remote Control, but its failure is told once per session.
    remote_control_warned: Cell<bool>,
    /// The running process took the prompt hook. A process kept across an update is asked again, which Claude accepts.
    hooked: Cell<bool>,
    developer_instructions: RefCell<String>,
    pub history: RefCell<String>,
    first_event: Cell<u64>,
    stop_watch: Cell<u64>,
    /// When the process last printed or was written to.
    last_activity: Cell<Instant>,
}

type Answer = Result<Value, AgentError>;

fn failure(message: impl Into<String>) -> AgentError {
    AgentError { message: message.into(), code: None }
}

impl ClaudeConnection {
    /// Checks the sign-in (a Claude subscription, never API billing) and makes the connection; claude itself starts
    /// with the first prompt or catalog read.
    pub async fn start(options: ClaudeOptions) -> Result<(Rc<Self>, mpsc::UnboundedReceiver<Incoming>), AgentError> {
        if options.command.is_none() {
            subscription::check(options.environment.as_deref()).await?;
        }
        let stream = ClaudeStream::new(&options.cwd, &options.mode, options.paths.clone());
        Ok(Self::new(options, stream))
    }

    fn new(options: ClaudeOptions, stream: ClaudeStream) -> (Rc<Self>, mpsc::UnboundedReceiver<Incoming>) {
        let (events, incoming) = mpsc::unbounded_channel();
        let connection = Rc::new(Self {
            stream: RefCell::new(stream),
            options,
            process: RefCell::new(None),
            lines: RefCell::new(None),
            generation: Cell::new(0),
            waiting: RefCell::default(),
            events,
            closed: Cell::new(false),
            resumed: Cell::new(false),
            remote_control_warned: Cell::new(false),
            hooked: Cell::new(false),
            developer_instructions: RefCell::default(),
            history: RefCell::default(),
            first_event: Cell::new(0),
            stop_watch: Cell::new(0),
            last_activity: Cell::new(Instant::now()),
        });
        (connection, incoming)
    }

    /// What another image of the worker needs to go on with this conversation and its process, or `None` while a
    /// prompt, a permission or a control request is in flight: the next image could not rebuild a turn. The
    /// environment stays out of it: it may hold his secrets, and the next image gives its agents the same one.
    pub fn freeze(&self) -> Option<Value> {
        if self.closed.get() || !self.waiting.borrow().is_empty() || !self.stream.borrow().idle() {
            return None;
        }
        let agent = match self.process.borrow().as_ref() {
            Some(process) => {
                let unread = self.lines.borrow().as_ref().is_some_and(|lines| !lines.borrow().is_empty());
                process.freeze().filter(|_| !unread)?
            }
            None => Value::Null,
        };
        let options = &self.options;
        let path = |path: &Option<PathBuf>| path.as_ref().map(|path| path.to_string_lossy().into_owned());
        Some(json!({
            "agent": agent,"stream": self.stream.borrow().frozen(), "resumed": self.resumed.get(), "remoteControlWarned": self.remote_control_warned.get(),
            "developerInstructions": *self.developer_instructions.borrow(), "history": *self.history.borrow(),
            "command": options.command, "cwd": options.cwd, "mode": options.mode, "log": path(&options.log), "settings": path(&options.settings), "profile": path(&options.profile),
        }))
    }

    /// Goes on with a connection a previous image of the worker froze, its process included. The process's pipes are
    /// taken over whether or not this succeeds: on an error the process is stopped.
    pub fn adopt(state: &Value, environment: Option<Vec<(String, String)>>) -> std::io::Result<(Rc<Self>, mpsc::UnboundedReceiver<Incoming>)> {
        let process = match &state["agent"] {
            Value::Null => None,
            agent => Some(Lines::adopt(agent)?),
        };
        let text = |key: &str| state[key].as_str().map(str::to_owned);
        let path = |key: &str| state[key].as_str().map(PathBuf::from);
        let restored = ClaudeStream::adopted(&state["stream"]).zip(text("cwd")).zip(text("mode"));
        let Some(((stream, cwd), mode)) = restored else {
            if let Some((process, _)) = &process {
                process.close(libc::SIGTERM);
            }
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid adopted Claude connection."));
        };
        let command = serde_json::from_value(state["command"].clone()).ok();
        let options = ClaudeOptions { command, cwd, mode, environment, log: path("log"), settings: path("settings"), paths: stream.paths.clone(), profile: path("profile") };
        let (connection, incoming) = Self::new(options, stream);
        connection.resumed.set(state["resumed"] == true);
        connection.remote_control_warned.set(state["remoteControlWarned"] == true);
        *connection.developer_instructions.borrow_mut() = text("developerInstructions").unwrap_or_default();
        *connection.history.borrow_mut() = text("history").unwrap_or_default();
        if let Some((process, lines)) = process {
            connection.follow(process, lines);
        }
        Ok((connection, incoming))
    }

    /// Reads `process` as the one this connection talks to, and says which reader that makes.
    fn follow(self: &Rc<Self>, process: Lines, lines: mpsc::UnboundedReceiver<Line>) -> u64 {
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        let lines = Rc::new(RefCell::new(lines));
        *self.process.borrow_mut() = Some(process);
        *self.lines.borrow_mut() = Some(Rc::clone(&lines));
        self.last_activity.set(Instant::now());
        tokio::task::spawn_local(Rc::clone(self).read(lines, generation));
        tokio::task::spawn_local(Rc::clone(self).sleep_when_idle(generation));
        generation
    }

    async fn sleep_when_idle(self: Rc<Self>, generation: u64) {
        loop {
            tokio::time::sleep(SLEEP_AFTER.saturating_sub(self.last_activity.get().elapsed()).max(SLEEP_RECHECK)).await;
            if !self.current(generation) || !self.running() {
                return;
            }
            let quiet = self.last_activity.get().elapsed() >= SLEEP_AFTER;
            if quiet && self.waiting.borrow().is_empty() && self.stream.borrow().may_sleep(Instant::now()) {
                self.generation.set(generation + 1);
                if let Some(process) = self.process.borrow_mut().take() {
                    process.close(libc::SIGTERM);
                }
                return;
            }
        }
    }

    pub fn thread(&self) -> String {
        self.stream.borrow().thread.clone()
    }

    fn emit(&self, method: &str, params: Value) {
        let effect = self.stream.borrow().event(method, object(params));
        self.apply(vec![effect]);
    }

    fn apply(&self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Event(message) => drop(self.events.send(Incoming::Message(protocol::parse(message)))),
                Effect::Write(line) => drop(self.write(&line)),
                Effect::Resolve { request_id, outcome } => {
                    if let Some(waiter) = self.waiting.borrow_mut().remove(&request_id) {
                        let _ = waiter.send(outcome);
                    }
                }
                Effect::Answered => self.first_event.set(self.first_event.get() + 1),
                Effect::TurnEnded => self.stop_watch.set(self.stop_watch.get() + 1),
            }
        }
    }

    fn write(&self, line: &Object) -> Result<(), AgentError> {
        let process = self.process.borrow();
        let process = process.as_ref().filter(|process| process.is_running()).ok_or_else(|| failure("Claude is disconnected."))?;
        self.last_activity.set(Instant::now());
        process.send(line).map_err(failure)
    }

    fn arguments(&self, resume: bool) -> Vec<String> {
        if let Some(command) = &self.options.command {
            return command.clone();
        }
        let stream = self.stream.borrow();
        let id = stream.session_id().to_owned();
        let mut arguments: Vec<String> = ["claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--replay-user-messages", "--include-hook-events", "--permission-prompt-tool", "stdio", "--permission-mode"]
            .map(str::to_owned).into();
        arguments.push(if stream.mode == "bypass" { "bypassPermissions" } else { "default" }.into());
        arguments.push("--allow-dangerously-skip-permissions".into());
        arguments.push(if resume && transcripts::saved(&id, &self.options.paths.config, &stream.initial_directory, self.options.profile.is_none() && self.options.command.is_none()) { "--resume" } else { "--session-id" }.into());
        arguments.push(id);
        if !["", "Claude"].contains(&stream.model.as_str()) {
            arguments.extend(["--model".to_owned(), stream.model.clone()]);
        }
        if let Some(settings) = self.options.settings.as_ref().filter(|path| path.exists()) {
            arguments.extend(["--settings".to_owned(), settings.to_string_lossy().into_owned()]);
        }
        let instructions = self.developer_instructions.borrow();
        if !instructions.is_empty() {
            arguments.extend(["--append-system-prompt".to_owned(), instructions.clone()]);
        }
        arguments
    }

    fn launch(self: &Rc<Self>, resume: bool) -> Result<(), AgentError> {
        let arguments = self.arguments(resume);
        let (cwd, id) = { let stream = self.stream.borrow(); (stream.initial_directory.clone(), stream.session_id().to_owned()) };
        transcripts::carry(&self.options.paths.config, &cwd, crate::process::standing(Path::new(&cwd)), &id);
        let launch = Launch { command: &arguments, cwd: Path::new(&cwd), environment: self.options.environment.as_deref(), log: self.options.log.as_deref() };
        let (process, lines) = Lines::spawn(launch).map_err(|error| failure(format!("Cannot start Claude: {error}")))?;
        self.emit("vcx/launch", json!({"arguments": arguments, "pid": process.pid}));
        self.hooked.set(false);
        let generation = self.follow(process, lines);
        if self.options.command.is_none() {
            tokio::task::spawn_local(Rc::clone(self).remote_control(generation));
        }
        Ok(())
    }

    fn current(&self, generation: u64) -> bool {
        !self.closed.get() && self.generation.get() == generation
    }

    async fn read(self: Rc<Self>, lines: Reading, generation: u64) {
        while let Some(line) = std::future::poll_fn(|context| lines.borrow_mut().poll_recv(context)).await {
            if !self.current(generation) {
                return;
            }
            match line {
                Line::Message(message) => {
                    self.last_activity.set(Instant::now());
                    let effects = self.stream.borrow_mut().receive(&message);
                    self.apply(effects);
                }
                Line::Invalid(_) => {}
                Line::Failed(message) => self.emit("vcx/error", json!({"message": message.replace("agent", "Claude")})),
                Line::Exited { crash, log_tail } => {
                    self.process.borrow_mut().take();
                    if log_tail.contains("No conversation found") {
                        self.emit("vcx/resumeFailed", json!({}));
                    } else if crash.is_empty() {
                        self.emit("vcx/disconnected", json!({"ended": true, "message": "Claude session ended."}));
                    } else {
                        let mut notice = crash;
                        notice.insert("message".into(), "Claude disconnected. Reconnect to continue the saved conversation.".into());
                        self.emit("vcx/disconnected", Value::Object(notice));
                    }
                }
            }
        }
    }

    /// claude -p leaves Remote Control to its host, so VCX turns it on for every process it starts.
    async fn remote_control(self: Rc<Self>, generation: u64) {
        for wait in REMOTE_CONTROL_WAITS {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            if !self.current(generation) {
                return;
            }
            match self.control_result(json!({"subtype": "remote_control", "enabled": true}), REMOTE_CONTROL_TIMEOUT).await {
                Ok(_) => return,
                Err(error) if wait == REMOTE_CONTROL_WAITS[REMOTE_CONTROL_WAITS.len() - 1] => {
                    if self.remote_control_warned.replace(true) {
                        return;
                    }
                    self.emit("warning", json!({"message": format!("Remote Control did not start: {error}")}));
                }
                Err(_) => {}
            }
        }
    }

    async fn control_result(&self, request: Value, timeout: Duration) -> Result<Object, AgentError> {
        let id = crate::shape::new_id();
        let (waiter, answer) = oneshot::channel();
        self.waiting.borrow_mut().insert(id.clone(), waiter);
        if let Err(error) = self.write(&object(json!({"type": "control_request", "request_id": id, "request": request}))) {
            self.waiting.borrow_mut().remove(&id);
            return Err(error);
        }
        match tokio::time::timeout(timeout, answer).await {
            Ok(Ok(outcome)) => outcome.map_err(failure),
            Ok(Err(_)) => Err(failure("Claude is disconnected.")),
            Err(_) => {
                self.waiting.borrow_mut().remove(&id);
                Err(failure("Claude metadata request timed out."))
            }
        }
    }

    fn control(&self, request: Value) -> Result<(), AgentError> {
        self.write(&object(json!({"type": "control_request", "request_id": crate::shape::new_id(), "request": request})))
    }

    fn running(&self) -> bool {
        self.process.borrow().as_ref().is_some_and(Lines::is_running)
    }

    async fn initialize(&self) -> Result<Object, AgentError> {
        let result = self.control_result(json!({"subtype": "initialize", "hooks": notes::hooks()}), INITIALIZE_TIMEOUT).await?;
        self.hooked.set(true);
        Ok(result)
    }

    /// Takes a prompt's notes out of it for the hook to hand over; a Claude that refuses the hook reads them in the prompt.
    async fn take_notes(&self, content: &mut Vec<Value>) -> Option<(String, String)> {
        let mut without = content.clone();
        let taken = notes::take(&mut without)?;
        if !self.hooked.get() && self.initialize().await.is_err() {
            return None;
        }
        *content = without;
        Some(taken)
    }

    async fn catalog(self: &Rc<Self>) -> Result<Object, AgentError> {
        if let Some(metadata) = self.stream.borrow().metadata.clone() {
            return Ok(metadata);
        }
        if !self.running() {
            self.launch(self.resumed.get())?;
        }
        let mut result = self.initialize().await?;
        let models: Vec<Value> = result.get("models").and_then(Value::as_array).cloned().unwrap_or_default();
        let configured = models::configured_model(&[self.options.settings.clone().unwrap_or_default(), self.options.paths.config.join("settings.json")]);
        let resolved = models::start_model(&models, configured.as_deref());
        if let Some(resolved) = resolved.clone().filter(|_| self.stream.borrow().model == "Claude") {
            self.stream.borrow_mut().model = resolved.clone();
            self.emit("vcx/model", json!({"model": resolved}));
        }
        if let Some(resolved) = &resolved {
            result.insert("defaultModel".into(), json!(resolved));
        }
        // "default" duplicates the alias it resolves to; the menu highlights that alias instead.
        result.insert("models".into(), models.into_iter().filter(|model| model["value"] != "default").collect());
        self.stream.borrow_mut().metadata = Some(result.clone());
        self.emit("vcx/catalog", Value::Object(result.clone()));
        Ok(result)
    }

    fn content(&self, pieces: &[Value]) -> Result<Vec<Value>, AgentError> {
        let mut content = Vec::new();
        let history = std::mem::take(&mut *self.history.borrow_mut());
        if !history.is_empty() {
            content.push(json!({"type": "text", "text": history}));
        }
        for piece in pieces {
            if piece["type"] == "text" {
                content.push(json!({"type": "text", "text": piece["text"].as_str().unwrap_or_default()}));
            } else if let Some(path) = piece["path"].as_str() {
                let (data, media) = image::read(path)?;
                use base64::Engine;
                content.push(json!({"type": "image", "source": {"type": "base64", "media_type": media, "data": base64::engine::general_purpose::STANDARD.encode(data)}}));
            }
        }
        Ok(content)
    }

    async fn turn(self: &Rc<Self>, steering: bool, params: &Object) -> Answer {
        if !self.running() {
            self.launch(self.resumed.get())?;
            self.resumed.set(true);
        }
        let pieces = params.get("input").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut content = self.content(&pieces)?;
        let noted = self.take_notes(&mut content).await;
        let effort = params.get("effort").and_then(Value::as_str).map(str::to_owned);
        if let (false, Some(effort)) = (steering, &effort) {
            self.control_result(json!({"subtype": "apply_flag_settings", "settings": {"effortLevel": effort}}), CONTROL_TIMEOUT).await?;
        }
        if steering && text(params, "expectedTurnId") != Some(self.stream.borrow().turn.as_str()) {
            return Err(failure("The Claude turn has changed. Your draft has been kept."));
        }
        let user = text(params, "clientUserMessageId").map_or_else(crate::shape::new_id, str::to_owned);
        let (line, effects) = self.stream.borrow_mut().prompt(&user, content, steering);
        if let Some((prompt, note)) = noted {
            self.stream.borrow_mut().notes.add(&user, &prompt, note);
        }
        self.write(&line)?;
        if !steering {
            self.watch_first_event(line, effort, false);
        }
        self.resumed.set(true);
        self.apply(effects);
        Ok(json!({"turn": {"id": self.stream.borrow().turn}}))
    }

    fn kill_process(&self) {
        self.generation.set(self.generation.get() + 1);
        if let Some(process) = self.process.borrow_mut().take() {
            process.close(libc::SIGKILL);
        }
    }

    fn watch_stop(self: &Rc<Self>) {
        let token = self.stop_watch.get() + 1;
        self.stop_watch.set(token);
        let (connection, current) = (Rc::clone(self), self.stream.borrow().turn.clone());
        tokio::task::spawn_local(async move {
            tokio::time::sleep(STOP_TIMEOUT).await;
            let stream = connection.stream.borrow();
            if connection.closed.get() || connection.stop_watch.get() != token || !stream.stopped || stream.turn != current || !connection.running() {
                return;
            }
            drop(stream);
            connection.kill_process();
            connection.stream.borrow_mut().forget_process();
            connection.emit("turn/completed", json!({"turn": {"id": current, "status": "interrupted"}}));
        });
    }

    fn watch_first_event(self: &Rc<Self>, prompt: Object, effort: Option<String>, retried: bool) {
        let token = self.first_event.get() + 1;
        self.first_event.set(token);
        let (connection, current) = (Rc::clone(self), self.stream.borrow().turn.clone());
        tokio::task::spawn_local(async move {
            tokio::time::sleep(FIRST_EVENT_TIMEOUT).await;
            {
                let stream = connection.stream.borrow();
                if connection.closed.get() || connection.first_event.get() != token || stream.stopped || stream.turn != current || !connection.running() {
                    return;
                }
            }
            if retried {
                let seconds = FIRST_EVENT_TIMEOUT.as_secs();
                connection.emit("warning", json!({"message": format!("Claude has not answered in {seconds} s. Stop and send again.")}));
                return;
            }
            connection.kill_process();
            if let Err(error) = connection.resend(prompt, effort).await {
                connection.emit("vcx/error", json!({"message": format!("Claude did not answer and could not be restarted: {error}")}));
            }
        });
    }

    /// A resumed claude replays a saved uuid as done without running it, so each prompt goes again under a new uuid,
    /// the steered ones too: they waited in the killed process's queue.
    async fn resend(self: &Rc<Self>, prompt: Object, effort: Option<String>) -> Result<(), AgentError> {
        self.launch(true)?;
        self.stream.borrow_mut().notes.give_again();
        if !self.stream.borrow().notes.is_empty() {
            self.initialize().await?;
        }
        if let Some(effort) = &effort {
            self.control_result(json!({"subtype": "apply_flag_settings", "settings": {"effortLevel": effort}}), CONTROL_TIMEOUT).await?;
        }
        let first = text(&prompt, "uuid").map(str::to_owned);
        let queued: Vec<Object> = {
            let stream = self.stream.borrow();
            stream.pending_users.iter().filter(|id| Some(id.as_str()) != first.as_deref()).filter_map(|id| stream.steered.get(id).cloned()).collect()
        };
        let mut sent = Vec::new();
        for mut message in std::iter::once(prompt).chain(queued) {
            if let Some(old) = text(&message, "uuid").map(str::to_owned) {
                let fresh = crate::shape::new_id();
                message.insert("uuid".into(), fresh.clone().into());
                let mut stream = self.stream.borrow_mut();
                stream.resent.insert(fresh.clone(), old.clone());
                for pending in stream.pending_users.iter_mut().filter(|pending| **pending == old) {
                    *pending = fresh.clone();
                }
            }
            self.write(&message)?;
            sent.push(message);
        }
        self.watch_first_event(sent.swap_remove(0), effort, true);
        Ok(())
    }

    pub fn respond(&self, id: &Value, result: Value) -> Result<(), AgentError> {
        let key = id.as_str().map_or_else(|| id.to_string(), str::to_owned);
        let line = self.stream.borrow_mut().respond(&key, &obj(Some(&result))).map_err(failure)?;
        self.write(&line)
    }

    pub fn reject(&self, id: &Value) -> Result<(), AgentError> {
        self.respond(id, json!({"decision": "decline"}))
    }

    pub fn is_closed(&self) -> bool {
        self.closed.get()
    }

    pub fn close(&self) {
        if self.closed.replace(true) {
            return;
        }
        self.first_event.set(self.first_event.get() + 1);
        self.stop_watch.set(self.stop_watch.get() + 1);
        for (_, waiter) in self.waiting.borrow_mut().drain() {
            let _ = waiter.send(Err("Claude is disconnected.".into()));
        }
        if let Some(process) = self.process.borrow_mut().take() {
            process.close(libc::SIGTERM);
        }
    }
}

pub type Connection = Rc<ClaudeConnection>;

impl AgentConnection for Rc<ClaudeConnection> {
    const SIGNED_IN: Option<SignedIn> = Some(identity::signed_in);
    const PLAN: Option<Plan> = Some(identity::plan);
    const FROZEN_DURING_TURN: bool = false;
    const BACKGROUND: Option<&'static Background> = Some(&background::BACKGROUND);

    fn request(&self, method: &str, params: Value, timeout: Duration) -> impl Future<Output = Answer> {
        ClaudeConnection::request(self, method, params, timeout)
    }

    /// Only Codex takes notifications (`initialized`); Claude has nothing to be told.
    fn notify(&self, _method: &str, _params: Option<Value>) -> Result<(), AgentError> {
        Ok(())
    }

    fn respond(&self, id: &Value, result: Value) -> Result<(), AgentError> {
        ClaudeConnection::respond(self, id, result)
    }

    /// Claude hears a declined permission, whatever the session's error.
    fn reject(&self, id: &Value, _code: i64, _message: &str) -> Result<(), AgentError> {
        ClaudeConnection::reject(self, id)
    }

    fn freeze(&self) -> Option<Value> {
        ClaudeConnection::freeze(self)
    }

    fn adopt(state: &Value, environment: Option<Vec<(String, String)>>) -> std::io::Result<(Self, mpsc::UnboundedReceiver<Incoming>)> {
        ClaudeConnection::adopt(state, environment)
    }

    fn is_closed(&self) -> bool {
        ClaudeConnection::is_closed(self)
    }

    fn close(&self) {
        ClaudeConnection::close(self)
    }
}
