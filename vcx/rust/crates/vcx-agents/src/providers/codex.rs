//! Codex: `codex app-server` answers the session's requests itself, so its connection is the agent process alone.

mod identity;

use crate::capabilities::{Catalog, hook_summary, mcp_summary};
use crate::connection::{AgentConnection, SignedIn};
use crate::rpc::{Agent, AgentError, Incoming};
use serde_json::{Value, json};
use std::io;
use std::time::Duration;
use tokio::sync::mpsc;

const CATALOG_TIMEOUT: Duration = Duration::from_secs(15);
const MCP_PAGE: u64 = 100;

pub type Connection = Agent;

impl AgentConnection for Agent {
    const SIGNED_IN: Option<SignedIn> = Some(identity::signed_in);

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

    async fn catalog(&self, thread: &str) -> Result<Catalog, AgentError> {
        let unavailable = |error: AgentError| vec![format!("Catalog unavailable: {}", error.message)];
        let hooks = Agent::request(self, "hooks/list", json!({"threadId": thread}), CATALOG_TIMEOUT).await.map(|result| {
            result["data"].as_array().into_iter().flatten().flat_map(|group| group["hooks"].as_array().cloned().unwrap_or_default())
                .map(|hook| hook_summary(&hook, hook["eventName"].as_str().unwrap_or("Hook"), None, None)).collect()
        });
        let mcp = mcp_servers(self, thread).await;
        Ok(Catalog { hooks: hooks.unwrap_or_else(unavailable), mcp: mcp.unwrap_or_else(unavailable), ..Catalog::default() })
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

async fn mcp_servers(agent: &Agent, thread: &str) -> Result<Vec<String>, AgentError> {
    let (mut cursor, mut servers): (Option<String>, Vec<Value>) = (None, Vec::new());
    loop {
        let mut params = json!({"threadId": thread, "limit": MCP_PAGE, "detail": "toolsAndAuthOnly"});
        if let Some(cursor) = &cursor {
            params["cursor"] = cursor.clone().into();
        }
        let result = agent.request("mcpServerStatus/list", params, CATALOG_TIMEOUT).await?;
        servers.extend(result["data"].as_array().cloned().unwrap_or_default());
        cursor = result["nextCursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            let mut summaries: Vec<String> = servers.iter().filter_map(mcp_summary).collect();
            summaries.sort();
            return Ok(summaries);
        }
    }
}
