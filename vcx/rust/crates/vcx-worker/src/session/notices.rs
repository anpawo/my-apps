//! The one-line notices the chat shows, and the trace log beside it.

use super::{Object, RECONNECTING, Session, new_id, text};
use serde_json::{Value, json};
use std::path::Path;

impl Session {
    /// The message of an agent's error, inside its `error` object or beside it.
    pub(super) fn error_message(&self, params: &Object) -> String {
        let told = text(params.get("error").and_then(Value::as_object).unwrap_or(params), "message");
        told.map_or_else(|| format!("{} reported an error.", self.provider_label), str::to_owned)
    }

    /// A notice of what the agent did, after its provider's name.
    pub fn agent_notice(&mut self, did: &str) {
        self.notice(&format!("{} {did}", self.provider_label));
    }

    pub fn notice(&mut self, message: &str) {
        self.notice_linked(message, None);
    }

    /// One line of the trace log, with the session's record, thread and folder.
    pub fn trace(&self, kind: &str, mut data: Value) {
        if !self.tracing {
            return;
        }
        if let Some(fields) = data.as_object_mut() {
            fields.insert("record".into(), json!(self.record_id));
            if let Some(thread) = &self.thread_id {
                fields.insert("thread".into(), json!(thread));
            }
            fields.insert("cwd".into(), json!(self.cwd));
        }
        crate::trace::write(Path::new(&self.state_directory), kind, data);
    }

    pub fn trace_prompt(&self, text: &str, images: usize, retry: bool) {
        self.trace("prompt", json!({"text": text, "images": images, "retry": retry, "ready": self.ready, "busy": self.busy}));
    }

    /// A notice that opens `link` (an agent's log) when clicked.
    pub fn notice_linked(&mut self, message: &str, link: Option<&str>) {
        self.trace("notice", json!({"text": message}));
        let id = new_id();
        let mut data = json!({"id": id, "type": "notice", "text": message});
        if let Some(link) = link {
            data["link"] = json!(link);
        }
        self.set_item(&id, data.as_object().cloned().unwrap_or_default());
        let index = self.rows.len();
        self.insert_row(index, "notice", vec![id]);
    }

    /// One notice says the agent retries, updated in place until the agent makes progress again.
    pub(super) fn retry_notice(&mut self, message: &str) {
        self.trace("notice", json!({"text": message}));
        let retry = self.rows.iter().rev().filter_map(|row| row.items.first()).find(|id| self.is_retry(id)).cloned();
        match retry.and_then(|id| Some((self.items.get(&id)?.clone(), id))) {
            Some((mut item, id)) => {
                item.insert("text".into(), json!(message));
                self.set_item(&id, item);
            }
            None => {
                let id = new_id();
                self.set_item(&id, json!({"id": id, "type": "notice", "text": message, "retry": true}).as_object().cloned().unwrap_or_default());
                let index = self.rows.len();
                self.insert_row(index, "notice", vec![id]);
            }
        }
        self.status = RECONNECTING.into();
    }

    pub(super) fn clear_retry_notice(&mut self) {
        if self.status != RECONNECTING {
            return;
        }
        let retries: Vec<String> = self.rows.iter().filter(|row| row.items.first().is_some_and(|id| self.is_retry(id))).map(|row| row.id.clone()).collect();
        for row in retries {
            self.remove_row(&row);
        }
        self.status = "Working…".into();
    }

    fn is_retry(&self, id: &str) -> bool {
        self.items.get(id).is_some_and(|item| item.get("retry") == Some(&Value::Bool(true)))
    }
}
