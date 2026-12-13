//! The options of `vcx -p`.

use crate::arguments::{Declared, Given, Parser, Stop, Takes, number};
use crate::background_providers;
use std::path::Path;
use vcx_agents::background::{Failure, Task, read_text};
use vcx_config::{Json, Provider};

const FORMAT_VARIABLE: &str = "VCX_SESSION_FORMAT";
const UUID: &str = "uuid";
const ANY: &str = "auto";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
    Stream,
}

pub struct Options {
    pub task: Task,
    /// `--provider`, else the provider whose own flag was given.
    pub preferred: Option<String>,
    /// The providers `--provider` and those flags name.
    pub asked: Vec<Provider>,
    pub resume: Option<String>,
    pub output: Format,
    /// Each line of stdin is a message, one turn each.
    pub reads_stream: bool,
    /// A session is told by its bare id, where the default is `native:<id>`.
    pub bare_session_id: bool,
    pub subscription_only: bool,
    pub prompt: String,
}

pub enum Refusal {
    Stop(Stop),
    Failed(Failure),
}

impl From<Stop> for Refusal {
    fn from(stop: Stop) -> Self {
        Self::Stop(stop)
    }
}

impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

fn parser() -> Parser {
    let option = |names: &[&'static str], takes: Takes| Declared { names: names.to_vec(), takes, help: None };
    let text = |names: &[&'static str]| option(names, Takes::Text);
    let switch = |name: &'static str| option(&[name], Takes::Nothing);
    let providers = || background_providers().map(|(provider, background)| (provider, background));
    let names = std::iter::once(ANY).chain(providers().map(|(provider, _)| provider.name())).collect();

    let mut options = vec![Declared { help: Some("show this help message and exit".into()), ..option(&["-h", "--help"], Takes::Help) }];
    options.extend([option(&["-p", "--print", "--headless"], Takes::Nothing), option(&["--provider"], Takes::OneOf(names))]);
    options.extend(providers().filter_map(|(_, background)| background.shortcut).map(switch));
    options.extend([text(&["--cwd", "-C"]), text(&["--resume", "-r"]), switch("--fork-session"), text(&["--session-id"])]);
    options.extend([option(&["--session-id-format"], Takes::OneOf(vec!["native", UUID])), text(&["--model"])]);
    options.extend([option(&["--output-format"], Takes::OneOf(vec!["text", "json", "stream-json"])), option(&["--input-format"], Takes::OneOf(vec!["text", "stream-json"]))]);
    options.extend(["--system-prompt", "--append-system-prompt", "--append-system-prompt-file", "--json-schema", "--tools"].map(|name| text(&[name])));
    options.extend([text(&["--allowedTools", "--allowed-tools"]), text(&["--disallowedTools", "--disallowed-tools"])]);
    options.extend(["--setting-sources", "--settings", "--mcp-config"].map(|name| text(&[name])));
    options.extend(providers().filter_map(|(provider, background)| {
        let help = format!("Use these explicit MCP tools in place of native tools on {}.", provider.label());
        Some(Declared { help: Some(help), ..text(&[background.replacement_servers?]) })
    }));
    options.extend([text(&["--permission-mode"]), text(&["--effort"]), option(&["--max-turns"], Takes::Number), text(&["--add-dir"])]);
    options.extend(["--strict-mcp-config", "--disable-slash-commands", "--no-session-persistence", "--dangerously-skip-permissions"].map(switch));
    options.extend(["--restricted", "--verbose", "--include-partial-messages", "--subscription-only"].map(switch));
    Parser { program: "vcx -p", options, words: "prompt" }
}

pub fn read(line: &[String]) -> Result<Options, Refusal> {
    let parser = parser();
    let given = parser.read(line)?;
    let mut task = task(&given)?;
    if !Path::new(&task.cwd).is_dir() {
        return Err(parser.refuse("Working folder does not exist.").into());
    }
    let turns = given.last("--max-turns").and_then(|turns| number(&turns));
    if turns.is_some_and(|turns| turns < 1) {
        return Err(parser.refuse("--max-turns must be positive.").into());
    }
    task.max_turns = turns.and_then(|turns| u64::try_from(turns).ok());
    for (provider, background) in background_providers() {
        let Some((flag, servers)) = background.replacement_servers.and_then(|flag| Some((flag, given.last(flag)?))) else { continue };
        if !servers.is_empty() && (!task.strict_mcp_config || task.tools.is_none() || !task.mcp_config.is_empty()) {
            return Err(parser.refuse(&format!("{flag} requires --tools and --strict-mcp-config, and replaces --mcp-config on {}.", provider.label())).into());
        }
        task.replacement_servers = Some(servers).filter(|servers| !servers.is_empty());
    }
    if let Some(schema) = Task::given(&task.json_schema) {
        Json::loads_text(schema).map_err(Failure::Failed)?;
    }
    if let Some(file) = given.last("--append-system-prompt-file").filter(|file| !file.is_empty()) {
        task.append_system_prompt.push('\n');
        task.append_system_prompt.push_str(&read_text(&Path::new(&task.cwd).join(file))?);
    }
    Ok(options(&given, task))
}

fn task(given: &Given) -> Result<Task, Failure> {
    let cwd = match given.last("--cwd") {
        Some(cwd) => cwd,
        None => std::env::current_dir().map_err(|error| Failure::Failed(vcx_agents::background::worded(&error)))?.to_string_lossy().into_owned(),
    };
    let all = |name: &str| given.all(name).map(str::to_owned).collect();
    Ok(Task {
        cwd,
        model: given.last("--model"),
        session_id: given.last("--session-id"),
        streams: given.last("--output-format").as_deref() == Some("stream-json"),
        system_prompt: given.last("--system-prompt").unwrap_or_default(),
        append_system_prompt: given.last("--append-system-prompt").unwrap_or_default(),
        json_schema: given.last("--json-schema"),
        tools: given.last("--tools"),
        allowed_tools: given.last("--allowedTools"),
        disallowed_tools: given.last("--disallowedTools"),
        setting_sources: given.last("--setting-sources"),
        settings: given.last("--settings"),
        mcp_config: all("--mcp-config"),
        replacement_servers: None,
        permission_mode: given.last("--permission-mode"),
        effort: given.last("--effort"),
        max_turns: None,
        add_dir: all("--add-dir"),
        fork_session: given.has("--fork-session"),
        strict_mcp_config: given.has("--strict-mcp-config"),
        disable_slash_commands: given.has("--disable-slash-commands"),
        no_session_persistence: given.has("--no-session-persistence"),
        dangerously_skip_permissions: given.has("--dangerously-skip-permissions"),
        restricted: given.has("--restricted"),
    })
}

fn options(given: &Given, task: Task) -> Options {
    let shortcuts: Vec<(&str, Provider)> = background_providers().filter_map(|(provider, background)| Some((background.shortcut?, provider))).collect();
    let shortcut = shortcuts.iter().rev().find(|(flag, _)| given.has(flag)).map(|(_, provider)| *provider);
    let named = given.last("--provider");
    Options {
        asked: named.as_deref().and_then(Provider::named).into_iter().chain(shortcut).collect(),
        preferred: named.or_else(|| shortcut.map(|provider| provider.name().to_owned())),
        resume: given.last("--resume"),
        output: match given.last("--output-format").as_deref() {
            Some("json") => Format::Json,
            Some("stream-json") => Format::Stream,
            _ => Format::Text,
        },
        reads_stream: given.last("--input-format").as_deref() == Some("stream-json"),
        bare_session_id: given.last("--session-id-format").or_else(|| std::env::var(FORMAT_VARIABLE).ok()).as_deref() == Some(UUID),
        subscription_only: given.has("--subscription-only"),
        prompt: given.words.join(" "),
        task,
    }
}
