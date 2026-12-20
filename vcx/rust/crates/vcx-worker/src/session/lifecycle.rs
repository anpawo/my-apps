//! The agent behind the session: opened on a thread, lost, or recovered from a checkpoint.

use super::{RECOVERED_NOTICE, Effect, Interrupt, Object, Session, text};
use serde_json::{Value, json};
use vcx_config::provider::ContextWindow;

impl Session {
    fn instruction_sources(&mut self, result: &Object) {
        let sources: Vec<String> = result.get("instructionSources").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
        if !sources.is_empty() {
            self.capabilities.instructions = sources;
        }
    }

    /// An adapter's agent stopped: on purpose (`ended`), or crashed, with why and its log's last error line, to restart.
    pub fn agent_stopped(&mut self, params: &Object) -> Vec<Effect> {
        self.clear_retry_notice();
        let ended = params.get("ended") == Some(&Value::Bool(true));
        self.ended(false);
        if params.contains_key("reason") && !ended {
            self.lost(false);
            return vec![Effect::Crashed(params.clone())];
        }
        let mut message = self.error_message(params);
        if let Some(line) = text(params, "line") {
            message = format!("{message} Last error: {line}");
        }
        self.notice_linked(&message, text(params, "log"));
        self.lost(ended);
        Vec::new()
    }

    /// How the agent's process ended, an `ended` line of the trace (so of the archive's `events`): clean only when VCX
    /// closed it; a TERM or HUP from anyone else (a `kill`, a shutdown) is not.
    pub fn ended(&self, clean: bool) {
        if self.closing && !clean {
            return;
        }
        self.trace("ended", json!({"clean": clean}));
    }

    /// The agent ended: the session cannot work until it is reopened.
    pub fn disconnected(&mut self, reason: &str, ended: bool) {
        self.notice(reason);
        self.lost(ended);
    }

    fn lost(&mut self, ended: bool) {
        self.needs_attention = !ended;
        self.lost_connection = !ended;
        self.ready = false;
        self.busy = false;
        self.background_tasks = 0;
        self.background_list.clear();
        self.item_subagents.clear();
        self.turn_id = None;
        self.interrupt = Interrupt::Waiting;
        self.status = if ended { "Ended" } else { "Disconnected" }.into();
        self.permissions.clear();
    }

    /// The thread is open: its history, if resumed, becomes the transcript; `keep_rows` keeps the transcript, as when
    /// another agent takes the conversation over.
    pub fn opened(&mut self, result: &Object, history: &[Value], keep_rows: bool) {
        self.flush();
        if !keep_rows {
            for row in std::mem::take(&mut self.rows) {
                for item in row.items {
                    self.items.remove(&item);
                }
            }
            self.seen.clear();
        }
        self.order_dirty = true;
        self.needs_attention = false;
        self.group = None;
        let thread = result.get("thread").and_then(Value::as_object);
        self.thread_id = thread.and_then(|thread| text(thread, "id")).map(str::to_owned);
        self.native_history_path = thread.and_then(|thread| text(thread, "path")).map(str::to_owned);
        self.conversation_name = thread.and_then(|thread| text(thread, "name")).map(str::to_owned);
        self.turn_id = None;
        self.busy = false;
        self.stop_requested = false;
        self.interrupt = Interrupt::Waiting;
        self.background_tasks = 0;
        self.background_list.clear();
        self.item_subagents.clear();
        self.planning = false;
        self.model = text(result, "model").unwrap_or(&self.provider_label).to_owned();
        self.archive_service = text(result, "modelProvider").unwrap_or_default().to_owned();
        self.default_effort = text(result, "reasoningEffort").map(str::to_owned).or_else(|| self.configured_effort());
        if let Some(policy) = text(result, "approvalPolicy") {
            let full = result.get("sandbox").and_then(|sandbox| sandbox.get("type")).and_then(Value::as_str) == Some("dangerFullAccess");
            self.active_mode = if policy == "never" && full { "bypass" } else { "ask" }.into();
        }
        self.context.clear();
        self.context_used = None;
        self.context_limit = if matches!(self.provider.facts().context_window, ContextWindow::Remembered) { self.remembered_window(&self.model) } else { None };
        self.instruction_sources(result);
        for turn in history.iter().filter_map(Value::as_object) {
            self.group = None;
            for item in turn.get("items").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object) {
                self.show(item);
            }
            if text(turn, "status") == Some("inProgress") {
                self.turn_id = text(turn, "id").map(str::to_owned);
                self.busy = true;
                self.interrupt = Interrupt::Ready;
            }
        }
        self.ready = true;
        self.status = if self.busy { "Working…" } else { "Ready" }.into();
    }

    /// A conversation reopened cold: what was running is not replayed, the unsent draft comes back.
    pub fn recovered(&mut self, state: &Object) {
        if let Some(Value::Array(draft)) = state.get("draft") {
            let generation = state.get("draftGeneration").and_then(Value::as_i64).unwrap_or(self.draft_generation);
            self.set_draft(draft.clone(), generation);
        }
        self.busy = false;
        self.turn_id = None;
        self.permissions.clear();
        self.active_actions.clear();
        self.needs_attention = self.needs_attention || state.get("interrupted") == Some(&Value::Bool(true));
        if self.needs_attention {
            self.status = "Interrupted".into();
        }
        self.ended(false);
        self.notice(RECOVERED_NOTICE);
    }
}
