//! The commands the app runs itself (Swift `Session.command`'s frontend verbs): sign-in, a new window, closing.

use crate::app::{App, AppEvent, Open};
use crate::login;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tao::event_loop::EventLoopWindowTarget;
use vcx_config::Provider;

#[derive(Debug, PartialEq)]
pub enum Local {
    SignIn(Provider),
    /// An account added from a pasted subscription token.
    AddToken(Provider, String),
    CancelSignIn,
    DismissSignIn,
    Window(PathBuf),
    Close,
    /// The page's own Settings sheet, on its Session tab.
    OpenSettings,
    /// The last picture of the conversation, in the page's preview.
    PreviewLast,
    /// Every action's details shown, or folded again (Swift `/details`, `/focus`).
    ToggleDetails,
    /// Said in the window's notice: a wrong use, or a command the page has no part for yet.
    Notice(String),
}

/// What `text` asks of the app in a session whose folder is `cwd`.
pub fn read(text: &str, cwd: &str, home: &str) -> Local {
    let (token, argument) = text.trim().split_once(char::is_whitespace).map_or((text.trim(), ""), |(token, argument)| (token, argument.trim()));
    let verb = format!("/{}", token.to_lowercase().rsplit(':').next().unwrap_or_default().trim_matches('/'));
    match verb.as_str() {
        "/login" => login_command(argument),
        "/window" => {
            let folder = if argument.is_empty() { PathBuf::from(cwd) } else { resolved(argument, cwd, home) };
            if folder.is_dir() { Local::Window(folder) } else { Local::Notice("Directory does not exist.".into()) }
        }
        "/quit" | "/exit" => Local::Close,
        "/settings" => Local::OpenSettings,
        "/preview" => Local::PreviewLast,
        "/details" | "/focus" => Local::ToggleDetails,
        _ => Local::Notice(format!("{verb} is not in VCX Rust yet.")),
    }
}

/// `/login <provider>` signs in to a provider with a login of its own; one that takes a token adds it from the rest.
fn login_command(argument: &str) -> Local {
    let (first, rest) = argument.split_once(char::is_whitespace).map_or((argument, ""), |(first, rest)| (first, rest.trim()));
    let login = Provider::named(first).and_then(|provider| Some((provider, provider.facts().login.as_ref()?)));
    match (first, rest, login) {
        ("cancel", "", _) => Local::CancelSignIn,
        ("dismiss", "", _) => Local::DismissSignIn,
        (_, "", Some((provider, _))) => Local::SignIn(provider),
        (_, token, Some((provider, login))) if login.token.is_some() => Local::AddToken(provider, token.to_owned()),
        _ => Local::Notice(login_usage()),
    }
}

fn login_usage() -> String {
    let signed = Provider::ALL.into_iter().filter(|provider| !provider.built_in()).map(|provider| format!("/login {provider}"));
    let pasted = Provider::ALL.into_iter().filter(|provider| provider.token().is_some()).map(|provider| format!("/login {provider} <token>"));
    format!("Use {} or /login cancel.", signed.chain(pasted).collect::<Vec<_>>().join(", "))
}

/// `~` is his home, a relative path the session's folder.
fn resolved(path: &str, cwd: &str, home: &str) -> PathBuf {
    match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => Path::new(home).join(rest.trim_start_matches('/')),
        _ => Path::new(cwd).join(path),
    }
}

/// Runs it in window `key`; the app's exit code once its last window closed.
pub(crate) fn run(app: &mut App, target: &EventLoopWindowTarget<AppEvent>, key: u64, text: &str) -> Option<i32> {
    let win = app.windows.get(&key)?;
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    match read(text, &win.cwd, &home) {
        Local::SignIn(provider) => {
            if app.login.as_ref().is_some_and(login::Running::is_running) {
                return None;
            }
            let proxy = app.proxy.clone();
            let start = login::Start { provider, shared: &app.homes.shared, home: Path::new(&home), program: None };
            match login::start(start, move |message| drop(proxy.send_event(AppEvent::Login(message)))) {
                Ok(running) => app.login = Some(running),
                Err(problem) => app.windows.get_mut(&key)?.pane.note(problem),
            }
        }
        Local::AddToken(provider, token) => {
            let added = login::add_token(&app.homes.shared_settings(), provider, provider.token()?, &token);
            app.show_login(login::message(&added.map_or_else(|problem| problem, |()| login::ADDED.to_owned()), false));
        }
        Local::CancelSignIn => {
            if let Some(running) = &app.login {
                running.cancel();
            }
            app.show_login(login::message("", false));
        }
        Local::DismissSignIn => app.show_login(login::message("", false)),
        Local::Window(folder) => drop(app.new_session(target, Open { cwd: folder.to_string_lossy().into_owned(), focus: true, ..Open::default() })),
        Local::Close => return app.close_window(key),
        Local::OpenSettings => app.windows.get(&key)?.pane.to_page(&json!({"type": "openSettings"})),
        Local::PreviewLast => {
            let proxy = app.proxy.clone();
            app.windows.get(&key)?.pane.read(PREVIEW_LAST, move |result| drop(proxy.send_event(AppEvent::Previewed(key, previewed(&result)))));
        }
        Local::ToggleDetails => app.windows.get(&key)?.pane.read(TOGGLE_DETAILS, |_| {}),
        Local::Notice(text) => app.windows.get_mut(&key)?.pane.note(text),
    }
    None
}

/// The page answers whether it had a picture to open.
const PREVIEW_LAST: &str = "Boolean(window.vcx && vcx.previewLast())";
const TOGGLE_DETAILS: &str = "Boolean(window.vcx && vcx.toggleDetails && vcx.toggleDetails())";
pub(crate) const NO_PICTURE: &str = "No image is available in this conversation.";

/// The web view hands the script's value JSON-encoded, a string around it on some builds.
fn previewed(result: &str) -> bool {
    matches!(serde_json::from_str::<Value>(result), Ok(Value::Bool(true))) || matches!(serde_json::from_str::<Value>(result), Ok(Value::String(text)) if text == "true")
}

/// The sign-in panel is the app's, shown in every window.
pub(crate) fn shown(message: &Value) -> bool {
    message["text"].as_str().is_some_and(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_sign_in_commands_and_says_how_to_use_them() {
        let read = |text: &str| read(text, "/", "/");

        let commands = [read("/login claude"), read("/login codex"), read("/login cancel"), read("/login dismiss"), read("/login")];

        assert_eq!(commands[..4], [Local::SignIn(Provider::Claude), Local::SignIn(Provider::Codex), Local::CancelSignIn, Local::DismissSignIn]);
        assert_eq!(commands[4], Local::Notice("Use /login claude, /login codex, /login claude <token> or /login cancel.".into()));
    }

    #[test]
    fn takes_a_token_for_claude_only() {
        let read = |text: &str| read(text, "/", "/");

        let commands = [read("/login claude  sk-ant-oat01-abc "), read("/login codex sk-ant-oat01-abc")];

        assert_eq!(commands[0], Local::AddToken(Provider::Claude, "sk-ant-oat01-abc".into()));
        assert!(matches!(commands[1], Local::Notice(_)));
    }

    #[test]
    fn opens_a_window_in_the_folder_named_from_home_or_the_session_folder() {
        let root = std::env::temp_dir().join(format!("vcx-app-local-{}", std::process::id()));
        std::fs::create_dir_all(root.join("home/p")).unwrap();
        std::fs::create_dir_all(root.join("cwd/sub")).unwrap();
        let (home, cwd) = (root.join("home").to_string_lossy().into_owned(), root.join("cwd").to_string_lossy().into_owned());

        let opened = [read("/window ~/p", &cwd, &home), read("/window sub", &cwd, &home), read("/window", &cwd, &home), read("/window missing", &cwd, &home)];

        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(opened[..3], [Local::Window(root.join("home/p")), Local::Window(root.join("cwd/sub")), Local::Window(root.join("cwd"))]);
        assert_eq!(opened[3], Local::Notice("Directory does not exist.".into()));
    }

    #[test]
    fn closes_on_quit_and_exit_and_names_what_is_not_here_yet() {
        let read = |text: &str| read(text, "/", "/");

        assert_eq!([read("/quit"), read("/EXIT"), read("/vcx:quit")], [Local::Close, Local::Close, Local::Close]);
        assert_eq!(read("/attach"), Local::Notice("/attach is not in VCX Rust yet.".into()));
    }

    #[test]
    fn hands_settings_and_preview_to_the_page() {
        assert_eq!([read("/settings", "/", "/"), read("/preview", "/", "/")], [Local::OpenSettings, Local::PreviewLast]);
        assert_eq!([read("/details", "/", "/"), read("/focus", "/", "/")], [Local::ToggleDetails, Local::ToggleDetails]);
        assert_eq!([previewed("true"), previewed("\"true\""), previewed("false"), previewed("")], [true, true, false, false]);
    }
}
