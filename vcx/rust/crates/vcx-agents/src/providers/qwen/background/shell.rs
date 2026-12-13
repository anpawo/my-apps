//! Runs the commands Qwen asks for, behind the task's refusals and his permission hooks.

use super::REPEAT_STOP;
use crate::Object;
use crate::background::command::Call;
use crate::background::{Failure, Run, Task, events, fresh_id, guard, object, read_json, text};
use crate::shape::{self, suffix};
use regex_lite::Regex;
use serde_json::{Value, json};
use std::time::Duration;
use vcx_config::Json;
use vcx_config::homes::home_directory;

const TOOL: &str = "run_command";
/// What the task's options and his hooks call it.
const SHELL: &str = "Bash";
const HOOKS: &str = ".codex/hooks.json";
const HOOK_STOP: Duration = Duration::from_secs(30);
const COMMAND_STOP: Duration = Duration::from_secs(120);
const LONGEST_COMMAND: usize = 65536;
const OUTPUT_KEPT: usize = 16384;

pub(super) fn tool() -> Value {
    let parameters = json!({"type": "object", "properties": {"command": {"type": "string"}}, "required": ["command"]});
    json!({"type": "function", "function": {"name": TOOL, "description": "Run a shell command in the working folder.", "parameters": parameters}})
}

/// Whether the task leaves Qwen its shell.
pub(super) fn allowed(task: &Task) -> bool {
    let named = |tools: &str| tools.split(',').any(|tool| tool == SHELL);
    !task.disallowed_tools.as_deref().is_some_and(named) && task.tools.as_deref().is_none_or(named)
}

pub(super) struct Shell {
    enabled: bool,
    /// Each command with what it gave.
    seen: Vec<(String, String)>,
}

fn answer(messages: &mut Vec<Object>, said: &str) {
    messages.push(shape::object(json!({"role": "tool", "tool_name": TOOL, "content": said})));
}

impl Shell {
    pub(super) fn new(enabled: bool) -> Self {
        Self { enabled, seen: Vec::new() }
    }

    /// Answers one call; true once the same command gave the same output too often.
    pub(super) fn repeats(&mut self, run: &mut Run, messages: &mut Vec<Object>, call: &Value) -> Result<bool, Failure> {
        let script = call["function"]["arguments"]["command"].as_str().unwrap_or_default();
        let runnable = !script.is_empty() && !script.contains('\0') && script.chars().count() <= LONGEST_COMMAND;
        if !self.enabled || call["function"]["name"] != TOOL || !runnable {
            return Err(Failure::Failed("Qwen requested a tool that this task does not allow.".into()));
        }
        let asked = object([("tool_name", SHELL.into()), ("tool_input", object([("command", script.into())])), ("cwd", run.cwd.into())]);
        if guard::denied(&asked, run.task.disallowed_tools.as_deref().unwrap_or_default()) {
            answer(messages, "The command is denied by this task. Do not retry it.");
            return Ok(false);
        }
        if !permitted(run, &asked)? {
            answer(messages, "The command was blocked by the permission hook. Do not retry it.");
            return Ok(false);
        }
        let id = fresh_id();
        run.activity.push(events::row(&id, script, events::UNKNOWN_OUTCOME, "failed"));
        let command = ["/bin/zsh", "-lc", script].map(str::to_owned);
        let output = Call { environment: Some(&run.environment), limit: Some(COMMAND_STOP), ..Call::new(&command) }.run()?;
        let printed = [output.out, output.err].concat();
        let result = format!("Exit: {}\n{}", output.status, suffix(&String::from_utf8_lossy(&printed), OUTPUT_KEPT));
        answer(messages, &result);
        run.activity.pop();
        run.activity.push(events::row(&id, script, result.as_str(), if output.status == 0 { "completed" } else { "failed" }));
        self.seen.push((script.to_owned(), result));
        Ok(self.seen.iter().filter(|seen| Some(*seen) == self.seen.last()).count() >= REPEAT_STOP)
    }
}

/// Whether his permission hooks, as Codex reads them, and the task's let the command run.
fn permitted(run: &Run, asked: &Json) -> Result<bool, Failure> {
    let his = if run.task.setting_sources.as_deref() == Some("") { Json::default() } else { read_json(&home_directory().join(HOOKS)) };
    let (payload, mut permitted) = (asked.dumps(), true);
    for settings in [his, run.task.custom_settings()?] {
        let groups = settings.get("hooks").and_then(|hooks| hooks.get("PreToolUse")).and_then(Json::as_array).unwrap_or_default();
        for hook in groups.iter().filter(|group| matches(group)).flat_map(|group| group.get("hooks").and_then(Json::as_array).unwrap_or_default()) {
            let Some(script) = text(hook, "command").filter(|_| text(hook, "type") == Some("command")) else {
                return Err(Failure::Failed("Qwen cannot preserve this hook type.".into()));
            };
            let command = ["/bin/sh", "-c", script].map(str::to_owned);
            let limit = hook.get("timeout").and_then(Json::as_f64).and_then(|seconds| Duration::try_from_secs_f64(seconds).ok()).unwrap_or(HOOK_STOP);
            let output = Call { input: Some(payload.as_bytes()), environment: Some(&run.environment), limit: Some(limit), ..Call::new(&command) }.run()?;
            let decision = if output.out.trim_ascii().is_empty() { Json::default() } else { Json::loads_bytes(&output.out)? };
            let denied = decision.get("hookSpecificOutput").and_then(|said| text(said, "permissionDecision")) == Some("deny");
            permitted &= output.status == 0 && !denied;
        }
    }
    Ok(permitted)
}

/// Whether a group of hooks is for the shell; a pattern that cannot be read counts as one.
fn matches(group: &Json) -> bool {
    let pattern = text(group, "matcher").unwrap_or_default();
    Regex::new(pattern).map_or(true, |matcher| matcher.is_match(SHELL))
}
