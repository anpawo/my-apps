//! Codex: `codex app-server` runs his skills, and his Claude instructions and commands mapped for it.

use super::{Behaviour, Boxed, Configure, ListSkills, Sources, Update, claude};
use crate::backend::REQUEST_TIMEOUT;
use crate::capabilities::{Capabilities, command, file_hint, folders, tilde, unavailable};
use crate::fleet;
use crate::instructions;
use crate::provider::{self, Start, Started, environment};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use vcx_agents::capabilities::{hook_summary, mcp_summary};
use vcx_agents::{Agent, AgentError, Connection};
use vcx_config::{Account, Provider};

mod remote;

const COMMAND: [&str; 2] = ["codex", "app-server"];
const LOG_LIMIT: u64 = 1024 * 1024;
const CATALOG_TIMEOUT: Duration = Duration::from_secs(15);
const MCP_PAGE: u64 = 100;
/// The instruction files VCX lists, all it finds in each folder.
const INSTRUCTIONS: [&str; 2] = ["AGENTS.md", "AGENTS.override.md"];
/// The files it reads itself in each folder, the first one found only.
const NATIVE_FILES: [&str; 2] = ["AGENTS.override.md", "AGENTS.md"];

pub(crate) struct Own;

/// `program` (`codex app-server`, or a test's agent) under `env`, with the environment the other agents get: only names
/// are removed and PATH, CODEX_HOME and the session's files set on its command line, since any process can read
/// another's arguments.
fn codex_command(environment: &[(String, String)], program: Vec<String>) -> Vec<String> {
    let mut command = vec!["/usr/bin/env".to_owned()];
    for (key, _) in std::env::vars().filter(|(key, _)| !environment.iter().any(|(kept, _)| kept == key)) {
        command.extend(["-u".to_owned(), key]);
    }
    command.extend(environment.iter().filter(|(key, _)| key == "PATH" || key == "CODEX_HOME" || fleet::VARIABLES.contains(&key.as_str())).map(|(key, value)| format!("{key}={value}")));
    command.extend(program);
    command
}

/// Opens the log for appending, cut back to its last half once past the limit, as `vcx-agents` keeps the other
/// agents' logs (its own opener is private to it).
fn open_log(path: &Path) -> std::io::Result<std::fs::File> {
    use std::io::{Read, Seek, SeekFrom};
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if std::fs::metadata(path).is_ok_and(|meta| meta.len() > LOG_LIMIT) {
        let mut old = std::fs::File::open(path)?;
        old.seek(SeekFrom::End(-((LOG_LIMIT / 2) as i64)))?;
        let mut kept = Vec::new();
        old.read_to_end(&mut kept)?;
        std::fs::write(path, kept)?;
    }
    std::fs::OpenOptions::new().create(true).append(true).open(path)
}

async fn connect(start: Start<'_>) -> Result<Started, String> {
    let environment = environment(start.account, &vcx_config::homes::home_directory(), start.fleet);
    let recorded = start.fixture.is_some();
    let command = codex_command(&environment, start.fixture.unwrap_or_else(|| COMMAND.map(str::to_owned).into()));
    let log = open_log(&start.log).map_err(|error| format!("Cannot open the agent log: {error}"))?;
    let (agent, incoming) = Agent::spawn(&command, Path::new(start.cwd), Stdio::from(log)).map_err(|error| format!("Cannot start the agent: {error}"))?;
    if let Err(error) = greet(&agent, recorded).await {
        agent.close();
        return Err(error);
    }
    Ok((Connection::Codex(agent), incoming))
}

/// Codex is a JSON-RPC server to greet and to ask for its sign-in, which a recorded one is not asked for.
async fn greet(agent: &Agent, recorded: bool) -> Result<(), String> {
    let failed = |error: AgentError| error.message;
    let client = json!({"clientInfo": {"name": "vcx", "title": "Vibe Code X", "version": "0.2.0"}, "capabilities": {"experimentalApi": true}});
    agent.request("initialize", client, REQUEST_TIMEOUT).await.map_err(failed)?;
    agent.notify("initialized", None).map_err(failed)?;
    if !recorded {
        let status = agent.request("account/read", json!({"refreshToken": false}), REQUEST_TIMEOUT).await.map_err(failed)?;
        if status["account"]["type"] != "chatgpt" {
            return Err("Sign in with a ChatGPT subscription in Settings. vcx does not use API-key billing.".into());
        }
    }
    Ok(())
}

/// Its own files, then his Claude ones mapped for it.
fn instruction_files(folder: &Path, home: &Path, cwd: &Path) -> Vec<String> {
    let native = std::iter::once(folder.join("AGENTS.md")).chain(folders(cwd).iter().flat_map(|folder| INSTRUCTIONS.map(|name| folder.join(name)))).filter(|path| path.exists()).collect();
    let files: BTreeSet<String> = tilde(native, home).into_iter().chain(tilde(claude::files::instructions(&home.join(".claude"), cwd, home), home)).collect();
    files.into_iter().collect()
}

async fn hooks(agent: &Connection, thread: &str) -> Result<Vec<String>, AgentError> {
    let result = agent.request("hooks/list", json!({"threadId": thread}), CATALOG_TIMEOUT).await?;
    Ok(result["data"].as_array().into_iter().flatten().flat_map(|group| group["hooks"].as_array().cloned().unwrap_or_default())
        .map(|hook| hook_summary(&hook, hook["eventName"].as_str().unwrap_or("Hook"), None, None)).collect())
}

async fn mcp_servers(agent: &Connection, thread: &str) -> Result<Vec<String>, AgentError> {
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

fn list_skills(own: &mut Capabilities, listed: &Value, home: &Path, cwd: &Path) {
    let entries: Vec<&Value> = listed["data"].as_array().into_iter().flatten().flat_map(|group| group["skills"].as_array().into_iter().flatten()).filter(|skill| skill["enabled"] != false).collect();
    own.skill_paths = entries.iter().filter_map(|skill| Some((skill["name"].as_str()?.to_owned(), skill["path"].as_str()?.to_owned()))).rev().collect();
    own.provider_commands = entries.iter().filter_map(|skill| {
        let hint = skill["path"].as_str().map(|path| file_hint(Path::new(path))).unwrap_or_default();
        Some(command(skill["name"].as_str()?, skill["description"].as_str().unwrap_or("Codex skill"), "Codex skill", Provider::Codex, &hint))
    }).collect();
    own.legacy_command_paths = claude::files::commands(&home.join(".claude"), cwd).into_iter().filter(|(name, _)| !own.skill_paths.contains_key(name)).collect();
    let legacy = own.legacy_command_paths.iter().map(|(name, path)| command(name, "Claude command translated for Codex", "Claude command", Provider::Codex, &file_hint(Path::new(path))));
    own.provider_commands.extend(legacy);
    let names: BTreeSet<String> = entries.iter().filter_map(|skill| skill["name"].as_str().map(str::to_owned)).chain(own.legacy_command_paths.keys().cloned()).collect();
    own.skills = names.into_iter().collect();
}

impl Behaviour for Own {
    fn connect<'a>(&self, start: Start<'a>) -> Boxed<'a, Result<Started, String>> {
        Box::pin(connect(start))
    }

    fn developer_instructions(&self, account: &Account, cwd: &str, home: &Path) -> String {
        let folders = std::iter::once(provider::folder(account, home)).chain(instructions::folders(cwd));
        let native: Vec<PathBuf> = folders.filter_map(|folder| NATIVE_FILES.iter().map(|name| folder.join(name)).find(|file| file.exists())).collect();
        claude::mapped::developer_instructions(cwd, home, &native)
    }

    fn refresh<'a>(&self, sources: Sources<'a>) -> Boxed<'a, Option<Update>> {
        Box::pin(async move {
            let instructions = instruction_files(sources.folder, sources.home, sources.cwd);
            let missing = |error: AgentError| unavailable(&error.message);
            let hooks = hooks(sources.agent, sources.thread).await.unwrap_or_else(missing);
            let mcp = mcp_servers(sources.agent, sources.thread).await.unwrap_or_else(missing);
            let update: Update = Box::new(move |own| {
                (own.hooks, own.mcp, own.instructions) = (hooks, mcp, instructions);
                None
            });
            Some(update)
        })
    }

    fn list_skills(&self) -> Option<ListSkills> {
        Some(list_skills)
    }

    fn catalog(&self, _own: &mut Capabilities, _catalog: &Value) -> Option<String> {
        None
    }

    fn configure(&self) -> Option<Configure> {
        Some(|backend, argument| Box::pin(remote::configure(backend, argument)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capabilities::tests::{folder, write};

    #[test]
    fn reads_the_hint_of_a_skill_from_its_frontmatter() {
        let root = folder("codex-hints");
        let skill = root.join("codex/sweeper/SKILL.md");
        write(&skill, "---\nname: sweeper\nargument-hint: \"[run|scan|list]\"\n---\n# sweeper\nargument-hint: [no|body]\n");
        let listed = json!({"data": [{"skills": [{"name": "sweeper", "path": skill}]}]});
        let mut capabilities = Capabilities::default();

        list_skills(&mut capabilities, &listed, &root, &root);

        assert_eq!(capabilities.provider_commands[0].options, ["run", "scan", "list"]);
    }

    #[test]
    fn codex_gets_the_session_files_on_its_command_line_and_runs_the_given_agent() {
        let environment = environment(&provider::built_in(Provider::Codex), Path::new("/Users/fixture"), "/tmp/fleet-a/task.context");

        let command = codex_command(&environment, vec!["/usr/bin/python3".into(), "agent.py".into()]);

        assert!(command.contains(&"VCX_TASK_FILE=/tmp/fleet-a/task.goal".to_owned()), "{command:?}");
        assert_eq!(command[command.len() - 2..], ["/usr/bin/python3", "agent.py"]);
    }
}
