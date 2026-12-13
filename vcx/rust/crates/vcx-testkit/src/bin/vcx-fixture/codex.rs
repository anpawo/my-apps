//! A stand-in for `codex app-server` that answers one turn with a tool call and a streamed Markdown answer.
//!
//! The worker starts it through `--runtime-test --runtime-fixture-command`, so interop tests need no account.
//! With `--history <file>` it also behaves as Codex does across restarts: each thread gets its own id, the prompt comes
//! back as a userMessage item, and finished turns are kept in the file for `thread/resume` and `thread/turns/list`.
//! A prompt holding `fixture:hold` starts a turn that stays open until `turn/interrupt`; one holding `fixture:approve`
//! also asks for a command approval and ends once it is answered, accepted or declined. `fixture:limit` fails the turn
//! on the plan's usage limit unless the prompt carries the context VCX hands a fallback account; `fixture:ratelimit` fails
//! it on a server rate limit; `fixture:crash` writes an error to stderr and exits. `fixture:pending:<absolute path>` leaves
//! the turn/start request unanswered until a file exists at that path, then answers it and runs the turn as usual;
//! `fixture:heavy:<MiB>` answers with an agentMessage that many mebibytes long. `fixture:dropped` fails the turn as a
//! dropped connection does; `fixture:apiretry` holds the turn as `fixture:hold` does after announcing an API retry.
//! `fixture:question` (one question, `pick`) and `fixture:twoquestions` (`first`, `second`) hold the turn on a question and
//! answer with the answers received. `thread/compact/start` reports the thread compacted; `review/start` runs a turn
//! whose answer names the review target.
//! `fixture:opened` answers with the JSON of what the last thread/start or thread/resume was given (developer
//! instructions, dynamic tool names) and the session files in the agent's own environment.
//! `skills/list` and `hooks/list` read `skills/<name>/SKILL.md` and `hooks.json` in its Codex home: `CODEX_HOME`, else
//! `.codex` in the test worker's `VCX_RUNTIME_HOME`, never his own; with neither, both lists are empty.
//! `fixture:edit:<absolute path>` writes that file and reports it as a fileChange item before the turn's tool.
//! `fixture:cd:<absolute path>` reports a finished `cd '<path>'` command before the turn's tool. `fixture:echo` answers
//! with the JSON of the turn's `cwd` and its whole input text.
//! A `routing-timeout` file in the test worker's `VCX_RUNTIME_HOME` fails the next thread/start or thread/resume once, as
//! Codex's workspace routing does when it times out, and is removed.
//! `fixture:quiet` holds the turn as `fixture:hold` does but shows nothing. A steer holding `fixture:queued` is reported
//! waiting in the agent's queue (`vcx/userQueue`), as Claude reports one, and `vcx/unsend` takes it back.
//! `fixture:lastopen` answers with the JSON of every parameter the last thread/start or thread/resume was given.
//! `fixture:end` runs the turn, then reports the agent ended on purpose (`vcx/disconnected` with `ended`), as Claude does
//! once a session closes itself.

mod history;
mod home;
mod turns;

use crate::wire::{messages, prompt, send, text};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const THREAD: &str = "fixture-thread";
const TURN: &str = "fixture-turn";
const PENDING: &str = "fixture:pending:";
const QUEUED: &str = "fixture:queued";
const PENDING_POLL: Duration = Duration::from_millis(20);
const ROUTING_TIMEOUT_FLAG: &str = "routing-timeout";
const HOLD_USAGE_FLAG: &str = "hold-usage";
const ENVIRONMENT: &str = "fixture-environment";

struct Agent {
    history: Option<PathBuf>,
    /// What the last thread/start or thread/resume was given.
    opened: Mutex<Value>,
    /// The steers waiting in the agent's queue.
    queued: Mutex<HashSet<String>>,
    /// The thread and turn each unanswered request holds.
    awaiting: Mutex<HashMap<u64, (String, String)>>,
    remote: Mutex<&'static str>,
}

pub fn run(arguments: &[String]) -> ExitCode {
    let history = arguments.iter().position(|argument| argument == "--history").map(|at| PathBuf::from(&arguments[at + 1]));
    let agent = Arc::new(Agent { history, opened: Mutex::default(), queued: Mutex::default(), awaiting: Mutex::default(), remote: Mutex::new("disabled") });
    for message in messages() {
        let (Some(method), Some(id)) = (message["method"].as_str(), message.get("id")) else {
            turns::answered(&agent, &message);
            continue;
        };
        let pending = Some(prompt(&message["params"])).filter(|_| method == "turn/start" && !id.is_null()).and_then(|text| after(&text, PENDING));
        match pending {
            Some(file) => in_background(&agent, move |agent| {
                while !Path::new(&file).exists() {
                    std::thread::sleep(PENDING_POLL);
                }
                agent.respond(&message);
            }),
            None => agent.respond(&message),
        }
    }
    ExitCode::SUCCESS
}

fn in_background(agent: &Arc<Agent>, work: impl FnOnce(&Arc<Agent>) + Send + 'static) {
    let agent = Arc::clone(agent);
    std::thread::spawn(move || work(&agent));
}

/// The word that follows `marker` in `text`.
fn after(text: &str, marker: &str) -> Option<String> {
    let (_, rest) = text.split_once(marker)?;
    rest.split_whitespace().next().filter(|_| !rest.starts_with(char::is_whitespace)).map(str::to_owned)
}

fn event(method: &str, thread: &str, mut parameters: Value) {
    parameters["threadId"] = json!(thread);
    send(&json!({"method": method, "params": parameters}));
}

impl Agent {
    fn respond(self: &Arc<Self>, message: &Value) {
        let (method, parameters) = (text(&message["method"]), &message["params"]);
        if method == "account/rateLimits/read" && take_flag(HOLD_USAGE_FLAG) {
            return;
        }
        let opens = matches!(method.as_str(), "thread/start" | "thread/resume");
        if opens && take_flag(ROUTING_TIMEOUT_FLAG) {
            send(&json!({"id": message["id"], "error": {"code": -32603, "message": "workspace routing discovery timed out"}}));
            return;
        }
        if opens {
            *self.opened.lock().unwrap() = parameters.clone();
        }
        let answer = self.answer(&method, parameters);
        let answer = match answer {
            Ok(result) => json!({"id": message["id"], "result": result}),
            Err(error) => json!({"id": message["id"], "error": error}),
        };
        send(&answer);
        // The turn speaks once its request is answered.
        if answer.get("error").is_none() {
            self.act(&method, parameters, &text(&answer["result"]["turn"]["id"]));
        }
    }

    fn answer(&self, method: &str, parameters: &Value) -> Result<Value, Value> {
        match (method, &self.history) {
            ("skills/list", _) => Ok(home::skills(parameters)),
            ("hooks/list", _) => Ok(home::hooks()),
            ("vcx/unsend", _) => Ok(json!({"cancelled": self.queued.lock().unwrap().remove(&text(&parameters["id"]))})),
            (remote, _) if remote.starts_with("remoteControl/") => Ok(self.remote_control(remote, parameters)),
            (method, Some(file)) => history::answer(file, method, parameters),
            (method, None) => Ok(opened_as_asked(method, result(method), parameters)),
        }
    }

    fn act(self: &Arc<Self>, method: &str, parameters: &Value, turn: &str) {
        let thread = parameters["threadId"].as_str().filter(|_| self.history.is_some()).unwrap_or(THREAD).to_owned();
        match method {
            "turn/start" => turns::start(self, thread, turn.to_owned(), parameters.clone()),
            "turn/steer" if prompt(parameters).contains(QUEUED) => {
                self.queued.lock().unwrap().insert(text(&parameters["clientUserMessageId"]));
                event("vcx/userQueue", THREAD, json!({"id": parameters["clientUserMessageId"], "queued": true}));
            }
            "turn/interrupt" => {
                self.awaiting.lock().unwrap().clear();
                let turn = if self.history.is_some() { parameters["turnId"].clone() } else { json!(TURN) };
                event("turn/completed", &thread, json!({"turn": {"id": turn, "status": "interrupted"}}));
            }
            "thread/compact/start" if self.history.is_none() => event("thread/compacted", THREAD, json!({})),
            "review/start" if self.history.is_none() => {
                let answer = format!("Review of {}", parameters["target"]);
                in_background(self, move |agent| turns::play(agent, THREAD, TURN, &turns::Turn::answering(answer)));
            }
            _ => {}
        }
    }

    fn remote_control(&self, method: &str, parameters: &Value) -> Value {
        let mut status = self.remote.lock().unwrap();
        match method {
            "remoteControl/enable" | "remoteControl/disable" => {
                assert_eq!(*parameters, json!({"ephemeral": true}));
                *status = if method == "remoteControl/enable" { "connecting" } else { "disabled" };
            }
            "remoteControl/status/read" if *status == "connecting" => *status = "connected",
            "remoteControl/client/list" => {
                assert_eq!(parameters["environmentId"], ENVIRONMENT);
                return json!({"data": []});
            }
            "remoteControl/pairing/start" => {
                assert_eq!((*status, parameters), ("connected", &json!({"manualCode": true})));
                return json!({"manualPairingCode": "fixture-code", "pairingCode": "private-token"});
            }
            _ => {}
        }
        let environment = if *status == "connected" { json!(ENVIRONMENT) } else { Value::Null };
        json!({"status": *status, "serverName": "fixture-mac", "environmentId": environment})
    }
}

fn result(method: &str) -> Value {
    match method {
        "initialize" => json!({"userAgent": "fixture"}),
        "account/read" => json!({"account": {"type": "chatgpt"}}),
        "thread/start" | "thread/resume" => json!({"thread": {"id": THREAD}, "model": "fixture-model", "approvalPolicy": "never", "sandbox": {"type": "dangerFullAccess"}}),
        "thread/list" | "thread/turns/list" => json!({"data": []}),
        "model/list" => json!({"data": [{"id": "fixture-model", "defaultReasoningEffort": "high", "supportedReasoningEfforts": [{"reasoningEffort": "high"}]}]}),
        "turn/start" => json!({"turn": {"id": TURN}}),
        _ => json!({}),
    }
}

/// Echoes an asking policy at a thread's start, as Codex does: the thread then runs sandboxed.
fn opened_as_asked(method: &str, mut result: Value, parameters: &Value) -> Value {
    if method == "thread/start" && parameters["approvalPolicy"] == "on-request" {
        result["approvalPolicy"] = json!("on-request");
        result["sandbox"] = json!({"type": "workspaceWrite"});
    }
    result
}

fn take_flag(name: &str) -> bool {
    std::env::var_os("VCX_RUNTIME_HOME").is_some_and(|runtime| std::fs::remove_file(Path::new(&runtime).join(name)).is_ok())
}
