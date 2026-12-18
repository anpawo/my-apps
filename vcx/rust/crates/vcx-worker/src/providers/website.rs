//! What every website's provider does: no commands, hooks or settings of their own, one site per provider, and his
//! Claude skills sent as their text since a site cannot read files.

use super::{Behaviour, Boxed, Configure, ListSkills, Sources, Update};
use super::claude;
use crate::capabilities::{Capabilities, command, file_field, file_hint};
use crate::provider::{Start, Started, environment};
use serde_json::Value;
use std::path::Path;
use vcx_agents::Connection;
use vcx_agents::website::{WebConnection, WebOptions};
use vcx_config::{Account, Provider};
use std::rc::Rc;

/// The site's provider, the deep skill's script its rounds run, and its variant of `Connection`.
pub(crate) struct Own {
    pub provider: Provider,
    pub runner: &'static str,
    pub wrap: fn(Rc<WebConnection>) -> Connection,
}

async fn connect(own: &Own, start: Start<'_>) -> Result<Started, String> {
    let home = vcx_config::homes::home_directory();
    let environment = environment(start.account, &home, start.fleet);
    let options = WebOptions { provider: own.provider, runner: own.runner.into(), cwd: start.cwd.to_owned(), environment: Some(environment), home };
    let (web, incoming) = WebConnection::start(options);
    Ok(((own.wrap)(web), incoming))
}

/// His Claude skills and commands, a skill over a command of its name, each sent with its file's text.
fn read_skills(own: &mut Capabilities, provider: Provider, claude: &Path, cwd: &Path) {
    let mut paths = claude::files::commands(claude, cwd);
    paths.extend(claude::files::skills(claude, cwd));
    own.provider_commands = paths.iter().map(|(name, path)| {
        let path = Path::new(path);
        let detail = Some(file_field(path, "description")).filter(|text| !text.is_empty()).unwrap_or_else(|| "Claude skill".into());
        command(name, &detail, "Claude skill, sent as text", provider, &file_hint(path))
    }).collect();
    own.skills = paths.keys().cloned().collect();
    own.inline_skill_paths = paths;
}

impl Behaviour for Own {
    fn connect<'a>(&self, start: Start<'a>) -> Boxed<'a, Result<Started, String>> {
        let (provider, runner, wrap) = (self.provider, self.runner, self.wrap);
        Box::pin(async move { connect(&Own { provider, runner, wrap }, start).await })
    }

    /// A website hears only his words: VCX's instructions are for agents that run commands.
    fn developer_instructions(&self, _account: &Account, _cwd: &str, _home: &Path) -> String {
        String::new()
    }

    fn refresh<'a>(&self, sources: Sources<'a>) -> Boxed<'a, Option<Update>> {
        let (provider, claude, cwd) = (self.provider, sources.home.join(".claude"), sources.cwd.to_owned());
        let update: Update = Box::new(move |own| {
            read_skills(own, provider, &claude, &cwd);
            own.hooks = vec!["Only your reply format (reply-format.md) goes with each message".into()];
            own.mcp = vec!["No tools: a website cannot run commands here".into()];
            own.instructions = vec!["Your messages and your reply format reach the website".into()];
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
    fn lists_his_claude_skills_and_sends_a_skill_as_its_text_without_frontmatter() {
        let root = folder("website-skills");
        write(&root.join(".claude/skills/ss/SKILL.md"), "---\nname: ss\ndescription: Session summary\n---\nSum up the session.\n");
        let mut capabilities = Capabilities::default();

        read_skills(&mut capabilities, Provider::Glm, &root.join(".claude"), &root.join("project"));
        let skill = capabilities.skill(Provider::Glm, "/ss short").unwrap();

        assert_eq!(capabilities.provider_commands.iter().map(|command| (command.name.as_str(), command.detail.as_str())).collect::<Vec<_>>(), [("/ss", "Session summary")]);
        assert!(skill.text.contains("Arguments: short") && skill.text.ends_with("Sum up the session.") && !skill.text.contains("description:"));
        assert_eq!(skill.shown, "/ss short");
    }
}
