use super::record::{Agent, PROMPT, TURN_TIMEOUT};
use super::{Recorded, at, update};
use serde_json::{Value, json};

const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
const DROPPED_METHOD: &str = "turn/moderationMetadata";
/// Enough of a list (his models, his skills) for the adapter to read one.
const KEPT_ENTRIES: usize = 3;

pub const RECORDED: Recorded = Recorded { name: "codex", command, converse, answer, neutral };

fn command() -> Vec<String> {
    ["codex", "app-server"].map(str::to_owned).to_vec()
}

fn converse(agent: &Agent, project: &str) {
    let call = |id: u64, method: &str, params: Value| {
        agent.send(&json!({"id": id, "method": method, "params": params}));
        agent.wait(REQUEST_TIMEOUT, |message| message["id"] == id && message.get("method").is_none())
    };
    call(1, "initialize", json!({"clientInfo": {"name": "vcx", "title": "Vibe Code X", "version": "0.2.0"}, "capabilities": {"experimentalApi": true}}));
    agent.send(&json!({"method": "initialized"}));
    call(2, "account/read", json!({"refreshToken": false}));
    call(3, "model/list", json!({"limit": 100}));
    let thread = call(4, "thread/start", json!({"cwd": project, "approvalPolicy": "on-request", "sandbox": "read-only", "developerInstructions": ""}));
    call(5, "turn/start", json!({"threadId": thread["result"]["thread"]["id"], "input": [{"type": "text", "text": PROMPT}], "cwd": project}));
    agent.wait(TURN_TIMEOUT, |message| message["method"] == "turn/completed");
}

fn answer(message: &Value) -> Option<Value> {
    (message.get("id").is_some() && message.get("method").is_some()).then(|| json!({"id": message["id"], "result": {"decision": "accept"}}))
}

fn neutral(mut message: Value) -> Option<Value> {
    match message["method"].as_str() {
        Some(DROPPED_METHOD) => return None,
        Some("remoteControl/status/changed") => update(&mut message["params"], json!({"installationId": "installation", "serverName": "mac"})),
        Some("mcpServer/startupStatus/updated") => message["params"]["name"] = json!("fixture-mcp"),
        Some("hook/started" | "hook/completed") => hook(&mut message["params"]["run"]),
        Some("account/rateLimits/updated") => {
            message["params"]["rateLimits"]["credits"]["balance"] = json!("0");
            message["params"]["rateLimits"]["limitId"] = json!("codex");
        }
        // His login shell prints its own notices around the output.
        Some("item/commandExecution/outputDelta") => {
            let kept: Vec<&str> = message["params"]["delta"].as_str().unwrap().split('\n').filter(|line| ["vcx", ""].contains(line)).collect();
            message["params"]["delta"] = json!(kept.join("\n"));
        }
        _ => {}
    }
    if let Some(item) = at(&mut message, "/params/item").filter(|item| item["type"] == "commandExecution") {
        command_item(item);
    }
    if message.pointer("/result/account").is_some() {
        account(&mut message["result"]);
    }
    if let Some(Value::Array(entries)) = at(&mut message, "/result/data") {
        entries.truncate(KEPT_ENTRIES);
    }
    for holder in ["/result", "/result/thread", "/params/thread"] {
        if let Some(sources) = at(&mut message, holder).and_then(|holder| holder.get_mut("instructionSources")) {
            *sources = json!(["/Users/user/.codex/AGENTS.md"]);
        }
    }
    Some(message)
}

fn hook(run: &mut Value) {
    let order = run["displayOrder"].as_u64().unwrap_or_default();
    let entries: Vec<Value> = run["entries"].as_array().into_iter().flatten().map(|entry| json!({"kind": entry["kind"], "text": "Hook context."})).collect();
    update(run, json!({"id": format!("hook-{order}"), "sourcePath": "/Users/user/.codex/hooks.json", "entries": entries}));
}

/// A hook of his rewrites the command with his PATH.
fn command_item(item: &mut Value) {
    let actions: Vec<Value> = item["commandActions"].as_array().into_iter().flatten().map(|action| json!({"type": action["type"], "command": "echo vcx"})).collect();
    update(item, json!({"command": "/bin/zsh -lc 'echo vcx'", "commandActions": actions}));
    if item["aggregatedOutput"].as_str().is_some_and(|output| !output.is_empty()) {
        item["aggregatedOutput"] = json!("vcx\n");
    }
}

fn account(result: &mut Value) {
    let kind = result["account"]["type"].clone();
    update(result, json!({
        "account": {"type": kind, "email": "user@example.com", "planType": "pro", "workspaceName": null},
        "userId": "user",
        "workspaceRouting": {"accountRoutingOverride": "none", "backendOrigin": "https://chatgpt.com", "chatgptAccountId": "account"},
    }));
}
