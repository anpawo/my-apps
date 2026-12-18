//! The open models on their websites: no skills, commands, hooks or settings of their own; the model picks the site.

use super::{Behaviour, Boxed, Configure, ListSkills, Sources, Update};
use crate::capabilities::Capabilities;
use crate::provider::{Start, Started, environment};
use serde_json::Value;
use std::path::Path;
use vcx_agents::Connection;
use vcx_agents::webchat::{WebConnection, WebOptions};
use vcx_config::Account;

pub(crate) struct Own;

/// The site is the model the session opens its thread with; until then the first one.
async fn connect(start: Start<'_>) -> Result<Started, String> {
    let home = vcx_config::homes::home_directory();
    let environment = environment(start.account, &home, start.fleet);
    let options = WebOptions { model: String::new(), cwd: start.cwd.to_owned(), environment: Some(environment), home };
    let (web, incoming) = WebConnection::start(options);
    Ok((Connection::Webchat(web), incoming))
}

impl Behaviour for Own {
    fn connect<'a>(&self, start: Start<'a>) -> Boxed<'a, Result<Started, String>> {
        Box::pin(connect(start))
    }

    /// A website hears only his words: VCX's instructions are for agents that run commands.
    fn developer_instructions(&self, _account: &Account, _cwd: &str, _home: &Path) -> String {
        String::new()
    }

    fn refresh<'a>(&self, _sources: Sources<'a>) -> Boxed<'a, Option<Update>> {
        let update: Update = Box::new(|own| {
            own.hooks = vec!["Not supported on the websites".into()];
            own.skills = vec!["No skills: a website only chats".into()];
            own.mcp = vec!["No tools: a website cannot run commands here".into()];
            own.instructions = vec!["Only your messages reach the website".into()];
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
