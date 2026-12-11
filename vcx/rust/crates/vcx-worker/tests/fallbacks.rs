//! What the worker does when a turn cannot go on, as the Swift `Session` does: a usage limit moves the conversation
//! to the next account, a rate limit is retried, `/provider` hands the conversation to another provider, his mode
//! sets the approval policy, and a crashed agent's last error is read from its log. Only fixtures run.

mod common;

use common::{Ollama, answers};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use vcx_conformance::Target;
use vcx_conformance::peer::{Held, answered, prompt, user_rows};
use vcx_model::SessionState;
use vcx_testkit::RustWorker;

const QWEN_PROMPT: &str = "Run the shell command `echo vcx` once, then reply with the single word: done.";
const HANDOFF: &str = "Context from this conversation";
/// A Claude that, the first time, exits as Claude does on a conversation it cannot find, then replays a recorded turn.
const FAILS_TO_RESUME_ONCE: &str = "import os, sys\nflag = sys.argv[1]\nif not os.path.exists(flag):\n    open(flag, 'w').close()\n    sys.stderr.write('No conversation found with session ID: fixture\\n')\n    sys.exit(1)\nos.execv('/usr/bin/python3', ['/usr/bin/python3', '-I'] + sys.argv[2:])\n";

fn fixture() -> Vec<String> {
    let agent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/fake_agent.py").canonicalize().unwrap();
    vec!["/usr/bin/python3".into(), agent.to_string_lossy().into_owned()]
}

fn codex(name: &str, settings: Value) -> RustWorker {
    RustWorker::start_provider(Path::new(env!("CARGO_BIN_EXE_vcx-worker")), name, "codex", &fixture(), &settings)
}

fn held(worker: &RustWorker) -> Held {
    let mut held = Held::open(&Target { socket: worker.socket.clone(), directory: worker.directory.clone(), pid: worker.pid() });
    held.follow(|state| meta(state, "ready") == &json!(true));
    held
}

fn meta<'a>(state: &'a SessionState, key: &str) -> &'a Value {
    state.meta.get(key).unwrap_or(&Value::Null)
}

fn notices(state: &SessionState) -> Vec<String> {
    state.rows.iter().filter(|row| row.kind == "notice").flat_map(|row| &row.items).filter_map(|id| state.items[id]["text"].as_str().map(str::to_owned)).collect()
}

fn noticed(text: &str) -> impl Fn(&SessionState) -> bool {
    move |state| notices(state).iter().any(|notice| notice.contains(text))
}

fn send(held: &mut Held, text: &str) {
    held.lease.perform(&held.peer.client, "send", prompt(text)).expect("the worker takes the message");
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64()
}

#[test]
fn moves_a_usage_limited_turn_to_the_next_account_with_the_conversation() {
    let accounts = json!({"accounts": [{"id": "codex-a", "name": "A", "provider": "codex"}, {"id": "codex-b", "name": "B", "provider": "codex"}]});
    let worker = codex("usage-limit", accounts);
    let mut held = held(&worker);

    send(&mut held, "fixture:limit");
    held.follow(|state| meta(state, "account")["id"] == "codex-b" && answered(state));

    let state = held.replica.state().unwrap();
    let settings: Value = serde_json::from_str(&std::fs::read_to_string(worker.directory.join("config/settings.json")).unwrap()).unwrap();
    assert!(settings["limits"]["codex-a"].as_f64().is_some_and(|reset| reset > now()), "{settings}");
    assert_eq!(user_rows(state), 1, "the prompt is sent again, not shown twice");
}

#[test]
fn sends_the_next_he_answered_again_to_the_fallback_account() {
    let accounts = json!({"accounts": [{"id": "codex-a", "name": "A", "provider": "codex"}, {"id": "codex-b", "name": "B", "provider": "codex"}]});
    let worker = codex("usage-limit-next", accounts);
    let mut held = held(&worker);

    let answer = json!({"text": "yes fixture:limit fixture:echo", "images": [], "next": "Ship it?"});
    held.lease.perform(&held.peer.client, "send", answer).expect("the worker takes the message");
    held.follow(|state| meta(state, "account")["id"] == "codex-b" && answered(state));

    let state = held.replica.state().unwrap();
    let answers: Vec<&str> = state.items.values().filter(|item| item["type"] == "agentMessage").filter_map(|item| item["text"].as_str()).collect();
    assert!(answers.iter().any(|text| text.contains("this answers the Next shown: \\\"Ship it?\\\"")), "{answers:?}");
}

#[test]
fn retries_a_rate_limited_turn_on_the_same_account() {
    let worker = codex("rate-limit", json!({}));
    let mut held = held(&worker);

    send(&mut held, "fixture:ratelimit");
    held.follow(answered);

    let state = held.replica.state().unwrap();
    assert!(notices(state).contains(&"Codex is rate limited. Retry 1 of 3 in 10 s.".to_owned()), "{:?}", notices(state));
    assert_eq!(meta(state, "account")["id"], "codex-default");
}

#[test]
fn hands_the_conversation_to_the_provider_named_mid_conversation() {
    let ollama = Ollama::serve(answers("qwen-turn.jsonl"));
    let worker = codex("provider-switch", json!({"qwenURL": "http://pc.fixture:11434/api/chat", "qwenProxy": format!("socks5h://{}", ollama.address)}));
    let mut held = held(&worker);
    held.turn("list the files");

    held.lease.perform(&held.peer.client, "command", json!({"text": "/provider qwen"})).expect("the worker switches provider");
    held.follow(|state| meta(state, "providerLabel") == "Qwen" && meta(state, "ready") == &json!(true));
    send(&mut held, QWEN_PROMPT);
    held.follow(|state| user_rows(state) == 2 && answered(state) && state.rows.last().is_some_and(|row| row.kind == "assistant"));

    let state = held.replica.state().unwrap();
    assert_eq!(user_rows(state), 2, "the Codex turn stays in the transcript");
    assert!(notices(state).iter().any(|notice| notice == "Connected to Qwen: provider changed. Recent messages are passed to it as context."), "{:?}", notices(state));
    let first = ollama.bodies().into_iter().next().unwrap_or_default();
    assert!(first.contains(HANDOFF) && first.contains("User: list the files"), "{first}");
}

#[test]
fn reconnects_a_qwen_window_only_for_a_qwen_setting_that_changed() {
    let ollama = Ollama::serve(Vec::new());
    let url = "http://pc.fixture:11434/api/chat";
    let worker = codex("qwen-settings", json!({"qwenURL": url, "qwenProxy": format!("socks5h://{}", ollama.address)}));
    let mut held = held(&worker);
    held.lease.perform(&held.peer.client, "command", json!({"text": "/provider qwen"})).expect("the worker switches provider");
    held.follow(|state| meta(state, "providerLabel") == "Qwen" && meta(state, "ready") == &json!(true));

    for change in [format!("/qwen url {url}"), "/qwen model other-model".to_owned()] {
        held.lease.perform(&held.peer.client, "command", json!({"text": change})).expect("the worker saves the setting");
    }
    held.follow(|state| notices(state).iter().filter(|notice| *notice == "Qwen setting saved.").count() == 2);

    let shown = notices(held.replica.state().unwrap());
    assert_eq!(shown.iter().filter(|notice| notice.contains("Qwen settings changed")).count(), 1, "{shown:?}");
}

#[test]
fn asks_for_approval_when_his_mode_is_ask_and_after_perms_ask() {
    let asking = codex("mode-ask", json!({"mode": "ask"}));
    let bypassing = codex("mode-perms", json!({}));
    let asked = held(&asking);
    let mut changed = held(&bypassing);
    let before = meta(changed.replica.state().unwrap(), "activeMode").clone();

    changed.lease.perform(&changed.peer.client, "command", json!({"text": "/perms ask"})).expect("the worker changes the mode");
    changed.follow(noticed("Permission mode changed to Ask for approval."));

    assert_eq!(meta(asked.replica.state().unwrap(), "activeMode"), "ask", "the fixture echoes the on-request policy it was opened with");
    assert_eq!((before, meta(changed.replica.state().unwrap(), "activeMode")), (json!("bypass"), &json!("ask")));
}

#[test]
fn restarts_a_crashed_agent_once_and_names_its_last_error_from_its_log() {
    let worker = codex("crash", json!({}));
    let mut held = held(&worker);

    send(&mut held, "fixture:crash");
    held.follow(noticed("Codex stopped (exited with status 3). Restarted it, context kept. Last error: fatal: fixture crashed"));
    held.follow(|state| meta(state, "ready") == &json!(true));
    held.turn("still there?");
    send(&mut held, "fixture:crash");
    held.follow(noticed("It stopped twice in 5 minutes, so VCX did not restart it."));

    let state = held.replica.state().unwrap();
    let log = PathBuf::from(meta(state, "stateDirectory").as_str().unwrap()).join("logs").join(format!("{}.log", meta(state, "recordID").as_str().unwrap()));
    assert!(std::fs::read_to_string(&log).unwrap().contains("fatal: fixture crashed"), "{}", log.display());
    let notice = state.rows.iter().rev().find(|row| row.kind == "notice").unwrap();
    assert_eq!(state.items[&notice.items[0]]["link"], json!(log.to_string_lossy()));
    assert_eq!(meta(state, "ready"), &json!(false));
}

#[test]
fn starts_a_new_claude_conversation_when_the_saved_one_cannot_be_resumed() {
    let flag = std::env::temp_dir().join(format!("vcx-resume-failed-{}", std::process::id()));
    let _ = std::fs::remove_file(&flag);
    let streams = common::streams();
    let command: Vec<String> = ["/usr/bin/python3", "-I", "-c", FAILS_TO_RESUME_ONCE].into_iter().map(str::to_owned)
        .chain([flag.clone(), streams.join("replay.py"), streams.join("claude-turn.jsonl")].map(|path| path.to_string_lossy().into_owned())).collect();
    let worker = RustWorker::start_provider(Path::new(env!("CARGO_BIN_EXE_vcx-worker")), "resume-failed", "claude", &command, &json!({}));
    let mut held = Held::open(&Target { socket: worker.socket.clone(), directory: worker.directory.clone(), pid: worker.pid() });

    held.follow(noticed("Claude could not resume this conversation, so a new one started."));
    held.follow(|state| meta(state, "ready") == &json!(true));

    assert!(flag.exists(), "the first Claude ran and failed");
    let _ = std::fs::remove_file(&flag);
}

#[test]
fn renames_the_account_in_use_without_reconnecting() {
    let accounts = json!({"accounts": [{"id": "codex-a", "name": "A", "provider": "codex"}, {"id": "codex-b", "name": "B", "provider": "codex"}]});
    let worker = codex("rename", accounts);
    let mut held = held(&worker);
    let in_use = meta(held.replica.state().unwrap(), "account")["id"].as_str().unwrap().to_owned();

    held.lease.perform(&held.peer.client, "command", json!({"text": format!("/account rename {in_use} Work")})).expect("the worker renames the account");
    held.follow(|state| meta(state, "account")["name"] == "Work");

    let state = held.replica.state().unwrap();
    assert_eq!(meta(state, "account")["id"], in_use.as_str());
    assert!(!notices(state).iter().any(|notice| notice.contains("onnected to")), "{:?}", notices(state));
}

#[test]
fn reconnects_for_an_account_state_only_when_the_window_runs_that_account() {
    let accounts = json!({"accounts": [{"id": "codex-a", "name": "A", "provider": "codex"}, {"id": "codex-b", "name": "B", "provider": "codex"}]});
    let worker = codex("state", accounts);
    let mut held = held(&worker);

    for change in ["/account disable codex-b", "/account enable codex-b", "/account disable codex-a"] {
        held.lease.perform(&held.peer.client, "command", json!({"text": change})).expect("the worker changes the account");
    }
    held.follow(|state| meta(state, "account")["id"] == "codex-b" && meta(state, "ready") == &json!(true));

    assert_eq!(notices(held.replica.state().unwrap()), ["Connected to Codex: account settings changed."]);
}

#[test]
fn uses_the_account_named_by_account_and_reconnects_on_request() {
    let accounts = json!({"accounts": [{"id": "codex-a", "name": "A", "provider": "codex"}, {"id": "codex-b", "name": "B", "provider": "codex"}]});
    let worker = codex("account", accounts);
    let mut held = held(&worker);

    held.lease.perform(&held.peer.client, "command", json!({"text": "/account B"})).expect("the worker uses account B");
    held.follow(|state| meta(state, "account")["id"] == "codex-b" && meta(state, "ready") == &json!(true));
    held.lease.perform(&held.peer.client, "command", json!({"text": "/reconnect"})).expect("the worker reconnects");
    held.follow(noticed("Reconnected to Codex: reconnect requested. Context kept."));

    let state = held.replica.state().unwrap();
    assert!(notices(state).contains(&"Connected to Codex: account changed.".to_owned()), "{:?}", notices(state));
    assert_eq!(meta(state, "account")["id"], "codex-b");
}

#[test]
fn opens_a_window_moved_to_a_login_on_the_model_set_for_that_login() {
    let accounts = json!({"accounts": [{"id": "codex-a", "name": "A", "provider": "codex"}, {"id": "codex-b", "name": "B", "provider": "codex", "model": "other-model"}]});
    let worker = codex("account-model", accounts);
    let mut held = held(&worker);

    held.lease.perform(&held.peer.client, "command", json!({"text": "/account B"})).expect("the worker uses account B");
    held.follow(noticed("B stays on its current model; its default other-model did not open"));
    held.lease.perform(&held.peer.client, "command", json!({"text": "/account model codex-a fixture-model"})).expect("the worker sets A's model");

    let settings: Value = serde_json::from_str(&std::fs::read_to_string(worker.directory.join("config/settings.json")).unwrap()).unwrap();
    assert_eq!(settings["accounts"][0]["model"], "fixture-model", "{settings}");
}
