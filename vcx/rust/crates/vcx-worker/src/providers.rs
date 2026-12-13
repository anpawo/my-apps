//! What a session asks of its provider beyond the agent's connection, one module per provider (`providers/<name>.rs`).
//! A provider of `each_provider!` without its module, or with a piece of `Behaviour` missing, does not build.

use crate::backend::SessionBackend;
use crate::capabilities::Capabilities;
use crate::provider::{Start, Started};
use serde_json::Value;
use std::path::Path;
use std::pin::Pin;
use std::rc::Rc;
use vcx_agents::Connection;
use vcx_config::{Account, Provider, each_provider};

pub(crate) type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;
/// What a refresh found, applied to the session once it is sure that session still runs the agent asked; returns the
/// permission mode the agent reported.
pub(crate) type Update = Box<dyn FnOnce(&mut Capabilities) -> Option<String>>;
/// Applies the answer to `skills/list` for a session in the folder given last, his home before it.
pub(crate) type ListSkills = fn(&mut Capabilities, &Value, &Path, &Path);
pub(crate) type Configure = for<'a> fn(&'a Rc<SessionBackend>, &'a str) -> Boxed<'a, Result<CommandReply, String>>;

pub(crate) enum CommandReply {
    Menu(Option<String>),
    /// Only the requesting window sees this, so a pairing code never enters the saved conversation.
    Notice(String),
}

/// Where a refresh reads the lists from.
pub(crate) struct Sources<'a> {
    pub agent: &'a Connection,
    pub thread: &'a str,
    /// The provider's own folder for the account in use.
    pub folder: &'a Path,
    pub home: &'a Path,
    pub cwd: &'a Path,
    /// VCX's settings folder.
    pub settings_folder: &'a Path,
    /// A recorded agent answers only the requests of its recording.
    pub recorded: bool,
}

/// No method has a default: each provider states every piece, a missing capability as `None`.
pub(crate) trait Behaviour {
    /// Starts the agent, greeted and signed in.
    fn connect<'a>(&self, start: Start<'a>) -> Boxed<'a, Result<Started, String>>;
    /// What VCX tells the agent when it opens a thread in the folder given before his home.
    fn developer_instructions(&self, account: &Account, cwd: &str, home: &Path) -> String;
    /// The skills, commands, hooks, MCP servers and instruction files it runs with; `None` when it cannot say.
    fn refresh<'a>(&self, sources: Sources<'a>) -> Boxed<'a, Option<Update>>;
    /// None: it has no `skills/list`, which a reload reads again without reconnecting.
    fn list_skills(&self) -> Option<ListSkills>;
    /// The catalog it sends of itself (`vcx/catalog`); returns the permission mode it reports.
    fn catalog(&self, own: &mut Capabilities, catalog: &Value) -> Option<String>;
    /// The change its `Facts::settings_command` makes.
    fn configure(&self) -> Option<Configure>;
}

macro_rules! behaviours {
    ($($(#[$attribute:meta])* $variant:ident => $module:ident),+ $(,)?) => {
        $(pub mod $module;)+

        pub(crate) fn of(provider: Provider) -> &'static dyn Behaviour {
            match provider {
                $(Provider::$variant => &$module::Own),+
            }
        }
    };
}

each_provider!(behaviours);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_provider_with_a_settings_command_runs_it_and_no_other_does() {
        let named = Provider::ALL.map(|provider| provider.facts().settings_command.is_some());

        let run = Provider::ALL.map(|provider| of(provider).configure().is_some());

        assert_eq!(run, named);
    }
}
