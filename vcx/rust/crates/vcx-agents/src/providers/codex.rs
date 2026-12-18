//! Codex: `codex app-server` answers the session's requests itself, so its connection is the agent process alone.

mod background;
mod identity;

use crate::background::Background;
use crate::connection::{AgentConnection, Plan, SignedIn};
use crate::rpc::{Agent, AgentError, Incoming};
use serde_json::{Value, json};
use std::io;
use std::time::Duration;
use tokio::sync::mpsc;

pub type Connection = Agent;

impl AgentConnection for Agent {
    const SIGNED_IN: Option<SignedIn> = Some(identity::signed_in);
    const PLAN: Option<Plan> = Some(identity::plan);
    const FROZEN_DURING_TURN: bool = true;
    const BACKGROUND: Option<&'static Background> = Some(&background::BACKGROUND);

    fn request(&self, method: &str, params: Value, timeout: Duration) -> impl Future<Output = Result<Value, AgentError>> {
        Agent::request(self, method, params, timeout)
    }

    fn notify(&self, method: &str, params: Option<Value>) -> Result<(), AgentError> {
        Agent::notify(self, method, params)
    }

    fn respond(&self, id: &Value, result: Value) -> Result<(), AgentError> {
        Agent::respond(self, id, result)
    }

    /// Codex hears the error itself.
    fn reject(&self, id: &Value, code: i64, message: &str) -> Result<(), AgentError> {
        Agent::reject(self, id, code, message)
    }

    fn freeze(&self) -> Option<Value> {
        Agent::freeze(self).map(|agent| json!({"agent": agent}))
    }

    fn adopt(state: &Value, _environment: Option<Vec<(String, String)>>) -> io::Result<(Self, mpsc::UnboundedReceiver<Incoming>)> {
        Agent::adopt(&state["agent"])
    }

    fn is_closed(&self) -> bool {
        Agent::is_closed(self)
    }

    fn close(&self) {
        Agent::close(self)
    }
}
