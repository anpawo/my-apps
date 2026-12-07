//! One provider behind the requests a session sends `codex app-server`, as the Swift `Connection` protocol: Codex
//! answers them itself, the other adapters translate them.

use crate::agy::AgyConnection;
use crate::claude::ClaudeConnection;
use crate::qwen::QwenConnection;
use crate::rpc::{Agent, AgentError, Incoming};
use serde_json::Value;
use std::io;
use std::rc::Rc;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

/// Everything a session asks of one provider, implemented in that provider's module. No method has a default body,
/// so a provider that lacks one does not build.
pub trait AgentConnection: Sized {
    /// The `kind` its frozen state is stamped with, and the one `Connection::adopt` hands back to it.
    const KIND: &'static str;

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

type Adopted = io::Result<(Connection, UnboundedReceiver<Incoming>)>;
type Adopter = fn(&Value, Option<Vec<(String, String)>>) -> Adopted;

/// Declares the providers once: the enum and the registry `adopt` reads both come from this list, so a provider
/// that freezes is always one that can be adopted.
macro_rules! providers {
    ($($variant:ident($provider:ty)),+ $(,)?) => {
        #[derive(Clone)]
        pub enum Connection {
            $($variant($provider)),+
        }

        impl Connection {
            /// The provider that adopts a frozen state of `kind`.
            fn adopter(kind: &str) -> Option<Adopter> {
                $(if kind == <$provider as AgentConnection>::KIND {
                    let adopt: Adopter = |state, environment| {
                        <$provider as AgentConnection>::adopt(state, environment).map(|(provider, incoming)| (Self::$variant(provider), incoming))
                    };
                    return Some(adopt);
                })+
                None
            }
        }
    };
}

providers!(Codex(Agent), Claude(Rc<ClaudeConnection>), Agy(Rc<AgyConnection>), Qwen(Rc<QwenConnection>));

/// The one place a call reaches a provider. No wildcard arm: a new provider does not build until it is listed here.
macro_rules! each {
    ($connection:expr, $provider:ident => $call:expr) => {
        match $connection {
            Connection::Codex($provider) => $call,
            Connection::Claude($provider) => $call,
            Connection::Agy($provider) => $call,
            Connection::Qwen($provider) => $call,
        }
    };
}

fn stamped<T: AgentConnection>(provider: &T) -> Option<Value> {
    let mut state = provider.freeze()?;
    state["kind"] = T::KIND.into();
    Some(state)
}

impl Connection {
    pub async fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, AgentError> {
        each!(self, provider => AgentConnection::request(provider, method, params, timeout).await)
    }

    pub fn notify(&self, method: &str, params: Option<Value>) -> Result<(), AgentError> {
        each!(self, provider => AgentConnection::notify(provider, method, params))
    }

    pub fn respond(&self, id: &Value, result: Value) -> Result<(), AgentError> {
        each!(self, provider => AgentConnection::respond(provider, id, result))
    }

    pub fn reject(&self, id: &Value, code: i64, message: &str) -> Result<(), AgentError> {
        each!(self, provider => AgentConnection::reject(provider, id, code, message))
    }

    /// Codex is carried at any time, Claude, agy and Qwen between two turns.
    pub fn freeze(&self) -> Option<Value> {
        each!(self, provider => stamped(provider))
    }

    /// Whether `adopt` knows the provider of a frozen connection.
    pub fn adoptable(state: &Value) -> bool {
        state["kind"].as_str().and_then(Self::adopter).is_some()
    }

    /// The descriptors a frozen connection names: its worker keeps them open across the exec.
    pub fn descriptors(state: &Value) -> Vec<std::os::fd::RawFd> {
        Agent::descriptors(&state["agent"])
    }

    pub fn adopt(state: &Value, environment: Option<Vec<(String, String)>>) -> Adopted {
        let unknown = || io::Error::new(io::ErrorKind::InvalidData, "This agent connection cannot be adopted.");
        let adopt = state["kind"].as_str().and_then(Self::adopter).ok_or_else(unknown)?;
        adopt(state, environment)
    }

    pub fn is_closed(&self) -> bool {
        each!(self, provider => AgentConnection::is_closed(provider))
    }

    pub fn close(&self) {
        each!(self, provider => AgentConnection::close(provider))
    }
}
