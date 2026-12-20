//! One conversation as its worker holds it: rows of
//! provider-shaped items, the metadata a frontend reads, and what changed since the last patch.

use crate::capabilities::Capabilities;
use crate::records::NativeSource;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use vcx_agents::hooks::Fed;
use vcx_config::Provider;

pub type Object = serde_json::Map<String, Value>;

mod delivery;
mod done_check;
mod events;
mod folder;
mod items;
mod lifecycle;
mod limits;
mod models;
mod notices;
mod records;
mod sending;
#[cfg(test)]
mod tests;
mod view;
pub use records::Choices;

const OWN_ROW_ITEMS: [&str; 3] = ["agentMessage", "plan", "userMessage"];
const RECONNECTING: &str = "Reconnecting…";
/// A prompt the worker puts back into the draft must outrank the page's own count: the page counts one more after its
/// send and one per edit it has not saved yet, and it ignores a draft that is not newer than its count.
const RESTORED_DRAFT_LEAP: i64 = 1_000;
pub const RECOVERED_NOTICE: &str = "Recovered saved conversation and unsent draft. The runtime was interrupted; previous tools were not replayed.";

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Row {
    pub id: String,
    pub kind: String,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Permission {
    pub id: String,
    /// The agent's request id exactly as it came: a number stays a number.
    pub rpc_id: Value,
    pub method: String,
    pub params: Object,
}

/// What the session asks of its driver after an event.
#[derive(Debug, PartialEq)]
pub enum Effect {
    Decline { id: Value, method: String },
    /// The agent's request is answered at once with this result.
    Respond { id: Value, result: Value },
    Stop,
    /// The plan's usage limit stopped the turn: its account rests and the next available one takes the prompt.
    Limit(Object),
    /// A server rate limit failed the turn: the same account retries it after a wait.
    RateLimited,
    /// The agent stopped on its own (why, its last error line, its log): it is restarted on its conversation.
    Crashed(Object),
    /// Claude could not find the conversation it was asked to resume: a new one takes the recent messages.
    ResumeFailed,
    /// The network may be gone (why): the process probes it until it answers.
    Offline(&'static str),
    /// A step stopped because it waited on a request sent while the network was down: the agent is told to go on.
    KeepGoing,
    /// A Codex window is used up: the account rests until then (seconds since 1970).
    Rest(f64),
    /// A turn edited a file in another folder: the footer names it.
    RefreshRepository,
    /// The turn was stopped for the prompt waiting on it (its id): a turn with no input now answers it.
    ContinueWith(String),
    /// The answer said Done while Session tasks were open: a turn with this check follows, once per prompt.
    CheckDone(String),
    /// The first prompt named no project and its answer ended at `/`: the answer's words are the last try.
    RouteByAnswer,
}

/// How the prompt waiting for the running turn goes now (Shift+Return).
#[derive(Debug, PartialEq)]
pub enum SendNow {
    /// Claude takes this queued prompt in itself.
    Queued(String),
    /// The turn is interrupted; `ContinueWith` follows once it ends.
    Interrupt,
}

/// A prompt on its way: the row is already shown, the request not yet answered.
#[derive(Debug, Clone)]
pub struct Outgoing {
    pub id: String,
    pub method: &'static str,
    pub params: Value,
    pub was_busy: bool,
    saved_draft: Vec<Value>,
    /// What the prompt row shows, kept to rebuild `params` once an account switch behind the row is done.
    content: Vec<Value>,
}

#[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
enum Interrupt {
    Waiting,
    // Older live snapshots can already have an active turn.
    #[default]
    Ready,
    Sent,
}

// Serialized whole for a live update (`swap.rs`); a field the frozen image did not have starts at its default.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Session {
    pub cwd: String,
    pub conversation_directory: String,
    pub state_directory: String,
    pub provider: Provider,
    pub provider_label: String,
    pub account: Value,
    pub model: String,
    pub status: String,
    pub ready: bool,
    pub busy: bool,
    pub needs_attention: bool,
    pub changing: bool,
    pub background_tasks: i64,
    /// Each of them as the agent names it: `{id, kind, description, startedAt, agent, step}`, for Fleet's card.
    pub background_list: Vec<Value>,
    /// The subagents its turns' items tell of, frozen under the name an image before the provider modules reads.
    #[serde(rename = "codex_subagents")]
    item_subagents: HashSet<String>,
    pub active_actions: Vec<String>,
    pub context: String,
    pub usage: String,
    pub usage_loading: bool,
    pub usage_percent: Option<f64>,
    pub tokens: String,
    pub context_used: Option<i64>,
    pub context_limit: Option<i64>,
    pub models: Vec<String>,
    /// The service each model of `models` comes from, when the provider names one (`/model` shows it).
    pub model_servers: Object,
    /// Every service the provider asked, with whether it answered and what it serves (the Qwen connections).
    pub model_services: Vec<Value>,
    pub model_efforts: Object,
    pub model_default_efforts: Object,
    pub model_aliases: Object,
    /// The model the provider opens a new conversation on, as its own catalog names it; none until one is read.
    pub default_model: Option<String>,
    pub record_id: String,
    /// Where the agent writes its Fleet label; its progress and task files sit beside it.
    pub fleet_context_file: String,
    pub thread_id: Option<String>,
    pub turn_id: Option<String>,
    pub effort: Option<String>,
    pub default_effort: Option<String>,
    pub active_mode: String,
    pub planning: bool,
    pub conversation_name: Option<String>,
    pub native_history_path: Option<String>,
    pub archive_service: String,
    pub permissions: Vec<Permission>,
    pub stop_requested: bool,
    pub stop_source: Option<String>,
    interrupt: Interrupt,
    pub draft: Vec<Value>,
    pub draft_generation: i64,
    pub opening_prompt: bool,
    /// The prompt of the running turn, guidance included, sent again to a fallback account.
    pub pending_input: Option<(String, Vec<String>)>,
    /// The recent conversation a newly connected agent gets before its first prompt.
    pub injected_context: String,
    /// Retries sent on their own since the last turn that went well.
    pub auto_resumes: usize,
    /// Codex takes a changed permission mode with the next turn.
    pub mode_override: bool,
    /// The ERRORS lines recalled for this conversation's prompts, and the heading each sits under.
    pub recalled_rules: Vec<String>,
    pub recalled_sections: Object,
    /// The agent stopped or could not start: it reconnects once the network comes back from a real drop.
    pub lost_connection: bool,
    /// A turn the network killed continues once the network is back.
    pub resume_when_back: bool,
    /// When the API retry the agent announced is due (seconds since 1970), until the API answers.
    pub retry_attempt: Option<f64>,
    /// The running step was stopped because its retry hung on a dead network.
    pub retry_stopped: bool,
    /// The command palette's and the sidebar's lists.
    pub capabilities: Capabilities,
    /// The last rate limits reported, drawn again as their reset countdown moves.
    pub last_rate: Object,
    /// When `last_rate` was read, by this session or another on the same account.
    pub last_rate_at: f64,
    /// When the usage endpoint was last read, in seconds since 1970.
    pub last_usage_refresh: f64,
    pub repository: String,
    pub branch: String,
    pub repository_status: String,
    pub repository_changes: Vec<String>,
    pub repository_directory: Option<String>,
    pub pull_request: String,
    pub pull_request_url: String,
    /// The folder of the last file a turn edited, which the footer adds to the project's name.
    pub edited_folder: Option<String>,
    /// The conversations `/resume` lists: `{id, title, backendID}`.
    pub recent: Vec<Value>,
    /// The provider threads the record owns.
    pub native_sources: Vec<NativeSource>,
    pub archive_client_versions: Object,
    /// The running agent's provider version, which each source it writes keeps.
    pub client_version: Option<String>,
    /// The files the running turn edited.
    turn_edits: Vec<String>,
    /// The first prompt named no project: the words of its answer are tried once its turn completes.
    pub answer_route: bool,
    /// The project found once the agent had started elsewhere: the next prompt tells it to cd there.
    project_note: Option<String>,
    /// Prompts, agent events and notices go to the trace in `state_directory`: a worker's sessions, never a test's model.
    pub tracing: bool,
    /// VCX closes it: the TERM its agent then gets is that close, not another end.
    pub closing: bool,
    draft_revision: u64,
    rows: Vec<Row>,
    items: HashMap<String, Object>,
    seen: HashSet<String>,
    deliveries: HashMap<String, delivery::Delivery>,
    group: Option<String>,
    deltas: Vec<(String, String)>,
    turn_prompt: Option<String>,
    /// What hooks gave the agent before a prompt was there to show it under (a session starting).
    pending_hooks: Vec<Fed>,
    /// The prompt Shift+Return stopped the turn for, answered once the turn ends.
    sending_now: Option<String>,
    dirty_items: BTreeSet<String>,
    dirty_rows: BTreeSet<String>,
    order_dirty: bool,
    last_meta: Option<Object>,
    published_draft: Option<(u64, i64)>,
}

/// What Codex is asked for in `mode`: `bypass` runs everything, any other mode asks first.
pub fn approval_policy(mode: &str) -> &'static str {
    if mode == "bypass" { "never" } else { "on-request" }
}

pub fn sandbox(mode: &str) -> &'static str {
    if mode == "bypass" { "danger-full-access" } else { "workspace-write" }
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string().to_uppercase()
}

fn text<'a>(object: &'a Object, key: &str) -> Option<&'a str> {
    object.get(key).and_then(Value::as_str)
}

/// `number` with thousands separators.
fn grouped(number: i64) -> String {
    let digits = number.unsigned_abs().to_string();
    let mut out = if number < 0 { "-".to_owned() } else { String::new() };
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

impl Session {
    pub fn new(cwd: &str, state_directory: &str) -> Self {
        let first = crate::provider::built_in(Provider::default());
        Self {
            cwd: cwd.to_owned(),
            conversation_directory: cwd.to_owned(),
            state_directory: state_directory.to_owned(),
            provider: first.provider,
            provider_label: first.provider.label().into(),
            account: json!({"id": first.id, "name": first.name, "provider": first.provider}),
            model: first.provider.label().into(),
            status: "Connecting…".into(),
            tokens: "Not reported".into(),
            usage_loading: true,
            repository: "Checking…".into(),
            record_id: new_id(),
            active_mode: "bypass".into(),
            ..Self::default()
        }
    }
}
