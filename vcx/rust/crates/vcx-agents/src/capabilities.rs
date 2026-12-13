//! What each provider can do and what it has loaded, read the way `Capabilities.swift` and the Swift adapters'
//! request switches tell them apart: the actions a session may offer, the models with their efforts, and the
//! skills, hooks and MCP servers the agent reports.

use serde_json::Value;
pub use vcx_config::provider::{Features, Provider};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub efforts: Vec<String>,
    pub default_effort: Option<String>,
}

/// `model/list` in Codex's shape, which every adapter answers in.
pub fn models(list: &Value) -> Vec<Model> {
    list["data"].as_array().into_iter().flatten().filter_map(|entry| {
        let id = entry["id"].as_str().or_else(|| entry["model"].as_str())?.to_owned();
        let efforts = entry["supportedReasoningEfforts"].as_array().into_iter().flatten()
            .filter_map(|effort| effort["reasoningEffort"].as_str().or_else(|| effort.as_str()).map(str::to_owned)).collect();
        let name = entry["displayName"].as_str().unwrap_or(&id).to_owned();
        Some(Model { id, name, efforts, default_effort: entry["defaultReasoningEffort"].as_str().map(str::to_owned) })
    }).collect()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    pub skills: Vec<String>,
    /// Built-in slash commands, without the hidden ones.
    pub commands: Vec<String>,
    pub hooks: Vec<String>,
    pub mcp: Vec<String>,
    /// Lines that say where the agent keeps what VCX cannot list.
    pub notes: Vec<String>,
    /// The current permission mode as VCX names it (`bypass` or `ask`).
    pub mode: Option<String>,
}

pub fn mcp_summary(server: &Value) -> Option<String> {
    let name = server["name"].as_str()?;
    let status = ["status", "runtimeStatus", "authStatus"].iter().find_map(|key| server[*key].as_str()).unwrap_or("configured");
    let mut tools: Vec<String> = match &server["tools"] {
        Value::Object(tools) => tools.keys().cloned().collect(),
        Value::Array(tools) => tools.iter().filter_map(|tool| tool["name"].as_str().map(str::to_owned)).collect(),
        _ => Vec::new(),
    };
    tools.sort();
    let detail = server["description"].as_str().map(str::to_owned).unwrap_or_else(|| if tools.is_empty() { String::new() } else { format!("Tools: {}", tools.join(", ")) });
    Some([name, status, &detail].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · "))
}

pub fn hook_summary(hook: &Value, event: &str, matcher: Option<&str>, plugin: Option<&str>) -> String {
    let described = match event.to_lowercase().as_str() {
        "sessionstart" => "Loads context when a session starts.",
        "sessionend" => "Runs cleanup when a session ends.",
        "userpromptsubmit" => "Checks a prompt before it is sent.",
        "pretooluse" => "Checks a tool call before it runs.",
        "posttooluse" => "Runs after a tool call completes.",
        "posttoolusefailure" => "Handles a failed tool call.",
        "permissionrequest" => "Handles tool permission requests.",
        "notification" => "Handles session notifications.",
        "stop" => "Runs when the agent finishes responding.",
        "precompact" => "Preserves context before compaction.",
        "configchange" => "Responds to configuration changes.",
        "messagedisplay" => "Formats messages for display.",
        _ => "",
    };
    let command = hook["command"].as_str().unwrap_or_default();
    let script = command.split(|c: char| c.is_whitespace() || c == '"' || c == '\'').filter_map(|word| word.rsplit('/').next())
        .find(|word| [".py", ".sh", ".bash", ".zsh", ".mjs", ".js", ".rb", ".pl", ".ps1"].iter().any(|end| word.len() > end.len() && word.ends_with(end)));
    let name = hook["name"].as_str().or(script).or(plugin).or(hook["tool"].as_str()).unwrap_or(event);
    let status = if hook["enabled"] == false { "disabled" } else { hook["trustStatus"].as_str().unwrap_or("configured") };
    let fallback = format!("Runs on {event}.");
    let detail = hook["description"].as_str().or(hook["statusMessage"].as_str()).unwrap_or(if described.is_empty() { &fallback } else { described });
    let mut parts = vec![name.to_owned(), event.to_owned(), status.to_owned(), detail.to_owned()];
    if let Some(matcher) = matcher.or(hook["matcher"].as_str()).filter(|matcher| !matcher.is_empty()) {
        parts.push(format!("Matches: {matcher}"));
    }
    if let Some(plugin) = plugin {
        parts.push(format!("Plugin: {plugin}"));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_models_and_their_efforts_from_a_model_list() {
        let list = json!({"data": [
            {"id": "gpt-5.5", "displayName": "GPT-5.5", "supportedReasoningEfforts": [{"reasoningEffort": "low"}, {"reasoningEffort": "high"}], "defaultReasoningEffort": "high"},
            {"id": "qwen3.5-9b-abl"},
        ]});

        let models = models(&list);

        assert_eq!(models[0], Model { id: "gpt-5.5".into(), name: "GPT-5.5".into(), efforts: vec!["low".into(), "high".into()], default_effort: Some("high".into()) });
        assert_eq!((models[1].name.as_str(), models[1].efforts.len()), ("qwen3.5-9b-abl", 0));
    }

    #[test]
    fn sums_up_a_hook_by_its_script_and_an_mcp_server_by_its_tools() {
        let hook = json!({"command": "python3 ~/.claude/hooks/gateguard.py --strict"});
        let server = json!({"name": "lightpanda", "status": "connected", "tools": [{"name": "goto"}, {"name": "click"}]});

        assert_eq!(hook_summary(&hook, "PreToolUse", Some("Bash"), None), "gateguard.py · PreToolUse · configured · Checks a tool call before it runs. · Matches: Bash");
        assert_eq!(mcp_summary(&server).unwrap(), "lightpanda · connected · Tools: click, goto");
    }
}
