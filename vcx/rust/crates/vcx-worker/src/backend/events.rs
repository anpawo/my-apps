//! What the agent sends, given to the session, and what the session asks for in return.

use super::{SessionBackend, carry, object};
use crate::fallback;
use crate::session::Effect;
use serde_json::json;
use std::rc::Rc;
use vcx_agents::{Inbound, Incoming};
use vcx_agents::process::{last_error_line, log_tail};
use vcx_agents::rpc::METHOD_NOT_FOUND;

impl SessionBackend {
    pub(super) async fn pump(self: Rc<Self>, incoming: carry::Stream, generation: u64) {
        while let Some(message) = std::future::poll_fn(|context| incoming.borrow_mut().poll_recv(context)).await {
            if self.generation.get() != generation {
                return;
            }
            match message {
                Incoming::Message(message) if self.loading.get() => self.buffered.borrow_mut().push(message),
                Incoming::Message(message) => self.apply(message),
                Incoming::Exited { reason } => {
                    if !self.closed.get() {
                        // Codex's stderr goes to the log; the adapters read theirs and say why themselves.
                        let log = self.log_path();
                        let line = last_error_line(&log_tail(&log, self.log_start.get()));
                        let why = reason.trim_end_matches('.').trim_start_matches("The agent ");
                        let mut stopped = object(json!({"message": reason, "reason": why, "log": log.to_string_lossy()}));
                        if let Some(line) = line {
                            stopped.insert("line".into(), json!(line));
                        }
                        let effects = self.session.borrow_mut().agent_stopped(&stopped);
                        self.run_effects(effects);
                    }
                    return;
                }
            }
        }
    }

    pub(super) fn apply(self: &Rc<Self>, message: Inbound) {
        self.trace_inbound(&message);
        let effects = match &message {
            Inbound::Event(event) => self.session.borrow_mut().event(event),
            Inbound::Request { id, method, params } => self.session.borrow_mut().request(id.clone(), method, params),
            Inbound::Invalid(text) => {
                self.session.borrow_mut().agent_notice(text);
                Vec::new()
            }
            Inbound::Response { .. } => Vec::new(),
        };
        self.after_inbound(&message, &effects);
        self.run_effects(effects);
    }

    pub(super) fn run_effects(self: &Rc<Self>, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Respond { id, result } => {
                    if let Ok(agent) = self.agent() {
                        let _ = agent.respond(&id, result);
                    }
                }
                Effect::Decline { id, method } => {
                    if let Ok(agent) = self.agent() {
                        let _ = agent.reject(&id, METHOD_NOT_FOUND, &format!("vcx does not support {method}"));
                    }
                }
                Effect::Stop => {
                    let backend = Rc::clone(self);
                    self.detach(async move { backend.stop("Stop command").await });
                }
                Effect::Limit(info) => {
                    self.detach(Rc::clone(self).limit_reached(info));
                }
                Effect::RateLimited => {
                    self.detach(Rc::clone(self).retry_rate_limit());
                }
                Effect::Crashed(params) => {
                    self.detach(Rc::clone(self).restart_after_crash(params));
                }
                Effect::ResumeFailed => {
                    self.detach(Rc::clone(self).resume_failed());
                }
                Effect::Offline(reason) => self.config.connectivity.lost(reason, false),
                Effect::KeepGoing => {
                    let backend = Rc::clone(self);
                    self.detach(async move {
                        let _ = backend.send(fallback::KEEP_GOING_DROPPED, &[], None, None, false).await;
                    });
                }
                Effect::Rest(reset) => self.rest_current(reset),
                Effect::RefreshRepository => self.detach(Rc::clone(self).refresh_repository()),
                Effect::ContinueWith(prompt) => self.detach(Rc::clone(self).continue_with(prompt)),
                Effect::CheckDone(prompt) => self.detach(Rc::clone(self).check_done(prompt)),
                Effect::RouteByAnswer => self.route_by_answer(),
            }
        }
        let idle = !self.session.borrow().busy && !self.transferring.get();
        if let Some(command) = self.pending_command.borrow_mut().take_if(|_| idle) {
            let backend = Rc::clone(self);
            self.detach(async move {
                if let Err(error) = Rc::clone(&backend).command(&command).await {
                    backend.session.borrow_mut().notice(&error);
                    backend.schedule();
                }
            });
        }
        self.schedule();
    }
}
