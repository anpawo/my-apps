//! One provider behind the requests a session sends `codex app-server`, as the Swift `Connection` protocol: Codex
//! answers them itself, the other adapters translate them.

use crate::capabilities::Catalog;
use crate::rpc::{AgentError, Incoming};
use serde_json::Value;
use std::io;
use std::path::Path;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

/// The email of the login in a profile folder, or in the provider's default one under his home.
pub type SignedIn = fn(Option<&Path>, &Path) -> Option<String>;

/// Everything a session asks of one provider, implemented in that provider's module. No item has a default, so a
/// provider that lacks one does not build.
pub trait AgentConnection: Sized {
    /// None: it keeps no login VCX can read.
    const SIGNED_IN: Option<SignedIn>;

    fn request(&self, method: &str, params: Value, timeout: Duration) -> impl Future<Output = Result<Value, AgentError>>;
    fn notify(&self, method: &str, params: Option<Value>) -> Result<(), AgentError>;
    fn respond(&self, id: &Value, result: Value) -> Result<(), AgentError>;
    /// A request the session cannot answer.
    fn reject(&self, id: &Value, code: i64, message: &str) -> Result<(), AgentError>;
    /// What the agent of `thread` reports it has loaded.
    fn catalog(&self, thread: &str) -> impl Future<Output = Result<Catalog, AgentError>>;
    /// What a newer image of the worker needs to keep the agent, its `kind` left to `Connection::freeze`, or `None`
    /// when it cannot be carried over now.
    fn freeze(&self) -> Option<Value>;
    /// `environment` is what this image gives the agents it starts; the frozen state carries none.
    fn adopt(state: &Value, environment: Option<Vec<(String, String)>>) -> io::Result<(Self, UnboundedReceiver<Incoming>)>;
    fn is_closed(&self) -> bool;
    fn close(&self);
}
