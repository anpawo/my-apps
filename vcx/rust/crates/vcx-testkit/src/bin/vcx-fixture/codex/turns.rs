//! What a turn does, as its prompt asks: see the markers in the parent module.

use super::history::{self, unique};
use super::{Agent, after, event, in_background};
use crate::wire::{prompt, send};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

const ANSWER: &str = "## Fixture answer\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nDone with **bold** text.";
const APPROVE: &str = "fixture:approve";
const QUESTION: &str = "fixture:question";
const TWO_QUESTIONS: &str = "fixture:twoquestions";
const API_RETRY: &str = "fixture:apiretry";
const QUIET: &str = "fixture:quiet";
const HOLDING: [&str; 6] = ["fixture:hold", APPROVE, API_RETRY, QUESTION, TWO_QUESTIONS, QUIET];
const CRASH: &str = "fixture:crash";
const DROPPED: &str = "fixture:dropped";
const LIMIT: &str = "fixture:limit";
const RATE_LIMIT: &str = "fixture:ratelimit";
const END: &str = "fixture:end";
const HEAVY: &str = "fixture:heavy:";
const EDIT: &str = "fixture:edit:";
const CD: &str = "fixture:cd:";
const ECHO: &str = "fixture:echo";
const OPENED: &str = "fixture:opened";
const LAST_OPEN: &str = "fixture:lastopen";
/// How a prompt handed to a fallback account starts.
const HANDOFF: &str = "Context from this conversation";
const APPROVAL: u64 = 7301;
const HELD_TOOL: &str = "fixture-held-tool";
const SESSION_FILES: [&str; 3] = ["FLEET_CONTEXT_FILE", "VCX_PROGRESS_FILE", "VCX_TASK_FILE"];
const MEBIBYTE: usize = 1024 * 1024;
const CRASH_STATUS: i32 = 3;
/// Between the last words on stderr and the exit, so the worker reads them first.
const LAST_WORDS: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct Turn {
    prompt: Option<Value>,
    text: String,
    edit: Option<String>,
    cd: Option<String>,
    ends_session: bool,
}

impl Turn {
    pub fn answering(text: String) -> Self {
        Self { text, ..Self::default() }
    }
}

enum Failure {
    Crash,
    Error(Value),
}

pub fn start(agent: &Arc<Agent>, thread: String, turn: String, parameters: Value) {
    let words = prompt(&parameters);
    if let Some(failure) = failure(&parameters) {
        fail(&thread, &turn, failure);
    } else if HOLDING.iter().any(|marker| words.contains(marker)) {
        in_background(agent, move |agent| hold(agent, &thread, &turn, &words));
    } else {
        let mut played = Turn::answering(answer(agent, &parameters, &words));
        if agent.history.is_some() {
            played.prompt = Some(json!({"id": format!("fixture-user-{turn}"), "type": "userMessage", "clientId": parameters["clientUserMessageId"], "content": parameters["input"]}));
        } else {
            (played.edit, played.cd, played.ends_session) = (after(&words, EDIT), after(&words, CD), words.contains(END));
        }
        in_background(agent, move |agent| play(agent, &thread, &turn, &played));
    }
}

/// The error the prompt names.
fn failure(parameters: &Value) -> Option<Failure> {
    let words = prompt(parameters);
    let handed_off = parameters["input"][0]["text"].as_str().is_some_and(|text| text.starts_with(HANDOFF));
    let error = |value: Value| Some(Failure::Error(value));
    if words.contains(CRASH) {
        Some(Failure::Crash)
    } else if words.contains(DROPPED) {
        error(json!({"message": "stream disconnected before completion: error sending request"}))
    } else if words.contains(LIMIT) && !handed_off {
        error(json!({"message": "You've hit your usage limit.", "codexErrorInfo": "usageLimitExceeded"}))
    } else if words.contains(RATE_LIMIT) {
        error(json!({"message": "exceeded retry limit, last status: 429 Too Many Requests"}))
    } else {
        None
    }
}

fn fail(thread: &str, turn: &str, failure: Failure) {
    let Failure::Error(error) = failure else {
        eprintln!("fatal: fixture crashed");
        std::thread::sleep(LAST_WORDS);
        std::process::exit(CRASH_STATUS);
    };
    event("turn/started", thread, json!({"turn": {"id": turn}}));
    event("turn/completed", thread, json!({"turn": {"id": turn, "status": "failed", "error": error}}));
}

fn answer(agent: &Agent, parameters: &Value, words: &str) -> String {
    let opened = agent.opened.lock().unwrap();
    if words.contains(LAST_OPEN) {
        return opened.to_string();
    }
    if words.contains(OPENED) {
        let tools: Vec<&Value> = opened["dynamicTools"].as_array().into_iter().flatten().map(|tool| &tool["name"]).collect();
        let environment: Value = SESSION_FILES.iter().map(|name| ((*name).to_owned(), json!(std::env::var(name).ok()))).collect::<serde_json::Map<_, _>>().into();
        return json!({"developerInstructions": opened["developerInstructions"], "dynamicTools": tools, "environment": environment}).to_string();
    }
    if words.contains(ECHO) {
        return json!({"cwd": parameters["cwd"], "input": words}).to_string();
    }
    let digits = |word: String| word.split(|c: char| !c.is_ascii_digit()).next().and_then(|digits| digits.parse::<usize>().ok());
    after(words, HEAVY).and_then(digits).map_or_else(|| ANSWER.to_owned(), |size| "x".repeat(size * MEBIBYTE))
}

/// A turn with a tool call and an answer, streamed unless it is another than the usual one.
pub fn play(agent: &Agent, thread: &str, turn: &str, played: &Turn) {
    let completed = |item: &Value| event("item/completed", thread, json!({"item": item}));
    let tell = |item: &Value| {
        event("item/started", thread, json!({"item": item}));
        completed(item);
    };
    event("turn/started", thread, json!({"turn": {"id": turn}}));
    played.prompt.iter().for_each(tell);
    if let Some(path) = &played.edit {
        fs::create_dir_all(Path::new(path).parent().unwrap()).unwrap();
        fs::write(path, "fixture\n").unwrap();
        completed(&json!({"id": "fixture-edit", "type": "fileChange", "status": "completed", "changes": [{"path": path, "kind": "add"}]}));
    }
    if let Some(folder) = &played.cd {
        completed(&json!({"id": "fixture-cd", "type": "commandExecution", "status": "completed", "exitCode": 0, "command": format!("cd '{folder}'")}));
    }
    let named = |id: &str| if agent.history.is_some() { format!("{id}-{turn}") } else { id.to_owned() };
    let mut tool = json!({"id": named("fixture-tool"), "type": "commandExecution", "command": "echo fixture", "status": "inProgress"});
    event("item/started", thread, json!({"item": tool}));
    (tool["status"], tool["exitCode"], tool["aggregatedOutput"]) = (json!("completed"), json!(0), json!("fixture\n"));
    completed(&tool);
    // An answer of its own arrives whole, under its own id: a heavy one as deltas would cost a frame per word, and a
    // conversation grows with them.
    let usual = played.text == ANSWER;
    let id = if usual { named("fixture-answer") } else { unique(&named("fixture-answer")) };
    for word in ANSWER.split(' ').filter(|_| usual) {
        event("item/agentMessage/delta", thread, json!({"itemId": id, "delta": format!("{word} ")}));
    }
    let answer = json!({"id": id, "type": "agentMessage", "text": played.text});
    completed(&answer);
    if let Some(file) = &agent.history {
        let items: Vec<&Value> = played.prompt.iter().chain([&tool, &answer]).collect();
        history::keep(file, thread, json!({"id": turn, "status": "completed", "items": items}));
    }
    event("turn/completed", thread, json!({"turn": {"id": turn, "status": "completed"}}));
    if played.ends_session {
        event("vcx/disconnected", thread, json!({"ended": true, "message": "Claude session ended."}));
    }
}

/// A turn left open, on an approval or a question when the prompt asks for one.
fn hold(agent: &Agent, thread: &str, turn: &str, words: &str) {
    event("turn/started", thread, json!({"turn": {"id": turn}}));
    if words.contains(QUIET) {
        return;
    }
    event("item/started", thread, json!({"item": {"id": HELD_TOOL, "type": "commandExecution", "command": HELD_TOOL, "status": "inProgress"}}));
    if words.contains(API_RETRY) {
        // Claude's announced API retry, which the adapters pass on as `vcx/apiRetry`.
        event("vcx/apiRetry", thread, json!({"delay": 0}));
    }
    let ask = |method: &str, mut parameters: Value| {
        agent.awaiting.lock().unwrap().insert(APPROVAL, (thread.to_owned(), turn.to_owned()));
        (parameters["threadId"], parameters["turnId"], parameters["itemId"]) = (json!(thread), json!(turn), json!(HELD_TOOL));
        send(&json!({"id": APPROVAL, "method": method, "params": parameters}));
    };
    if words.contains(APPROVE) {
        ask("item/commandExecution/requestApproval", json!({"command": HELD_TOOL}));
    }
    let asked: &[&str] = if words.contains(TWO_QUESTIONS) { &["first", "second"] } else if words.contains(QUESTION) { &["pick"] } else { &[] };
    if !asked.is_empty() {
        let questions: Vec<Value> = asked.iter().map(|id| json!({"id": id, "header": id, "question": format!("Which {id}?"), "options": null})).collect();
        ask("item/tool/requestUserInput", json!({"questions": questions}));
    }
}

/// Ends the turn a request held, once it is answered.
pub fn answered(agent: &Agent, message: &Value) {
    let held = message["id"].as_u64().filter(|_| message["method"].is_null()).and_then(|id| agent.awaiting.lock().unwrap().remove(&id));
    let Some((thread, turn)) = held else { return };
    let result = &message["result"];
    let answers = result.get("answers");
    let accepted = result["decision"] == "accept" || answers.is_some();
    let (status, code) = if accepted { ("completed", json!(0)) } else { ("declined", Value::Null) };
    event("item/completed", &thread, json!({"item": {"id": HELD_TOOL, "type": "commandExecution", "command": HELD_TOOL, "status": status, "exitCode": code}}));
    let told = answers.map_or_else(|| if accepted { "approved" } else { "declined" }.to_owned(), |answers| format!("answers {answers}"));
    event("item/completed", &thread, json!({"item": {"id": "fixture-held-answer", "type": "agentMessage", "text": told}}));
    event("turn/completed", &thread, json!({"turn": {"id": turn, "status": "completed"}}));
}
