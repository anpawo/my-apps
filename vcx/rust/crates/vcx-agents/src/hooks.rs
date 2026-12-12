//! The text a hook gives the agent, read from what each provider reports of the hooks it ran.

use crate::Object;
use crate::shape::text;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Events whose plain output Claude reads as context; from any other it takes only the JSON fields meant for it.
const PLAIN_CONTEXT_EVENTS: [&str; 2] = ["SessionStart", "UserPromptSubmit"];
/// A hook that exits with this hands Claude its stderr, except on a prompt, which it drops.
const BLOCKING_EXIT: i64 = 2;
/// What Codex says a hook handed the model; its warnings and errors are for the person.
const CODEX_FED_KINDS: [&str; 2] = ["context", "feedback"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fed {
    /// The hook's event by Claude's name (`PreToolUse`).
    pub event: String,
    /// The tool it ran for, when the provider names one.
    pub tool: Option<String>,
    pub text: String,
}

impl Fed {
    fn new(event: &str, tool: Option<&str>, parts: &[&str]) -> Option<Self> {
        let text = parts.iter().map(|part| part.trim()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n");
        (!text.is_empty()).then(|| Self { event: event.to_owned(), tool: tool.map(str::to_owned), text })
    }

    /// Claude's `hook_response` line.
    pub fn claude(message: &Object) -> Option<Self> {
        let event = text(message, "hook_event")?;
        let tool = text(message, "hook_name").and_then(|name| name.split_once(':')).map(|(_, tool)| tool).filter(|_| event.contains("ToolUse"));
        let on_prompt = event == "UserPromptSubmit";
        if message.get("exit_code").and_then(Value::as_i64) == Some(BLOCKING_EXIT) {
            return Self::new(event, tool, &[text(message, "stderr").filter(|_| !on_prompt)?]);
        }
        if text(message, "outcome").is_some_and(|outcome| outcome != "success") {
            return None;
        }
        let stdout = text(message, "stdout").unwrap_or_default().trim();
        match serde_json::from_str::<Value>(stdout) {
            Ok(reply @ Value::Object(_)) => Self::claude_reply(event, tool, &reply),
            _ if PLAIN_CONTEXT_EVENTS.contains(&event) => Self::new(event, tool, &[stdout]),
            _ => None,
        }
    }

    /// A Claude hook's JSON answer, from a command's stdout or from VCX's own callback.
    pub fn claude_reply(event: &str, tool: Option<&str>, reply: &Value) -> Option<Self> {
        let own = &reply["hookSpecificOutput"];
        let refusal = own["permissionDecisionReason"].as_str().filter(|_| own["permissionDecision"] == "deny");
        let block = reply["reason"].as_str().filter(|_| reply["decision"] == "block" && event != "UserPromptSubmit");
        let parts: Vec<&str> = [refusal, block, own["additionalContext"].as_str()].into_iter().flatten().collect();
        Self::new(event, tool, &parts)
    }

    /// The params of Codex's `hook/completed`, which names its events `preToolUse`.
    pub fn codex(params: &Object) -> Option<Self> {
        let run = params.get("run")?;
        let name = run["eventName"].as_str()?;
        let event = format!("{}{}", name.get(..1)?.to_uppercase(), name.get(1..)?);
        let entries = run["entries"].as_array()?;
        let parts: Vec<&str> = entries.iter().filter(|entry| entry["kind"].as_str().is_some_and(|kind| CODEX_FED_KINDS.contains(&kind))).filter_map(|entry| entry["text"].as_str()).collect();
        Self::new(&event, None, &parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn claude(event: &str, name: &str, exit: i64, stdout: &str, stderr: &str) -> Option<Fed> {
        let line = json!({"hook_event": event, "hook_name": name, "exit_code": exit, "outcome": if exit == 0 { "success" } else { "error" }, "stdout": stdout, "stderr": stderr});
        Fed::claude(line.as_object().unwrap())
    }

    fn fed(event: &str, tool: Option<&str>, text: &str) -> Option<Fed> {
        Some(Fed { event: event.into(), tool: tool.map(str::to_owned), text: text.into() })
    }

    #[test]
    fn reads_the_context_a_claude_hook_adds_and_the_tool_it_ran_for() {
        let context = |event: &str| json!({"hookSpecificOutput": {"hookEventName": event, "additionalContext": "use grep -r"}}).to_string();

        assert_eq!(claude("PreToolUse", "PreToolUse:Bash", 0, &context("PreToolUse"), ""), fed("PreToolUse", Some("Bash"), "use grep -r"));
        assert_eq!(claude("SessionStart", "SessionStart:startup", 0, &context("SessionStart"), ""), fed("SessionStart", None, "use grep -r"));
        assert_eq!(claude("UserPromptSubmit", "UserPromptSubmit", 0, "plain rules\n", ""), fed("UserPromptSubmit", None, "plain rules"));
    }

    #[test]
    fn reads_the_reason_a_claude_hook_refuses_a_call_with() {
        let denied = json!({"hookSpecificOutput": {"permissionDecision": "deny", "permissionDecisionReason": "use mktemp"}}).to_string();

        assert_eq!(claude("PreToolUse", "PreToolUse:Bash", 0, &denied, ""), fed("PreToolUse", Some("Bash"), "use mktemp"));
        assert_eq!(claude("PreToolUse", "PreToolUse:Edit", 2, "", "read it first"), fed("PreToolUse", Some("Edit"), "read it first"));
    }

    #[test]
    fn skips_a_claude_hook_that_tells_the_agent_nothing() {
        let rewritten = json!({"hookSpecificOutput": {"updatedInput": {"command": "ls"}}}).to_string();

        assert_eq!(claude("PreToolUse", "PreToolUse:Bash", 0, &rewritten, ""), None);
        assert_eq!(claude("PostToolUse", "PostToolUse:Bash", 0, "done", ""), None);
        assert_eq!(claude("UserPromptSubmit", "UserPromptSubmit", 2, "", "prompt dropped"), None);
        assert_eq!(claude("Stop", "Stop", 0, "", ""), None);
        assert_eq!(claude("SessionStart", "SessionStart:startup", 1, "half", "boom"), None);
    }

    #[test]
    fn reads_what_a_codex_hook_handed_the_model() {
        let run = |entries: Value| json!({"run": {"eventName": "preToolUse", "entries": entries}}).as_object().unwrap().clone();

        assert_eq!(Fed::codex(&run(json!([{"kind": "warning", "text": "slow"}, {"kind": "context", "text": "use grep -r"}]))), fed("PreToolUse", None, "use grep -r"));
        assert_eq!(Fed::codex(&run(json!([]))), None);
    }
}
