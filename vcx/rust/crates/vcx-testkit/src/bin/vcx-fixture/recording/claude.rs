use super::record::{Agent, PROMPT, TURN_TIMEOUT};
use super::{Recorded, at, update};
use serde_json::{Value, json};

const CATALOG_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
const KEPT_BUILTINS: [&str; 6] = ["compact", "context", "cost", "clear", "model", "review"];
const FIXTURE_PID: u32 = 4242;

pub const RECORDED: Recorded = Recorded { name: "claude", command, converse, answer, neutral };

/// No user settings (his hooks would print their context into the stream) and no MCP servers.
fn command() -> Vec<String> {
    const WORDS: &str = "claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages \
        --replay-user-messages --permission-prompt-tool stdio --permission-mode default --allow-dangerously-skip-permissions \
        --setting-sources project --strict-mcp-config --session-id";
    WORDS.split_whitespace().map(str::to_owned).chain([uuid::Uuid::new_v4().to_string()]).collect()
}

fn converse(agent: &Agent, _: &str) {
    agent.send(&json!({"type": "control_request", "request_id": "catalog", "request": {"subtype": "initialize"}}));
    agent.wait(CATALOG_TIMEOUT, |message| message["type"] == "control_response");
    agent.send(&json!({"type": "user", "uuid": uuid::Uuid::new_v4().to_string(), "message": {"role": "user", "content": [{"type": "text", "text": PROMPT}]}}));
    agent.wait(TURN_TIMEOUT, |message| message["type"] == "result");
}

fn answer(message: &Value) -> Option<Value> {
    (message["type"] == "control_request").then(|| {
        let input = message.pointer("/request/input").cloned().unwrap_or_else(|| json!({}));
        json!({"type": "control_response", "response": {"subtype": "success", "request_id": message["request_id"], "response": {"behavior": "allow", "updatedInput": input}}})
    })
}

fn neutral(mut message: Value) -> Option<Value> {
    match message["type"].as_str() {
        Some("control_response") => {
            if let Some(body) = at(&mut message, "/response/response") {
                catalog(body);
            }
        }
        Some("system") if message["subtype"] == "init" => opening(&mut message),
        Some("result") => message["credential_expires_at"] = json!("2026-01-01T00:00:00.000Z"),
        _ => {}
    }
    Some(message)
}

fn catalog(body: &mut Value) {
    if body.get("account").is_some() {
        body["account"] = json!({"apiProvider": "firstParty", "email": "user@example.com", "organization": "Fixture", "subscriptionType": "max"});
    }
    if let Some(Value::Array(commands)) = body.get_mut("commands") {
        commands.retain(|command| command["builtin"] == true && builtin(&command["name"]));
        commands.push(json!({"name": "fixture-skill", "description": "A fixture skill (user)", "argumentHint": "", "builtin": false}));
    }
    for (key, value) in [("agents", json!([])), ("pid", json!(FIXTURE_PID))] {
        if let Some(held) = body.get_mut(key) {
            *held = value;
        }
    }
}

fn opening(message: &mut Value) {
    let kept = |key: &str| -> Vec<Value> { message[key].as_array().into_iter().flatten().filter(|name| builtin(name)).cloned().collect() };
    let (mut commands, terminal) = (kept("slash_commands"), kept("terminal_slash_commands"));
    commands.push(json!("fixture-skill"));
    update(message, json!({
        "additional_directories": [], "agents": [], "plugins": [], "mcp_servers": [], "skills": ["fixture-skill"],
        "messaging_socket_path": "/tmp/claude-fixture.sock", "slash_commands": commands, "terminal_slash_commands": terminal,
        "memory_paths": {"auto": "/Users/user/.claude/projects/-tmp-vcx-fixture-project/memory"},
    }));
}

fn builtin(name: &Value) -> bool {
    name.as_str().is_some_and(|name| KEPT_BUILTINS.contains(&name))
}
