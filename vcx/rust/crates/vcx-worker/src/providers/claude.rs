//! Claude: it reads his instructions, skills and hooks itself, and reports the rest in its catalog.

pub(crate) mod files;
pub mod mapped;

use super::{Behaviour, Boxed, Configure, ListSkills, Sources, Update};
use crate::capabilities::{Capabilities, command, folders, tilde, unavailable};
use crate::instructions::{SESSION_TASKS, SKILLED_AGENT_INSTRUCTIONS, joined};
use crate::provider::{Start, Started, environment, has_token, profile};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;
use vcx_agents::Connection;
use vcx_agents::claude::stream::ClaudePaths;
use vcx_agents::claude::{ClaudeConnection, ClaudeOptions, catalog};
use vcx_config::{Account, Provider};

/// VCX's own Claude settings, layered over his when the file exists.
const SETTINGS: &str = "claude-settings.json";
const CATALOG_TIMEOUT: Duration = Duration::from_secs(25);

pub(crate) struct Own;

async fn connect(start: Start<'_>) -> Result<Started, String> {
    let home = vcx_config::homes::home_directory();
    let environment = environment(start.account, &home, start.fleet);
    let cwd = start.cwd.to_owned();
    // Without its token, a token account would run on the default login, its usage and limit included.
    if start.settings.account_token_ending(&start.account.id).is_some() && !has_token(start.account, &environment) {
        return Err(format!("The token of {} could not be read from the keychain: add it again in Settings > Accounts.", start.account.name));
    }
    let profile = profile(start.account, &home).map(|(_, profile)| PathBuf::from(profile));
    let settings = Some(start.settings_folder.join(SETTINGS)).filter(|file| file.exists());
    let options = ClaudeOptions { command: start.fixture, cwd, mode: start.mode.to_owned(), environment: Some(environment), log: Some(start.log), settings, paths: ClaudePaths::standard(profile.clone()), profile };
    let (claude, incoming) = ClaudeConnection::start(options).await.map_err(|error| error.message)?;
    Ok((Connection::Claude(claude), incoming))
}

/// The Swift `applyClaudeCatalog`.
fn apply_catalog(own: &mut Capabilities, reported: &Value) -> Option<String> {
    let read = catalog::read(reported);
    if let Some(commands) = reported["commands"].as_array() {
        own.provider_commands = commands.iter().flat_map(|entry| {
            let detail = entry["description"].as_str().unwrap_or("Claude command");
            let hint = entry["argumentHint"].as_str().unwrap_or_default();
            let aliases = entry["aliases"].as_array().into_iter().flatten().filter_map(Value::as_str);
            entry["name"].as_str().into_iter().chain(aliases).map(|name| command(name, detail, "Claude", Provider::Claude, hint)).collect::<Vec<_>>()
        }).collect();
        own.skills = read.skills;
        own.builtin_commands = read.commands;
    }
    if reported["mcp_servers"].is_array() {
        own.mcp = read.mcp;
    }
    read.mode
}

impl Behaviour for Own {
    fn connect<'a>(&self, start: Start<'a>) -> Boxed<'a, Result<Started, String>> {
        Box::pin(connect(start))
    }

    fn developer_instructions(&self, _account: &Account, _cwd: &str, _home: &Path) -> String {
        joined(&[SKILLED_AGENT_INSTRUCTIONS, SESSION_TASKS])
    }

    /// Hooks and instructions from his files, the rest from its catalog.
    fn refresh<'a>(&self, sources: Sources<'a>) -> Boxed<'a, Option<Update>> {
        Box::pin(async move {
            let hooks = files::hooks(sources.folder, &folders(sources.cwd), &[sources.settings_folder.join(SETTINGS)]);
            let instructions = tilde(files::instructions(sources.folder, sources.cwd, sources.home), sources.home);
            // Recorded, its lists come with the catalog it sends itself.
            let catalog = if sources.recorded { Ok(json!({})) } else { sources.agent.request("vcx/catalog", json!({}), CATALOG_TIMEOUT).await };
            let update: Update = Box::new(move |own| {
                (own.hooks, own.instructions) = (hooks, instructions);
                match catalog {
                    Ok(catalog) => apply_catalog(own, &catalog),
                    Err(error) => {
                        own.mcp = unavailable(&error.message);
                        None
                    }
                }
            });
            Some(update)
        })
    }

    fn list_skills(&self) -> Option<ListSkills> {
        None
    }

    fn catalog(&self, own: &mut Capabilities, catalog: &Value) -> Option<String> {
        apply_catalog(own, catalog)
    }

    fn configure(&self) -> Option<Configure> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_claude_commands_with_their_aliases_and_keeps_mcp_when_the_catalog_has_none() {
        let mut capabilities = Capabilities { mcp: vec!["kept".into()], ..Capabilities::default() };
        let catalog = json!({"commands": [{"name": "review", "aliases": ["rv"], "description": "Review"}, {"name": "compact", "builtin": true}], "current_permission_mode": "default"});

        let mode = apply_catalog(&mut capabilities, &catalog);

        let names: Vec<&str> = capabilities.provider_commands.iter().map(|command| command.name.as_str()).collect();
        assert_eq!(names, ["/review", "/rv", "/compact"]);
        assert_eq!((capabilities.skills, capabilities.builtin_commands, capabilities.mcp, mode), (vec!["review".into()], vec!["compact".into()], vec!["kept".into()], Some("ask".into())));
    }

    #[test]
    fn offers_the_words_of_a_bracketed_hint_and_none_for_free_text() {
        let catalog = json!({"commands": [
            {"name": "s14", "description": "Round", "argumentHint": "[pr|msg|mail|todo]"},
            {"name": "clear", "argumentHint": "[name]", "builtin": true},
            {"name": "review", "argumentHint": "<file>"},
            {"name": "run", "argumentHint": "[a|b] [path]"},
        ]});
        let mut capabilities = Capabilities::default();

        apply_catalog(&mut capabilities, &catalog);

        let options: Vec<&[String]> = capabilities.provider_commands.iter().map(|command| command.options.as_slice()).collect();
        assert_eq!(options, [&["pr", "msg", "mail", "todo"].map(String::from)[..], &[], &[], &[]]);
    }
}
