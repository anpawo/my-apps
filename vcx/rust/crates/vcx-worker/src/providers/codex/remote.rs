use crate::backend::SessionBackend;
use crate::providers::CommandReply;
use serde_json::{Value, json};
use std::time::Duration;
use vcx_agents::{Agent, Connection};

const RPC_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECT_WAIT: Duration = Duration::from_secs(8);
const STATUS_INTERVAL: Duration = Duration::from_millis(250);
const USAGE: &str = "Use /rc to connect, /rc pair for a new code, /rc status or /rc off.";
const STATUS: &str = "remoteControl/status/read";
const DISABLE: &str = "remoteControl/disable";

async fn request(agent: &Agent, method: &str, params: Value) -> Result<Value, String> {
    agent.request(method, params, RPC_TIMEOUT).await.map_err(|error| format!("Codex Remote: {}", error.message))
}

// Keep the live thread on its own app-server. A separate daemon would see the saved thread but not its running turn.
async fn enable(agent: &Agent) -> Result<Value, String> {
    let mut state = request(agent, "remoteControl/enable", json!({"ephemeral": true})).await?;
    let deadline = tokio::time::Instant::now() + CONNECT_WAIT;
    while state["status"] == "connecting" && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(STATUS_INTERVAL).await;
        state = request(agent, STATUS, Value::Null).await?;
    }
    if state["status"] == "errored" {
        request(agent, DISABLE, json!({"ephemeral": true})).await?;
    }
    Ok(state)
}

async fn pair(agent: &Agent, host: &str) -> Result<String, String> {
    let result = request(agent, "remoteControl/pairing/start", json!({"manualCode": true})).await?;
    let code = result["manualPairingCode"].as_str().filter(|code| !code.is_empty()).ok_or("Codex returned no manual code. Try /rc pair again.")?;
    Ok(format!("In ChatGPT Remote on your phone, pair {host} with this temporary code: {code}"))
}

async fn connected(agent: &Agent, state: &Value, argument: &str) -> Result<String, String> {
    let host = state["serverName"].as_str().unwrap_or("this Mac");
    if argument == "pair" {
        return pair(agent, host).await;
    }
    if let Some(environment) = state["environmentId"].as_str() {
        let clients = request(agent, "remoteControl/client/list", json!({"environmentId": environment, "limit": 1})).await;
        if clients.is_ok_and(|list| list["data"].as_array().is_some_and(Vec::is_empty)) {
            return if argument.is_empty() { pair(agent, host).await } else { Ok(format!("{host} is connected. Use /rc pair to pair your phone.")) };
        }
    }
    Ok(format!("Open {host} in ChatGPT Remote. Use /rc pair for a new device or /rc off to disconnect."))
}

pub(super) async fn configure(backend: &SessionBackend, argument: &str) -> Result<CommandReply, String> {
    let Connection::Codex(agent) = backend.agent()? else {
        return Err("Use /rc in a Codex session.".into());
    };
    let state = match argument {
        "" | "on" | "pair" => enable(&agent).await?,
        "status" => request(&agent, STATUS, Value::Null).await?,
        "off" => request(&agent, DISABLE, json!({"ephemeral": true})).await?,
        _ => return Err(USAGE.into()),
    };
    let text = match state["status"].as_str() {
        Some("connected") => connected(&agent, &state, argument).await?,
        Some("connecting") => "Codex Remote is still connecting. Check /rc status or cancel with /rc off.".into(),
        Some("disabled") => "Codex Remote is off for this window. Use /rc to connect.".into(),
        Some("errored") => "Codex Remote could not connect. Check your connection and MFA in ChatGPT Settings → Security, then retry /rc.".into(),
        _ => return Err("Codex did not report its Remote status.".into()),
    };
    Ok(CommandReply::Notice(text))
}
