//! The open models on their own websites: each turn is one round of the deep skill's `ask-web.mjs`, which types the
//! message in headless Firefox signed in with his Firefox's session and reads the answer back. The site keeps the
//! conversation; VCX keeps its URL per thread, so a reopened session goes on in the same chat.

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
use vcx_config::provider::webchat::SITES;

/// Under his home: the deep skill's runner, and one folder per thread holding the round's files and the chat's URL.
const RUNNER: &str = ".claude/skills/deep/ask-web.mjs";
const STATE: &str = ".local/state/vcx-web";
const PROMPT: &str = "prompt.md";
const ANSWER: &str = "answer.md";
const SITE_THREAD: &str = "thread";
const SITE_FILE: &str = "site";
const LABEL: &str = "Web chat";
const BUSY: &str = "Stop the website's answer before sending another message. Your draft has been kept.";
const EMPTY: &str = "Nothing to send: the websites take text only.";

pub struct WebOptions {
    pub model: String,
    pub cwd: String,
    /// The environment the runner starts in (none inherited when set).
    pub environment: Option<Vec<(String, String)>>,
    pub home: PathBuf,
}

struct State {
    thread: String,
    model: String,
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

fn site(model: &str) -> Option<&'static str> {
    SITES.iter().find(|site| site.id == model).map(|site| site.key)
}

impl WebConnection {
    pub fn start(options: WebOptions) -> (Rc<Self>, mpsc::UnboundedReceiver<Incoming>) {
        let model = if site(&options.model).is_some() { options.model.clone() } else { SITES[0].id.to_owned() };
        let state = State { thread: format!("webchat:{}", new_id()), model, turn: String::new() };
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
        Some(json!({"thread": state.thread, "model": state.model, "options": {"model": options.model, "cwd": options.cwd, "home": options.home.to_string_lossy()}}))
    }

    pub fn adopt(state: &Value, environment: Option<Vec<(String, String)>>) -> std::io::Result<(Rc<Self>, mpsc::UnboundedReceiver<Incoming>)> {
        let invalid = || std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid adopted Web chat connection.");
        let text = |value: &Value| value.as_str().map(str::to_owned).ok_or_else(invalid);
        let saved = &state["options"];
        let options = WebOptions { model: text(&saved["model"])?, cwd: text(&saved["cwd"])?, environment, home: PathBuf::from(text(&saved["home"])?) };
        let restored = State { thread: text(&state["thread"])?, model: text(&state["model"])?, turn: String::new() };
        Ok(Self::new(options, restored))
    }

    pub fn thread(&self) -> String {
        self.state.borrow().thread.clone()
    }

    /// The thread's own folder; its id is a UUID VCX made, with the provider's prefix.
    fn folder(&self) -> PathBuf {
        let thread = self.state.borrow().thread.clone();
        let id = thread.strip_prefix("webchat:").unwrap_or(&thread).replace(['/', '.'], "_");
        self.options.home.join(STATE).join(id)
    }

    fn emit(&self, method: &str, mut params: Value) {
        params["threadId"] = self.state.borrow().thread.clone().into();
        let _ = self.events.send(Incoming::Message(protocol::parse(object(json!({"method": method, "params": params})))));
    }

    /// A model of another site starts a new chat there: the URL kept is the old site's.
    fn pick(&self, model: &str) -> Result<(), AgentError> {
        if site(model).is_none() {
            return Err(failure(format!("{model} is not one of the websites: {}.", SITES.map(|site| site.id).join(", "))));
        }
        let folder = self.folder();
        let before = std::fs::read_to_string(folder.join(SITE_FILE)).unwrap_or_default();
        if !before.is_empty() && before != model {
            let _ = std::fs::remove_file(folder.join(SITE_THREAD));
        }
        self.state.borrow_mut().model = model.to_owned();
        Ok(())
    }

    pub async fn request(self: &Rc<Self>, method: &str, params: Value, _timeout: Duration) -> Result<Value, AgentError> {
        let params = obj(Some(&params));
        match method {
            "initialize" => Ok(json!({})),
            "thread/start" | "thread/resume" => {
                if let Some(id) = text(&params, "threadId") {
                    self.state.borrow_mut().thread = id.to_owned();
                    // A reopened chat stays on the site it was on.
                    let kept = std::fs::read_to_string(self.folder().join(SITE_FILE)).unwrap_or_default();
                    if site(&kept).is_some() {
                        self.state.borrow_mut().model = kept;
                    }
                }
                if let Some(model) = text(&params, "model").filter(|model| site(model).is_some()) {
                    self.pick(model)?;
                }
                let state = self.state.borrow();
                Ok(json!({"thread": {"id": state.thread}, "model": state.model}))
            }
            "thread/turns/list" | "thread/list" => Ok(json!({"data": []})),
            "account/rateLimits/read" | "config/read" => Ok(json!({})),
            "model/list" => {
                let current = self.state.borrow().model.clone();
                Ok(json!({"data": SITES.iter().map(|site| json!({"id": site.id, "model": site.id, "isDefault": site.id == current})).collect::<Vec<_>>()}))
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
        // VCX's own notes (his rules, the project folder) stay on this Mac: only his words go to the website.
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
                self.emit("item/completed", json!({"item": {"id": new_id(), "type": "agentMessage", "text": answer, "provider": LABEL}}));
                self.emit("turn/completed", json!({"turn": {"id": current, "status": "completed"}}));
            }
            Err(message) => self.emit("turn/completed", json!({"turn": {"id": current, "status": "failed", "error": {"message": message}}})),
        }
    }

    /// One round: the message in, the answer out, the chat's URL kept for the next.
    async fn round(&self, said: &str) -> Result<String, String> {
        let folder = self.folder();
        let model = self.state.borrow().model.clone();
        let key = site(&model).ok_or_else(|| format!("{model} is not one of the websites."))?;
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        std::fs::write(folder.join(SITE_FILE), &model).map_err(|error| error.to_string())?;
        std::fs::write(folder.join(PROMPT), said).map_err(|error| error.to_string())?;
        let _ = std::fs::remove_file(folder.join(ANSWER));
        let errors = self.ask(key, &folder).await?;
        match std::fs::read_to_string(folder.join(ANSWER)) {
            Ok(answer) if !answer.trim().is_empty() => Ok(answer),
            _ => Err(if errors.trim().is_empty() { format!("{model} wrote no answer.") } else { errors.trim().to_owned() }),
        }
    }

    /// Runs `ask-web.mjs` in a login zsh (where node is on the PATH); returns what it printed on error.
    async fn ask(&self, key: &str, folder: &Path) -> Result<String, String> {
        let runner = self.options.home.join(RUNNER);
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

pub type Connection = Rc<WebConnection>;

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

    fn connection(home: &Path) -> (Rc<WebConnection>, mpsc::UnboundedReceiver<Incoming>) {
        WebConnection::start(WebOptions { model: String::new(), cwd: "/".into(), environment: None, home: home.to_owned() })
    }

    #[test]
    fn starts_on_the_first_site_and_offers_each_as_a_model() {
        let home = std::env::temp_dir().join(format!("vcx-web-models-{}", std::process::id()));
        let (web, _events) = connection(&home);

        let listed = block_on(web.request("model/list", json!({}), Duration::from_secs(1))).unwrap();

        let ids: Vec<&str> = listed["data"].as_array().unwrap().iter().filter_map(|model| model["id"].as_str()).collect();
        assert_eq!((web.state.borrow().model.as_str(), ids), ("kimi", vec!["kimi", "deepseek", "qwen-chat"]));
    }

    #[test]
    fn another_site_starts_a_new_chat_and_the_same_site_keeps_it() {
        let home = std::env::temp_dir().join(format!("vcx-web-pick-{}", std::process::id()));
        let (web, _events) = connection(&home);
        let folder = web.folder();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(SITE_FILE), "kimi").unwrap();
        std::fs::write(folder.join(SITE_THREAD), "https://www.kimi.ai/chat/1").unwrap();

        web.pick("kimi").unwrap();
        let kept = folder.join(SITE_THREAD).exists();
        web.pick("deepseek").unwrap();
        let dropped = !folder.join(SITE_THREAD).exists();

        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!((kept, dropped, web.pick("gpt").is_err()), (true, true, true));
    }

    /// A real round on his DeepSeek account: run by hand with `--ignored`.
    #[test]
    #[ignore]
    fn answers_a_turn_from_the_website_and_keeps_its_chat() {
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        let (web, mut events) = connection(&home);

        let answer = block_on(async {
            web.request("thread/start", json!({"model": "deepseek"}), Duration::from_secs(1)).await.unwrap();
            web.request("turn/start", json!({"input": [{"type": "text", "text": "Reply with exactly one word: PINEAPPLE"}]}), Duration::from_secs(1)).await.unwrap();
            let mut said = String::new();
            while let Some(Incoming::Message(message)) = events.recv().await {
                let message = serde_json::to_value(format!("{message:?}")).unwrap().as_str().unwrap_or_default().to_owned();
                if message.contains("agentMessage") { said = message.clone(); }
                if message.contains("turn/completed") { break; }
            }
            said
        });

        let chat = std::fs::read_to_string(web.folder().join(SITE_THREAD)).unwrap_or_default();
        std::fs::remove_dir_all(web.folder()).unwrap();
        assert!(answer.contains("PINEAPPLE") && chat.starts_with("https://chat.deepseek.com/"), "{answer} {chat}");
    }

    fn block_on<T>(future: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(tokio::task::LocalSet::new().run_until(future))
    }
}
