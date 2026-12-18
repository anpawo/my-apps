//! The open models on their own websites, the connection each site's provider runs: each turn is one round of the deep
//! skill's `ask-web.mjs`, which types the message in headless Firefox signed in with his Firefox's session and reads
//! the answer back. The site keeps the conversation; VCX keeps its URL per thread, so a reopened session goes on in
//! the same chat.

use crate::background::Background;
use crate::connection::{AgentConnection, Plan, SignedIn};
use crate::rpc::{AgentError, Incoming};
use crate::shape::{new_id, obj, object, text};
use crate::{Object, notes, protocol};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use vcx_config::Provider;

/// Under his home: the deep skill's runners, and one folder per thread holding the round's files and the chat's URL.
const DEEP: &str = ".claude/skills/deep";
/// The runner of every chat website; a model reached another way has its own, called the same way.
pub const SITES: &str = "ask-web.mjs";
const STATE: &str = ".local/state/vcx-web";
const PROMPT: &str = "prompt.md";
const ANSWER: &str = "answer.md";
const SITE_THREAD: &str = "thread";
/// His reply format, the one hook a website gets: VCX colours its `⟶` first line and ending.
const REPLY_FORMAT: &str = ".claude/hooks/reply-format.md";
const REPLY_FORMAT_HEADING: &str = "How to format your reply:";
const BUSY: &str = "Stop the website's answer before sending another message. Your draft has been kept.";
const EMPTY: &str = "Nothing to send: the websites take text only.";

pub struct WebOptions {
    /// The site's provider, whose name is its key in `ask-web.mjs`.
    pub provider: Provider,
    /// The deep skill's script each round runs.
    pub runner: String,
    pub cwd: String,
    /// The environment the runner starts in (none inherited when set).
    pub environment: Option<Vec<(String, String)>>,
    pub home: PathBuf,
}

struct State {
    thread: String,
    turn: String,
}

pub struct WebConnection {
    state: RefCell<State>,
    options: WebOptions,
    events: mpsc::UnboundedSender<Incoming>,
    task: RefCell<Option<JoinHandle<()>>>,
    runner: Cell<Option<i32>>,
    closed: Cell<bool>,
}

fn failure(message: impl Into<String>) -> AgentError {
    AgentError { message: message.into(), code: None }
}

impl WebConnection {
    pub fn start(options: WebOptions) -> (Rc<Self>, mpsc::UnboundedReceiver<Incoming>) {
        let state = State { thread: options.provider.native_thread(&new_id()), turn: String::new() };
        Self::new(options, state)
    }

    fn new(options: WebOptions, state: State) -> (Rc<Self>, mpsc::UnboundedReceiver<Incoming>) {
        let (events, incoming) = mpsc::unbounded_channel();
        let connection = Rc::new(Self { state: RefCell::new(state), options, events, task: RefCell::new(None), runner: Cell::new(None), closed: Cell::new(false) });
        (connection, incoming)
    }

    /// Between two turns everything is in its folder and these few fields.
    pub fn freeze(&self) -> Option<Value> {
        if self.closed.get() || self.task.borrow().is_some() {
            return None;
        }
        let (state, options) = (self.state.borrow(), &self.options);
        Some(json!({"thread": state.thread, "options": {"provider": options.provider.name(), "runner": options.runner, "cwd": options.cwd, "home": options.home.to_string_lossy()}}))
    }

    pub fn adopt(state: &Value, environment: Option<Vec<(String, String)>>) -> std::io::Result<(Rc<Self>, mpsc::UnboundedReceiver<Incoming>)> {
        let invalid = || std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid adopted website connection.");
        let text = |value: &Value| value.as_str().map(str::to_owned).ok_or_else(invalid);
        let saved = &state["options"];
        let provider = Provider::named(&text(&saved["provider"])?).ok_or_else(invalid)?;
        // A connection frozen before the runner was saved was a website's.
        let runner = saved["runner"].as_str().unwrap_or(SITES).to_owned();
        let options = WebOptions { provider, runner, cwd: text(&saved["cwd"])?, environment, home: PathBuf::from(text(&saved["home"])?) };
        let restored = State { thread: text(&state["thread"])?, turn: String::new() };
        Ok(Self::new(options, restored))
    }

    pub fn thread(&self) -> String {
        self.state.borrow().thread.clone()
    }

    /// The thread's own folder; its id is a UUID VCX made, with the provider's prefix.
    fn folder(&self) -> PathBuf {
        let thread = self.state.borrow().thread.clone();
        let id = Provider::session_id(&thread).replace(['/', '.'], "_");
        self.options.home.join(STATE).join(id)
    }

    fn emit(&self, method: &str, mut params: Value) {
        params["threadId"] = self.state.borrow().thread.clone().into();
        let _ = self.events.send(Incoming::Message(protocol::parse(object(json!({"method": method, "params": params})))));
    }

    pub async fn request(self: &Rc<Self>, method: &str, params: Value, _timeout: Duration) -> Result<Value, AgentError> {
        let params = obj(Some(&params));
        match method {
            "initialize" => Ok(json!({})),
            "thread/start" | "thread/resume" => {
                if let Some(id) = text(&params, "threadId") {
                    self.state.borrow_mut().thread = id.to_owned();
                }
                Ok(json!({"thread": {"id": self.state.borrow().thread}, "model": self.options.provider.name()}))
            }
            "thread/turns/list" | "thread/list" => Ok(json!({"data": []})),
            "account/rateLimits/read" | "config/read" => Ok(json!({})),
            "model/list" => {
                let site = self.options.provider.name();
                Ok(json!({"data": [{"id": site, "model": site, "isDefault": true}]}))
            }
            "vcx/mode" => Ok(json!({})),
            "turn/start" => self.start_turn(&params),
            "turn/steer" => Err(failure(BUSY)),
            "turn/interrupt" => {
                self.interrupt();
                Ok(json!({}))
            }
            _ => Err(failure("The websites do not support this action. Send your request as a message.")),
        }
    }

    fn start_turn(self: &Rc<Self>, params: &Object) -> Result<Value, AgentError> {
        if self.task.borrow().is_some() {
            return Err(failure(BUSY));
        }
        let pieces = params.get("input").and_then(Value::as_array).cloned().unwrap_or_default();
        let words: Vec<&str> = pieces.iter().filter_map(|piece| piece["text"].as_str()).collect();
        // VCX's own notes (his rules, the project folder) stay on this Mac: only his words and reply format go out.
        let said = notes::strip_recall(&words.join("\n")).to_owned();
        if said.trim().is_empty() {
            return Err(failure(EMPTY));
        }
        let current = new_id();
        self.state.borrow_mut().turn = current.clone();
        self.emit("turn/started", json!({"turn": {"id": current}}));
        let handle = tokio::task::spawn_local(Rc::clone(self).run(current.clone(), said));
        *self.task.borrow_mut() = Some(handle);
        Ok(json!({"turn": {"id": current}}))
    }

    async fn run(self: Rc<Self>, current: String, said: String) {
        let outcome = self.round(&said).await;
        self.task.borrow_mut().take();
        match outcome {
            Ok(answer) => {
                self.emit("item/completed", json!({"item": {"id": new_id(), "type": "agentMessage", "text": answer, "provider": self.options.provider.label()}}));
                self.emit("turn/completed", json!({"turn": {"id": current, "status": "completed"}}));
            }
            Err(message) => self.emit("turn/completed", json!({"turn": {"id": current, "status": "failed", "error": {"message": message}}})),
        }
    }

    /// One round: the message in, the answer out, the chat's URL kept for the next.
    async fn round(&self, said: &str) -> Result<String, String> {
        let folder = self.folder();
        let (key, label) = (self.options.provider.name(), self.options.provider.label());
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        std::fs::write(folder.join(PROMPT), with_reply_format(said, &self.options.home)).map_err(|error| error.to_string())?;
        let _ = std::fs::remove_file(folder.join(ANSWER));
        let errors = self.ask(key, &folder).await?;
        match std::fs::read_to_string(folder.join(ANSWER)) {
            Ok(answer) if !answer.trim().is_empty() => Ok(answer),
            _ => Err(if errors.trim().is_empty() { format!("{label} wrote no answer.") } else { errors.trim().to_owned() }),
        }
    }

    /// Runs the round's script in a login zsh (where node is on the PATH); returns what it printed on error.
    async fn ask(&self, key: &str, folder: &Path) -> Result<String, String> {
        let runner = self.options.home.join(DEEP).join(&self.options.runner);
        let mut process = tokio::process::Command::new("/bin/zsh");
        process.arg("-lc").arg("exec node \"$@\"").arg("zsh").arg(&runner).arg(key).arg(PROMPT).arg(ANSWER).arg(SITE_THREAD);
        process.current_dir(folder).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).process_group(0).kill_on_drop(true);
        if let Some(environment) = &self.options.environment {
            process.env_clear().envs(environment.iter().map(|(key, value)| (key, value)));
        }
        let child = process.spawn().map_err(|error| format!("Cannot run the website runner: {error}"))?;
        self.runner.set(child.id().and_then(|pid| i32::try_from(pid).ok()));
        let output = child.wait_with_output().await.map_err(|error| error.to_string());
        self.runner.set(None);
        Ok(String::from_utf8_lossy(&output?.stderr).into_owned())
    }

    /// Stop: the runner and its Firefox end, and the turn ends interrupted.
    fn interrupt(&self) {
        let Some(task) = self.task.borrow_mut().take() else { return };
        task.abort();
        self.kill_runner();
        let current = self.state.borrow().turn.clone();
        self.emit("turn/completed", json!({"turn": {"id": current, "status": "interrupted"}}));
    }

    fn kill_runner(&self) {
        if let Some(group) = self.runner.take() {
            unsafe { libc::kill(-group, libc::SIGKILL) };
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed.get()
    }

    pub fn close(&self) {
        if self.closed.replace(true) {
            return;
        }
        if let Some(task) = self.task.borrow_mut().take() {
            task.abort();
        }
        self.kill_runner();
    }
}

fn with_reply_format(said: &str, home: &Path) -> String {
    match std::fs::read_to_string(home.join(REPLY_FORMAT)) {
        Ok(rules) if !rules.trim().is_empty() => format!("{said}\n\n{REPLY_FORMAT_HEADING}\n{}", rules.trim()),
        _ => said.to_owned(),
    }
}

impl AgentConnection for Rc<WebConnection> {
    const SIGNED_IN: Option<SignedIn> = None;
    const PLAN: Option<Plan> = None;
    const FROZEN_DURING_TURN: bool = false;
    const BACKGROUND: Option<&'static Background> = None;

    fn request(&self, method: &str, params: Value, timeout: Duration) -> impl Future<Output = Result<Value, AgentError>> {
        WebConnection::request(self, method, params, timeout)
    }

    /// Only Codex takes notifications; the websites have nothing to be told.
    fn notify(&self, _method: &str, _params: Option<Value>) -> Result<(), AgentError> {
        Ok(())
    }

    /// It never asks anything of the session.
    fn respond(&self, _id: &Value, _result: Value) -> Result<(), AgentError> {
        Ok(())
    }

    fn reject(&self, _id: &Value, _code: i64, _message: &str) -> Result<(), AgentError> {
        Ok(())
    }

    fn freeze(&self) -> Option<Value> {
        WebConnection::freeze(self)
    }

    fn adopt(state: &Value, environment: Option<Vec<(String, String)>>) -> std::io::Result<(Self, mpsc::UnboundedReceiver<Incoming>)> {
        WebConnection::adopt(state, environment)
    }

    fn is_closed(&self) -> bool {
        WebConnection::is_closed(self)
    }

    fn close(&self) {
        WebConnection::close(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connection(provider: Provider, home: &Path) -> (Rc<WebConnection>, mpsc::UnboundedReceiver<Incoming>) {
        WebConnection::start(WebOptions { provider, runner: SITES.into(), cwd: "/".into(), environment: None, home: home.to_owned() })
    }

    #[test]
    fn names_its_thread_and_its_one_model_after_the_site() {
        let home = std::env::temp_dir().join(format!("vcx-web-models-{}", std::process::id()));
        let (web, _events) = connection(Provider::Deepseek, &home);

        let listed = block_on(web.request("model/list", json!({}), Duration::from_secs(1))).unwrap();

        let ids: Vec<&str> = listed["data"].as_array().unwrap().iter().filter_map(|model| model["id"].as_str()).collect();
        assert_eq!((Provider::of_thread(&web.thread()), ids), (Provider::Deepseek, vec!["deepseek"]));
    }

    #[test]
    fn comes_back_on_the_same_site_and_thread_once_adopted() {
        let home = std::env::temp_dir().join(format!("vcx-web-adopt-{}", std::process::id()));
        let (web, _events) = connection(Provider::Qwenchat, &home);

        let (adopted, _incoming) = WebConnection::adopt(&web.freeze().unwrap(), None).unwrap();

        assert_eq!((adopted.options.provider, adopted.thread()), (Provider::Qwenchat, web.thread()));
    }

    #[test]
    fn keeps_its_own_runner_once_adopted() {
        let home = std::env::temp_dir().join(format!("vcx-web-runner-{}", std::process::id()));
        let options = WebOptions { provider: Provider::Glm, runner: "ask-glm.mjs".into(), cwd: "/".into(), environment: None, home };
        let (web, _events) = WebConnection::start(options);

        let (adopted, _incoming) = WebConnection::adopt(&web.freeze().unwrap(), None).unwrap();

        assert_eq!(adopted.options.runner, "ask-glm.mjs");
    }

    #[test]
    fn sends_his_reply_format_after_his_words() {
        let home = std::env::temp_dir().join(format!("vcx-web-format-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".claude/hooks")).unwrap();
        std::fs::write(home.join(REPLY_FORMAT), "Start with the answer.\n").unwrap();

        let sent = with_reply_format("analyze this", &home);

        assert_eq!(sent, format!("analyze this\n\n{REPLY_FORMAT_HEADING}\nStart with the answer."));
    }

    #[test]
    fn sends_only_his_words_without_a_reply_format_file() {
        let home = std::env::temp_dir().join(format!("vcx-web-noformat-{}", std::process::id()));

        assert_eq!(with_reply_format("analyze this", &home), "analyze this");
    }

    /// One real round with his account: the answer it said, and what its thread file kept.
    fn real_round(provider: Provider, runner: &str) -> (String, String) {
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        let options = WebOptions { provider, runner: runner.into(), cwd: "/".into(), environment: None, home };
        let (web, mut events) = WebConnection::start(options);

        let answer = block_on(async {
            web.request("thread/start", json!({}), Duration::from_secs(1)).await.unwrap();
            web.request("turn/start", json!({"input": [{"type": "text", "text": "Reply with exactly one word: PINEAPPLE"}]}), Duration::from_secs(1)).await.unwrap();
            let mut said = String::new();
            while let Some(Incoming::Message(message)) = events.recv().await {
                let message = serde_json::to_value(format!("{message:?}")).unwrap().as_str().unwrap_or_default().to_owned();
                if message.contains("agentMessage") { said = message.clone(); }
                if message.contains("turn/completed") { break; }
            }
            said
        });

        let kept = std::fs::read_to_string(web.folder().join(SITE_THREAD)).unwrap_or_default();
        std::fs::remove_dir_all(web.folder()).unwrap();
        (answer, kept)
    }

    /// Run by hand with `--ignored`: they reach his real accounts.
    #[test]
    #[ignore]
    fn answers_a_turn_from_the_website_and_keeps_its_chat() {
        let (answer, chat) = real_round(Provider::Deepseek, SITES);

        assert!(answer.contains("PINEAPPLE") && chat.starts_with("https://chat.deepseek.com/"), "{answer} {chat}");
    }

    #[test]
    #[ignore]
    fn answers_a_turn_from_its_own_runner_and_keeps_the_conversation() {
        let (answer, kept) = real_round(Provider::Glm, "ask-glm.mjs");

        // GLM-4.7-Flash does not always say the asked word back (once "Fruit"): any answer it kept counts.
        assert!(answer.contains(r#""provider": String("GLM")"#) && kept.contains(r#""role":"assistant""#), "{answer} {kept}");
    }

    fn block_on<T>(future: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(tokio::task::LocalSet::new().run_until(future))
    }
}
