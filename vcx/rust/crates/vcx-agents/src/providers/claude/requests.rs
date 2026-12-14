//! The requests a session sends `codex app-server`, answered by Claude.

use super::{Answer, CONTROL_TIMEOUT, ClaudeConnection, failure, history, models, stream, usage};
use crate::Object;
use crate::shape::{obj, text};
use serde_json::{Value, json};
use std::rc::Rc;
use std::time::Duration;

const QUICK_CONTROL_TIMEOUT: Duration = Duration::from_secs(5);
const RELOAD_TIMEOUT: Duration = Duration::from_secs(10);

impl ClaudeConnection {
    pub async fn request(self: &Rc<Self>, method: &str, params: Value, _timeout: Duration) -> Answer {
        let params = obj(Some(&params));
        match method {
            "initialize" => Ok(json!({})),
            "thread/start" => {
                *self.developer_instructions.borrow_mut() = text(&params, "developerInstructions").unwrap_or_default().to_owned();
                self.stream.borrow_mut().mode = mode(text(&params, "approvalPolicy"));
                self.thread_answer()
            }
            "thread/resume" => self.resume(&params).await,
            "thread/turns/list" => Ok(json!({"data": self.turns()})),
            "thread/list" => Ok(json!({})),
            "model/list" => Ok(json!({"data": models::model_list(&self.catalog().await?)})),
            "vcx/catalog" => self.loaded().await,
            "account/rateLimits/read" => self.limits().await,
            "turn/start" | "turn/steer" => self.turn(method == "turn/steer", &params).await,
            "turn/interrupt" => self.interrupt(),
            "vcx/sendNow" => self.send_now(&params).await,
            "vcx/mode" => self.change_mode(&params).await,
            "vcx/unsend" => self.unsend(&params).await,
            "thread/compact/start" => Err(failure("Claude manages context compaction automatically.")),
            "review/start" => Err(failure("Ask Claude to review your changes in a message.")),
            _ => Err(failure(format!("Unsupported Claude action: {method}"))),
        }
    }

    fn thread_answer(&self) -> Answer {
        let stream = self.stream.borrow();
        Ok(json!({"thread": {"id": stream.thread}, "model": stream.model}))
    }

    fn turns(&self) -> Vec<Value> {
        let stream = self.stream.borrow();
        let transcript = history::read(stream.session_id(), &self.options.paths.config).unwrap_or_default();
        history::turns(&transcript, &stream.thread, &stream.initial_directory, self.options.paths.clone())
    }

    async fn resume(&self, params: &Object) -> Answer {
        if let Some(instructions) = text(params, "developerInstructions") {
            *self.developer_instructions.borrow_mut() = instructions.to_owned();
        }
        if let Some(approval) = text(params, "approvalPolicy") {
            self.stream.borrow_mut().mode = mode(Some(approval));
        }
        let id = text(params, "threadId").ok_or_else(|| failure("Missing Claude conversation ID."))?.to_owned();
        if let Some(model) = text(params, "model") {
            if self.running() {
                let settings = match params.get("effort") {
                    Some(effort) => json!({"subtype": "apply_flag_settings", "settings": {"model": model, "effortLevel": effort}}),
                    None => json!({"subtype": "set_model", "model": model}),
                };
                self.control_result(settings, CONTROL_TIMEOUT).await?;
            }
            self.stream.borrow_mut().model = model.to_owned();
        }
        self.stream.borrow_mut().thread = id;
        self.resumed.set(true);
        self.thread_answer()
    }

    /// What Claude has loaded, its skills and MCP servers read again.
    async fn loaded(self: &Rc<Self>) -> Answer {
        let mut result = self.catalog().await?;
        // An asleep claude keeps the lists it last read rather than waking up for a menu.
        if !self.running() {
            return Ok(Value::Object(result));
        }
        // initialize lists skills as at launch; reload_skills rereads only the user's and project's from disk.
        if let Ok(fresh) = self.control_result(json!({"subtype": "reload_skills"}), RELOAD_TIMEOUT).await {
            if let Some(skills) = fresh.get("skills").and_then(Value::as_array) {
                let commands = result.get("commands").and_then(Value::as_array).cloned().unwrap_or_default();
                result.insert("commands".into(), stream::reloaded_commands(&commands, skills).into());
                self.stream.borrow_mut().metadata = Some(result.clone());
            }
        }
        let servers = match self.control_result(json!({"subtype": "mcp_status"}), RELOAD_TIMEOUT).await {
            Ok(status) => status.get("mcpServers").or_else(|| status.get("mcp_servers")).cloned().unwrap_or(Value::Null),
            Err(error) => json!([{"name": "MCP status", "status": error.message}]),
        };
        result.insert("mcp_servers".into(), servers);
        Ok(Value::Object(result))
    }

    async fn limits(&self) -> Answer {
        if self.options.environment.iter().flatten().any(|(key, _)| key == vcx_config::provider::claude::TOKEN_VARIABLE) {
            return Err(failure("Usage unavailable: this account runs on a token."));
        }
        let usage = usage::read_usage(self.options.profile.as_deref(), &self.options.paths.config).await.map_err(failure)?;
        Ok(json!({"rateLimits": usage::rate_limits(&usage).map_err(failure)?}))
    }

    fn interrupt(self: &Rc<Self>) -> Answer {
        {
            let mut stream = self.stream.borrow_mut();
            stream.stopped = true;
            stream.sending_now = false;
        }
        self.first_event.set(self.first_event.get() + 1);
        self.control(json!({"subtype": "interrupt"}))?;
        self.watch_stop();
        Ok(json!({}))
    }

    async fn send_now(&self, params: &Object) -> Answer {
        self.stream.borrow_mut().sending_now = true;
        let request = json!({"subtype": "interrupt", "send_now": true, "message_uuid": text(params, "id").unwrap_or_default()});
        let result = self.control_result(request, QUICK_CONTROL_TIMEOUT).await;
        // "delivering": the turn takes the prompt in and goes on; only "stopped" ends it with a result to absorb.
        if result.as_ref().map_or(true, |result| text(result, "send_now") != Some("stopped")) {
            self.stream.borrow_mut().sending_now = false;
        }
        result.map(Value::Object)
    }

    async fn change_mode(&self, params: &Object) -> Answer {
        let value: String = if text(params, "mode") == Some("bypass") { "bypass" } else { "ask" }.into();
        let native = if value == "bypass" { "bypassPermissions" } else { "default" };
        let mut result = Object::new();
        if self.running() {
            result = self.control_result(json!({"subtype": "set_permission_mode", "mode": native}), CONTROL_TIMEOUT).await?;
            if let Some(metadata) = self.stream.borrow_mut().metadata.as_mut() {
                metadata.insert("current_permission_mode".into(), native.into());
            }
        }
        self.stream.borrow_mut().mode = value;
        Ok(Value::Object(result))
    }

    /// Claude drops a prompt only while it waits in its queue; once the turn took it in, it answers cancelled: false.
    async fn unsend(&self, params: &Object) -> Answer {
        let id = text(params, "id").ok_or_else(|| failure("Missing message ID."))?.to_owned();
        let result = self.control_result(json!({"subtype": "cancel_async_message", "message_uuid": id}), QUICK_CONTROL_TIMEOUT).await?;
        if result.get("cancelled") == Some(&Value::Bool(true)) {
            let mut stream = self.stream.borrow_mut();
            stream.pending_users.retain(|pending| *pending != id);
            stream.notes.remove(&id);
        }
        Ok(Value::Object(result))
    }
}

fn mode(approval: Option<&str>) -> String {
    if approval == Some("never") { "bypass" } else { "ask" }.into()
}
