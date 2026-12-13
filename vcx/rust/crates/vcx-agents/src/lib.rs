//! Provider adapters for the runtime worker. Each reads its agent's stream into typed events and keeps the message
//! each came from, so the session can show what it does not type yet.

pub mod background;
pub mod capabilities;
pub mod connection;
pub mod directory;
pub mod hooks;
pub mod http;
pub mod identity;
pub mod notes;
pub mod process;
pub mod protocol;
pub mod providers;
pub mod rpc;
pub mod shape;
pub mod token;

pub use protocol::{Event, Inbound, Kind, Object, RpcError, Stream, TurnStatus};
pub use providers::*;
pub use rpc::{Agent, AgentError, Incoming};
