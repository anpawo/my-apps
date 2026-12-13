//! A stand-in for `codex app-server` whose one turn streams for a few seconds, for the live-update tests.
//!
//! The answer is its own pid, then the numbers 1 to `COUNT`, one delta each, and no final text: what the session shows
//! at the end is exactly what crossed the pipe, so a delta lost or doubled by a worker swap shows. Every line is
//! written in two halves. A prompt holding `hold` keeps the line of `HELD` unfinished until the file `RESUMED` appears
//! in the agent's folder: the test asks for the swap meanwhile, so the worker leaves its image with half a line read.

use crate::wire::{messages, prompt};
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::thread::sleep;
use std::time::{Duration, Instant};

const THREAD: &str = "swap-thread";
const TURN: &str = "swap-turn";
const ANSWER: &str = "swap-answer";
const COUNT: u32 = 150;
const HALF_LINE_PAUSE: Duration = Duration::from_millis(10);
const HELD: u32 = 20;
const RESUMED: &str = "swap-resumed";
const HOLD_POLL: Duration = Duration::from_millis(5);
const HOLD_LIMIT: Duration = Duration::from_secs(20);

pub fn run(_: &[String]) -> ExitCode {
    for message in messages() {
        let (Some(method), Some(id)) = (message["method"].as_str(), message.get("id")) else { continue };
        send(&json!({"id": id, "result": result(method)}), Duration::ZERO, false);
        if method == "turn/start" {
            let holding = prompt(&message["params"]).contains("hold");
            std::thread::spawn(move || stream(holding));
        }
    }
    ExitCode::SUCCESS
}

fn result(method: &str) -> Value {
    match method {
        "thread/start" => json!({"thread": {"id": THREAD}, "model": "fixture-model"}),
        "model/list" => json!({"data": [{"id": "fixture-model", "defaultReasoningEffort": "high", "supportedReasoningEfforts": [{"reasoningEffort": "high"}]}]}),
        "turn/start" => json!({"turn": {"id": TURN}}),
        _ => json!({}),
    }
}

fn stream(holding: bool) {
    let delta = |text: String| event("item/agentMessage/delta", json!({"itemId": ANSWER, "delta": text}));
    send(&event("turn/started", json!({"turn": {"id": TURN}})), Duration::ZERO, false);
    send(&delta(format!("{}:", std::process::id())), Duration::ZERO, false);
    for number in 1..=COUNT {
        send(&delta(format!("{number} ")), HALF_LINE_PAUSE, holding && number == HELD);
        sleep(HALF_LINE_PAUSE);
    }
    send(&event("turn/completed", json!({"turn": {"id": TURN, "status": "completed"}})), Duration::ZERO, false);
}

fn event(method: &str, mut parameters: Value) -> Value {
    parameters["threadId"] = json!(THREAD);
    json!({"method": method, "params": parameters})
}

fn send(value: &Value, pause: Duration, hold: bool) {
    let line = format!("{value}\n");
    let (first, second) = line.split_at(line.floor_char_boundary(line.len() / 2));
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(first.as_bytes()).and_then(|()| out.flush());
    sleep(pause);
    let deadline = Instant::now() + HOLD_LIMIT;
    while hold && !Path::new(RESUMED).exists() && Instant::now() < deadline {
        sleep(HOLD_POLL);
    }
    let _ = out.write_all(second.as_bytes()).and_then(|()| out.flush());
}
