//! The slash commands the worker answers itself, ported from the Swift `Session.command` (Commands.swift): an error
//! becomes a notice, as the Swift worker shows it, and a command that needs a choice answers the menu to open.

use super::{Object, SessionBackend, object};
use crate::fallback;
use crate::providers::{self, Configure};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::Duration;
use vcx_config::provider::{Catalog, Shortcut};
use vcx_config::{Provider, SettingsFile};

/// What a command answers: nothing, or the composer's menu to open (`/model `).
type Reply = Option<String>;

const FRONTEND_COMMANDS: [&str; 8] = ["/r", "/window", "/settings", "/login", "/attach", "/preview", "/quit", "/exit"];

const MODE_TIMEOUT: Duration = Duration::from_secs(20);
const RELEASE_DATE_DIGITS: usize = 8;
const QUESTION: &str = "item/tool/requestUserInput";
const CHANGING: &str = "A connection change is already in progress.";
const NOT_REPORTED: &str = "Not reported";
/// What Swift shows for a folder outside any repository, until the worker reads repositories.
const HELP_KEYS: &str = "\nType / to search. ↑/↓ select. Tab completes. Return completes the highlighted command; the next Return runs it. Escape dismisses the popup. Shift+Return adds a line. /vcx:<command> explicitly selects vcx commands.";

/// Each model shortcut with its provider, by name.
fn shortcuts() -> Vec<(Provider, &'static Shortcut)> {
    let mut shortcuts: Vec<_> = Provider::ALL.into_iter().flat_map(|provider| provider.facts().shortcuts.iter().map(move |shortcut| (provider, shortcut))).collect();
    shortcuts.sort_by_key(|(_, shortcut)| shortcut.command);
    shortcuts
}

fn shortcut(verb: &str) -> Option<(Provider, &'static Shortcut)> {
    shortcuts().into_iter().find(|(_, shortcut)| verb.strip_prefix('/') == Some(shortcut.command))
}

/// What the settings command `name` of a provider runs.
fn settings_command(name: &str) -> Option<Configure> {
    let provider = Provider::ALL.into_iter().find(|provider| provider.facts().settings_command.as_ref().is_some_and(|own| own.command == name))?;
    providers::of(provider).configure()
}

fn labels(holds: fn(&Provider) -> bool) -> String {
    Provider::any_of(holds, |provider| provider.label().to_owned())
}

/// vcx's own commands and what `/help` says of them, the providers' shortcuts and settings among them.
static APP_COMMANDS: LazyLock<Vec<(&'static str, String)>> = LazyLock::new(|| {
    let mut commands = vec![
        ("r", "Answer the next task, quoted above your answer".to_owned()),
        ("model", "Choose provider, model, and reasoning effort".to_owned()),
        ("account", "Use, enable, disable, or rename a subscription account".to_owned()),
        ("perms", "Choose bypass / YOLO or ask for approval".to_owned()),
        ("dir", "Change the working directory".to_owned()),
        ("window", "Open another window, optionally in a directory".to_owned()),
        ("new", "Start a new conversation; current work stays saved".to_owned()),
        ("clear", "Start a new conversation".to_owned()),
        ("resume", "Choose a saved conversation".to_owned()),
        ("fork", format!("Branch the current {} conversation", labels(|provider| provider.facts().features.fork))),
        ("rename", "Name the current conversation".to_owned()),
        ("plan", format!("Use {} plan mode; off returns to implementation", labels(|provider| provider.facts().features.turn_modes))),
        ("effort", "Set reasoning effort for the active model".to_owned()),
    ];
    commands.extend(shortcuts().into_iter().map(|(_, shortcut)| (shortcut.command, shortcut.detail.to_owned())));
    commands.extend([
        ("reconnect", "Reconnect the current conversation".to_owned()),
        ("stop", "Interrupt the current response".to_owned()),
        ("settings", "Show configuration and available settings commands".to_owned()),
        ("login", format!("Add a {} subscription, or cancel sign-in", labels(|provider| !provider.built_in()))),
    ]);
    commands.extend(Provider::ALL.into_iter().filter_map(|provider| provider.facts().settings_command.as_ref()).map(|own| (own.command, own.detail.to_owned())));
    commands.extend([
        ("hooks", "List provider hooks; add reload to refresh".to_owned()),
        ("skills", "List provider skills; add reload to refresh".to_owned()),
        ("mcp", "List Model Context Protocol servers; add reload to refresh".to_owned()),
        ("instructions", "List discovered instruction files".to_owned()),
        ("tokens", "Show reported token and context usage".to_owned()),
        ("usage", "Refresh subscription usage".to_owned()),
        ("repo", "Show repository and branch".to_owned()),
        ("status", "Show the current session".to_owned()),
        ("details", "Expand or collapse action details".to_owned()),
        ("focus", "Expand or collapse action details".to_owned()),
        ("attach", "Attach an image by its path".to_owned()),
        ("preview", "Preview the last image in the conversation".to_owned()),
        ("answer", "Answer the current question from chat".to_owned()),
        ("allow", "Approve the pending action".to_owned()),
        ("decline", "Decline the pending action".to_owned()),
        ("help", "Show commands and keyboard shortcuts".to_owned()),
        ("quit", "Save and close this instance".to_owned()),
        ("exit", "Save and close this instance".to_owned()),
    ]);
    commands
});

/// Whether `name` is one of vcx's own commands: a skill of the same bare name is inserted under its provider's
/// namespace.
pub(crate) fn is_app_command(name: &str) -> bool {
    APP_COMMANDS.iter().any(|(known, _)| *known == name)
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

fn help(provider: Provider) -> String {
    let available = |name: &str| is_app_command(name) || ["compact", "review"].contains(&name);
    let catalogs = provider.facts().catalogs;
    let native = |catalog: &Catalog| -> Vec<String> {
        let (source, unavailable) = (catalog.source, catalog.unavailable);
        catalog.names.split(' ').map(|name| {
            let mapped = alias(catalogs, name).unwrap_or(name);
            if available(mapped) { format!("/{name} · {source}: Use through vcx /{mapped}") } else { format!("/{name} · {source} terminal: Unavailable in vcx ({unavailable})") }
        }).collect()
    };
    let mut lines: Vec<String> = APP_COMMANDS.iter().map(|(name, detail)| format!("/{name} · vcx: {detail}")).collect();
    if let Some(catalog) = catalogs.first() {
        lines.extend(native(catalog));
    }
    lines.join("\n") + HELP_KEYS
}

fn unquoted(text: &str) -> &str {
    let quoted = text.len() >= 2 && ((text.starts_with('"') && text.ends_with('"')) || (text.starts_with('\'') && text.ends_with('\'')));
    if quoted { &text[1..text.len() - 1] } else { text }
}

/// The Swift `resolvedPath`: `~` is his home, a relative path starts at `cwd`, and `.` and `..` are folded away.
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
    /// The `command` action, as the Swift worker answers it: the frontend's own commands are refused, any other
    /// answers a menu to open or nothing, its error shown as a notice.
    pub(super) async fn command(self: Rc<Self>, text: &str) -> Result<Object, String> {
        if let Some(skill) = self.skill(text) {
            return self.send_as(&skill.text.clone(), &[], None, None, false, Some(skill)).await;
        }
        let token = text.split_whitespace().next().unwrap_or_default().to_lowercase();
        let verb = format!("/{}", token.rsplit(':').next().unwrap_or_default().trim_matches('/'));
        if FRONTEND_COMMANDS.contains(&verb.as_str()) {
            return Err("This command belongs to the frontend.".into());
        }
        match self.run_command(text).await {
            Ok(Some(query)) => Ok(object(json!({"commandQuery": query}))),
            Ok(None) => Ok(Object::new()),
            Err(error) => {
                self.session.borrow_mut().notice(&error);
                Ok(Object::new())
            }
        }
    }

    async fn run_command(self: &Rc<Self>, text: &str) -> Result<Reply, String> {
        let provider = self.session.borrow().provider;
        let original = text.split_whitespace().next().unwrap_or_default();
        let verb = resolve(provider, original);
        let typed = text.split_once(char::is_whitespace).map_or("", |(_, rest)| rest.trim());
        let argument = if original.rsplit(['/', ':']).next() == Some("reload-skills") { "reload" } else { typed };
        if let Some(configure) = settings_command(&verb[1..]) {
            return configure(self, argument).await;
        }
        match verb.as_str() {
            "/provider" | "/model" => self.change_provider(&verb, text, argument).await,
            _ if shortcut(&verb).is_some() => self.change_provider(&verb, text, argument).await,
            "/perms" => self.change_mode(argument).await,
            "/account" if argument.is_empty() => Ok(Some("/account ".into())),
            "/account" => {
                self.idle()?;
                self.change_account(argument).await.map(|()| None)
            }
            "/new" | "/clear" => {
                self.idle()?;
                self.switch_thread(None, true).await;
                Ok(None)
            }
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
            "/fork" => self.fork().await.map(|()| None),
            "/reconnect" => {
                self.idle()?;
                let name = original.rsplit(':').next().unwrap_or_default().trim_matches('/');
                let reason = if name == "reload-plugins" { "plugins reloaded".to_owned() } else { format!("{name} requested") };
                self.reconnect(&reason).await.map(|()| None)
            }
            "/stop" => {
                Rc::clone(self).stop("Stop command").await;
                Ok(None)
            }
            "/dir" | "/rename" | "/plan" | "/effort" => self.conversation_setting(&verb, argument).await,
            "/hooks" | "/skills" | "/mcp" | "/instructions" | "/tokens" | "/usage" | "/repo" | "/status" | "/help" => self.report(&verb, argument).await.map(|()| None),
            "/compact" | "/review" => self.native_action(&verb, argument).await.map(|()| None),
            "/allow" | "/decline" | "/answer" => self.answer_pending(&verb, argument).map(|()| None),
            "/details" | "/focus" => Ok(None),
            _ if provider.facts().catalogs.first().is_some_and(|catalog| catalog.lists(&verb[1..])) => {
                let catalog = provider.facts().catalogs[0].described;
                self.session.borrow_mut().notice(&format!("{verb} is listed from {catalog} but is not implemented in vcx. It was not sent to the model. Use /help for available vcx actions."));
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
            "/rename" => self.rename(argument).await?,
            "/plan" => self.plan(argument).await?,
            _ => {
                self.idle()?;
                let model = self.session.borrow().model.clone();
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

    /// `/provider`, `/model` and the shortcuts (`/opus high` is Opus at high, one without a model its provider's newest).
    async fn change_provider(self: &Rc<Self>, verb: &str, source: &str, argument: &str) -> Result<Reply, String> {
        let shortcut = shortcut(verb);
        if argument.is_empty() && shortcut.is_none() {
            return Ok(Some("/model ".into()));
        }
        if self.session.borrow().changing {
            return Err(CHANGING.into());
        }
        let named = shortcut.map(|(provider, shortcut)| format!("{provider} {}", shortcut.model.unwrap_or_default())).unwrap_or_default();
        let mut args: Vec<String> = format!("{named} {argument}").split_whitespace().map(str::to_owned).collect();
        if self.session.borrow().busy || self.transferring.get() {
            return Ok(self.queue_model_change(shortcut.is_some(), source, argument, &args));
        }
        let choice = args[0].clone();
        if choice != "auto" && Provider::named(&choice).is_none() {
            if !self.session.borrow().ready {
                return Err("Reconnect before changing models.".into());
            }
            return self.change_model(argument, None).await.map(|()| None);
        }
        self.take_provider(&choice).await?;
        if let Some((provider, _)) = shortcut.filter(|(_, shortcut)| shortcut.model.is_none()) {
            let newest = latest_models(&self.session.borrow().models, &Object::new()).into_iter().next().ok_or_else(|| format!("{} listed no model.", provider.label()))?;
            args.insert(1, newest);
        }
        if args.len() == 1 {
            return Ok(Some(format!("/model {choice} ")));
        }
        if args.len() > 3 || !self.session.borrow().models.contains(&args[1]) {
            return Err("Choose a model from the menu.".into());
        }
        let efforts = self.efforts(&args[1]);
        if args.len() == 2 && !efforts.is_empty() && shortcut.is_none() {
            return Ok(Some(format!("/model {choice} {} ", args[1])));
        }
        if args.get(2).is_some_and(|effort| !efforts.contains(effort)) {
            return Err("Choose an effort from the menu.".into());
        }
        // A shortcut keeps the effort chosen earlier when the new model has it, else the model's default.
        let kept = shortcut.and_then(|_| self.session.borrow().effort.clone().filter(|effort| efforts.contains(effort)));
        self.change_model(&args[1], args.get(2).cloned().or(kept)).await.map(|()| None)
    }

    /// During a turn the current provider's menus still open; the final choice waits for the turn to end.
    fn queue_model_change(&self, shortcut: bool, source: &str, argument: &str, args: &[String]) -> Reply {
        let current = Provider::named(&args[0]) == Some(self.session.borrow().provider);
        if !shortcut && current && args.len() == 1 {
            return Some(format!("/model {} ", args[0]));
        }
        if !shortcut && current && args.len() == 2 && self.session.borrow().models.contains(&args[1]) && !self.efforts(&args[1]).is_empty() {
            return Some(format!("/model {argument} "));
        }
        *self.pending_command.borrow_mut() = Some(if shortcut { source.to_owned() } else { format!("/model {argument}") });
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

    /// The Swift `switchMode`: an agent whose turns carry it takes `mode` with the next one, the others at once; an agent that is not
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

    async fn rename(self: &Rc<Self>, name: &str) -> Result<(), String> {
        self.idle()?;
        let (ready, renames, thread) = {
            let session = self.session.borrow();
            (session.ready, session.provider.facts().features.rename, session.thread_id.clone().unwrap_or_default())
        };
        if !ready || name.is_empty() {
            return Err("Use /rename <name> in a connected conversation.".into());
        }
        if renames {
            self.request("thread/name/set", json!({"threadId": thread, "name": name}), super::REQUEST_TIMEOUT).await?;
        }
        self.session.borrow_mut().conversation_name = Some(name.to_owned());
        self.refresh_catalog().await;
        Ok(())
    }

    /// `/plan [on|off|<prompt>]`: Codex's plan mode, kept for the next turns; Claude reads `/plan` itself.
    async fn plan(self: &Rc<Self>, argument: &str) -> Result<(), String> {
        self.idle()?;
        let (ready, features, label) = {
            let session = self.session.borrow();
            (session.ready, session.provider.facts().features, session.provider_label.clone())
        };
        if !ready {
            return Err("Reconnect first.".into());
        }
        if features.slash_commands {
            let text = if argument.is_empty() { "/plan".to_owned() } else { format!("/plan {argument}") };
            return Rc::clone(self).send(&text, &[], None, None, false).await.map(|_| ());
        }
        if !features.turn_modes {
            return Err(format!("{label} has no native plan mode in VCX."));
        }
        let planning = !["off", "execute", "default"].contains(&argument);
        self.session.borrow_mut().planning = planning;
        if !argument.is_empty() && !["on", "off", "execute", "default"].contains(&argument) {
            return Rc::clone(self).send(argument, &[], None, None, false).await.map(|_| ());
        }
        self.session.borrow_mut().notice(if planning { "Plan mode enabled. Use /plan off to implement." } else { "Implementation mode enabled." });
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
        let message = match verb {
            "/hooks" | "/skills" | "/mcp" | "/instructions" => {
                let name = &verb[1..];
                if argument == "reload" {
                    let provider = self.session.borrow().provider;
                    if let Some(list) = providers::of(provider).list_skills().filter(|_| verb == "/skills") {
                        self.refresh_skills(list).await?;
                    } else {
                        self.idle()?;
                        match self.reconnect(&format!("{name} reloaded")).await {
                            Ok(()) => self.refresh_capabilities().await,
                            Err(error) => self.session.borrow_mut().notice(&error),
                        }
                    }
                }
                let session = self.session.borrow();
                let entries = match verb {
                    "/hooks" => &session.capabilities.hooks,
                    "/skills" => &session.capabilities.skills,
                    "/mcp" => &session.capabilities.mcp,
                    _ => &session.capabilities.instructions,
                };
                if entries.is_empty() { format!("No entries reported for {name}.") } else { entries.join("\n") }
            }
            "/tokens" => {
                let session = self.session.borrow();
                let tokens = if session.tokens.is_empty() { NOT_REPORTED } else { &session.tokens };
                if session.context.is_empty() { tokens.to_owned() } else { format!("{tokens}\n{}", session.context) }
            }
            "/usage" => {
                self.refresh_usage(true).await;
                let usage = self.session.borrow().usage.clone();
                if usage.is_empty() { "The provider has not reported subscription usage yet.".to_owned() } else { usage }
            }
            "/repo" => {
                Rc::clone(self).refresh_repository().await;
                let session = self.session.borrow();
                let label = if session.branch.is_empty() { "not a repo".to_owned() } else if session.repository_status.is_empty() { format!("@{}", session.branch) } else { format!("@{} - {}", session.branch, session.repository_status) };
                std::iter::once(format!("{} · {label}", session.repository)).chain(session.repository_changes.iter().cloned()).collect::<Vec<_>>().join("\n")
            }
            "/status" => self.status_text(),
            _ => help(self.session.borrow().provider),
        };
        self.session.borrow_mut().notice(&message);
        Ok(())
    }

    fn status_text(&self) -> String {
        let session = self.session.borrow();
        let mode = if session.active_mode == "bypass" { "Bypass / YOLO" } else { "Ask for approval" };
        let tokens = if session.tokens.is_empty() { NOT_REPORTED } else { &session.tokens };
        let usage = if session.usage.is_empty() { NOT_REPORTED } else { &session.usage };
        let account = session.account["name"].as_str().unwrap_or_default();
        format!("Directory: {}\nProvider: {} · {account}\nMode: {mode}\nModel: {}\nTokens: {tokens}\nUsage: {usage}\nRepository: {} · {}", session.cwd, session.provider_label, session.model, session.repository, session.branch)
    }

    /// `/compact` and `/review` (uncommitted changes, or the instructions given): Codex's own requests, Claude's own
    /// commands.
    async fn native_action(self: &Rc<Self>, verb: &str, argument: &str) -> Result<(), String> {
        self.idle()?;
        let (ready, features, thread, label) = {
            let session = self.session.borrow();
            (session.ready, session.provider.facts().features, session.thread_id.clone().unwrap_or_default(), session.provider_label.clone())
        };
        if !ready {
            return Err("Reconnect first.".into());
        }
        if verb == "/compact" && features.compact {
            self.request("thread/compact/start", json!({"threadId": thread}), super::REQUEST_TIMEOUT).await.map(|_| ())
        } else if verb == "/review" && features.review {
            let target = if argument.is_empty() { json!({"type": "uncommittedChanges"}) } else { json!({"type": "custom", "instructions": argument}) };
            self.request("review/start", json!({"threadId": thread, "target": target, "delivery": "inline"}), super::REQUEST_TIMEOUT).await.map(|_| ())
        } else if features.slash_commands {
            let text = if argument.is_empty() { verb.to_owned() } else { format!("{verb} {argument}") };
            Rc::clone(self).send(&text, &[], None, None, false).await.map(|_| ())
        } else {
            Err(format!("{label} has no native compact/review command. Ask it to review in a message."))
        }
    }

    /// `/allow`, `/decline` and `/answer <text>` answer the first pending approval or question; several questions
    /// take a JSON object of answers by question id.
    fn answer_pending(&self, verb: &str, argument: &str) -> Result<(), String> {
        let pending = self.session.borrow().permissions.first().cloned().ok_or("No pending question or approval.")?;
        let result = if pending.method != QUESTION {
            json!({"decision": if verb == "/allow" { "accept" } else { "decline" }})
        } else if verb == "/decline" {
            json!({"answers": {}})
        } else {
            if verb != "/answer" || argument.is_empty() {
                return Err("Use /answer <text> for the next question.".into());
            }
            let questions = pending.params.get("questions").and_then(Value::as_array).cloned().unwrap_or_default();
            let ids: Vec<&str> = questions.iter().filter_map(|question| question.get("id").and_then(Value::as_str)).collect();
            let answers: Vec<(String, String)> = match ids.as_slice() {
                [id] if questions.len() == 1 => vec![((*id).to_owned(), argument.to_owned())],
                _ => {
                    let values: HashMap<String, String> = serde_json::from_str(argument).unwrap_or_default();
                    if ids.len() != questions.len() || !ids.iter().all(|id| values.get(*id).is_some_and(|value| !value.is_empty())) {
                        return Err("Use /answer followed by a JSON object mapping every question ID to an answer.".into());
                    }
                    values.into_iter().collect()
                }
            };
            json!({"answers": answers.into_iter().map(|(id, value)| (id, json!({"answers": [value]}))).collect::<Object>()})
        };
        let permission = self.session.borrow_mut().take_permission(&pending.rpc_id, &pending.method).ok_or("No pending question or approval.")?;
        if let Some(result) = result.as_object() {
            self.session.borrow_mut().answered(&permission, result);
        }
        if let Err(error) = self.agent()?.respond(&permission.rpc_id, result) {
            self.session.borrow_mut().notice(&format!("Could not send your answer: {error}"));
        }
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
        let (codex_alias, claude_alias, native, explicit) = (resolve(Provider::Codex, "/cwd"), resolve(Provider::Claude, "/permissions"), resolve(Provider::Codex, "/codex:pwd"), resolve(Provider::Codex, "/vcx:status"));

        assert_eq!((codex_alias.as_str(), claude_alias.as_str(), native.as_str(), explicit.as_str()), ("/dir", "/perms", "/dir", "/status"));
        assert_eq!(resolve(Provider::Qwen, "/permissions"), "/permissions", "only Claude and Codex have these aliases");
    }

    #[test]
    fn resolves_a_folder_against_the_working_directory() {
        let (relative, parent, quoted) = (resolved_path("/a/b", "c"), resolved_path("/a/b", "../c/./d"), resolved_path("/a", "'/x y'"));

        assert_eq!((relative, parent, quoted), (PathBuf::from("/a/b/c"), PathBuf::from("/a/c/d"), PathBuf::from("/x y")));
    }

}
