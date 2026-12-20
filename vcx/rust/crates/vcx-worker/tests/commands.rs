//! The slash commands the worker answers itself: menus, model changes, reports and conversation settings. None reaches
//! the model as a prompt. Only fixtures run.

use serde_json::{Value, json};
use std::path::Path;
use vcx_conformance::Target;
use vcx_conformance::peer::{Held, prompt, user_rows};
use vcx_model::SessionState;
use vcx_testkit::RustWorker;

type Object = serde_json::Map<String, Value>;


fn fixture() -> Vec<String> {
    vcx_testkit::fake(&["codex"])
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

fn said(text: &str) -> impl Fn(&SessionState) -> bool {
    move |state| meta(state, "busy") == &json!(false) && state.items.values().any(|item| item.get("type") == Some(&json!("agentMessage")) && item.get("text") == Some(&json!(text)))
}

fn command(held: &mut Held, text: &str) -> Object {
    held.lease.perform(&held.peer.client, "command", json!({"text": text})).expect("the worker takes the command")
}

fn send(held: &mut Held, text: &str) {
    held.lease.perform(&held.peer.client, "send", prompt(text)).expect("the worker takes the message");
}

#[test]
fn opens_menus_and_changes_model_and_effort_by_command() {
    let worker = codex("command-model", json!({}));
    let mut held = held(&worker);

    let menus: Vec<Value> = ["/model", "/model codex", "/model codex fixture-model", "/perms", "/account"].into_iter().map(|text| command(&mut held, text)["commandQuery"].clone()).collect();
    command(&mut held, "/model codex fixture-model high");
    command(&mut held, "/model codex nope");
    command(&mut held, "/effort low");
    held.follow(noticed("Choose an effort supported by the active model: high"));
    send(&mut held, "fixture:hold");
    held.follow(|state| meta(state, "busy") == &json!(true));
    let during = command(&mut held, "/model codex")["commandQuery"].clone();
    command(&mut held, "/model codex fixture-model high");
    held.follow(noticed("Model change queued: codex fixture-model high applies when the current turn ends."));

    let state = held.replica.state().unwrap();
    assert_eq!(menus, ["/model ", "/model codex ", "/model codex fixture-model ", "/perms ", "/account "]);
    assert_eq!((meta(state, "model"), meta(state, "effort")), (&json!("fixture-model"), &json!("high")));
    assert!(notices(state).contains(&"Choose a model from the menu.".to_owned()), "{:?}", notices(state));
    assert_eq!(during, "/model codex ", "the current provider's menu opens during a turn");
}

#[test]
fn an_account_change_during_a_turn_waits_for_it_then_sends_its_prompt_on_that_account() {
    let accounts = json!({"accounts": [{"id": "codex-a", "name": "A", "provider": "codex"}, {"id": "codex-b", "name": "B", "provider": "codex"}]});
    let worker = codex("command-account", accounts);
    let mut held = held(&worker);
    send(&mut held, "fixture:hold");
    held.follow(|state| meta(state, "busy") == &json!(true));

    command(&mut held, "/account B\nhello from B");
    held.follow(noticed("Account change queued: B applies when the current turn ends."));
    held.lease.perform(&held.peer.client, "stop", json!({})).expect("the worker stops the turn");
    held.follow(|state| meta(state, "account")["id"] == "codex-b" && user_rows(state) == 2);

    let state = held.replica.state().unwrap();
    let last = state.rows.iter().rev().find(|row| row.kind == "user").and_then(|row| row.items.first()).map(|id| Value::Object(state.items[id].clone()).to_string());
    assert!(last.is_some_and(|item| item.contains("hello from B")), "{:?}", notices(state));
    assert!(notices(state).contains(&"Connected to Codex: account changed. Recent messages are passed to it as context.".to_owned()), "{:?}", notices(state));
}

#[test]
fn reports_the_repository_and_skills_without_reaching_the_model() {
    let worker = codex("command-reports", json!({}));
    let mut held = held(&worker);

    command(&mut held, "/skills");
    command(&mut held, "/repo");
    held.follow(noticed("not a repo"));

    let state = held.replica.state().unwrap();
    let shown = notices(state);
    let no_repository = format!("{} · not a repo", meta(state, "repository").as_str().unwrap());
    for expected in ["No entries reported for skills.", no_repository.as_str()] {
        assert!(shown.contains(&expected.to_owned()), "{expected} not in {shown:?}");
    }
    assert_eq!(user_rows(state), 0);
}

#[test]
fn keeps_the_open_conversation_when_changing_directory() {
    let worker = codex("command-conversation", json!({}));
    let mut held = held(&worker);
    let folder = worker.directory.join("elsewhere");
    std::fs::create_dir(&folder).unwrap();
    let before_prompt = "fixture:echo before changing directory";
    let before_answer = format!("{{\"cwd\":{},\"input\":{}}}", meta(held.replica.state().unwrap(), "cwd"), json!(before_prompt));
    send(&mut held, before_prompt);
    held.follow(said(&before_answer));
    let (record, thread, cwd) = {
        let state = held.replica.state().unwrap();
        (meta(state, "recordID").clone(), meta(state, "threadID").clone(), meta(state, "cwd").as_str().unwrap().to_owned())
    };

    command(&mut held, "/dir");
    command(&mut held, "/dir /nonexistent/vcx-folder");
    held.follow(noticed("Directory does not exist."));
    let before = notices(held.replica.state().unwrap());
    command(&mut held, &format!("/dir {}", folder.display()));
    held.follow(|state| meta(state, "cwd") == folder.to_str().unwrap() && meta(state, "ready") == &json!(true));

    let state = held.replica.state().unwrap();
    assert!(before.contains(&format!("{cwd}\nUse /dir <folder> to change directory.")), "{before:?}");
    assert_eq!(meta(state, "recordID"), &record);
    assert_eq!(meta(state, "threadID"), &thread);
    assert_eq!(meta(state, "conversationDirectory"), folder.to_str().unwrap());
    assert_eq!(user_rows(state), 1);
    assert!(said(&before_answer)(state));

    send(&mut held, "fixture:echo");
    let reply = format!("{{\"cwd\":{},\"input\":\"fixture:echo\"}}", json!(folder));
    held.follow(said(&reply));
}

#[test]
fn answers_a_codex_command_vcx_lacks_without_sending_it_to_the_model() {
    let worker = codex("command-native", json!({}));
    let mut held = held(&worker);

    send(&mut held, "/daybreak");
    command(&mut held, "/codex:pet");
    held.follow(noticed("/pet is listed"));

    let state = held.replica.state().unwrap();
    assert!(notices(state).contains(&"/daybreak is listed from the Codex terminal catalog but is not implemented in vcx. It was not sent to the model.".to_owned()), "{:?}", notices(state));
    assert_eq!(user_rows(state), 0);
}

#[test]
fn reconnects_for_a_mode_change_when_the_agent_is_not_ready() {
    let worker = codex("command-perms", json!({}));
    let mut held = held(&worker);
    send(&mut held, "fixture:crash");
    held.follow(noticed("Restarted it, context kept."));
    held.follow(|state| meta(state, "ready") == &json!(true));
    send(&mut held, "fixture:crash");
    held.follow(noticed("It stopped twice in 5 minutes"));

    command(&mut held, "/perms ask");
    held.follow(noticed("Reconnected to Codex: permission mode changed. Context kept."));

    held.follow(|state| meta(state, "ready") == &json!(true));
}

#[test]
fn saves_qwen_settings() {
    let worker = codex("command-settings", json!({}));
    let mut held = held(&worker);

    let menu = command(&mut held, "/qwen")["commandQuery"].clone();
    command(&mut held, "/qwen host mac");
    command(&mut held, "/qwen url http://localhost:11434/api/chat");
    command(&mut held, "/qwen proxy none");
    command(&mut held, "/qwen url ftp://pc.fixture");
    command(&mut held, "/qwen model none");
    held.follow(noticed("Model names cannot be empty."));

    let shown = notices(held.replica.state().unwrap());
    for expected in ["Qwen setting saved.", "Use /qwen host pc.", "Enter an HTTP or HTTPS Ollama URL without credentials.", "Model names cannot be empty."] {
        assert!(shown.contains(&expected.to_owned()), "{expected} not in {shown:?}");
    }
    let settings: Value = serde_json::from_str(&std::fs::read_to_string(worker.directory.join("config/settings.json")).unwrap()).unwrap();
    assert_eq!((&settings["qwenURL"], &settings["qwenProxy"]), (&json!("http://localhost:11434/api/chat"), &json!("")));
    assert_eq!(menu, "/qwen ");
}

#[test]
fn adds_and_removes_his_own_qwen_servers() {
    let worker = codex("command-qwen-servers", json!({}));
    let mut held = held(&worker);

    command(&mut held, "/qwen server add http://10.0.0.5:9000/v1/chat/completions");
    command(&mut held, "/qwen server add http://10.0.0.5:9000/v1/chat/completions");
    command(&mut held, "/qwen server add ftp://10.0.0.5");
    held.follow(noticed("That server is already listed."));
    held.follow(noticed("Use /qwen server add <url> or /qwen server remove <url>."));

    let read = |name: &str| -> Value { serde_json::from_str(&std::fs::read_to_string(worker.directory.join(name)).unwrap()).unwrap() };
    let settings = read("config/settings.json");
    assert_eq!(settings["qwenServers"], json!(["http://10.0.0.5:9000/v1/chat/completions"]));

    command(&mut held, "/qwen server remove http://10.0.0.5:9000/v1/chat/completions");
    command(&mut held, "/qwen server remove http://10.0.0.5:9000/v1/chat/completions");
    held.follow(noticed("That server is not listed."));
    assert_eq!(read("config/settings.json")["qwenServers"], json!([]));
}

#[test]
fn changes_removes_and_brings_back_qwen_agy_and_a_qwen_server_like_an_account() {
    const SERVER: &str = "http://10.0.0.5:9000";
    let worker = codex("command-connections", json!({}));
    let mut held = held(&worker);
    let read = || -> Value { serde_json::from_str(&std::fs::read_to_string(worker.directory.join("config/settings.json")).unwrap()).unwrap() };

    for text in [format!("/qwen server add {SERVER}"), format!("/account rename {SERVER} Lab"), format!("/account disable {SERVER}"), "/account disable agy".into(), "/account remove qwen".into()] {
        command(&mut held, &text);
    }
    let changed = read()["connections"].clone();
    for text in [format!("/account remove {SERVER}"), "/account add qwen".into(), "/account add agy".into()] {
        command(&mut held, &text);
    }
    held.follow(noticed("Use /account add qwen or /account add agy or /account add kimi or /account add deepseek or /account add qwenchat or /account add glm for one you removed"));

    assert_eq!(changed, json!({SERVER: {"name": "Lab", "enabled": false}, "agy": {"enabled": false}, "qwen": {"removed": true}}));
    let settings = read();
    assert_eq!((&settings["connections"], &settings["qwenServers"]), (&json!({SERVER: {}, "agy": {"enabled": false}, "qwen": {}}), &json!([])));
}

#[test]
fn saves_the_fallback_order_and_refuses_one_naming_an_unknown_account() {
    let worker = codex("command-fallback", json!({}));
    let mut held = held(&worker);

    command(&mut held, "/fallback qwen codex-default agy claude-default");
    command(&mut held, "/fallback qwen nobody");
    held.follow(noticed("Use /fallback <account id>… with each account once."));

    let settings: Value = serde_json::from_str(&std::fs::read_to_string(worker.directory.join("config/settings.json")).unwrap()).unwrap();
    assert_eq!(settings["fallbackOrder"], json!(["qwen", "codex-default", "agy", "claude-default"]));
}
