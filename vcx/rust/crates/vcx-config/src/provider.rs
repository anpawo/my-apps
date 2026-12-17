//! The providers VCX runs. Each is one module that fills in `Facts` whole: a provider is added by its line in
//! `each_provider!` and its module in every layer that reads the list (`providers/<name>.rs`), and none of them builds
//! until it states every piece. Their names are strings only where they are read or written: his settings, records,
//! frozen states and the page protocol.

use crate::Settings;
use std::fmt;
use std::path::Path;

/// Everything VCX knows of one provider.
pub struct Facts {
    /// Its name in his settings, a record, a frozen connection's `kind` and the page protocol.
    pub name: &'static str,
    pub label: &'static str,
    /// Its own folder under his home; Qwen, which keeps none, files its sources under agy's.
    pub home: &'static str,
    /// The command it is installed as, which prints its version; none for the one VCX runs itself.
    pub command: Option<&'static str>,
    /// How he signs in to it with a subscription. None: it is one built-in connection, never in his saved accounts.
    pub login: Option<Login>,
    /// Whether `auto` and a fallback may pick it: his precise tasks need Claude or Codex.
    pub fallback: bool,
    /// Whether its threads are named `<name>:<id>`; the provider of a bare id is `Provider::default()`.
    pub thread_prefixed: bool,
    pub features: Features,
    /// How a skill is typed to it (`$name` or `/name`); none when it has no skills of its own to list.
    pub skill_prefix: Option<&'static str>,
    /// The terminal catalogs whose commands VCX maps or refuses for it, its own first.
    pub catalogs: &'static [&'static Catalog],
    pub subagents: Subagents,
    pub context_window: ContextWindow,
    /// The effort his own settings for it give a model, read when the agent reports none.
    pub configured_effort: Option<ConfiguredEffort>,
    /// The effort shown when neither he, the agent nor the model names one.
    pub fallback_effort: Option<&'static str>,
    /// Whether its usage endpoint answers HTTP 429 when polled, so it is read once per agent and when he asks.
    pub usage_rate_limited: bool,
    /// Whether a used-up limit it reports rests the account until the limit resets.
    pub rests_when_spent: bool,
    /// Whether his `chats.py` deletes its closed transcripts, which a resume writes back first.
    pub pruned_by_chats: bool,
    /// Whether a home of it (`home` under his, or a profile's own) holds its transcript of a thread, for a provider whose
    /// ids he passes without their prefix.
    pub transcript: Option<fn(&Path, &str) -> bool>,
    /// Under his home: one file per running process of it, named after its pid, with its session and when it started.
    pub processes: Option<&'static str>,
    /// His script that asks it for its turn of a round between models.
    pub debate_script: Option<&'static str>,
    /// Whether a window running another provider starts a throwaway agent of it to read its models for the Settings
    /// sheet.
    pub probe_models: bool,
    /// The commands that switch to one of its models.
    pub shortcuts: &'static [Shortcut],
    /// The command that changes its own settings.
    pub settings_command: Option<SettingsCommand>,
    /// What it reads from the environment, withheld from everything VCX starts.
    pub environment: Environment,
    /// The servers he can add to it, each a connection of its own in his settings.
    pub servers: Option<Servers>,
    /// What the Settings sheet draws of its own settings, sent under its name.
    pub settings_page: Option<fn(&Settings) -> serde_json::Value>,
    /// The settings its connection starts from: a change to them reconnects it. None: none of his settings start it.
    pub start_settings: Option<fn(&Settings) -> Vec<String>>,
}

/// From the profile folder, else the default one, the working folder and the model.
pub type ConfiguredEffort = fn(Option<&str>, &str, &str) -> Option<String>;

/// From the model, the provider's folder and the window its config names.
pub type ConfiguredWindow = fn(&str, &Path, Option<i64>) -> Option<i64>;

pub struct Shortcut {
    /// Without its slash.
    pub command: &'static str,
    pub detail: &'static str,
    /// None: its newest.
    pub model: Option<&'static str>,
}

pub struct SettingsCommand {
    /// Without its slash.
    pub command: &'static str,
    pub detail: &'static str,
}

/// A provider he signs in to with a subscription, each login a profile folder of its own.
pub struct Login {
    /// The variable that names a profile folder to it.
    pub variable: &'static str,
    /// Whether its default folder is still passed by name. Claude reads the variable being set at all as another
    /// keychain login, so its default folder is never passed.
    pub passes_default: bool,
    /// Its sign-in, run under `/usr/bin/env` with the variable set to the new profile.
    pub sign_in: &'static [&'static str],
    /// What a new profile links from his default folder: his settings, instructions and skills.
    pub linked: &'static [&'static str],
    /// The pasted token an account can run on in place of a sign-in, over the default login.
    pub token: Option<Token>,
}

/// A subscription's own token: never an API key, which is metered.
pub struct Token {
    /// The variable that hands it to the provider.
    pub variable: &'static str,
    pub prefix: &'static str,
    /// What he is told when he pastes anything else.
    pub refused: &'static str,
}

pub struct Environment {
    /// A subscription is what he pays for: an inherited, metered API key must never be used instead.
    pub metered: &'static [&'static str],
    /// What its own variables start with: those of the agent VCX was started from belong to that agent.
    pub prefix: Option<&'static str>,
    /// The variable that names its thread, unprefixed, to the commands it runs.
    pub thread: Option<&'static str>,
}

pub struct Servers {
    /// Their URLs, in the order he added them.
    pub listed: fn(&Settings) -> Vec<String>,
    /// Returns whether the URL was one of them.
    pub remove: fn(&mut Settings, &str) -> bool,
}

/// The actions each adapter answers instead of refusing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Features {
    /// A message sent during a turn joins it (`turn/steer`) instead of waiting for its end.
    pub steer: bool,
    pub compact: bool,
    pub review: bool,
    /// A queued message can interrupt the turn to go now (`vcx/sendNow`) or be taken back (`vcx/unsend`).
    pub send_now: bool,
    pub unsend: bool,
    pub images: bool,
    pub effort: bool,
    /// The agent keeps the conversation, so a reopened session continues it.
    pub resume: bool,
    /// `thread/fork` copies the conversation.
    pub fork: bool,
    /// `thread/name/set` names the conversation.
    pub rename: bool,
    /// Its thread starts with VCX's question tool (`dynamicTools`).
    pub question_tool: bool,
    /// Its turn/start carries the plan and permission modes, kept for the turns after; the adapters take a new mode
    /// at once (`vcx/mode`).
    pub turn_modes: bool,
    /// A model is changed between turns by reopening its thread, which answers with the model it had.
    pub model_switch: bool,
    /// `/plan`, `/compact` and `/review` go to it as typed.
    pub slash_commands: bool,
    /// `vcx --resume last` opens the folder's last thread of it, from the pointer saved when it opened.
    pub resume_pointer: bool,
    /// Its own hooks run GateGuard, which hands it his ERRORS rules; VCX sends them to one without.
    pub gateguard: bool,
}

/// A terminal's own command list.
pub struct Catalog {
    /// `/codex:` before a name picks it from this catalog.
    pub namespace: &'static str,
    pub names: &'static str,
    /// A native name and the VCX command it is.
    pub aliases: &'static [(&'static str, &'static str)],
    pub source: &'static str,
    /// Why one VCX does not run is unavailable, in `/help`.
    pub unavailable: &'static str,
    /// The catalog as a refused command names it.
    pub described: &'static str,
}

impl Catalog {
    pub fn lists(&self, name: &str) -> bool {
        self.names.split(' ').any(|known| known == name)
    }
}

/// Where the subagents a session runs are counted from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subagents {
    /// Its background task list, the agents among them.
    Background,
    /// The subagent items of its turns.
    Items,
    None,
}

/// Where the context window of its model is known from before the first turn.
#[derive(Clone, Copy)]
pub enum ContextWindow {
    /// As last reported for the model.
    Remembered,
    /// Its config (`config/read`) and model cache.
    Configured(ConfiguredWindow),
    Unknown,
}

/// The one list of providers, in the default fallback order. Each layer hands it a macro that takes
/// `Variant => module` lines, declares the modules and reaches them through one match.
#[macro_export]
macro_rules! each_provider {
    ($layer:ident) => {
        // Codex is the default: a bare thread id is its, and a session is Codex's until its account is known.
        $layer! { Claude => claude, #[default] Codex => codex, Qwen => qwen, Agy => agy }
    };
}

macro_rules! providers {
    ($($(#[$attribute:meta])* $variant:ident => $module:ident),+ $(,)?) => {
        $(pub mod $module;)+

        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
        pub enum Provider {
            $($(#[$attribute])* $variant),+
        }

        impl Provider {
            pub const ALL: [Provider; [$(stringify!($variant)),+].len()] = [$(Self::$variant),+];

            pub const fn facts(self) -> &'static Facts {
                match self {
                    $(Self::$variant => &$module::FACTS),+
                }
            }
        }
    };
}

each_provider!(providers);

impl Provider {
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| provider.name() == name)
    }

    pub const fn name(self) -> &'static str {
        self.facts().name
    }

    pub const fn label(self) -> &'static str {
        self.facts().label
    }

    /// The provider whose agent named `thread`.
    pub fn of_thread(thread: &str) -> Self {
        let prefixed = |provider: &Self| provider.facts().thread_prefixed && thread.strip_prefix(provider.name()).is_some_and(|rest| rest.starts_with(':'));
        Self::ALL.into_iter().find(prefixed).unwrap_or_default()
    }

    /// `thread` as its agent resumes it: `<name>:<id>` for a provider that prefixes its threads.
    pub fn native_thread(self, thread: &str) -> String {
        if self.facts().thread_prefixed { format!("{self}:{thread}") } else { thread.to_owned() }
    }

    /// The bare session id of a `native_thread`, as tools outside VCX know it.
    pub fn session_id(thread: &str) -> &str {
        thread.strip_prefix(Self::of_thread(thread).name()).and_then(|rest| rest.strip_prefix(':')).unwrap_or(thread)
    }

    /// The token an account of it can run on in place of a sign-in.
    pub fn token(self) -> Option<&'static Token> {
        self.facts().login.as_ref()?.token.as_ref()
    }

    /// The providers `holds` is true of, by `name`, as a sentence lists them (`Claude or Codex`).
    pub fn any_of(holds: fn(&Self) -> bool, name: impl Fn(Self) -> String) -> String {
        Self::ALL.into_iter().filter(holds).map(name).collect::<Vec<_>>().join(" or ")
    }

    /// A built-in connection: one account under its own name, never in his saved list.
    pub const fn built_in(self) -> bool {
        self.facts().login.is_none()
    }
}

/// Whether an inherited `variable` is kept from what VCX starts: any provider's metered key, or a variable of its own.
pub fn withheld(variable: &str) -> bool {
    Provider::ALL.into_iter().map(|provider| &provider.facts().environment).any(|environment| environment.metered.contains(&variable) || environment.prefix.is_some_and(|prefix| variable.starts_with(prefix)))
}

/// Whether `variable` names a provider's profile folder.
pub fn names_a_profile(variable: &str) -> bool {
    Provider::ALL.into_iter().filter_map(|provider| provider.facts().login.as_ref()).any(|login| login.variable == variable)
}

impl fmt::Display for Provider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

impl serde::Serialize for Provider {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> serde::Deserialize<'de> for Provider {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        Self::named(&name).ok_or_else(|| serde::de::Error::custom(format!("unknown provider {name}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_provider_of_a_thread_from_its_prefix_and_a_bare_id_as_codex() {
        let threads = ["claude:x", "qwen:y", "agy:z", "codex:w", "019a", "claudes:x"];

        let providers = threads.map(Provider::of_thread);

        assert_eq!(providers, [Provider::Claude, Provider::Qwen, Provider::Agy, Provider::Codex, Provider::Codex, Provider::Codex]);
    }

    #[test]
    fn gives_back_the_session_id_each_provider_made_its_thread_from() {
        let threads = Provider::ALL.map(|provider| provider.native_thread("019a-7c"));

        assert_eq!(threads.each_ref().map(|thread| Provider::session_id(thread)), ["019a-7c"; 4]);
    }

    #[test]
    fn names_each_provider_as_his_settings_do_and_reads_them_back() {
        let names = Provider::ALL.map(Provider::name);

        assert_eq!(names, ["claude", "codex", "qwen", "agy"]);
        assert_eq!(names.map(|name| Provider::named(name).unwrap()), Provider::ALL);
        assert_eq!((Provider::named("auto"), serde_json::to_value(Provider::Agy).unwrap()), (None, serde_json::json!("agy")));
    }

    #[test]
    fn withholds_every_metered_key_and_claude_variable_and_no_other() {
        let variables = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "OPENAI_API_KEY", "CODEX_API_KEY", "CLAUDE_CONFIG_DIR", "CLAUDECODE", "CODEX_HOME", "PATH"];

        let kept: Vec<&str> = variables.into_iter().filter(|variable| !withheld(variable)).collect();

        assert_eq!(kept, ["CODEX_HOME", "PATH"]);
        assert_eq!(variables.into_iter().filter(|variable| names_a_profile(variable)).collect::<Vec<_>>(), ["CLAUDE_CONFIG_DIR", "CODEX_HOME"]);
    }

    #[test]
    fn offers_steer_and_send_now_only_where_the_adapter_answers_them() {
        let [claude, codex, qwen, agy] = Provider::ALL.map(|provider| provider.facts().features);

        assert!(codex.steer && codex.compact && !codex.send_now);
        assert!(claude.steer && claude.send_now && claude.unsend && !claude.compact);
        assert!(!agy.steer && !agy.effort && agy.resume);
        assert!(!qwen.steer && !qwen.resume);
    }
}
