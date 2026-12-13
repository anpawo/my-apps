//! The text a hook gives the agent, read from what each provider reports of the hooks it ran.

use crate::Object;
use serde::{Deserialize, Serialize};

/// What `hook/completed` says a hook handed the model; its warnings and errors are for the person.
const FED_KINDS: [&str; 2] = ["context", "feedback"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fed {
    /// The hook's event by Claude's name (`PreToolUse`).
    pub event: String,
    /// The tool it ran for, when the provider names one.
    pub tool: Option<String>,
    pub text: String,
}

impl Fed {
    pub(crate) fn new(event: &str, tool: Option<&str>, parts: &[&str]) -> Option<Self> {
        // A subagent starting or stopping is told, never the session.
        if event.starts_with("Subagent") {
            return None;
        }
        let text = parts.iter().map(|part| part.trim()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n");
        (!text.is_empty()).then(|| Self { event: event.to_owned(), tool: tool.map(str::to_owned), text })
    }

    /// The params of `hook/completed`, which names its events `preToolUse`.
    pub fn completed(params: &Object) -> Option<Self> {
        let run = params.get("run")?;
        let name = run["eventName"].as_str()?;
        let event = format!("{}{}", name.get(..1)?.to_uppercase(), name.get(1..)?);
        let entries = run["entries"].as_array()?;
        let parts: Vec<&str> = entries.iter().filter(|entry| entry["kind"].as_str().is_some_and(|kind| FED_KINDS.contains(&kind))).filter_map(|entry| entry["text"].as_str()).collect();
        Self::new(&event, None, &parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn reads_what_a_codex_hook_handed_the_model() {
        let run = |entries: Value| json!({"run": {"eventName": "preToolUse", "entries": entries}}).as_object().unwrap().clone();

        assert_eq!(Fed::completed(&run(json!([{"kind": "warning", "text": "slow"}, {"kind": "context", "text": "use grep -r"}]))), Some(Fed { event: "PreToolUse".into(), tool: None, text: "use grep -r".into() }));
        assert_eq!(Fed::completed(&run(json!([]))), None);
    }
}
