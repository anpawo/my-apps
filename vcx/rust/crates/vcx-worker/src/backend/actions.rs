//! What a window asks of its session.

use super::{Object, SessionBackend, object, text};
use crate::question;
use crate::server::Backend;
use serde_json::{Value, json};
use std::rc::Rc;
use vcx_agents::directory::working_directory;

const MAX_WINDOW_STATE_BYTES: usize = 65_536;
const INTERRUPTING_ACTIONS: [&str; 3] = ["answer", "stop", "checkpoint"];

impl SessionBackend {
    pub(super) async fn run(self: Rc<Self>, action: &str, params: Object) -> Result<Object, String> {
        if !INTERRUPTING_ACTIONS.contains(&action) {
            let mut started = self.started.subscribe();
            let _ = started.wait_for(|started| *started).await;
        }
        if self.closed.get() {
            return Err("This runtime session is closed.".into());
        }
        if self.session.borrow().ready {
            self.recovery.borrow_mut().take();
        }
        if let (Some(Value::Array(draft)), Some(generation)) = (params.get("draft"), params.get("generation").and_then(Value::as_i64)) {
            let mut session = self.session.borrow_mut();
            if generation >= session.draft_generation && generation > self.consumed_generation.get() {
                session.set_draft(draft.clone(), generation);
            }
        }
        let result = match action {
            "checkpoint" => return self.keep_window(&params),
            "send" => return self.send_message(&params).await,
            "linkedReport" => self.linked_report(&params)?,
            "stop" => {
                Rc::clone(&self).stop(text(&params, "source").unwrap_or("Stop command")).await;
                Object::new()
            }
            "sendNow" => {
                Rc::clone(&self).send_waiting_now().await;
                Object::new()
            }
            "unsend" => object(json!({"cancelled": self.unsend(&params).await})),
            "answer" => self.answer(&params)?,
            "command" => Rc::clone(&self).command(text(&params, "text").ok_or("Invalid command payload.")?).await?,
            "setModel" => {
                let model = text(&params, "model").ok_or_else(|| self.model_unavailable())?;
                self.set_model(model, text(&params, "effort")).await?;
                Object::new()
            }
            "moveDirectory" => {
                let path = text(&params, "path").and_then(|path| working_directory(path, "/")).ok_or("Directory does not exist.")?;
                if self.session.borrow().cwd != path {
                    let moved = self.session.borrow_mut().move_directory(&path);
                    self.run_effects(vec![moved]);
                }
                Object::new()
            }
            "refreshProviders" => {
                Rc::clone(&self).refresh_provider_catalogs().await;
                Object::new()
            }
            "searchSaved" => {
                self.search_saved(text(&params, "query").ok_or("Invalid search payload.")?).await;
                Object::new()
            }
            "refreshCatalog" => {
                self.refresh_catalog().await;
                Object::new()
            }
            "refreshUsage" => {
                let force = params.get("force").and_then(Value::as_bool).unwrap_or(true);
                let backend = Rc::clone(&self);
                self.detach(async move { backend.refresh_usage(force).await });
                Object::new()
            }
            "refreshRepository" => {
                self.detach(Rc::clone(&self).refresh_repository());
                Object::new()
            }
            "refreshCapabilities" => {
                Rc::clone(&self).refresh_repository().await;
                self.refresh_capabilities().await;
                Object::new()
            }
            "switchThread" => {
                let success = self.switch_thread(text(&params, "id"), params.get("fromCommand").and_then(Value::as_bool).unwrap_or(false)).await;
                object(json!({"success": success}))
            }
            "close" => return self.close_for_good().await,
            _ => return Err("Unknown runtime action.".into()),
        };
        self.publish();
        Ok(result)
    }

    /// The window's own state, saved with the draft.
    fn keep_window(self: &Rc<Self>, params: &Object) -> Result<Object, String> {
        if let Some(state) = params.get("windowState").filter(|state| state.is_object()) {
            if serde_json::to_vec(state).map_or(usize::MAX, |data| data.len()) > MAX_WINDOW_STATE_BYTES {
                return Err("Window state is too large.".into());
            }
            *self.window_state.borrow_mut() = state.clone();
        }
        self.save_checkpoint()?;
        self.schedule();
        Ok(Object::new())
    }

    /// A prompt from the composer: a `/command` of VCX runs as one, anything else goes to the agent.
    async fn send_message(self: Rc<Self>, params: &Object) -> Result<Object, String> {
        let (Some(text), Some(Value::Array(images))) = (text(params, "text"), params.get("images")) else { return Err("Invalid message payload.".into()) };
        let images: Option<Vec<String>> = images.iter().map(|image| image.as_str().map(str::to_owned)).collect();
        let Some(images) = images else { return Err("Invalid message payload.".into()) };
        let skill = self.skill(text);
        if text.starts_with('/') && images.is_empty() && skill.is_none() {
            self.session.borrow().trace_prompt(text, 0, false);
            return Box::pin(Rc::clone(&self).run("command", object(json!({"text": text})))).await;
        }
        let draft = params.get("draft").and_then(Value::as_array).cloned();
        let generation = params.get("generation").and_then(Value::as_i64);
        let result = match skill {
            Some(skill) => Rc::clone(&self).send_as(&skill.text.clone(), &images, draft, generation, false, Some(skill)).await?,
            None => Rc::clone(&self).send_as(text, &images, draft, generation, false, None).await?,
        };
        self.publish();
        Ok(result)
    }

    fn linked_report(&self, params: &Object) -> Result<Object, String> {
        let (Some(source), Some(report), Some(name), Some(body)) = (text(params, "source"), text(params, "report"), text(params, "name"), text(params, "text")) else {
            return Err("Invalid linked session report.".into());
        };
        let updated = self.session.borrow_mut().linked_report(source, report, name, body);
        if updated {
            self.save();
        }
        Ok(Object::new())
    }

    /// His answer to the agent's approval request or question.
    fn answer(&self, params: &Object) -> Result<Object, String> {
        let (Some(rpc_id), Some(method), Some(Value::Object(result))) = (params.get("rpcID"), text(params, "method"), params.get("result")) else {
            return Err("This approval is no longer pending.".into());
        };
        let permission = self.session.borrow_mut().take_permission(rpc_id, method).ok_or("This approval is no longer pending.")?;
        self.session.borrow_mut().answered(&permission, result);
        let answer = if permission.params.get(question::MARKER) == Some(&json!(true)) { question::answer(&permission.params, result) } else { Value::Object(result.clone()) };
        if let Err(error) = self.agent()?.respond(&permission.rpc_id, answer) {
            self.session.borrow_mut().notice(&format!("Could not send your answer: {error}"));
        }
        Ok(Object::new())
    }

    /// Ends the session: its turn stopped, its conversation archived, its checkpoint removed.
    async fn close_for_good(self: &Rc<Self>) -> Result<Object, String> {
        self.prepare_for_close()?;
        let busy = self.session.borrow().busy;
        if busy {
            Rc::clone(self).stop("Close Session").await;
        }
        {
            let mut session = self.session.borrow_mut();
            session.closing = true;
            session.ended(true);
        }
        // A failed archive keeps the record and its native history in place, so nothing is lost by
        // closing anyway: refusing left a window that could not be quit.
        match self.archive_for_close().await {
            Err(problem) if problem != crate::archive::FAILED => return Err(problem),
            _ => {}
        }
        self.config.store.remove(&self.id).map_err(|error| error.to_string())?;
        self.close();
        Ok(Object::new())
    }
}
