//! One provider behind the requests a session sends `codex app-server`: Codex
//! answers them itself, the other adapters translate them.

use crate::background::Background;
use crate::rpc::{AgentError, Incoming};
use serde_json::Value;
use std::io;
use std::path::Path;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

/// The email of the login in a profile folder, or in the provider's default one under his home.
pub type SignedIn = fn(Option<&Path>, &Path) -> Option<String>;
/// The subscription plan of the login in a profile folder (`Ultra`, `Pro Lite`), read as `SignedIn` reads its email.
pub type Plan = fn(Option<&Path>, &Path) -> Option<String>;

/// Everything a session asks of one provider, implemented in that provider's module. No item has a default, so a
/// provider that lacks one does not build.
pub trait AgentConnection: Sized {
    /// None: it keeps no login VCX can read.
    const SIGNED_IN: Option<SignedIn>;
    /// None: its login names no plan VCX can read.
    const PLAN: Option<Plan>;
    /// Whether it can be carried over during a turn: its lines need no memory of the turn they belong to.
    const FROZEN_DURING_TURN: bool;
    /// How `vcx -p` runs it. None: it has no background run.
    const BACKGROUND: Option<&'static Background>;

    fn request(&self, method: &str, params: Value, timeout: Duration) -> impl Future<Output = Result<Value, AgentError>>;
    fn notify(&self, method: &str, params: Option<Value>) -> Result<(), AgentError>;
    fn respond(&self, id: &Value, result: Value) -> Result<(), AgentError>;
    /// A request the session cannot answer.
    fn reject(&self, id: &Value, code: i64, message: &str) -> Result<(), AgentError>;
    /// What a newer image of the worker needs to keep the agent, its `kind` left to `Connection::freeze`, or `None`
    /// when it cannot be carried over now.
    fn freeze(&self) -> Option<Value>;
    /// `environment` is what this image gives the agents it starts; the frozen state carries none.
    fn adopt(state: &Value, environment: Option<Vec<(String, String)>>) -> io::Result<(Self, UnboundedReceiver<Incoming>)>;
    fn is_closed(&self) -> bool;
    fn close(&self);
}
