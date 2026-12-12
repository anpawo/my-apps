//! Each adapter driving a real child process (the replay agent playing a recording) through `Connection`, the way the
//! worker drives an agent: requests in, typed events out, a permission answered, until the turn ends.

mod common;

use common::*;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;
use vcx_agents::agy::{AgyConnection, AgyOptions};
use vcx_agents::claude::{ClaudeConnection, ClaudeOptions};
use vcx_agents::{Agent, Connection, Inbound, Incoming, Kind};

const TIMEOUT: Duration = Duration::from_secs(20);
const PROMPT: &str = "Run the shell command `echo vcx` once, then reply with the single word: done.";

fn run<F: std::future::Future>(test: F) -> F::Output {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    tokio::task::LocalSet::new().block_on(&runtime, test)
}

/// Reads until the turn ends, accepting every permission asked on the way.
async fn turn(connection: &Connection, incoming: &mut UnboundedReceiver<Incoming>) -> (Vec<Inbound>, usize) {
    let (mut seen, mut asked) = (Vec::new(), 0);
    loop {
        let next = tokio::time::timeout(TIMEOUT, incoming.recv()).await.expect("the turn ends in time").expect("the agent stays connected");
        let Incoming::Message(message) = next else { panic!("the agent exited mid-turn: {next:?}") };
        if let Inbound::Request { id, .. } = &message {
            asked += 1;
            connection.respond(id, json!({"decision": "accept"})).unwrap();
        }
        let ended = matches!(&message, Inbound::Event(event) if matches!(event.kind, Kind::TurnCompleted { .. }));
        seen.push(message);
        if ended {
            return (seen, asked);
        }
    }
}

fn input() -> Value {
    json!([{"type": "text", "text": PROMPT}])
}

#[test]
fn runs_the_recorded_codex_turn_through_the_codex_adapter() {
    run(async {
        let (agent, mut incoming) = Agent::spawn(&replay("codex-turn.jsonl"), std::path::Path::new("/tmp"), std::process::Stdio::null()).unwrap();
        let connection = Connection::Codex(agent);

        connection.request("initialize", json!({"clientInfo": {"name": "vcx"}, "capabilities": {}}), TIMEOUT).await.unwrap();
        connection.notify("initialized", None).unwrap();
        connection.request("account/read", json!({"refreshToken": false}), TIMEOUT).await.unwrap();
        let models = connection.request("model/list", json!({"limit": 3}), TIMEOUT).await.unwrap();
        let thread = connection.request("thread/start", json!({"cwd": PROJECT, "approvalPolicy": "on-request"}), TIMEOUT).await.unwrap();
        let id = thread["thread"]["id"].as_str().unwrap().to_owned();
        connection.request("turn/start", json!({"threadId": id, "input": input()}), TIMEOUT).await.unwrap();
        let (seen, _) = turn(&connection, &mut incoming).await;
        connection.close();

        assert!(!models["data"].as_array().unwrap().is_empty());
        ends_like_every_provider(&steps(&seen));
    });
}

#[test]
fn runs_the_recorded_claude_turn_through_the_claude_adapter() {
    run(async {
        let user = recording("claude-turn.jsonl").into_iter().find(|(dir, message)| dir == "send" && message["type"] == "user").unwrap().1;
        let options = ClaudeOptions { command: Some(replay("claude-turn.jsonl")), cwd: "/tmp".into(), mode: "ask".into(), environment: None, log: None, settings: None, paths: claude_paths(), profile: None };
        let (claude, mut incoming) = ClaudeConnection::start(options).await.unwrap();
        let connection = Connection::Claude(claude);

        let thread = connection.request("thread/start", json!({"approvalPolicy": "on-request"}), TIMEOUT).await.unwrap();
        let models = connection.request("model/list", json!({}), TIMEOUT).await.unwrap();
        let started = connection.request("turn/start", json!({"input": input(), "clientUserMessageId": user["uuid"]}), TIMEOUT).await.unwrap();
        let (seen, _) = turn(&connection, &mut incoming).await;
        connection.close();

        assert!(thread["thread"]["id"].as_str().unwrap().starts_with("claude:"));
        assert!(models["data"].as_array().unwrap().iter().any(|model| model["id"] == "claude-opus-5"), "{models}");
        assert!(started["turn"]["id"].is_string());
        ends_like_every_provider(&steps(&seen));
    });
}

/// A Claude that asks its prompt hook, if it took one, then answers with the prompt and the hook's answer as it got them.
const HOOKED_CLAUDE: &str = r#"
import json, sys
say = lambda message: print(json.dumps(message), flush=True)
accepts, hooks = sys.argv[1] == "accepts", None
for line in sys.stdin:
    sent = json.loads(line)
    if sent["type"] == "control_request":
        hooks = sent["request"].get("hooks") if accepts else None
        outcome = {"subtype": "success", "response": {"models": []}} if accepts else {"subtype": "error", "error": "no hooks"}
        say({"type": "control_response", "response": {"request_id": sent["request_id"], **outcome}})
    elif sent["type"] == "user":
        heard, texts = None, [piece["text"] for piece in sent["message"]["content"]]
        if hooks:
            say({"type": "control_request", "request_id": "hook-1", "request": {"subtype": "hook_callback", "callback_id": hooks["UserPromptSubmit"][0]["hookCallbackIds"][0], "input": {"prompt": "\n".join(texts)}}})
            heard = json.loads(sys.stdin.readline())["response"]["response"]["hookSpecificOutput"]["additionalContext"]
        text = " | ".join(["prompt", *texts, "hook", str(heard)])
        say({"type": "assistant", "message": {"id": "answer", "role": "assistant", "content": [{"type": "text", "text": text}]}})
        say({"type": "result", "subtype": "success", "result": text, "user_message_uuid": sent["uuid"], "queued_turn_count": 0})
"#;
const NOTE: &str = "VCX note, not part of the request: This chat's project folder is /tmp/atlas: cd there before working on it.";

/// What a Claude that `accepts` or refuses the hook got from a prompt with a note.
fn claude_heard(hook: &str) -> String {
    let command = ["/usr/bin/python3", "-I", "-c", HOOKED_CLAUDE, hook].map(str::to_owned).to_vec();
    run(async {
        let options = ClaudeOptions { command: Some(command), cwd: "/tmp".into(), mode: "ask".into(), environment: None, log: None, settings: None, paths: claude_paths(), profile: None };
        let (claude, mut incoming) = ClaudeConnection::start(options).await.unwrap();
        let connection = Connection::Claude(claude);
        connection.request("thread/start", json!({"approvalPolicy": "on-request"}), TIMEOUT).await.unwrap();
        let input = json!([{"type": "text", "text": "yes"}, {"type": "text", "text": NOTE}]);
        connection.request("turn/start", json!({"input": input}), TIMEOUT).await.unwrap();
        let (seen, _) = turn(&connection, &mut incoming).await;
        connection.close();
        format!("{seen:?}")
    })
}

#[test]
fn hands_claude_a_note_through_its_prompt_hook_and_leaves_the_prompt_as_typed() {
    let heard = claude_heard("accepts");

    assert!(heard.contains(&format!("prompt | yes | hook | {NOTE}")), "{heard}");
}

#[test]
fn keeps_the_note_in_the_prompt_of_a_claude_that_refuses_the_hook() {
    let heard = claude_heard("refuses");

    assert!(heard.contains(&format!("prompt | yes | {NOTE} | hook | None")), "{heard}");
}

#[test]
fn runs_an_agy_turn_through_the_agy_adapter_and_answers_its_permission() {
    run(async {
        let options = AgyOptions { command: Some(replay("agy-turn.jsonl")), cwd: "/tmp".into(), environment: None, log: None };
        let (agy, mut incoming) = AgyConnection::start(options).await.unwrap();
        let connection = Connection::Agy(agy);

        let thread = connection.request("thread/start", json!({"approvalPolicy": "on-request", "cwd": PROJECT}), TIMEOUT).await.unwrap();
        let models = connection.request("model/list", json!({}), TIMEOUT).await.unwrap();
        connection.request("turn/start", json!({"input": input()}), TIMEOUT).await.unwrap();
        let (seen, asked) = turn(&connection, &mut incoming).await;
        connection.close();

        assert_eq!(thread["thread"]["id"], "agy:00000000-0000-4000-8000-000000000001");
        assert_eq!(models["data"].as_array().unwrap().len(), 2);
        assert_eq!(asked, 1);
        ends_like_every_provider(&steps(&seen));
    });
}
