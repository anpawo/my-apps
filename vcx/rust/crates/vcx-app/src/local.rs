//! The commands the app runs itself: sign-in and closing.

use crate::app::{App, AppEvent};
use crate::login;
use serde_json::{Value, json};
use std::path::Path;
use tao::event_loop::EventLoopWindowTarget;
use vcx_config::Provider;

#[derive(Debug, PartialEq)]
pub enum Local {
    SignIn(Provider),
    /// An account added from a pasted subscription token.
    AddToken(Provider, String),
    CancelSignIn,
    DismissSignIn,
    Close,
    /// Said in the window's notice: a wrong use, or a command the page has no part for yet.
    Notice(String),
}

/// What `text` asks of the app.
pub fn read(text: &str) -> Local {
    let (token, argument) = text.trim().split_once(char::is_whitespace).map_or((text.trim(), ""), |(token, argument)| (token, argument.trim()));
    let verb = format!("/{}", token.to_lowercase().rsplit(':').next().unwrap_or_default().trim_matches('/'));
    match verb.as_str() {
        "/login" => login_command(argument),
        "/quit" => Local::Close,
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

/// Runs it in window `key`; the app's exit code once its last window closed.
pub(crate) fn run(app: &mut App, target: &EventLoopWindowTarget<AppEvent>, key: u64, text: &str) -> Option<i32> {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    match read(text) {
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
        Local::Close => return app.close_window(key),
        Local::Notice(text) => app.windows.get_mut(&key)?.pane.note(text),
    }
    None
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
        let commands = [read("/login claude"), read("/login codex"), read("/login cancel"), read("/login dismiss"), read("/login")];

        assert_eq!(commands[..4], [Local::SignIn(Provider::Claude), Local::SignIn(Provider::Codex), Local::CancelSignIn, Local::DismissSignIn]);
        assert_eq!(commands[4], Local::Notice("Use /login claude, /login codex, /login claude <token> or /login cancel.".into()));
    }

    #[test]
    fn takes_a_token_for_claude_only() {
        let commands = [read("/login claude  sk-ant-oat01-abc "), read("/login codex sk-ant-oat01-abc")];

        assert_eq!(commands[0], Local::AddToken(Provider::Claude, "sk-ant-oat01-abc".into()));
        assert!(matches!(commands[1], Local::Notice(_)));
    }

    #[test]
    fn closes_on_quit_and_names_what_is_not_here() {
        let (quit, named) = ([read("/quit"), read("/QUIT"), read("/vcx:quit")], read("/attach"));

        assert_eq!(quit, [Local::Close, Local::Close, Local::Close]);
        assert_eq!(named, Local::Notice("/attach is not in VCX Rust yet.".into()));
    }
}
