//! The agent's items drawn as rows: prompts, answers, tool activity, and what hooks and recall added to a prompt.

use super::{OWN_ROW_ITEMS, Object, Row, Session, new_id, text};
use crate::{capabilities, fleet, recall};
use serde_json::{Value, json};
use vcx_agents::hooks::Fed;
use vcx_agents::notes::strip_recall;
use vcx_model::item;

/// Tool output kept in the session; the complete output stays in the provider's history.
const MAX_OUTPUT_CHARS: usize = 16_384;
const STATUS_TITLE_CHARS: usize = 100;
const HIDDEN_ITEMS: [&str; 2] = ["hookPrompt", "contextCompaction"];

impl Session {
    /// A prompt sent while the agent works waits in its queue; once read, what the agent does next goes under it.
    pub(super) fn user_queue(&mut self, params: &Object) {
        let Some(id) = text(params, "id") else { return };
        let shown = self.rows.iter().any(|row| row.kind == "user" && row.items.first().map(String::as_str) == Some(id));
        let Some(mut item) = self.items.get(id).cloned().filter(|_| shown) else { return };
        let queued = params.get("queued") == Some(&Value::Bool(true));
        if !queued && item.contains_key("queued") {
            self.group = None;
        }
        if queued {
            item.insert("queued".into(), json!(true));
        } else {
            item.remove("queued");
        }
        self.set_item(id, item);
    }

    /// A prompt comes back with the notes the worker added (recalled ERRORS lines, its project's folder): the notes go,
    /// the ERRORS lines stay on the item.
    fn strip_recalled(&mut self, data: &mut Object) {
        let Some(Value::Array(content)) = data.get("content").filter(|_| text(data, "type") == Some("userMessage")) else { return };
        let mut lines = Vec::new();
        let mut kept = Vec::new();
        for piece in content {
            match piece.get("text").and_then(Value::as_str).filter(|text| text.contains(recall::MARKER)) {
                Some(text) => {
                    lines.extend(recall::lines(text));
                    let request = strip_recall(text).trim();
                    if !request.is_empty() {
                        let mut piece = piece.clone();
                        piece["text"] = json!(request);
                        kept.push(piece);
                    }
                }
                None => kept.push(piece.clone()),
            }
        }
        if lines.is_empty() && kept == *content {
            return;
        }
        data.insert("content".into(), Value::Array(kept));
        if lines.is_empty() {
            return;
        }
        data.insert("recalled".into(), json!(lines));
        for line in lines {
            if !self.recalled_rules.contains(&line) {
                self.recalled_rules.push(line);
            }
        }
    }

    /// A hook gave the agent some text: it is shown under the prompt it came with, or the next one between turns.
    pub(super) fn hook_fed(&mut self, hook: &Fed) {
        let hook = Fed { text: hook.text.chars().take(MAX_OUTPUT_CHARS).collect(), ..hook.clone() };
        // An agent restarted between two prompts runs its session hooks again.
        if self.pending_hooks.contains(&hook) {
            return;
        }
        self.pending_hooks.push(hook);
        if self.busy {
            self.place_hooks();
        }
    }

    /// The hooks waiting for a prompt go under the last one the agent has read.
    pub(super) fn place_hooks(&mut self) {
        if self.pending_hooks.is_empty() {
            return;
        }
        let read = self.rows.iter().rev().find(|row| row.kind == "user" && !self.queued(row)).and_then(|row| row.items.first()).cloned();
        let Some((id, mut item)) = read.and_then(|id| Some((id.clone(), self.items.get(&id)?.clone()))) else { return };
        let mut hooks = item.get("hooks").and_then(Value::as_array).cloned().unwrap_or_default();
        hooks.extend(std::mem::take(&mut self.pending_hooks).into_iter().map(|hook| json!(hook)));
        item.insert("hooks".into(), Value::Array(hooks));
        self.set_item(&id, item);
    }

    /// Prompt `id` shows `typed` (a skill as it was typed) in place of the text sent for it.
    pub fn show_typed(&mut self, id: &str, typed: &str) {
        let Some(mut item) = self.items.get(id).cloned() else { return };
        if let Some(first) = item.get_mut("content").and_then(Value::as_array_mut).and_then(|content| content.first_mut()) {
            first["text"] = json!(typed);
            item.remove("pasteRanges");
            self.set_item(id, item);
        }
    }

    /// The ERRORS lines sent with prompt `id`, with the section each sits under when its file names one.
    pub fn recalled(&mut self, id: &str, lines: &[String], sections: Vec<(String, String)>) {
        if let Some(item) = self.items.get(id).cloned() {
            let mut item = item;
            item.insert("recalled".into(), json!(lines));
            self.set_item(id, item);
        }
        for line in lines {
            if !self.recalled_rules.contains(line) {
                self.recalled_rules.push(line.clone());
            }
        }
        for (rule, section) in sections {
            self.recalled_sections.insert(rule, json!(section));
        }
    }

    /// Items a session kept from a build that stored whole outputs, cut like new ones.
    pub fn trim_outputs(&mut self) {
        self.items.values_mut().for_each(item::trim_outputs);
    }

    /// Adds or updates one provider item, grouping tools into the activity row under the last prompt.
    pub fn show(&mut self, source: &Object) {
        let mut data = source.clone();
        item::trim_outputs(&mut data);
        self.strip_recalled(&mut data);
        capabilities::typed_skill(&mut data);
        if text(&data, "type") == Some("agentMessage") && !data.contains_key("provider") {
            data.insert("provider".into(), json!(self.provider_label));
        }
        let (Some(id), Some(kind)) = (text(&data, "id").map(str::to_owned), text(&data, "type").map(str::to_owned)) else { return };
        if let Some(existing) = self.items.get(&id) {
            for key in ["sentAt", "endedTurn", "turnSeconds", "recalled", "hooks", super::done_check::CHECKED] {
                if let Some(value) = existing.get(key).filter(|_| !source.contains_key(key)) {
                    data.insert(key.into(), value.clone());
                }
            }
            if existing.get("content") == data.get("content") && let Some(ranges) = existing.get("pasteRanges") {
                data.insert("pasteRanges".into(), ranges.clone());
            }
            self.set_item(&id, data);
            return;
        }
        if kind == "userMessage" {
            let client = text(&data, "clientId").unwrap_or(&id).to_owned();
            if self.seen.contains(&id) || self.seen.contains(&client) {
                return;
            }
            self.seen.insert(id.clone());
            self.seen.insert(client);
        }
        if HIDDEN_ITEMS.contains(&kind.as_str()) {
            return;
        }
        let title = item::title(&data);
        let failed = item::failed(&data);
        self.set_item(&id, data.clone());
        let unread = self.rows.iter().rposition(|row| !(row.kind == "user" && self.queued(row))).map_or(0, |index| index + 1);
        if unread < self.rows.len() {
            self.group = (unread > 0 && self.rows[unread - 1].kind == "activity").then(|| self.rows[unread - 1].id.clone());
        }
        let debate = kind == item::DEBATE_ROUND || kind == "commandExecution" && item::debate_scripts().any(|script| text(&data, "command").unwrap_or_default().contains(script));
        if OWN_ROW_ITEMS.contains(&kind.as_str()) || debate {
            self.group = None;
            let row_kind = match kind.as_str() {
                "userMessage" => "user",
                _ if debate => "debate",
                _ => "assistant",
            };
            self.insert_row(unread, row_kind, vec![id]);
            return;
        }
        match self.group.clone().and_then(|group| self.rows.iter().position(|row| row.id == group)) {
            Some(index) => {
                self.rows[index].items.push(id);
                let row = self.rows[index].id.clone();
                self.dirty_rows.insert(row);
            }
            None => self.group = Some(self.insert_row(unread, "activity", vec![id])),
        }
        if self.busy && !failed {
            self.status = format!("Working: {}", title.chars().take(STATUS_TITLE_CHARS).collect::<String>());
        }
    }

    /// The rounds its agent ran with other models since the last event, each a row of its own whatever became of the
    /// command's output.
    pub(super) fn show_rounds(&mut self) {
        for round in fleet::take_rounds(&self.fleet_context_file) {
            self.show(json!({"id": new_id(), "type": item::DEBATE_ROUND, "text": round}).as_object().expect("an object literal"));
        }
    }

    pub(super) fn update_subagents(&mut self, item: &Object) {
        match text(item, "type") {
            Some("subAgentActivity") => {
                let Some(id) = text(item, "agentThreadId") else { return };
                match text(item, "kind") {
                    Some("started") => { self.item_subagents.insert(id.to_owned()); }
                    Some("completed" | "interrupted") => { self.item_subagents.remove(id); }
                    _ => {}
                }
            }
            Some("collabAgentToolCall") => {
                for (id, agent) in item.get("agentsStates").and_then(Value::as_object).into_iter().flatten() {
                    match agent["status"].as_str() {
                        Some("pendingInit" | "running") => { self.item_subagents.insert(id.clone()); }
                        Some("completed" | "interrupted" | "errored" | "shutdown" | "notFound") => { self.item_subagents.remove(id); }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn queued(&self, row: &Row) -> bool {
        row.items.first().and_then(|id| self.items.get(id)).is_some_and(|item| item.get("queued") == Some(&Value::Bool(true)))
    }

    /// Appends streamed text into the items it belongs to.
    pub fn flush(&mut self) {
        for (id, delta) in std::mem::take(&mut self.deltas) {
            let Some(item) = self.items.get_mut(&id) else { continue };
            let key = if text(item, "type") == Some("commandExecution") { "aggregatedOutput" } else { "text" };
            let mut joined = text(item, key).unwrap_or_default().to_owned() + &delta;
            if key == "aggregatedOutput" {
                let extra = joined.chars().count().saturating_sub(MAX_OUTPUT_CHARS);
                joined = joined.chars().skip(extra).collect();
            }
            item.insert(key.into(), json!(joined));
            self.dirty_items.insert(id);
        }
    }
}
