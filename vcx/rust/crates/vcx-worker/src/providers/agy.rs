//! Antigravity (`agy acp`): it reports none of what it runs with, which is read from its files.

use super::{Behaviour, Boxed, Configure, ListSkills, Sources, Update, claude};
use crate::capabilities::{Capabilities, command, file_hint, read_json, tilde};
use crate::instructions::standardized;
use crate::provider::{Start, Started, environment};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use vcx_agents::Connection;
use vcx_agents::agy::{AgyConnection, AgyOptions};
use vcx_agents::capabilities::hook_summary;
use vcx_config::{Account, Provider};

/// Tells his Antigravity rules that VCX hands it the Claude instructions itself.
const MAPPED_INSTRUCTIONS: &str = "VCX_AGY_MAPPED_INSTRUCTIONS";

pub(crate) struct Own;

async fn connect(start: Start<'_>) -> Result<Started, String> {
    let mut environment = environment(start.account, &vcx_config::homes::home_directory(), start.fleet);
    environment.push((MAPPED_INSTRUCTIONS.into(), "1".into()));
    let options = AgyOptions { command: start.fixture, cwd: start.cwd.to_owned(), environment: Some(environment), log: Some(start.log) };
    let (agy, incoming) = AgyConnection::start(options).await.map_err(|error| error.message)?;
    Ok((Connection::Agy(agy), incoming))
}

fn workspace_folders(cwd: &Path) -> Vec<PathBuf> {
    let cwd = standardized(cwd);
    let Some(root) = cwd.ancestors().find(|folder| folder.join(".git").exists()) else { return vec![cwd] };
    let mut paths: Vec<_> = cwd.ancestors().take_while(|folder| *folder != root).chain([root]).map(Path::to_path_buf).collect();
    paths.reverse();
    paths
}

/// The instruction files it reads itself.
fn native_files(home: &Path, cwd: &Path) -> Vec<PathBuf> {
    let global = home.join(".gemini");
    [global.clone(), global.join("config")].into_iter()
        .chain(workspace_folders(cwd).into_iter().flat_map(|folder| [folder.clone(), folder.join(".agents")]))
        .flat_map(|folder| ["AGENTS.md", "GEMINI.md"].map(|name| folder.join(name)))
        .filter(|file| file.is_file()).collect()
}

fn hook_summaries(config: &Value) -> Vec<String> {
    let events = config.as_object().into_iter().flatten().flat_map(|(_, group)| group.as_object().into_iter().flatten());
    events.flat_map(|(event, groups)| groups.as_array().into_iter().flatten().flat_map(move |group| {
        let hooks = group["hooks"].as_array().map(Vec::as_slice).unwrap_or_else(|| std::slice::from_ref(group));
        hooks.iter().map(move |hook| hook_summary(hook, event, group["matcher"].as_str(), None))
    })).collect()
}

fn instruction_files(home: &Path, cwd: &Path) -> Vec<String> {
    let paths = native_files(home, cwd).into_iter().chain(claude::files::instructions(&home.join(".claude"), cwd, home));
    let mut seen = HashSet::new();
    tilde(paths.filter(|path| seen.insert(std::fs::canonicalize(path).unwrap_or_else(|_| path.clone()))).collect(), home)
}

fn hooks(home: &Path, cwd: &Path) -> Vec<String> {
    let configs = std::iter::once(home.join(".gemini/config/hooks.json")).chain(workspace_folders(cwd).into_iter().map(|folder| folder.join(".agents/hooks.json")));
    configs.filter_map(|file| read_json(&file)).flat_map(|config| hook_summaries(&config)).collect()
}

/// Everything agy runs with, read from its files: it reports none of it.
fn read(own: &mut Capabilities, home: &Path, cwd: &Path) {
    own.instructions = instruction_files(home, cwd);
    own.hooks = hooks(home, cwd);
    let config = home.join(".gemini/config");
    let project_configs: Vec<_> = workspace_folders(cwd).into_iter().map(|folder| folder.join(".agents")).collect();
    let configs = std::iter::once(config.clone()).chain(project_configs.iter().cloned());
    let servers: BTreeMap<String, bool> = configs.filter_map(|root| read_json(&root.join("mcp_config.json")))
        .filter_map(|config| config["mcpServers"].as_object().cloned())
        .flat_map(|servers| servers.into_iter().map(|(name, server)| (name, server["disabled"] == true))).collect();
    own.mcp = servers.into_iter().map(|(name, disabled)| format!("{name} · {}", if disabled { "disabled" } else { "configured" })).collect();
    let skill_roots = [home.join(".gemini/skills"), config.join("skills"), home.join(".gemini/antigravity-cli/skills")]
        .into_iter().chain(project_configs.iter().map(|folder| folder.join("skills")));
    let mut skills: BTreeMap<String, PathBuf> = BTreeMap::new();
    for entry in skill_roots.flat_map(|root| std::fs::read_dir(root).into_iter().flatten().flatten()).filter(|entry| entry.path().join("SKILL.md").is_file()) {
        if let Ok(name) = entry.file_name().into_string() {
            skills.entry(name).or_insert_with(|| entry.path().join("SKILL.md"));
        }
    }
    own.legacy_command_paths = claude::files::commands(&home.join(".claude"), cwd).into_iter().filter(|(name, _)| !skills.contains_key(name)).collect();
    own.provider_commands = skills.iter().map(|(name, path)| command(name, "Antigravity skill", "Antigravity", Provider::Agy, &file_hint(path)))
        .chain(own.legacy_command_paths.iter().map(|(name, path)| command(name, "Claude command", "Claude command", Provider::Agy, &file_hint(Path::new(path))))).collect();
    own.skills = skills.into_keys().chain(own.legacy_command_paths.keys().cloned()).collect();
    own.skills.sort();
}

impl Behaviour for Own {
    fn connect<'a>(&self, start: Start<'a>) -> Boxed<'a, Result<Started, String>> {
        Box::pin(connect(start))
    }

    fn developer_instructions(&self, _account: &Account, cwd: &str, home: &Path) -> String {
        claude::mapped::developer_instructions(cwd, home, &native_files(home, Path::new(cwd)))
    }

    fn refresh<'a>(&self, sources: Sources<'a>) -> Boxed<'a, Option<Update>> {
        let (home, cwd) = (sources.home.to_owned(), sources.cwd.to_owned());
        let update: Update = Box::new(move |own| {
            read(own, &home, &cwd);
            None
        });
        Box::pin(std::future::ready(Some(update)))
    }

    fn list_skills(&self) -> Option<ListSkills> {
        None
    }

    fn catalog(&self, _own: &mut Capabilities, _catalog: &Value) -> Option<String> {
        None
    }

    fn configure(&self) -> Option<Configure> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capabilities::tests::{folder, write};

    #[test]
    fn reads_the_hint_of_a_skill_from_its_frontmatter() {
        let root = folder("agy-hints");
        write(&root.join(".gemini/skills/s14/SKILL.md"), "---\nname: s14\nargument-hint: '[pr|msg]'\n---\n");
        write(&root.join(".gemini/skills/plain/SKILL.md"), "# no frontmatter\nargument-hint: [a|b]\n");
        let mut capabilities = Capabilities::default();

        read(&mut capabilities, &root, &root);

        let options: Vec<(&str, &[String])> = capabilities.provider_commands.iter().map(|command| (command.name.as_str(), command.options.as_slice())).collect();
        assert_eq!(options, [("/plain", &[][..]), ("/s14", &["pr", "msg"].map(String::from)[..])]);
    }

    #[test]
    fn lists_antigravity_hooks_skills_and_servers_from_configuration() {
        let root = folder("agy");
        let config = root.join(".gemini/config");
        write(&config.join("hooks.json"), r#"{"bridge":{"SessionStart":[{"type":"command","command":"python3 bridge.py session"}]}}"#);
        write(&config.join("mcp_config.json"), r#"{"mcpServers":{"my-rag":{"serverUrl":"http://localhost:47311"},"off":{"disabled":true}}}"#);
        write(&config.join("skills/sm/SKILL.md"), "");
        write(&root.join(".claude/commands/review.md"), "");
        let mut capabilities = Capabilities::default();

        read(&mut capabilities, &root, &root);

        assert!(capabilities.hooks[0].starts_with("bridge.py · SessionStart"));
        assert_eq!(capabilities.mcp, ["my-rag · configured", "off · disabled"]);
        assert_eq!(capabilities.skills, ["review", "sm"]);
        assert_eq!(capabilities.skill(Provider::Agy, "/agy:skill:sm").unwrap().text, "/sm");
        assert!(capabilities.skill(Provider::Agy, "/review branch").unwrap().text.ends_with("Arguments: branch"));
    }
}
