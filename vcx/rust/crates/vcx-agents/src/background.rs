//! What a background run (`vcx -p`, the `vcx-headless` crate) asks of a provider: each tells it in its own module
//! (`providers/<name>/background.rs`) as one `Background`, whose fields have no default, and drives its command with
//! what is shared here.

pub mod command;
pub mod events;
pub mod guard;

use std::ffi::OsString;
use std::io;
use std::path::{Component, Path, PathBuf};
use crate::providers::background;
use vcx_config::json::{Text, decoded};
use vcx_config::settings::default_accounts;
use vcx_config::{Json, Provider, SettingsFile};

/// The whole environment of a child: none is inherited.
pub type Environment = Vec<(OsString, OsString)>;

pub struct Background {
    /// The flag that picks it first in place of `--provider`.
    pub shortcut: Option<&'static str>,
    /// The flag of an MCP configuration that takes the place of its native tools.
    pub replacement_servers: Option<&'static str>,
    /// Keeps a run to the explicit file tools of `--restricted`.
    pub restricted_tools: bool,
    /// Can search and fetch the web.
    pub web_tools: bool,
    /// Only a usage limit moves a task off it: a missing command or sign-in stops the run.
    pub kept_until_limit: bool,
    /// Variables of an agent session around VCX that its runs never inherit, by prefix.
    pub environment_prefix: Option<&'static str>,
    /// The `settings.json` keys it reads, with the value a run takes without them.
    pub settings: &'static [(&'static str, &'static str)],
    /// Whether its command holds a subscription sign-in. None: it runs on no subscription.
    pub signed_in: Option<fn(&Environment) -> Result<bool, Failure>>,
    /// Whether a limit VCX's own usage file does not hold stops this account; given its id, the windows that file
    /// holds for it and the time.
    pub limited_elsewhere: Option<fn(&str, &Json, f64) -> bool>,
    pub ready: Option<Ready>,
    /// One turn, given what is asked and its own session id to continue.
    pub run: fn(&mut Run, &[Json], Option<&str>) -> Result<Turn, Failure>,
}

pub struct Ready {
    /// The flag that only asks whether it can serve now.
    pub flag: &'static str,
    /// Returns once it can, given his settings.
    pub check: fn(&Json) -> Result<(), Failure>,
}

/// The options of the command line a provider acts on.
#[derive(Debug, Clone, Default)]
pub struct Task {
    pub cwd: String,
    pub model: Option<String>,
    pub session_id: Option<String>,
    /// `--output-format stream-json`: what the provider says is told as it comes.
    pub streams: bool,
    pub system_prompt: String,
    pub append_system_prompt: String,
    pub json_schema: Option<String>,
    pub tools: Option<String>,
    pub allowed_tools: Option<String>,
    pub disallowed_tools: Option<String>,
    pub setting_sources: Option<String>,
    pub settings: Option<String>,
    pub mcp_config: Vec<String>,
    pub replacement_servers: Option<String>,
    pub permission_mode: Option<String>,
    pub effort: Option<String>,
    pub max_turns: Option<u64>,
    pub add_dir: Vec<String>,
    pub fork_session: bool,
    pub strict_mcp_config: bool,
    pub disable_slash_commands: bool,
    pub no_session_persistence: bool,
    pub dangerously_skip_permissions: bool,
    pub restricted: bool,
}

impl Task {
    /// The text of an option that was given and is not empty.
    pub fn given(option: &Option<String>) -> Option<&str> {
        option.as_deref().filter(|text| !text.is_empty())
    }

    pub fn names(option: &Option<String>) -> impl Iterator<Item = &str> {
        Self::given(option).into_iter().flat_map(|text| text.split(','))
    }

    /// Both system prompts as one text; empty without either.
    pub fn system(&self) -> String {
        [self.system_prompt.as_str(), &self.append_system_prompt].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n\n")
    }

    pub fn bypasses(&self, settings: &Json) -> bool {
        self.dangerously_skip_permissions || Self::given(&self.permission_mode).map_or_else(|| bypass(settings), |mode| mode == "bypassPermissions")
    }

    /// `--settings`, given as JSON or as a file.
    pub fn custom_settings(&self) -> Result<Json, Failure> {
        match Self::given(&self.settings) {
            None => Ok(Json::default()),
            Some(text) if text.trim_start().starts_with('{') => Json::loads(text).map_err(Failure::Failed),
            Some(path) => Ok(read_json(Path::new(path))),
        }
    }
}

/// His shared settings in `folder`, over what a run takes without them.
pub fn preferences(folder: &Path) -> Json {
    let accounts = default_accounts().into_iter().filter(|account| account.provider.facts().fallback);
    let accounts = accounts.map(|account| object([("id", account.id.into()), ("provider", account.provider.name().into())])).collect();
    let mut settings = object([("defaultProvider", "auto".into()), ("mode", "bypass".into()), ("limits", Json::default()), ("accounts", Json::Array(accounts))]);
    for (key, value) in Provider::ALL.into_iter().filter_map(background).flat_map(|provider| provider.settings) {
        settings.set(key, (*value).into());
    }
    for (key, value) in read_json(&SettingsFile::new(folder).path()).entries() {
        settings.set(key, value.clone());
    }
    settings
}

/// Whether his settings let agents act without asking.
pub fn bypass(settings: &Json) -> bool {
    settings.get("mode").and_then(Json::as_str) == Some("bypass")
}

/// One turn as its provider sees it.
pub struct Run<'a> {
    pub task: &'a Task,
    pub settings: &'a Json,
    pub account: &'a Json,
    pub environment: Environment,
    /// The id VCX gives the conversation.
    pub record: &'a str,
    /// The working folder with its links followed.
    pub cwd: &'a str,
    /// What was said and done in the turns before, as text.
    pub earlier: String,
    /// The provider's own session id, kept as soon as it is known.
    pub session: Option<String>,
    /// What its tools did so far, kept when the turn fails.
    pub activity: Vec<Json>,
    /// Writes an event of a streamed run.
    pub tell: &'a mut dyn FnMut(&Json) -> Result<(), Failure>,
}

impl Run<'_> {
    pub fn stream(&mut self, event: &Json) -> Result<(), Failure> {
        if self.task.streams { (self.tell)(event) } else { Ok(()) }
    }
}

/// How a turn ended: `result` holds `is_error`, `result` and what else the provider reports, in the order it is
/// printed.
pub struct Turn {
    pub result: Json,
    /// The events a streamed run prints; none when they are read from `rows`.
    pub events: Option<Vec<Json>>,
    /// Whether those events were told as they came.
    pub streamed: bool,
    pub rows: Vec<Json>,
    /// The limit that refused the turn, as the provider reports it.
    pub limit: Option<Json>,
}

impl Turn {
    pub fn failed(text: impl Into<String>, rows: Vec<Json>) -> Self {
        Self::new(object([("is_error", true.into()), ("result", text.into().into())]), rows)
    }

    pub fn new(result: Json, rows: Vec<Json>) -> Self {
        Self { result, events: None, streamed: false, rows, limit: None }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The provider cannot take this task, so another may.
    Unavailable(String),
    /// Its machine is at work on something VCX never waits for.
    Busy(String),
    /// A file it needs, its command first of all, is not there, as Python words it.
    Missing(String),
    TimedOut,
    /// Stopped by a signal, with the exit status it asks for.
    Cancelled(i32),
    Failed(String),
}

impl From<String> for Failure {
    fn from(text: String) -> Self {
        Self::Failed(text)
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Unavailable(reason) | Self::Busy(reason) | Self::Missing(reason) | Self::Failed(reason) => reason,
            Self::TimedOut => "A command of this run took too long.",
            Self::Cancelled(_) => "The run was stopped.",
        })
    }
}

impl Failure {
    /// `error` on `path`, as Python words it: other programs read the text.
    pub fn file(error: &io::Error, path: &Path) -> Self {
        let text = format!("{}: '{}'", worded(error), path.display());
        if error.kind() == io::ErrorKind::NotFound { Self::Missing(text) } else { Self::Failed(text) }
    }
}

/// `[Errno 13] Permission denied`.
pub fn worded(error: &io::Error) -> String {
    let Some(code) = error.raw_os_error() else { return error.to_string() };
    let text = error.to_string();
    format!("[Errno {code}] {}", text.strip_suffix(&format!(" (os error {code})")).unwrap_or(&text))
}

/// An object with these entries in this order.
pub fn object<const N: usize>(entries: [(&str, Json); N]) -> Json {
    Json::Object(entries.into_iter().map(|(key, value)| (Text::new(key), value)).collect())
}

/// What Python's `if` makes of a value.
pub fn truthy(value: Option<&Json>) -> bool {
    match value {
        None | Some(Json::Null) => false,
        Some(Json::Bool(value)) => *value,
        Some(Json::Number(number)) => number.as_f64() != 0.0,
        Some(Json::String(text)) => !text.as_str().is_empty(),
        Some(Json::Array(items)) => !items.is_empty(),
        Some(object) => object.entries().next().is_some(),
    }
}

pub fn text<'a>(value: &'a Json, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}

/// A text file with its line ends as `\n`.
pub fn read_text(path: &Path) -> Result<String, Failure> {
    let bytes = std::fs::read(path).map_err(|error| Failure::file(&error, path))?;
    Ok(unix_lines(decoded(&bytes)?))
}

fn unix_lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// A JSON file; an empty object when there is none or it cannot be read.
pub fn read_json(path: &Path) -> Json {
    read_text(path).ok().and_then(|text| Json::loads(&text).ok()).unwrap_or_default()
}

/// `path` from the root with its links followed; what does not exist is kept as written, the case of the rest too.
pub fn resolved(path: &Path) -> PathBuf {
    const MOST_LINKS: usize = 32;
    let mut walked = if path.is_absolute() { PathBuf::new() } else { std::env::current_dir().unwrap_or_default() };
    let (mut ahead, mut links) = (path.to_path_buf(), 0);
    loop {
        let mut parts = ahead.components();
        let Some(part) = parts.next() else { return walked };
        let rest = parts.as_path().to_path_buf();
        match part {
            Component::ParentDir => drop(walked.pop()),
            Component::CurDir => {}
            part => walked.push(part),
        }
        match std::fs::read_link(&walked) {
            Ok(target) if links < MOST_LINKS && matches!(part, Component::Normal(_)) => {
                links += 1;
                walked.pop();
                ahead = target.join(rest);
            }
            _ => ahead = rest,
        }
    }
}

/// An id for a row of the saved conversation.
pub fn fresh_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// `cwd` and the folders above it, the closest first.
pub fn folders(cwd: &str) -> Vec<PathBuf> {
    let plain: PathBuf = Path::new(cwd).components().filter(|part| *part != Component::CurDir).collect();
    plain.ancestors().map(Path::to_path_buf).collect()
}

/// The text pieces of a message.
pub fn content_text(content: &[Json]) -> String {
    content.iter().filter(|piece| text(piece, "type") == Some("text")).map(|piece| text(piece, "text").unwrap_or_default()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_a_file_error_as_the_programs_reading_a_run_know_it() {
        let denied = Failure::file(&io::Error::from_raw_os_error(libc::EACCES), Path::new("claude"));
        let missing = Failure::file(&io::Error::from_raw_os_error(libc::ENOENT), Path::new("claude"));

        assert_eq!((denied, missing), (Failure::Failed("[Errno 13] Permission denied: 'claude'".into()), Failure::Missing("[Errno 2] No such file or directory: 'claude'".into())));
    }

    #[test]
    fn lists_the_folders_above_a_working_folder_once_each() {
        let listed = ["/a/b", ".", "a/./b"].map(folders);

        assert_eq!(listed, [vec!["/a/b", "/a", "/"], vec![""], vec!["a/b", "a", ""]].map(|paths| paths.into_iter().map(PathBuf::from).collect::<Vec<_>>()));
    }
}
