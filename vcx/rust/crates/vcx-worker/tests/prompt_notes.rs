//! The worker adds no ERRORS rules to the prompt of an agent whose own hooks hand them over (Qwen's, which has none, are
//! in `providers.rs`).

mod common;

use serde_json::Value;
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
fn adds_no_rules_for_an_agent_whose_own_hooks_run_gateguard() {
    let worker = RustWorker::start_with_history(Path::new(env!("CARGO_BIN_EXE_vcx-worker")), "hooked-agent");
    common::gateguard(&worker.directory.join(RUNTIME), "Build one project at a time.");
    let mut held = Held::open(&Target { socket: worker.socket.clone(), directory: worker.directory.clone(), pid: worker.pid() });

    held.turn("build one project at a time fixture:echo");

    assert!(!echoed_input(held.replica.state().unwrap()).contains("VCX note"));
}
