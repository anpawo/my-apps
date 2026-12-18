//! One module per provider (`providers/<name>.rs`), each with its `Connection`. A provider of `each_provider!` without
//! its module, or with a piece of `AgentConnection` missing, does not build.

use crate::background::Background;
use crate::connection::{AgentConnection, Plan, SignedIn};
use crate::rpc::{Agent, AgentError, Incoming};
use serde_json::Value;
use std::io;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;
use vcx_config::{Provider, each_provider};

type Adopted = io::Result<(Connection, UnboundedReceiver<Incoming>)>;

fn stamped(provider: Provider, connection: &impl AgentConnection) -> Option<Value> {
    let mut state = connection.freeze()?;
    state["kind"] = provider.name().into();
    Some(state)
}

macro_rules! connections {
    ($($(#[$attribute:meta])* $variant:ident => $module:ident),+ $(,)?) => {
        $(pub mod $module;)+

        #[derive(Clone)]
        pub enum Connection {
            $($variant($module::Connection)),+
        }

        pub(crate) fn signed_in(provider: Provider) -> Option<SignedIn> {
            match provider {
                $(Provider::$variant => <$module::Connection as AgentConnection>::SIGNED_IN),+
            }
        }

        pub(crate) fn plan(provider: Provider) -> Option<Plan> {
            match provider {
                $(Provider::$variant => <$module::Connection as AgentConnection>::PLAN),+
            }
        }

        /// How `vcx -p` runs `provider`; none for one it does not run.
        pub fn background(provider: Provider) -> Option<&'static Background> {
            match provider {
                $(Provider::$variant => <$module::Connection as AgentConnection>::BACKGROUND),+
            }
        }

        impl Connection {
            pub async fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, AgentError> {
                match self {
                    $(Self::$variant(provider) => AgentConnection::request(provider, method, params, timeout).await),+
                }
            }

            pub fn notify(&self, method: &str, params: Option<Value>) -> Result<(), AgentError> {
                match self {
                    $(Self::$variant(provider) => AgentConnection::notify(provider, method, params)),+
                }
            }

            pub fn respond(&self, id: &Value, result: Value) -> Result<(), AgentError> {
                match self {
                    $(Self::$variant(provider) => AgentConnection::respond(provider, id, result)),+
                }
            }

            pub fn reject(&self, id: &Value, code: i64, message: &str) -> Result<(), AgentError> {
                match self {
                    $(Self::$variant(provider) => AgentConnection::reject(provider, id, code, message)),+
                }
            }

            pub fn frozen_during_turn(&self) -> bool {
                match self {
                    $(Self::$variant(_) => <$module::Connection as AgentConnection>::FROZEN_DURING_TURN),+
                }
            }

            /// `None` when the agent cannot be carried over now.
            pub fn freeze(&self) -> Option<Value> {
                match self {
                    $(Self::$variant(provider) => stamped(Provider::$variant, provider)),+
                }
            }

            pub fn adopt(state: &Value, environment: Option<Vec<(String, String)>>) -> Adopted {
                match state["kind"].as_str().and_then(Provider::named) {
                    $(Some(Provider::$variant) => <$module::Connection as AgentConnection>::adopt(state, environment).map(|(provider, incoming)| (Self::$variant(provider), incoming)),)+
                    None => Err(io::Error::new(io::ErrorKind::InvalidData, "This agent connection cannot be adopted.")),
                }
            }

            pub fn is_closed(&self) -> bool {
                match self {
                    $(Self::$variant(provider) => AgentConnection::is_closed(provider)),+
                }
            }

            pub fn close(&self) {
                match self {
                    $(Self::$variant(provider) => AgentConnection::close(provider)),+
                }
            }
        }
    };
}

each_provider!(connections);

/// The connection every website's provider runs.
pub mod website;

impl Connection {
    /// Whether `adopt` knows the provider of a frozen connection.
    pub fn adoptable(state: &Value) -> bool {
        state["kind"].as_str().and_then(Provider::named).is_some()
    }

    /// The descriptors a frozen connection names: its worker keeps them open across the exec.
    pub fn descriptors(state: &Value) -> Vec<std::os::fd::RawFd> {
        Agent::descriptors(&state["agent"])
    }
}
