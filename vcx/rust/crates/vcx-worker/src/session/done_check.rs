//! A turn that ends on `✓ Done:` while a Session task is still to do is sent back once, so the agent checks its tasks
//! before VCX takes the session for finished (20/12: "vcx harness should never send all done when tasks are still to
//! be done").

use super::{Session, new_id, text};
use serde_json::{Value, json};
use vcx_agents::hooks::Fed;
use vcx_model::markdown;

const DONE_LINE: &str = "✓ Done:";
const TASKS_FENCE: &str = "```session-tasks";
const TODO: &str = "todo";
const REMOVED: &str = "removed";
/// Set on the prompt whose turn was sent back: a second Done is left as it is, so the check never loops.
pub(super) const CHECKED: &str = "doneChecked";
/// The event the check is listed under among the turn's hooks.
const HOOK_EVENT: &str = "Stop";

impl Session {
    /// The check to send when the answer that just ended the turn says Done while tasks are open, once per prompt.
    pub(super) fn done_check(&mut self) -> Option<String> {
        let answer = self.rows.last().filter(|row| row.kind == "assistant")?.items.last()?;
        let answer = self.items.get(answer).filter(|item| text(item, "type") == Some("agentMessage"))?;
        if !text(answer, "text").unwrap_or_default().lines().any(|line| line.trim_start().starts_with(DONE_LINE)) {
            return None;
        }
        let question = self.rows.iter().rev().find(|row| row.kind == "user")?.items.first()?.clone();
        if self.items.get(&question)?.get(CHECKED) == Some(&Value::Bool(true)) {
            return None;
        }
        let open = self.open_tasks();
        if open.is_empty() {
            return None;
        }
        let mut item = self.items.get(&question)?.clone();
        item.insert(CHECKED.into(), json!(true));
        self.set_item(&question, item);
        let prompt = check_prompt(&open);
        self.pending_hooks.push(Fed { event: HOOK_EVENT.into(), tool: None, text: prompt.clone() });
        self.place_hooks();
        Some(prompt)
    }

    /// The titles of the tasks still to do, folded over every answer as the Tasks panel folds them.
    fn open_tasks(&self) -> Vec<String> {
        let mut tasks: Vec<(String, String, String)> = Vec::new();
        let answers = self.rows.iter().flat_map(|row| &row.items).filter_map(|id| self.items.get(id));
        for item in answers.filter(|item| text(item, "type") == Some("agentMessage")) {
            let body = text(item, "text").unwrap_or_default();
            if !body.contains(TASKS_FENCE) {
                continue;
            }
            let source = text(item, "linkedSource").unwrap_or_default();
            for update in markdown::answer(body).1.unwrap_or_default() {
                let key = format!("{source}:{}", update["id"].as_str().unwrap_or_default());
                tasks.retain(|(id, ..)| *id != key);
                let status = update["status"].as_str().unwrap_or_default();
                if status != REMOVED {
                    tasks.push((key, update["title"].as_str().unwrap_or_default().to_owned(), status.to_owned()));
                }
            }
        }
        tasks.into_iter().filter(|(.., status)| status == TODO).map(|(_, title, _)| title).collect()
    }

    /// The turn/start that sends the check, under the prompt it checks; no row of its own, like a hook's text.
    pub fn start_check(&mut self, prompt: &str) -> Option<Value> {
        let thread = self.thread_id.clone().filter(|_| self.ready && !self.busy && !self.changing)?;
        let id = new_id();
        self.seen.insert(id.clone());
        self.busy = true;
        self.active_actions.clear();
        self.status = "Checking the tasks…".into();
        let mut params = json!({"threadId": thread, "input": [{"type": "text", "text": prompt}], "clientUserMessageId": id, "cwd": self.cwd});
        if let Some(effort) = &self.effort {
            params["effort"] = json!(effort);
        }
        Some(params)
    }
}

fn check_prompt(open: &[String]) -> String {
    let titles = open.iter().map(|title| format!("\"{title}\"")).collect::<Vec<_>>().join(", ");
    format!(
        "VCX check: your answer ended on ✓ Done: while these Session tasks are still to do: {titles}. Run `vcx --tasks \
         self`. Mark a task finished in this session done, and one that no longer applies removed, in a session-tasks \
         block; start no new work for this check. Then write your answer's ending again: ✓ Done: only once no task is \
         left to do, otherwise ⟶ Next: developing one of them (or ⟶ Waiting: when only a wait is left)."
    )
}
