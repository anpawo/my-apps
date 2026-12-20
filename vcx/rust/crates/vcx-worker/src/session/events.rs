//! What the agent sends: its events and its requests, and how a turn ends.

use super::{Effect, Interrupt, OWN_ROW_ITEMS, Object, Permission, RECONNECTING, RESTORED_DRAFT_LEAP, Session, grouped, new_id, text};
use crate::{draft, question};
use serde_json::{Value, json};
use vcx_agents::protocol::usage_limit;
use vcx_agents::{Event, Kind, Stream, TurnStatus};
use vcx_config::provider::Subagents;

const ASKED_REQUESTS: [&str; 3] = ["item/tool/requestUserInput", "item/commandExecution/requestApproval", "item/fileChange/requestApproval"];
const WEBSOCKET_FALLBACK: &str = "Falling back from WebSockets to HTTPS transport";
const STATUS_EVENTS: [&str; 6] = ["vcx/model", "vcx/context", "vcx/tokens", "vcx/catalog", "vcx/backgroundTasks", "vcx/userQueue"];

impl Session {
    /// Applies an agent request: a question or an approval waits for the frontend, anything else is declined.
    pub fn request(&mut self, id: Value, method: &str, params: &Object) -> Vec<Effect> {
        if text(params, "threadId").is_some_and(|thread| Some(thread) != self.thread_id.as_deref()) {
            return Vec::new();
        }
        if method == "item/tool/call" && text(params, "tool") == Some(question::TOOL) {
            let Some(params) = question::questions(params) else { return vec![Effect::Respond { id, result: question::refused() }] };
            self.permissions.push(Permission { id: new_id(), rpc_id: id, method: question::ASKED_METHOD.to_owned(), params });
            return Vec::new();
        }
        if !ASKED_REQUESTS.contains(&method) {
            self.notice(&format!("Unsupported request declined: {method}"));
            return vec![Effect::Decline { id, method: method.to_owned() }];
        }
        let mut params = params.clone();
        if method == "item/fileChange/requestApproval" {
            let changes = text(&params, "itemId").and_then(|item| self.items.get(item)).and_then(|item| item.get("changes")).cloned();
            params.insert("changes".into(), changes.unwrap_or(Value::Null));
        }
        self.permissions.push(Permission { id: new_id(), rpc_id: id, method: method.to_owned(), params });
        Vec::new()
    }

    pub fn event(&mut self, event: &Event) -> Vec<Effect> {
        if event.thread_id.as_ref().is_some_and(|thread| Some(thread) != self.thread_id.as_ref()) {
            return Vec::new();
        }
        let (method, params) = (event.method(), event.params());
        if method == "vcx/limit" {
            return vec![Effect::Limit(params.get("limit").and_then(Value::as_object).cloned().unwrap_or_default())];
        }
        if matches!(event.kind, Kind::ItemStarted { .. } | Kind::ItemCompleted { .. } | Kind::Delta { .. } | Kind::TurnStarted { .. } | Kind::TurnCompleted { .. }) {
            self.clear_retry_notice();
        }
        if ["error", "vcx/error", "vcx/disconnected"].contains(&method) && usage_limit(params) && self.busy && !self.stop_requested {
            self.clear_retry_notice();
            return vec![Effect::Limit(params.clone())];
        }
        let turn = params.get("turn").and_then(Value::as_object);
        if matches!(event.kind, Kind::TurnCompleted { .. }) && !self.stop_requested && turn.is_some_and(usage_limit) {
            return vec![Effect::Limit(turn.cloned().unwrap_or_default())];
        }
        let mut effects = Vec::new();
        match &event.kind {
            Kind::ItemStarted { item } => self.item_moved(item, true),
            Kind::ItemCompleted { item } => {
                self.item_moved(item, false);
                effects.extend(self.followed_cd(item));
            }
            Kind::Delta { item_id, delta, stream } => {
                if !self.items.contains_key(item_id) {
                    let kind = if *stream == Stream::Plan { "plan" } else { "agentMessage" };
                    self.show(json!({"id": item_id, "type": kind, "text": ""}).as_object().expect("an object literal"));
                }
                self.deltas.push((item_id.clone(), delta.clone()));
            }
            Kind::TurnStarted { turn_id } => {
                self.turn_id = turn_id.clone();
                if self.interrupt == Interrupt::Waiting {
                    self.interrupt = Interrupt::Ready;
                }
                self.busy = true;
                self.needs_attention = false;
                self.status = "Working…".into();
                if self.stop_requested {
                    effects.push(Effect::Stop);
                }
            }
            Kind::TurnCompleted { status, error, .. } => effects.extend(self.turn_ended(status, error.as_deref(), turn)),
            Kind::Error { will_retry: true, .. } => {
                let message = params.get("error").and_then(Value::as_object).and_then(|error| text(error, "message")).unwrap_or(RECONNECTING).to_owned();
                self.retry_notice(&message);
            }
            Kind::Error { .. } => {
                self.clear_retry_notice();
                self.notice(&self.error_message(params));
            }
            Kind::Warning { message: Some(message) } if method == "warning" && message.starts_with(WEBSOCKET_FALLBACK) => self.retry_notice(message),
            Kind::Warning { message: Some(message) } if self.provider.facts().quiet_warnings.iter().any(|quiet| message.starts_with(quiet)) => {}
            Kind::Warning { message: Some(message) } => self.notice(message),
            Kind::Warning { message: None } => self.agent_notice("reported a configuration warning."),
            Kind::Compacted => self.notice("Conversation compacted. Earlier messages remain in history."),
            Kind::TokenUsage { total, last, window } => self.tokens_used(*total, *last, *window),
            Kind::RequestResolved { request_id } => self.permissions.retain(|permission| permission.rpc_id.to_string() != request_id.to_string()),
            Kind::HookFed { hook } => self.hook_fed(hook),
            Kind::RateLimits { limits } => effects.extend(self.rate_limits(limits)),
            Kind::Other if method == "vcx/error" => {
                self.clear_retry_notice();
                self.notice(&self.error_message(params));
            }
            Kind::Other if STATUS_EVENTS.contains(&method) => self.agent_status(method, params),
            Kind::Other if method == "vcx/disconnected" => effects.extend(self.agent_stopped(params)),
            Kind::Other if method == "vcx/resumeFailed" => {
                self.ended(false);
                effects.push(Effect::ResumeFailed);
            }
            Kind::Other if method == "vcx/apiRetry" => {
                if params.get("done") == Some(&Value::Bool(true)) {
                    self.retry_attempt = None;
                } else {
                    let delay = params.get("delay").and_then(Value::as_f64).unwrap_or_default() / 1000.0;
                    self.retry_attempt = Some(crate::fallback::now() + delay);
                    effects.push(Effect::Offline("an API retry"));
                }
            }
            Kind::Other => {}
        }
        effects
    }

    /// An item as its start or its end gives it.
    fn item_moved(&mut self, item: &Object, started: bool) {
        if self.provider.facts().subagents == Subagents::Items {
            self.update_subagents(item);
        }
        let mut data = item.clone();
        if let Some(id) = text(item, "id").filter(|_| !OWN_ROW_ITEMS.contains(&text(item, "type").unwrap_or_default())) {
            if started {
                if !self.active_actions.iter().any(|action| action == id) {
                    self.active_actions.push(id.to_owned());
                }
                data.insert("status".into(), json!("inProgress"));
            } else {
                self.active_actions.retain(|action| action != id);
            }
        }
        self.flush();
        self.show(&data);
        if text(&data, "type") == Some("userMessage") {
            if let Some(id) = text(&data, "clientId").or_else(|| text(&data, "id")) {
                self.confirm_delivery(id);
            }
            self.place_hooks();
        }
        if !started {
            self.show_rounds();
            let id = text(item, "id").unwrap_or_default().to_owned();
            self.deltas.retain(|(item, _)| *item != id);
            self.note_edits(item);
        }
    }

    /// What follows a turn: the prompt waiting on it, the folder it left the session in, and another try after a
    /// dropped connection or a rate limit.
    fn turn_ended(&mut self, status: &TurnStatus, error: Option<&str>, turn: Option<&Object>) -> Vec<Effect> {
        let mut effects = Vec::new();
        self.show_rounds();
        let interrupted = *status == TurnStatus::Interrupted;
        let restarting = std::mem::take(&mut self.retry_stopped) && interrupted;
        self.retry_attempt = None;
        self.resume_when_back = false;
        effects.extend(self.turn_completed(status, error, restarting));
        let moved = self.turn_moved();
        effects.extend(self.edited_elsewhere().or(moved));
        if *status == TurnStatus::Completed && error.is_none() && std::mem::take(&mut self.answer_route) && self.cwd == "/" {
            effects.push(Effect::RouteByAnswer);
        }
        if *status == TurnStatus::Completed && error.is_none() && let Some(prompt) = self.done_check() {
            effects.push(Effect::CheckDone(prompt));
        }
        if restarting {
            effects.push(Effect::KeepGoing);
        }
        if !self.needs_attention {
            self.auto_resumes = 0;
        } else if !interrupted && turn.is_some_and(crate::fallback::rate_limited) {
            effects.push(Effect::RateLimited);
        } else if !interrupted && self.auto_resumes < crate::fallback::NETWORK_RESUMES && turn.is_some_and(crate::fallback::network_dropped) {
            self.resume_when_back = true;
            effects.push(Effect::Offline("a dropped connection"));
        }
        effects
    }

    /// The tokens of the conversation, and of its last request against the window.
    fn tokens_used(&mut self, total: Option<i64>, last: Option<i64>, window: Option<i64>) {
        if let Some(total) = total {
            self.tokens = format!("{} total", grouped(total));
        }
        if let (Some(used), Some(limit)) = (last, window.filter(|limit| *limit > 0)) {
            self.context = format!("{}% context", (used as f64 / limit as f64 * 100.0).round() as i64);
        }
        self.context_used = last;
        if let Some(limit) = window.filter(|limit| *limit > 0) {
            self.context_limit = Some(limit);
        }
    }

    /// When the question this turn answers left the composer; a prompt from before a resume has no time.
    fn prompt_sent_at(&self) -> Option<f64> {
        let asked = self.rows.iter().rev().find(|row| row.kind == "user")?;
        asked.items.iter().find_map(|id| self.items.get(id)?.get("sentAt")?.as_f64())
    }

    /// `restarting`: the step was stopped to restart on a live network, which needs no notice. Gives the prompt
    /// Shift+Return stopped the turn for.
    fn turn_completed(&mut self, status: &TurnStatus, error: Option<&str>, restarting: bool) -> Option<Effect> {
        self.flush();
        self.turn_id = None;
        self.busy = false;
        self.stop_requested = false;
        self.interrupt = Interrupt::Waiting;
        // Codex sends no item/completed for a command its stopped turn cut short; Claude reports it failed.
        let running = std::mem::take(&mut self.active_actions);
        for id in running.into_iter().filter(|_| *status != TurnStatus::Completed) {
            if let Some(data) = self.items.get_mut(&id).filter(|data| data.get("status").and_then(Value::as_str) == Some("inProgress")) {
                data.insert("status".into(), json!("failed"));
                self.dirty_items.insert(id);
            }
        }
        if *status == TurnStatus::Completed {
            let last = self.rows.iter().rev().find(|row| row.kind == "assistant" || row.kind == "user");
            if let Some(item) = last.filter(|row| row.kind == "assistant").and_then(|row| row.items.last()).cloned() {
                let seconds = self.prompt_sent_at().map(|sent| (crate::fallback::now() - sent).max(0.0).round());
                if let Some(data) = self.items.get_mut(&item) {
                    data.insert("endedTurn".into(), json!(true));
                    if let Some(seconds) = seconds {
                        data.insert("turnSeconds".into(), json!(seconds));
                    }
                    self.dirty_items.insert(item);
                }
            }
        }
        self.permissions.clear();
        self.pending_input = None;
        let asked = self.stop_source.as_deref().is_some_and(|source| source != "Close Session");
        self.needs_attention = if *status == TurnStatus::Interrupted { !asked } else { *status == TurnStatus::Failed || error.is_some() };
        let interrupted = *status == TurnStatus::Interrupted;
        let withdrawn = interrupted && self.stop_source.as_deref() == Some("Escape") && self.withdraw_prompt();
        self.turn_prompt = None;
        if withdrawn {
        } else if interrupted {
            if !restarting && self.sending_now.is_none() {
                let who = self.stop_source.as_ref().map_or("The provider did not report who stopped it.".to_owned(), |source| format!("Stop requested by {source}."));
                self.notice(&format!("Work interrupted. {who} Send a message to continue."));
            }
        } else if self.needs_attention {
            self.notice(error.unwrap_or("Turn failed. Send a message to retry."));
        }
        self.stop_source = None;
        self.status = match (status, self.needs_attention) {
            _ if withdrawn => "Ready",
            (TurnStatus::Interrupted, _) => "Stopped",
            (_, true) => "Failed",
            _ => "Ready",
        }
        .into();
        self.sending_now.take().filter(|_| interrupted).map(Effect::ContinueWith)
    }

    /// Escape before the agent showed anything takes the prompt back into the composer, as Claude Code does.
    fn withdraw_prompt(&mut self) -> bool {
        let Some(row) = self.rows.last().filter(|row| row.kind == "user" && row.items.first() == self.turn_prompt.as_ref()) else { return false };
        let row = row.id.clone();
        let Some(content) = self.turn_prompt.as_ref().and_then(|id| self.items.get(id)).and_then(|item| item.get("content")).and_then(Value::as_array).cloned() else { return false };
        self.remove_row(&row);
        let restored = draft::withdrawn(&content, &self.draft);
        self.set_draft(restored, self.draft_generation + RESTORED_DRAFT_LEAP);
        true
    }
}
