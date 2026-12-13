//! How a task's options are said to `codex exec`.

use crate::background::guard::{ALLOWED_FLAG, DENIED_FLAG, WEB_TOOLS, shell_line};
use crate::background::{Failure, Run, Task, folders, read_text, text, truthy};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use std::path::Path;
use vcx_config::homes::home_directory;
use vcx_config::{Json, Provider};

/// A model named for Claude is left out: Codex then runs its own default.
const FOREIGN_MODELS: [&str; 3] = ["haiku", "sonnet", "opus"];
const FOREIGN_MODEL_PREFIX: &str = "claude-";
const SHELL: &str = "Bash";
const SERVERS: &str = "[mcp_servers.";
/// What a sealed task turns off beside its shell.
const SEALED: [&str; 9] = [
    "features.view_image=false", "features.code_mode=false", "features.multi_agent=false", "features.multi_agent_v2=false", "features.plugins=false", "features.apps=false",
    "features.hooks=false", "features.codex_hooks=false", "features.skip_host_skill_discovery=true",
];

/// The local tools a sealed task names.
fn local_tools(task: &Task) -> impl Iterator<Item = &str> {
    Task::names(&task.tools).filter(|name| task.replacement_servers.is_none() && !name.is_empty() && !WEB_TOOLS.contains(name))
}

/// Why Codex cannot run this task, or an error for one no other provider may take either.
pub(super) fn refused(task: &Task) -> Result<Option<&'static str>, Failure> {
    if local_tools(task).any(|name| name != SHELL) {
        return Ok(Some("Codex cannot preserve this explicit local-tool allowlist."));
    }
    match Task::given(&task.permission_mode) {
        None | Some("bypassPermissions" | "default") => Ok(None),
        Some(_) => Err(Failure::Failed("Codex cannot preserve this permission mode in a background task.".into())),
    }
}

/// `words` as one `-c` option each.
fn configured(words: impl IntoIterator<Item = impl Into<String>>) -> impl Iterator<Item = String> {
    words.into_iter().flat_map(|word| ["-c".to_owned(), word.into()])
}

pub(super) fn command(run: &Run, resume: Option<&str>, hooks: &Json) -> Result<Vec<String>, Failure> {
    let task = run.task;
    let sealed = task.tools.is_some();
    let shell = (!sealed || local_tools(task).any(|name| name == SHELL)) && !Task::names(&task.disallowed_tools).any(|name| name == SHELL);
    let mut command = vec!["codex".to_owned(), "exec".to_owned()];
    if let Some(session) = resume {
        command.extend([if task.fork_session { "fork" } else { "resume" }.to_owned(), session.to_owned()]);
    }
    command.extend(["--json", "--skip-git-repo-check"].map(str::to_owned));
    command.extend(task.no_session_persistence.then(|| "--ephemeral".to_owned()));
    command.extend(sandbox(task, task.bypasses(run.settings), shell));
    command.extend(refused_servers(task, run.account));
    command.extend(servers(task)?);
    if hooks.entries().next().is_some() {
        command.push("--dangerously-bypass-hook-trust".into());
        command.extend(configured(["features.hooks=true", "features.codex_hooks=true"]));
        command.extend(configured(hooks.entries().map(|(event, groups)| format!("hooks.{event}={}", toml(groups)))));
    }
    if let Some(model) = Task::given(&task.model).filter(|model| !FOREIGN_MODELS.contains(model) && !model.starts_with(FOREIGN_MODEL_PREFIX)) {
        command.extend(["--model".to_owned(), model.to_owned()]);
    }
    if let Some(effort) = Task::given(&task.effort) {
        command.extend(configured([format!("model_reasoning_effort={}", Json::from(effort).dumps())]));
    }
    if !sealed {
        command.extend(task.add_dir.iter().flat_map(|folder| ["--add-dir".to_owned(), folder.clone()]));
    }
    Ok(command)
}

fn toml(value: &Json) -> String {
    match value {
        Json::Object(entries) => format!("{{{}}}", entries.iter().map(|(key, value)| format!("{}={}", Json::from(key.as_str()).dumps(), toml(value))).collect::<Vec<_>>().join(",")),
        Json::Array(items) => format!("[{}]", items.iter().map(toml).collect::<Vec<_>>().join(",")),
        plain => plain.dumps(),
    }
}

/// The task's hooks, behind the guards that hold its refused and allowed tools.
pub(super) fn guarded_hooks(task: &Task) -> Result<Json, Failure> {
    const EVENT: &str = "PreToolUse";
    let mut hooks = task.custom_settings()?.get("hooks").cloned().unwrap_or_default();
    let refused = Task::given(&task.disallowed_tools).map(|names| (DENIED_FLAG, names));
    let allowed = task.tools.as_deref().filter(|_| task.replacement_servers.is_none()).map(|names| (ALLOWED_FLAG, names));
    for (flag, names) in refused.into_iter().chain(allowed) {
        let binary = std::env::current_exe().map_err(|error| Failure::Failed(crate::background::worded(&error)))?;
        let guard = Json::from([("type", "command".into()), ("command", shell_line([&*binary.to_string_lossy(), flag, names]).into())]);
        let mut groups = vec![Json::from([("matcher", ".*".into()), ("hooks", Json::Array(vec![guard]))])];
        groups.extend(hooks.get(EVENT).and_then(Json::as_array).unwrap_or_default().iter().cloned());
        hooks.set(EVENT, Json::Array(groups));
    }
    Ok(hooks)
}

fn sandbox(task: &Task, bypass: bool, shell: bool) -> Vec<String> {
    let Some(tools) = &task.tools else {
        let mut flags: Vec<String> = match bypass {
            true => vec!["--dangerously-bypass-approvals-and-sandbox".into()],
            false => ["--sandbox", "read-only", "-c", "approval_policy=\"never\""].map(str::to_owned).to_vec(),
        };
        flags.extend(configured((!shell).then_some("features.shell_tool=false")));
        return flags;
    };
    let web = task.replacement_servers.is_none() && tools.contains("Web");
    let mode = if shell && bypass { "danger-full-access" } else { "read-only" };
    let mut flags = vec!["--ignore-user-config".to_owned(), "--ignore-rules".to_owned()];
    flags.extend(configured(["approval_policy=\"never\"".to_owned(), format!("sandbox_mode=\"{mode}\""), "project_doc_max_bytes=0".to_owned(), format!("features.shell_tool={shell}")]));
    flags.extend(configured(SEALED));
    flags.extend(configured([format!("web_search=\"{}\"", if web { "live" } else { "disabled" })]));
    flags
}

/// Turns off the MCP servers of his own configuration a strict or refusing task must not reach.
fn refused_servers(task: &Task, account: &Json) -> Vec<String> {
    let refused = Task::given(&task.disallowed_tools);
    let mut flags = Vec::new();
    if task.tools.is_none() && (task.strict_mcp_config || refused.is_some()) {
        flags.extend(configured(task.strict_mcp_config.then_some("mcp_servers={}")));
        let home = text(account, "home").map_or_else(|| home_directory().join(Provider::Codex.facts().home), Into::into);
        let above = folders(&task.cwd).into_iter().map(|folder| folder.join(".codex/config.toml"));
        for file in std::iter::once(home.join("config.toml")).chain(above) {
            let configuration = read_text(&file).unwrap_or_default();
            let reached = |name: &&str| task.strict_mcp_config || refused.is_some_and(|tools| tools.split(',').any(|tool| tool.contains(&format!("mcp__{name}"))));
            flags.extend(configured(configuration.lines().filter_map(server_name).filter(reached).map(|name| format!("mcp_servers.{name}.enabled=false"))));
        }
    }
    flags.extend(configured(refused.into_iter().flat_map(|_| ["features.apps=false", "features.plugins=false"])));
    flags
}

/// The server whose table this line of a configuration opens.
fn server_name(line: &str) -> Option<&str> {
    let name = line.strip_prefix(SERVERS)?.split(']').next()?;
    let closed = line[SERVERS.len() + name.len()..].starts_with(']');
    (closed && !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')).then_some(name)
}

fn servers(task: &Task) -> Result<Vec<String>, Failure> {
    let mut flags = Vec::new();
    for config in task.replacement_servers.iter().chain(task.mcp_config.iter().filter(|_| task.replacement_servers.is_none())) {
        if task.tools.is_some() && task.replacement_servers.is_none() {
            return Err(Failure::Failed("An explicit MCP configuration cannot be added to a sealed tool allowlist.".into()));
        }
        let written = if config.trim_start().starts_with('{') { config.clone() } else { read_text(&Path::new(&task.cwd).join(config))? };
        let mut servers = Json::default();
        for (name, server) in Json::loads_text(&written)?.get("mcpServers").into_iter().flat_map(Json::entries) {
            servers.set(name, server_entry(server, task.replacement_servers.is_some())?);
        }
        flags.extend(configured([format!("mcp_servers={}", toml(&servers))]));
    }
    Ok(flags)
}

fn server_entry(server: &Json, replaces_native_tools: bool) -> Result<Json, Failure> {
    if !server.get("type").is_none_or(|kind| matches!(kind.as_str(), Some("stdio" | "http"))) {
        return Err(Failure::Unavailable("This MCP transport requires Claude.".into()));
    }
    let mut entry = Json::default();
    if server.get("command").is_some() {
        for key in ["command", "args", "env"] {
            if let Some(value) = server.get(key) {
                entry.set(key, value.clone());
            }
        }
    } else if let Some(url) = server.get("url") {
        entry.set("url", url.clone());
        entry.set("http_headers", server.get("headers").cloned().unwrap_or_default());
    } else {
        return Err(Failure::Failed("An MCP server needs a command or URL.".into()));
    }
    entry.set("enabled", (!truthy(server.get("disabled"))).into());
    if replaces_native_tools {
        entry.set("required", true.into());
        entry.set("default_tools_approval_mode", "approve".into());
    }
    Ok(entry)
}

/// The files and instructions of one turn, written in `folder`.
pub(super) fn input(task: &Task, content: &[Json], folder: &Path) -> Result<Vec<String>, Failure> {
    let save = |name: String, bytes: &[u8]| {
        let file = folder.join(name);
        std::fs::write(&file, bytes).map_err(|error| Failure::file(&error, &file))?;
        Ok::<String, Failure>(file.to_string_lossy().into_owned())
    };
    let mut flags = Vec::new();
    for (index, piece) in content.iter().enumerate().filter(|(_, piece)| text(piece, "type") == Some("image")) {
        let data = piece.get("source").and_then(|source| text(source, "data")).unwrap_or_default();
        let image = BASE64.decode(data).map_err(|error| Failure::Failed(error.to_string()))?;
        flags.extend(["--image".to_owned(), save(format!("{index}.png"), &image)?]);
    }
    if let Some(schema) = Task::given(&task.json_schema) {
        flags.extend(["--output-schema".to_owned(), save("schema.json".to_owned(), schema.as_bytes())?]);
    }
    let system = task.system();
    flags.extend(configured((!system.is_empty()).then(|| format!("developer_instructions={}", Json::from(system).dumps()))));
    Ok(flags)
}
