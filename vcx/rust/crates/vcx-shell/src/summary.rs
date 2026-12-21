//! What the rest of the Mac sees of a session: Fleet's card, the session list, the window list kept for a restart.

use serde_json::Value;
use vcx_config::provider::{Provider, Subagents};
use vcx_model::{Object, SessionState, item};

/// Fleet reads the last rows only, and a few items of each.
const PREVIEW_ROWS: usize = 16;
const PREVIEW_ITEMS: usize = 4;
const MAX_TEXT_CHARS: usize = 2000;
/// A deeper folder under ~/self is written as its project and its last folder only.
const OUTER_AND_LAST: usize = 2;
/// The worker's statuses for a window whose agent never started.
const STOPPED: [&str; 2] = ["Connection failed", "No available account"];
/// A sub-agent its provider gives no description of.
const UNNAMED_SUBAGENT: &str = "Sub-agent";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    pub cwd: String,
    /// The folder as the status bar writes it (`chrome.js` `directoryLabel`), so Fleet's card shows the same.
    pub directory: String,
    /// Fleet's word for it: waiting, failed, working, pending, fresh or ready.
    pub state: &'static str,
    /// Ready for a message from another window: nothing runs and nothing changes.
    pub idle: bool,
    /// What a close or quit warns about: a turn under way, and background tasks still running.
    pub busy: bool,
    /// The agent exited on purpose (the session closed itself): its window closes.
    pub ended: bool,
    /// No agent ever started (connection failed, no account): nothing runs, so a close loses nothing.
    pub stopped: bool,
    pub background_tasks: u64,
    /// Each of them as the worker lists it (`backgroundList`): Fleet names the agents and dates the shells from it.
    pub background: Vec<Value>,
    /// The composer holds text or a picture not sent yet, as last checkpointed to the worker.
    pub draft: bool,
    /// The generation of that draft, as the worker numbers it.
    pub draft_generation: i64,
    /// A permission the agent asked for waits on his answer.
    pub deciding: bool,
    pub prompt: Option<String>,
    /// The conversation's first prompt, the task the window was opened for: what names a window its agent left unlabelled.
    pub first_prompt: Option<String>,
    pub last_prompt_at: Option<f64>,
    pub context: Option<String>,
    pub thread_id: Option<String>,
    pub record_id: Option<String>,
    /// The worker's state folder and the folder the conversation is filed under: with `record_id`, where its snapshot is.
    pub state_directory: Option<String>,
    pub conversation_directory: Option<String>,
    /// Where the agent writes what it waits on ($VCX_PROGRESS_FILE).
    pub progress_file: Option<String>,
    /// Where the agent writes the task it works on ($VCX_TASK_FILE).
    pub task_file: Option<String>,
    /// The account the session runs on, as the worker names it: `{id, name, provider, …}`.
    pub account: Option<Value>,
    pub item_subagents: u64,
    /// The effort the next turn runs at, and the efforts each model of its list takes.
    pub effort: Option<String>,
    pub model_efforts: Object,
    /// (kind, text) with Fleet's kinds: user, tool, assistant.
    pub preview: Vec<(&'static str, String)>,
}

impl Summary {
    /// The effort to name so that a change to `model` keeps the session's own: `Some(None)` for a model that takes
    /// none, `None` when the model is not in its list or does not take that effort.
    pub fn kept_effort(&self, model: &str) -> Option<Option<&str>> {
        let efforts = self.model_efforts.get(model)?.as_array()?;
        if efforts.is_empty() {
            return Some(None);
        }
        self.effort.as_deref().filter(|effort| efforts.iter().any(|known| known == effort)).map(Some)
    }

    /// The session's provider and what each of its sub-agents works on, while its agent runs.
    pub fn agents(&self) -> Option<(&str, Vec<String>)> {
        if self.ended || self.stopped || self.thread_id.is_none() {
            return None;
        }
        let provider = self.account.as_ref()?.get("provider")?.as_str()?;
        let subagents = match Provider::named(provider).map(|provider| provider.facts().subagents) {
            Some(Subagents::Background) => self.background.iter().filter(|task| task["kind"] == "local_agent" || task["agent"].is_string())
                .map(|task| ["description", "summary", "agent"].iter().find_map(|key| task[*key].as_str()).unwrap_or(UNNAMED_SUBAGENT).to_owned())
                .collect(),
            Some(Subagents::Items) => vec![UNNAMED_SUBAGENT.to_owned(); usize::try_from(self.item_subagents).unwrap_or_default()],
            Some(Subagents::None) | None => Vec::new(),
        };
        Some((provider, subagents))
    }
}

pub fn of(state: &SessionState) -> Summary {
    let meta = &state.meta;
    let flag = |key: &str| meta.get(key) == Some(&Value::Bool(true));
    let user = state.rows.iter().rev().find(|row| row.kind == "user");
    let user_items: Vec<&Object> = user.map(|row| row.items.iter().filter_map(|id| state.items.get(id)).collect()).unwrap_or_default();
    let prompt = user.map(|_| user_items.iter().map(|item| user_text(item)).collect::<Vec<_>>().join("\n"));
    let waiting = meta.get("permissions").and_then(Value::as_array).is_some_and(|permissions| !permissions.is_empty());
    let background = meta.get("backgroundTasks").and_then(Value::as_u64).unwrap_or(0);
    let fleet_state = if waiting {
        "waiting"
    } else if flag("needsAttention") {
        "failed"
    } else if flag("busy") || flag("changing") {
        "working"
    } else if background > 0 {
        "pending"
    } else if user.is_none() {
        "fresh"
    } else {
        "ready"
    };
    let cwd = text(meta, "cwd").unwrap_or_default();
    Summary {
        directory: text(meta, "repositoryDirectory").filter(|folder| !folder.is_empty()).unwrap_or_else(|| directory_label(&cwd)),
        cwd,
        state: fleet_state,
        idle: flag("ready") && !flag("busy") && !flag("changing"),
        busy: flag("busy"),
        ended: text(meta, "status").as_deref() == Some("Ended"),
        stopped: !flag("busy") && !flag("changing") && STOPPED.contains(&text(meta, "status").as_deref().unwrap_or_default()),
        background_tasks: background,
        background: meta.get("backgroundList").and_then(Value::as_array).cloned().unwrap_or_default(),
        draft: state.draft.iter().any(|part| part.get("type").and_then(Value::as_str) != Some("text") || part.get("text").and_then(Value::as_str).is_some_and(|text| !text.is_empty())),
        draft_generation: state.draft_generation,
        deciding: waiting,
        prompt: prompt.map(|prompt| clipped(&prompt)),
        first_prompt: state.rows.iter().find(|row| row.kind == "user").map(|row| clipped(&row.items.iter().filter_map(|id| state.items.get(id)).map(user_text).collect::<Vec<_>>().join("\n"))),
        last_prompt_at: user_items.last().and_then(|item| item.get("sentAt")).and_then(Value::as_f64),
        context: text(meta, "fleetContext").filter(|context| !context.is_empty()),
        thread_id: text(meta, "threadID").filter(|thread| !thread.is_empty()),
        record_id: text(meta, "recordID").filter(|record| !record.is_empty()),
        state_directory: text(meta, "stateDirectory").filter(|folder| !folder.is_empty()),
        conversation_directory: text(meta, "conversationDirectory").filter(|folder| !folder.is_empty()),
        progress_file: text(meta, "progressFile").filter(|file| !file.is_empty()),
        task_file: text(meta, "taskFile").filter(|file| !file.is_empty()),
        account: meta.get("account").filter(|account| account.is_object()).cloned(),
        item_subagents: meta.get("codexSubagents").and_then(Value::as_u64).unwrap_or_default(),
        effort: text(meta, "effort").or_else(|| text(meta, "defaultEffort")),
        model_efforts: meta.get("modelEfforts").and_then(Value::as_object).cloned().unwrap_or_default(),
        preview: preview(state),
    }
}

/// `chrome.js` `directoryLabel` without a repository: the folder under ~/self as outer/last, else ~-relative.
fn directory_label(cwd: &str) -> String {
    let Some(home) = cwd.strip_prefix("/Users/").map(|rest| rest.find('/').map_or("", |cut| &rest[cut..])) else {
        return cwd.to_owned();
    };
    let Some(inside) = home.strip_prefix("/self/").filter(|inside| !inside.is_empty()) else {
        return format!("~{home}");
    };
    let parts: Vec<&str> = inside.split('/').filter(|part| !part.is_empty()).collect();
    if parts.len() > OUTER_AND_LAST { format!("{}/{}", parts[0], parts[parts.len() - 1]) } else { parts.join("/") }
}

fn preview(state: &SessionState) -> Vec<(&'static str, String)> {
    let first = state.rows.len().saturating_sub(PREVIEW_ROWS);
    let mut lines = Vec::new();
    for row in &state.rows[first..] {
        let items: Vec<&Object> = row.items.iter().filter_map(|id| state.items.get(id)).collect();
        let tool = matches!(row.kind.as_str(), "activity" | "peer");
        for item in &items[items.len().saturating_sub(PREVIEW_ITEMS)..] {
            let (kind, line) = match row.kind.as_str() {
                "user" => ("user", user_text(item)),
                _ if tool => ("tool", item::title(item)),
                _ => ("assistant", text(item, "text").unwrap_or_default()),
            };
            if !line.is_empty() {
                lines.push((kind, clipped(&line)));
            }
        }
    }
    lines
}

fn user_text(item: &Object) -> String {
    let parts = item.get("content").and_then(Value::as_array).into_iter().flatten();
    parts.filter_map(|part| part.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n")
}

fn text(object: &Object, key: &str) -> Option<String> {
    object.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn clipped(text: &str) -> String {
    text.chars().take(MAX_TEXT_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn state(value: Value) -> SessionState {
        SessionState::from_snapshot(value.as_object().unwrap())
    }

    #[test]
    fn writes_the_folder_as_the_status_bar_does() {
        let folder = |meta: Value| of(&state(meta)).directory;

        let labels = [
            folder(json!({"cwd": "/Users/mr/self/my-apps/fleet", "repositoryDirectory": "my-apps/fleet"})),
            folder(json!({"cwd": "/Users/mr/self/a/b/c"})),
            folder(json!({"cwd": "/Users/mr/self/a/b"})),
            folder(json!({"cwd": "/Users/mr/Downloads"})),
            folder(json!({"cwd": "/Users/mr"})),
            folder(json!({"cwd": "/tmp/p"})),
        ];

        assert_eq!(labels, ["my-apps/fleet", "a/c", "a/b", "~/Downloads", "~", "/tmp/p"]);
    }

    #[test]
    fn marks_a_session_ended_only_when_its_agent_exited_on_purpose() {
        let ended = state(json!({"status": "Ended", "rows": []}));
        let disconnected = state(json!({"status": "Disconnected", "rows": []}));

        let (ended, disconnected) = (of(&ended), of(&disconnected));

        assert!(ended.ended);
        assert!(!disconnected.ended);
    }

    #[test]
    fn calls_a_session_with_no_prompt_fresh_and_one_that_answered_ready() {
        let fresh = state(json!({"ready": true, "rows": []}));
        let answered = state(json!({"ready": true, "busy": false, "cwd": "/tmp/p", "threadID": "claude:T", "recordID": "R", "rows": [
            {"id": "R1", "kind": "user", "items": [{"id": "u", "type": "userMessage", "content": [{"type": "text", "text": "hi"}], "sentAt": 12.5}]},
            {"id": "R2", "kind": "assistant", "items": [{"id": "a", "type": "agentMessage", "text": "hello"}]}
        ]}));

        let (fresh, answered) = (of(&fresh), of(&answered));

        assert_eq!((fresh.state, fresh.idle, fresh.prompt), ("fresh", true, None));
        assert_eq!((answered.state, answered.idle, answered.prompt.as_deref()), ("ready", true, Some("hi")));
        assert_eq!((answered.thread_id.as_deref(), answered.record_id.as_deref(), answered.last_prompt_at), (Some("claude:T"), Some("R"), Some(12.5)));
        assert_eq!(answered.preview, [("user", "hi".to_owned()), ("assistant", "hello".to_owned())]);
    }

    #[test]
    fn puts_a_question_for_him_before_a_running_turn() {
        let asking = state(json!({"ready": true, "busy": true, "permissions": [{"id": "P"}], "rows": []}));
        let running = state(json!({"ready": true, "busy": true, "rows": []}));

        let (asking, running) = (of(&asking), of(&running));

        assert_eq!((asking.state, running.state), ("waiting", "working"));
        assert!(!running.idle);
    }

    #[test]
    fn keeps_the_effort_only_on_a_model_that_takes_it() {
        let efforts = json!({"opus": ["low", "high"], "haiku": [], "old": ["low"]});
        let chosen = of(&state(json!({"effort": "high", "defaultEffort": "low", "modelEfforts": efforts, "rows": []})));
        let default = of(&state(json!({"effort": null, "defaultEffort": "low", "modelEfforts": efforts, "rows": []})));

        let kept = ["opus", "haiku", "old", "missing"].map(|model| chosen.kept_effort(model));

        assert_eq!(kept, [Some(Some("high")), Some(None), None, None]);
        assert_eq!(default.kept_effort("opus"), Some(Some("low")));
    }

    #[test]
    fn counts_the_work_a_close_would_cut_short() {
        let pending = state(json!({"ready": true, "busy": false, "backgroundTasks": 2, "rows": []}));
        let running = state(json!({"ready": true, "busy": true, "rows": []}));

        let (pending, running) = (of(&pending), of(&running));

        assert_eq!((pending.busy, pending.background_tasks, pending.state), (false, 2, "pending"));
        assert_eq!((running.busy, running.background_tasks), (true, 0));
    }

    #[test]
    fn counts_linked_backends_and_subagents_without_counting_shells() {
        let claude = of(&state(json!({"threadID": "claude:T", "account": {"provider": "claude"}, "backgroundList": [
            {"id": "a", "kind": "local_agent", "description": "Port relayout"}, {"id": "b", "kind": "local_bash"}
        ]})));
        let codex = of(&state(json!({"threadID": "codex:T", "account": {"provider": "codex"}, "codexSubagents": 2})));
        let agy = of(&state(json!({"threadID": "agy:T", "account": {"provider": "agy"}})));
        let ended = Summary { ended: true, ..agy.clone() };

        assert_eq!([claude.agents(), codex.agents(), agy.agents(), ended.agents()],
            [Some(("claude", vec!["Port relayout".to_owned()])), Some(("codex", vec!["Sub-agent".to_owned(); 2])), Some(("agy", Vec::new())), None]);
    }

    #[test]
    fn counts_a_draft_only_when_it_holds_text_or_a_picture() {
        let drafts = [json!([{"type": "text", "text": "unsent"}]), json!([{"type": "localImage", "path": "/tmp/p.png"}]), json!([{"type": "text", "text": ""}]), json!([])];

        let held: Vec<bool> = drafts.into_iter().map(|draft| of(&state(json!({"ready": true, "draft": draft, "rows": []}))).draft).collect();

        assert_eq!(held, [true, true, false, false]);
    }

    #[test]
    fn says_a_decision_waits_while_a_permission_is_asked() {
        let (asking, free) = (state(json!({"ready": true, "permissions": [{"id": "P"}], "rows": []})), state(json!({"ready": true, "rows": []})));

        let (asking, free) = (of(&asking), of(&free));

        assert_eq!((asking.deciding, free.deciding), (true, false));
    }
}
