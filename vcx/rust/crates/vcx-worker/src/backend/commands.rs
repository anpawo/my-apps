//! The slash commands the worker answers itself: an error becomes a notice, and a command that needs a choice answers the menu to open.

use super::accounts::ACCOUNT_OPERATIONS;
use super::{Object, SessionBackend, object};
use crate::fallback;
use crate::providers::{self, Configure};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::Duration;
use vcx_config::provider::Catalog;
use vcx_config::{Provider, SettingsFile};

/// What a command answers: nothing, or the composer's menu to open (`/model `).
type Reply = Option<String>;

const FRONTEND_COMMANDS: [&str; 2] = ["/login", "/quit"];

const MODE_TIMEOUT: Duration = Duration::from_secs(20);
const RELEASE_DATE_DIGITS: usize = 8;
const CHANGING: &str = "A connection change is already in progress.";

/// What the settings command `name` of a provider runs.
fn settings_command(name: &str) -> Option<Configure> {
    let provider = Provider::ALL.into_iter().find(|provider| provider.facts().settings_command.as_ref().is_some_and(|own| own.command == name))?;
    providers::of(provider).configure()
}

/// vcx's own commands, the providers' settings commands among them.
static APP_COMMANDS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let mut commands = vec!["model", "account", "perms", "dir", "resume", "effort", "reconnect", "login"];
    commands.extend(Provider::ALL.into_iter().filter_map(|provider| provider.facts().settings_command.as_ref()).map(|own| own.command));
    commands.extend(["skills", "repo", "quit"]);
    commands
});

/// Whether `name` is one of vcx's own commands: a skill of the same bare name is inserted under its provider's
/// namespace.
pub(crate) fn is_app_command(name: &str) -> bool {
    APP_COMMANDS.contains(&name)
}

/// A native name's vcx command, from the first of `catalogs` that maps it.
fn alias(catalogs: &[&Catalog], name: &str) -> Option<&'static str> {
    catalogs.iter().flat_map(|catalog| catalog.aliases).find(|(from, _)| *from == name).map(|(_, to)| *to)
}

/// The vcx command `original` names for `provider`: `/vcx:x` is vcx's own, `/codex:x` and `/claude:x` a native name,
/// and a native alias (`/cwd`, `/permissions`) its vcx command. A name from one of its catalogs takes the aliases of
/// that catalog and the ones after it; a bare name, those of all.
fn resolve(provider: Provider, original: &str) -> String {
    let mut verb = original.replace("/vcx:", "/");
    let explicit = original.starts_with("/vcx:");
    let bare = original.strip_prefix('/').unwrap_or(original);
    let catalogs = provider.facts().catalogs;
    for (index, catalog) in catalogs.iter().enumerate() {
        match original.strip_prefix(catalog.namespace).filter(|name| catalog.lists(name)) {
            Some(name) => verb = format!("/{}", alias(&catalogs[index..], name).unwrap_or(name)),
            None if index == 0 && !explicit => verb = alias(catalogs, bare).map_or(verb, |mapped| format!("/{mapped}")),
            None => {}
        }
    }
    verb
}

/// "gpt-6.2-sol" → ("gpt-*-sol", [6, 2]); "claude-haiku-4-5-20251001" → ("claude-haiku-*", [4, 5]); none without a version.
fn model_version(id: &str) -> Option<(String, Vec<i64>)> {
    let (mut family, mut number) = (Vec::new(), Vec::new());
    for token in id.to_lowercase().split('-') {
        if token.len() == RELEASE_DATE_DIGITS && token.parse::<i64>().is_ok() {
            continue;
        }
        match token.split('.').map(|part| part.parse::<i64>().ok()).collect::<Option<Vec<_>>>() {
            Some(parts) => {
                if number.is_empty() {
                    family.push("*".to_owned());
                }
                number.extend(parts);
            }
            None => family.push(token.to_owned()),
        }
    }
    (!number.is_empty()).then(|| (family.join("-"), number))
}

fn is_newer(version: &[i64], other: &[i64]) -> bool {
    let at = |list: &[i64], index: usize| list.get(index).copied().unwrap_or(0);
    (0..version.len().max(other.len())).map(|index| (at(version, index), at(other, index))).find(|(left, right)| left != right).is_some_and(|(left, right)| left > right)
}

/// Each model family's newest version only, once, in the catalog's order (gpt-6.2-sol hides gpt-6.1-sol). An alias
/// counts as the model it resolves to, so "opus" on claude-opus-5-5 hides claude-opus-5 and claude-opus-4-8.
pub(crate) fn latest_models(models: &[String], aliases: &Object) -> Vec<String> {
    let versions: Vec<_> = models.iter().map(|model| model_version(aliases.get(model).and_then(Value::as_str).unwrap_or(model))).collect();
    let mut newest: HashMap<&str, &[i64]> = HashMap::new();
    for (family, number) in versions.iter().flatten() {
        if newest.get(family.as_str()).is_none_or(|known| is_newer(number, known)) {
            newest.insert(family, number);
        }
    }
    let mut shown = HashSet::new();
    models.iter().zip(&versions).filter(|(_, version)| version.as_ref().is_none_or(|(family, number)| newest.get(family.as_str()) == Some(&number.as_slice()) && shown.insert(family.as_str()))).map(|(model, _)| model.clone()).collect()
}

fn unquoted(text: &str) -> &str {
    let quoted = text.len() >= 2 && ((text.starts_with('"') && text.ends_with('"')) || (text.starts_with('\'') && text.ends_with('\'')));
    if quoted { &text[1..text.len() - 1] } else { text }
}

/// `~` is his home, a relative path starts at `cwd`, and `.` and `..` are folded away.
fn resolved_path(cwd: &str, text: &str) -> PathBuf {
    let text = unquoted(text);
    let expanded = match text.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{}{rest}", vcx_config::homes::home_directory().display()),
        _ => text.to_owned(),
    };
    let mut path = PathBuf::new();
    for component in Path::new(cwd).join(expanded).components() {
        match component {
            Component::ParentDir => {
                path.pop();
            }
            Component::CurDir => {}
            other => path.push(other),
        }
    }
    path
}

impl SessionBackend {
    /// The frontend's own commands are refused. Only errors go into the chat here.
    pub(super) async fn command(self: Rc<Self>, text: &str) -> Result<Object, String> {
        if let Some(skill) = self.skill(text) {
            return self.send_as(&skill.text.clone(), &[], None, None, false, Some(skill)).await;
        }
        let token = text.split_whitespace().next().unwrap_or_default().to_lowercase();
        let verb = format!("/{}", token.rsplit(':').next().unwrap_or_default().trim_matches('/'));
        if FRONTEND_COMMANDS.contains(&verb.as_str()) {
            return Err("This command belongs to the frontend.".into());
        }
        let provider = self.session.borrow().provider;
        let original = text.split_whitespace().next().unwrap_or_default();
        let verb = resolve(provider, original);
        let typed = text.split_once(char::is_whitespace).map_or("", |(_, rest)| rest.trim());
        let argument = if original.rsplit(['/', ':']).next() == Some("reload-skills") { "reload" } else { typed };
        let reply = match settings_command(&verb[1..]) {
            Some(configure) => configure(&self, argument).await,
            None => self.run_command(text, original, &verb, argument).await,
        };
        match reply {
            Ok(Some(query)) => Ok(object(json!({"commandQuery": query}))),
            Ok(None) => Ok(Object::new()),
            Err(error) => {
                self.session.borrow_mut().notice(&error);
                Ok(Object::new())
            }
        }
    }

    async fn run_command(self: &Rc<Self>, text: &str, original: &str, verb: &str, argument: &str) -> Result<Reply, String> {
        let provider = self.session.borrow().provider;
        match verb {
            "/provider" | "/model" => self.change_provider(argument).await,
            "/perms" => self.change_mode(argument).await,
            "/account" if argument.is_empty() => Ok(Some("/account ".into())),
            "/account" => self.account_command(argument).await,
            "/resume" if argument.is_empty() => {
                self.idle()?;
                self.refresh_catalog().await;
                Ok(Some("/resume ".into()))
            }
            "/resume" => {
                self.idle()?;
                self.switch_thread(Some(argument), true).await;
                Ok(None)
            }
            "/fallback" => self.order_fallbacks(argument).map(|()| None),
            "/reconnect" => {
                self.idle()?;
                let name = original.rsplit(':').next().unwrap_or_default().trim_matches('/');
                let reason = if name == "reload-plugins" { "plugins reloaded".to_owned() } else { format!("{name} requested") };
                self.reconnect(&reason).await.map(|()| None)
            }
            "/dir" | "/effort" => self.conversation_setting(verb, argument).await,
            "/skills" | "/repo" => self.report(verb, argument).await.map(|()| None),
            _ if provider.facts().catalogs.first().is_some_and(|catalog| catalog.lists(&verb[1..])) => {
                let catalog = provider.facts().catalogs[0].described;
                self.session.borrow_mut().notice(&format!("{verb} is listed from {catalog} but is not implemented in vcx. It was not sent to the model."));
                Ok(None)
            }
            // Skills that are not the worker's yet: the agent reads them as typed.
            _ => Rc::clone(self).send(text, &[], None, None, false).await.map(|_| None),
        }
    }

    async fn conversation_setting(self: &Rc<Self>, verb: &str, argument: &str) -> Result<Reply, String> {
        match verb {
            "/dir" if argument.is_empty() => {
                let cwd = self.session.borrow().cwd.clone();
                self.session.borrow_mut().notice(&format!("{cwd}\nUse /dir <folder> to change directory."));
            }
            "/dir" => self.change_directory(argument)?,
            _ => {
                self.idle()?;
                let model = self.session.borrow().listed_model().to_owned();
                let efforts = self.efforts(&model);
                if !efforts.iter().any(|effort| effort == argument) {
                    return Err(format!("Choose an effort supported by the active model: {}", efforts.join(", ")));
                }
                self.change_model(&model, Some(argument.to_owned())).await?;
            }
        }
        Ok(None)
    }

    pub(super) fn efforts(&self, model: &str) -> Vec<String> {
        let session = self.session.borrow();
        session.model_efforts.get(model).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
    }

    /// `/provider` and `/model`.
    async fn change_provider(self: &Rc<Self>, argument: &str) -> Result<Reply, String> {
        if argument.is_empty() {
            return Ok(Some("/model ".into()));
        }
        if self.session.borrow().changing {
            return Err(CHANGING.into());
        }
        let args: Vec<String> = argument.split_whitespace().map(str::to_owned).collect();
        if self.session.borrow().busy || self.transferring.get() {
            return Ok(self.queue_model_change(argument, &args));
        }
        let choice = args[0].clone();
        if choice != "auto" && Provider::named(&choice).is_none() {
            if !self.session.borrow().ready {
                return Err("Reconnect before changing models.".into());
            }
            return self.change_model(argument, None).await.map(|()| None);
        }
        self.take_provider(&choice).await?;
        if args.len() == 1 {
            return Ok(Some(format!("/model {choice} ")));
        }
        if args.len() > 3 || !self.session.borrow().models.contains(&args[1]) {
            return Err("Choose a model from the menu.".into());
        }
        let efforts = self.efforts(&args[1]);
        if args.len() == 2 && !efforts.is_empty() {
            return Ok(Some(format!("/model {choice} {} ", args[1])));
        }
        if args.get(2).is_some_and(|effort| !efforts.contains(effort)) {
            return Err("Choose an effort from the menu.".into());
        }
        self.change_model(&args[1], args.get(2).cloned()).await.map(|()| None)
    }

    /// `/account <id or name>`, with the lines after it sent once the session runs on that account (as
    /// `vcx --set-account` asks); during a turn the move waits for the turn to end.
    async fn account_command(self: &Rc<Self>, argument: &str) -> Result<Reply, String> {
        let (choice, then) = argument.split_once('\n').map_or((argument, ""), |(choice, then)| (choice.trim(), then.trim()));
        let using = !ACCOUNT_OPERATIONS.contains(&choice.split(' ').next().unwrap_or_default());
        if using && (self.session.borrow().busy || self.transferring.get()) {
            let account = self.settings().accounts().into_iter().find(|account| account.id == choice || account.name.eq_ignore_ascii_case(choice));
            let account = account.ok_or("Choose an account from /account.")?;
            *self.pending_command.borrow_mut() = Some(format!("/account {argument}"));
            self.session.borrow_mut().notice(&format!("Account change queued: {} applies when the current turn ends.", account.name));
            return Ok(None);
        }
        self.idle()?;
        self.change_account(choice).await?;
        if using && !then.is_empty() {
            Rc::clone(self).send(then, &[], None, None, false).await?;
        }
        Ok(None)
    }

    /// During a turn the current provider's menus still open; the final choice waits for the turn to end.
    fn queue_model_change(&self, argument: &str, args: &[String]) -> Reply {
        let current = Provider::named(&args[0]) == Some(self.session.borrow().provider);
        if current && args.len() == 1 {
            return Some(format!("/model {} ", args[0]));
        }
        if current && args.len() == 2 && self.session.borrow().models.contains(&args[1]) && !self.efforts(&args[1]).is_empty() {
            return Some(format!("/model {argument} "));
        }
        *self.pending_command.borrow_mut() = Some(format!("/model {argument}"));
        self.session.borrow_mut().notice(&format!("Model change queued: {} applies when the current turn ends.", args.join(" ")));
        None
    }

    /// The provider `choice` takes the conversation over unless it already runs it; its account is the one `/account`
    /// chose, else its first.
    async fn take_provider(self: &Rc<Self>, choice: &str) -> Result<(), String> {
        let settings = self.settings();
        let previous = self.provider_choice.replace(Some(choice.to_owned()));
        let provider = Provider::named(choice);
        let candidates = if choice == "auto" { self.available(&settings) } else { settings.candidates(provider).into_iter().filter(|account| Some(account.provider) == provider).collect() };
        let chosen = self.account_choice.borrow().clone();
        let running = self.session.borrow().account["id"].as_str().map(str::to_owned);
        // A model change keeps the login the session already runs on, resting or not: it is not a move to another one.
        let kept = candidates.iter().find(|account| choice != "auto" && Some(&account.id) == running.as_ref() && Some(account.provider) == provider);
        let next = kept.or_else(|| candidates.iter().find(|account| choice != "auto" && Some(&account.id) == chosen.as_ref())).or(candidates.first()).cloned();
        let Some(next) = next else {
            *self.provider_choice.borrow_mut() = previous;
            return Err(format!("No enabled account is available for {choice}. Enable one with /account or add one with /login."));
        };
        let (current, ready) = {
            let session = self.session.borrow();
            (session.account["id"].clone(), session.ready)
        };
        if current != json!(next.id) || !ready {
            if let Err(error) = self.activate(&next, None, Some("provider changed")).await {
                *self.provider_choice.borrow_mut() = previous;
                return Err(error);
            }
            self.refresh_catalog().await;
        }
        if choice != "auto" && settings.limit(&next.id).is_some_and(|reset| reset > fallback::now()) {
            self.rest(&next.id, 0.0);
        }
        Ok(())
    }

    /// `/perms`: an agent whose turns carry the mode takes it with the next one, the others at once; an agent that is not ready or refuses
    /// the switch is reconnected in the new mode.
    async fn change_mode(self: &Rc<Self>, argument: &str) -> Result<Reply, String> {
        if argument.is_empty() {
            return Ok(Some("/perms ".into()));
        }
        let mode = match argument {
            "bypass" | "yolo" => "bypass",
            "ask" => "ask",
            _ => return Err("Use /perms bypass or /perms ask.".into()),
        };
        self.idle()?;
        *self.mode_choice.borrow_mut() = Some(mode.to_owned());
        self.apply_mode(mode).await.map(|()| None)
    }

    /// An agent whose turns carry their mode takes `mode` with the next one, the others at once; an agent that is not
    /// ready or refuses it is reconnected in it.
    async fn apply_mode(self: &Rc<Self>, mode: &str) -> Result<(), String> {
        let (ready, turn_modes) = {
            let session = self.session.borrow();
            (session.ready, session.provider.facts().features.turn_modes)
        };
        let switched = match (ready, turn_modes) {
            (false, _) => false,
            (true, true) => true,
            (true, false) => self.request("vcx/mode", json!({"mode": mode}), MODE_TIMEOUT).await.is_ok(),
        };
        if !switched {
            return self.reconnect("permission mode changed").await;
        }
        let mut session = self.session.borrow_mut();
        session.mode_override |= turn_modes;
        session.active_mode = mode.to_owned();
        let label = if mode == "bypass" { "Bypass / YOLO" } else { "Ask for approval" };
        session.notice(&format!("Permission mode changed to {label}."));
        Ok(())
    }

    /// A mode changed in Settings, applied before the next turn; a failed reconnect is told and leaves it unready.
    pub(super) async fn switch_mode(self: &Rc<Self>, mode: &str) {
        if let Err(error) = self.apply_mode(mode).await {
            self.session.borrow_mut().notice(&error);
        }
    }

    fn change_directory(self: &Rc<Self>, argument: &str) -> Result<(), String> {
        let mut session = self.session.borrow_mut();
        if session.busy || session.changing {
            return Err("Stop the current turn before changing directory.".into());
        }
        let path = resolved_path(&session.cwd, argument);
        if !path.is_dir() {
            return Err("Directory does not exist.".into());
        }
        let directory = path.to_string_lossy();
        if session.cwd != directory || session.conversation_directory != directory {
            let moved = session.move_directory(&directory);
            session.conversation_directory = directory.into_owned();
            drop(session);
            self.run_effects(vec![moved]);
        }
        Ok(())
    }

    /// `/fallback <account id>…`: the order a usage limit hands the turn on in (the Settings sheet's Fallback panel
    /// sends it on each drop); every id must be one of his accounts, each once.
    fn order_fallbacks(&self, argument: &str) -> Result<(), String> {
        let ids: Vec<String> = argument.split_whitespace().map(str::to_owned).collect();
        SettingsFile::new(&self.config.settings).update(|settings| {
            let known: HashSet<String> = settings.ordered().into_iter().map(|account| account.id).collect();
            let unique: HashSet<&String> = ids.iter().collect();
            if !ids.is_empty() && unique.len() == ids.len() && ids.iter().all(|id| known.contains(id)) {
                settings.set_fallback_order(&ids);
            }
        })
        .and_then(|settings| if settings.fallback_order() == ids { Ok(()) } else { Err("Use /fallback <account id>… with each account once.".into()) })
    }

    async fn report(self: &Rc<Self>, verb: &str, argument: &str) -> Result<(), String> {
        let message = if verb == "/skills" {
            if argument == "reload" {
                let provider = self.session.borrow().provider;
                match providers::of(provider).list_skills() {
                    Some(list) => self.refresh_skills(list).await?,
                    None => {
                        self.idle()?;
                        match self.reconnect("skills reloaded").await {
                            Ok(()) => self.refresh_capabilities().await,
                            Err(error) => self.session.borrow_mut().notice(&error),
                        }
                    }
                }
            }
            let session = self.session.borrow();
            let skills = &session.capabilities.skills;
            if skills.is_empty() { "No entries reported for skills.".to_owned() } else { skills.join("\n") }
        } else {
            Rc::clone(self).refresh_repository().await;
            let session = self.session.borrow();
            let label = if session.branch.is_empty() { "not a repo".to_owned() } else if session.repository_status.is_empty() { format!("@{}", session.branch) } else { format!("@{} - {}", session.branch, session.repository_status) };
            std::iter::once(format!("{} · {label}", session.repository)).chain(session.repository_changes.iter().cloned()).collect::<Vec<_>>().join("\n")
        };
        self.session.borrow_mut().notice(&message);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_model_family_and_its_version_without_the_release_date() {
        let (sol, haiku, plain) = (model_version("gpt-6.2-sol"), model_version("claude-haiku-4-5-20251001"), model_version("fixture-model"));

        assert_eq!(sol, Some(("gpt-*-sol".to_owned(), vec![6, 2])));
        assert_eq!(haiku, Some(("claude-haiku-*".to_owned(), vec![4, 5])));
        assert_eq!(plain, None);
    }

    #[test]
    fn keeps_only_the_newest_model_of_each_family() {
        let models: Vec<String> = ["gpt-6.1-sol", "gpt-6.2-sol", "gpt-6.2-sol-mini", "fixture-model"].map(str::to_owned).into();

        let latest = latest_models(&models, &Object::new());

        assert_eq!(latest, ["gpt-6.2-sol", "gpt-6.2-sol-mini", "fixture-model"]);
    }

    #[test]
    fn shows_one_model_of_each_kind_an_alias_standing_for_the_model_it_resolves_to() {
        let models: Vec<String> = ["opus", "fable", "haiku", "claude-fable-5-1", "claude-haiku-4-5-20251001", "claude-opus-5", "claude-opus-4-8", "claude-sonnet-4-6"].map(str::to_owned).into();
        let aliases = object(json!({"opus": "claude-opus-5-5", "fable": "claude-fable-5-2", "haiku": "claude-haiku-5-5"}));

        let latest = latest_models(&models, &aliases);

        assert_eq!(latest, ["opus", "fable", "haiku", "claude-sonnet-4-6"]);
    }

    #[test]
    fn maps_native_names_and_aliases_to_vcx_commands() {
        let (codex_alias, claude_alias, native, explicit) = (resolve(Provider::Codex, "/cwd"), resolve(Provider::Claude, "/permissions"), resolve(Provider::Codex, "/codex:pwd"), resolve(Provider::Codex, "/vcx:repo"));

        assert_eq!((codex_alias.as_str(), claude_alias.as_str(), native.as_str(), explicit.as_str()), ("/dir", "/perms", "/dir", "/repo"));
        assert_eq!(resolve(Provider::Qwen, "/permissions"), "/permissions", "only Claude and Codex have these aliases");
    }

    #[test]
    fn resolves_a_folder_against_the_working_directory() {
        let (relative, parent, quoted) = (resolved_path("/a/b", "c"), resolved_path("/a/b", "../c/./d"), resolved_path("/a", "'/x y'"));

        assert_eq!((relative, parent, quoted), (PathBuf::from("/a/b/c"), PathBuf::from("/a/c/d"), PathBuf::from("/x y")));
    }

}
