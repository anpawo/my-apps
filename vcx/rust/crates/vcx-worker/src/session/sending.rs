//! What the user sends: prompts, stops and answers to the agent's questions.

use super::{Interrupt, Object, Outgoing, Permission, SendNow, Session, approval_policy, delivery, new_id};
use crate::{draft, question, recall, rephrase};
use serde_json::{Value, json};

impl Session {
    /// Shows a prompt and builds its request, or tells why it cannot go (`None`, with a notice when the user must know).
    /// A `retry` sends a prompt already shown again, to a fallback account: no new row, the draft untouched.
    pub fn begin_send(&mut self, text: &str, images: &[String], expected_draft: Option<Vec<Value>>, expected_generation: Option<i64>, retry: bool) -> Option<Outgoing> {
        self.trace_prompt(text, images.len(), retry);
        if !self.ready || self.changing {
            if !self.ready {
                self.notice("Not connected. Use /reconnect or /provider to continue. Your draft has been kept.");
            }
            return None;
        }
        if text.trim().is_empty() && images.is_empty() {
            return None;
        }
        if self.busy && self.turn_id.is_none() {
            self.notice("The current turn is still starting. Your draft has been kept.");
            return None;
        }
        let saved_draft = expected_draft.unwrap_or_else(|| self.draft.clone());
        let generation = expected_generation.unwrap_or(self.draft_generation);
        let was_busy = self.busy;
        let id = new_id();
        let mut content: Vec<Value> = if text.is_empty() { Vec::new() } else { vec![json!({"type": "text", "text": text})] };
        content.extend(images.iter().map(|path| json!({"type": "localImage", "path": path})));
        let sent_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |elapsed| elapsed.as_secs_f64());
        self.seen.insert(id.clone());
        self.deliveries.insert(id.clone(), delivery::Delivery::Sending);
        self.group = None;
        if !retry {
            let mut item = json!({"id": id, "type": "userMessage", "content": content, "sentAt": sent_at}).as_object().cloned().unwrap_or_default();
            let pastes = draft::paste_ranges(text, &saved_draft);
            if !pastes.is_empty() {
                item.insert("pasteRanges".into(), json!(pastes));
            }
            self.set_item(&id, item);
            let index = self.rows.len();
            self.insert_row(index, "user", vec![id.clone()]);
            if self.draft_generation == generation && self.draft == saved_draft {
                self.set_draft(Vec::new(), self.draft_generation);
            }
        }
        if !was_busy {
            self.active_actions.clear();
            self.turn_prompt = (!retry).then(|| id.clone());
            self.stop_requested = false;
            self.stop_source = None;
            self.interrupt = Interrupt::Waiting;
        }
        self.pending_input = match self.pending_input.take().filter(|_| was_busy) {
            Some((previous, mut earlier)) => {
                earlier.extend(images.iter().cloned());
                Some((format!("{previous}\n\nAdditional guidance: {text}"), earlier))
            }
            None => Some((text.to_owned(), images.to_vec())),
        };
        self.busy = true;
        self.needs_attention = false;
        self.status = if was_busy { "Sending guidance…" } else { "Working…" }.into();
        self.place_hooks();
        let params = self.turn_params(&id, content.clone(), was_busy);
        Some(Outgoing { id, method: if was_busy { "turn/steer" } else { "turn/start" }, params, was_busy, saved_draft, content })
    }

    /// After an account switch, the prompt already in the chat goes to the
    /// account just switched to, on its thread and with its model.
    pub fn resume_send(&mut self, outgoing: &mut Outgoing) {
        self.busy = true;
        self.status = "Working…".into();
        outgoing.params = self.turn_params(&outgoing.id, outgoing.content.clone(), outgoing.was_busy);
    }

    fn turn_params(&self, id: &str, mut content: Vec<Value>, was_busy: bool) -> Value {
        let typed = content.iter().filter_map(|piece| piece["text"].as_str()).collect::<Vec<_>>().join("\n");
        if let Some(note) = rephrase::note(&typed) {
            content.push(json!({"type": "text", "text": note}));
        }
        if !self.injected_context.is_empty() {
            content.insert(0, json!({"type": "text", "text": self.injected_context}));
        }
        if let Some(project) = &self.project_note {
            content.push(json!({"type": "text", "text": recall::project_note(project)}));
        }
        let mut params = json!({"threadId": self.thread_id.clone().unwrap_or_default(), "input": content, "clientUserMessageId": id});
        if was_busy {
            params["expectedTurnId"] = json!(self.turn_id);
        } else {
            params["cwd"] = json!(self.cwd);
            if let Some(effort) = &self.effort {
                params["effort"] = json!(effort);
            }
            if self.provider.facts().features.turn_modes {
                let effort = self.effort.clone().or_else(|| self.default_effort.clone());
                params["collaborationMode"] = json!({"mode": if self.planning { "plan" } else { "default" }, "settings": {"model": self.model, "reasoning_effort": effort, "developer_instructions": null}});
                // Codex takes a new mode with a turn and keeps it for the turns after.
                if self.mode_override {
                    let bypass = self.active_mode == "bypass";
                    params["approvalPolicy"] = json!(approval_policy(&self.active_mode));
                    params["sandboxPolicy"] = if bypass { json!({"type": "dangerFullAccess"}) } else { json!({"type": "workspaceWrite", "writableRoots": [], "networkAccess": false, "excludeTmpdirEnvVar": false, "excludeSlashTmp": false}) };
                }
            }
        }
        params
    }

    pub fn send_succeeded(&mut self, id: &str, result: &Value) {
        self.confirm_delivery(id);
        if self.busy && self.turn_id.is_none() {
            self.turn_id = result.get("turn").and_then(|turn| turn.get("id")).and_then(Value::as_str).map(str::to_owned);
        }
    }

    /// Codex can acknowledge turn/start before it accepts interrupts for that turn.
    pub fn begin_stop(&mut self, source: &str) -> Option<(String, String)> {
        if !self.busy || self.interrupt == Interrupt::Sent {
            return None;
        }
        if !self.stop_requested {
            self.stop_source = Some(source.to_owned());
        }
        self.stop_requested = true;
        if let Some(turn) = self.turn_id.as_ref().filter(|_| self.interrupt == Interrupt::Ready) {
            self.interrupt = Interrupt::Sent;
            self.status = "Stopping…".into();
            Some((self.thread_id.clone().unwrap_or_default(), turn.clone()))
        } else {
            self.status = "Stopping when the turn starts…".into();
            None
        }
    }

    pub fn stop_failed(&mut self, thread: &str, turn: &str, error: &str) {
        if self.interrupt == Interrupt::Sent && self.thread_id.as_deref() == Some(thread) && self.turn_id.as_deref() == Some(turn) {
            self.interrupt = Interrupt::Ready;
            self.stop_requested = false;
            self.stop_source = None;
            self.status = "Working…".into();
            self.notice(error);
        }
    }

    pub fn take_permission(&mut self, rpc_id: &Value, method: &str) -> Option<Permission> {
        let index = self.permissions.iter().position(|permission| permission.method == method && permission.rpc_id == *rpc_id)?;
        Some(self.permissions.remove(index))
    }

    /// A question he answered or dismissed stays in the chat, above the prompts still waiting to be read.
    pub fn answered(&mut self, permission: &Permission, result: &Object) {
        if permission.method != question::ASKED_METHOD {
            return;
        }
        let id = new_id();
        let mut data = question::record(&permission.params, result);
        data.insert("id".into(), json!(id));
        self.set_item(&id, data);
        let index = self.rows.iter().rposition(|row| !(row.kind == "user" && self.queued(row))).map_or(0, |index| index + 1);
        self.insert_row(index, question::ANSWERED_ROW, vec![id]);
    }

    /// The agent dropped a queued prompt: it leaves the chat, and the guidance it added to the turn's input goes too.
    pub fn unsent(&mut self, id: &str) {
        let content = self.items.get(id).and_then(|item| item.get("content")).and_then(Value::as_array).cloned().unwrap_or_default();
        let guidance = format!("\n\nAdditional guidance: {}", content.iter().filter_map(|piece| piece.get("text").and_then(Value::as_str)).collect::<String>());
        let images = content.iter().filter(|piece| piece.get("path").is_some()).count();
        if let Some((input, paths)) = self.pending_input.as_mut() {
            if let Some(kept) = input.strip_suffix(&guidance) {
                *input = kept.to_owned();
                paths.truncate(paths.len().saturating_sub(images));
            }
        }
        let rows: Vec<String> = self.rows.iter().filter(|row| row.kind == "user" && row.items.first().map(String::as_str) == Some(id)).map(|row| row.id.clone()).collect();
        for row in rows {
            self.remove_row(&row);
        }
    }

    /// The last prompt, sent during the turn and not yet read, goes now.
    pub fn begin_send_now(&mut self) -> Option<SendNow> {
        let row = self.rows.last().filter(|row| row.kind == "user")?;
        let id = row.items.first().filter(|id| self.busy && self.sending_now.is_none() && self.turn_prompt.as_ref() != Some(*id))?.clone();
        if self.provider.facts().features.send_now {
            return self.queued(row).then_some(SendNow::Queued(id));
        }
        self.sending_now = Some(id);
        Some(SendNow::Interrupt)
    }

    /// The turn/start that answers `prompt`, already in the agent's thread, once the turn Shift+Return stopped ended.
    pub fn continue_with(&mut self, prompt: &str) -> Option<Value> {
        let thread = self.thread_id.clone().filter(|_| self.ready && !self.busy && !self.changing)?;
        self.busy = true;
        self.turn_prompt = Some(prompt.to_owned());
        self.active_actions.clear();
        self.status = "Working…".into();
        let mut params = json!({"threadId": thread, "input": [], "cwd": self.cwd});
        if let Some(effort) = &self.effort {
            params["effort"] = json!(effort);
        }
        Some(params)
    }

    pub fn continue_failed(&mut self, message: &str) {
        self.busy = false;
        self.needs_attention = true;
        self.status = "Send failed".into();
        self.notice(&format!("Prompt was not sent: {message}"));
    }
}
