//! `vcx -p` on Qwen: VCX is the agent, so a turn is the loop between his model server and the commands it asks for.

mod opening;
mod shell;

use self::shell::Shell;
use super::{ensure, openai};
use crate::Object;
use crate::background::command::Call;
use crate::background::{Background, Failure, Ready, Run, Task, Turn, truthy};
use serde_json::{Value, json};
use std::time::Duration;
use vcx_config::{Json, Provider};

/// A Qwen run has no step cap (the model's context bounds it); the same command giving the same output this often is
/// a loop.
const REPEAT_STOP: usize = 3;
const REQUEST: Duration = Duration::from_secs(120);
const REQUEST_STOP: Duration = Duration::from_secs(125);
const THOUGHT: &str = "</think>";

pub(super) const BACKGROUND: Background = Background {
    shortcut: None,
    replacement_servers: None,
    restricted_tools: false,
    web_tools: false,
    kept_until_limit: false,
    environment_prefix: None,
    settings: &[("qwenURL", "http://mr-pc:8080/v1/chat/completions"), ("qwenProxy", "socks5h://127.0.0.1:1056"), ("qwenModel", "qwen3.6-35b-a3b")],
    signed_in: None,
    limited_elsewhere: None,
    ready: Some(Ready { flag: "--ensure-qwen", check: ensure::ready }),
    run,
};

fn run(run: &mut Run, content: &[Json], _resume: Option<&str>) -> Result<Turn, Failure> {
    let task = run.task;
    if !task.mcp_config.is_empty() || Task::given(&task.replacement_servers).is_some() {
        return Err(Failure::Unavailable("This task requires an MCP-capable provider.".into()));
    }
    ensure::ready(run.settings)?;
    let mut messages = opening::messages(run, content)?;
    let commands = shell::allowed(task);
    let unattended = matches!(task.permission_mode.as_deref(), None | Some("bypassPermissions" | "default")) && task.bypasses(run.settings);
    if commands && !unattended {
        return Err(Failure::Failed("Qwen requires command approval; no command was run in the background.".into()));
    }
    let mut shell = Shell::new(commands);
    let mut steps = 0;
    while task.max_turns.is_none_or(|most| steps < most) {
        steps += 1;
        let answer = match ask(run, &messages, commands)? {
            Ok(answer) => answer,
            Err(refusal) => return Ok(Turn::failed(refusal, run.activity.clone())),
        };
        let calls = answer.get("tool_calls").and_then(Value::as_array).cloned().unwrap_or_default();
        if calls.is_empty() {
            return Ok(said(run, &answer));
        }
        messages.push(answer);
        for call in &calls {
            if shell.repeats(run, &mut messages, call)? {
                return Ok(Turn::failed(format!("Qwen ran the same command {REPEAT_STOP} times with the same output; stopped as a loop."), run.activity.clone()));
            }
        }
    }
    Ok(Turn::failed("Qwen reached the tool-step limit; the task was not replayed.", run.activity.clone()))
}

fn said(run: &Run, answer: &Object) -> Turn {
    let content = answer.get("content").and_then(Value::as_str).unwrap_or_default();
    let text = content.rsplit(THOUGHT).next().unwrap_or(content).trim();
    let text = if text.contains("<think>") { "" } else { text };
    let shown = if text.is_empty() { "Qwen returned no final answer." } else { text };
    let session = Provider::Qwen.native_thread(run.record);
    Turn::new(Json::from([("is_error", text.is_empty().into()), ("result", shown.into()), ("session_id", session.into())]), run.activity.clone())
}

/// The request as either API reads it. The schema keeps the order of its keys, which is the order the model answers in.
fn body(run: &Run, messages: &[Object], commands: bool) -> Result<Json, Failure> {
    let model = crate::background::text(run.settings, "qwenModel").unwrap_or_default();
    let tools = commands.then(|| json!([shell::tool()]));
    let schema = Task::given(&run.task.json_schema).map(Json::loads_text).transpose()?;
    if openai::is_openai(ensure::url(run.settings)) {
        let mut body = Json::from_value(&openai::body(model, messages, false, tools));
        if let Some(schema) = schema {
            let named = Json::from([("name", "answer".into()), ("schema", schema)]);
            body.set("response_format", Json::from([("type", "json_schema".into()), ("json_schema", named)]));
        }
        return Ok(body);
    }
    let mut body = json!({"model": model, "messages": messages, "stream": false, "think": openai::OLLAMA_THINK, "keep_alive": "5m"});
    if let Some(tools) = tools {
        body["tools"] = tools;
    }
    let mut body = Json::from_value(&body);
    if let Some(schema) = schema {
        body.set("format", schema);
    }
    Ok(body)
}

/// The model's next message, or why there is none.
fn ask(run: &Run, messages: &[Object], commands: bool) -> Result<Result<Object, String>, Failure> {
    let mut command = ensure::curl(run.settings, ensure::url(run.settings), REQUEST)?;
    command.extend(["-H", "Content-Type: application/json", "--data-binary", "@-"].map(str::to_owned));
    let asked = body(run, messages, commands)?.dumps();
    let output = Call { input: Some(asked.as_bytes()), limit: Some(REQUEST_STOP), ..Call::new(&command) }.run()?;
    if output.status != 0 {
        let reason = openai::error_message(&output.out).map_or_else(String::new, |error| format!(": {}", error.trim_end_matches('.')));
        return Ok(Err(format!("Qwen request failed ({}){reason}.", output.status)));
    }
    let response = Json::loads(&output.out)?;
    if let Some(error) = response.get("error").filter(|error| truthy(Some(error))) {
        let said = error.as_str().or_else(|| error.get("message").and_then(Json::as_str));
        return Ok(Err(said.map_or_else(|| error.dumps(), str::to_owned)));
    }
    openai::reply(&response.to_value()).map(Ok).ok_or_else(|| Failure::Failed("Qwen's server answered no message.".into()))
}
