//! The notes the worker adds to a prompt: the Next it answers, and no ERRORS rules for an agent whose own hooks hand
//! them over (Qwen's, which has none, are in `providers.rs`).

mod common;

use serde_json::{Value, json};
use std::path::Path;
use vcx_conformance::Target;
use vcx_conformance::peer::Held;
use vcx_model::SessionState;
use vcx_testkit::{RUNTIME, RustWorker};

fn echoed_input(state: &SessionState) -> String {
    let answer = state.items.values().filter(|item| item["type"] == "agentMessage").last().expect("an answer");
    let echoed: Value = serde_json::from_str(answer["text"].as_str().unwrap()).unwrap();
    echoed["input"].as_str().unwrap().to_owned()
}

#[test]
fn sends_the_next_shown_with_his_answer_and_keeps_it_off_the_prompt() {
    let worker = RustWorker::start_with_history(Path::new(env!("CARGO_BIN_EXE_vcx-worker")), "next-answered");
    let mut held = Held::open(&Target { socket: worker.socket.clone(), directory: worker.directory.clone(), pid: worker.pid() });

    held.lease.perform(&held.peer.client, "send", json!({"text": "yes fixture:echo", "images": [], "next": "Store the typed\ntext?"})).unwrap();
    held.follow(vcx_conformance::peer::answered);

    let state = held.replica.state().unwrap();
    assert!(echoed_input(state).contains("VCX note, not part of the request: this answers the Next shown: \"Store the typed text?\""), "{}", echoed_input(state));
    let prompt = state.rows.iter().find(|row| row.kind == "user").and_then(|row| state.items.get(&row.items[0])).unwrap();
    assert_eq!(prompt["content"], json!([{"type": "text", "text": "yes fixture:echo"}]));
}

#[test]
fn sends_no_next_note_when_no_next_was_shown() {
    let worker = RustWorker::start_with_history(Path::new(env!("CARGO_BIN_EXE_vcx-worker")), "next-absent");
    let mut held = Held::open(&Target { socket: worker.socket.clone(), directory: worker.directory.clone(), pid: worker.pid() });

    held.turn("yes fixture:echo");

    assert!(!echoed_input(held.replica.state().unwrap()).contains("VCX note"));
}

#[test]
fn adds_no_rules_for_an_agent_whose_own_hooks_run_gateguard() {
    let worker = RustWorker::start_with_history(Path::new(env!("CARGO_BIN_EXE_vcx-worker")), "hooked-agent");
    common::gateguard(&worker.directory.join(RUNTIME), "Build one project at a time.");
    let mut held = Held::open(&Target { socket: worker.socket.clone(), directory: worker.directory.clone(), pid: worker.pid() });

    held.turn("build one project at a time fixture:echo");

    assert!(!echoed_input(held.replica.state().unwrap()).contains("VCX note"));
}
