//! Qwen on his own server: it keeps no skills, commands or hooks, and `/qwen` changes where it runs.

use super::{Behaviour, Boxed, Configure, ListSkills, Sources, Update};
use super::claude::mapped::fleet_section;
use crate::backend::SessionBackend;
use crate::capabilities::Capabilities;
use crate::instructions::{AGENT_INSTRUCTIONS, PROJECT_ADVICE, SESSION_TASKS, joined};
use crate::provider::{Start, Started, environment};
use serde_json::Value;
use std::path::Path;
use std::rc::Rc;
use vcx_agents::Connection;
use vcx_agents::qwen::{QwenConnection, QwenOptions, STEP_LIMIT};
use vcx_config::provider::qwen;
use vcx_config::{Account, Provider, Settings, SettingsFile};

/// The wake helper, as the app bundle holds it beside the worker's `Contents/MacOS`.
const WAKE_HELPER: &str = "../Resources/background.py";
/// What `/qwen` changes.
const SETTINGS: [&str; 5] = ["url", "proxy", "model", "host", "server"];

pub(crate) struct Own;

fn wake_command() -> Option<Vec<String>> {
    let helper = std::env::current_exe().ok()?.parent()?.join(WAKE_HELPER);
    helper.exists().then(|| vec!["/usr/bin/python3".to_owned(), helper.to_string_lossy().into_owned(), vcx_config::provider::qwen::ENSURE_FLAG.to_owned()])
}

async fn connect(start: Start<'_>) -> Result<Started, String> {
    let home = vcx_config::homes::home_directory();
    let environment = environment(start.account, &home, start.fleet);
    let qwen = start.settings.qwen();
    // Run whatever qwenWake says: the helper also checks the PC is free, and wakes it only when qwenWake is on.
    let options = QwenOptions {
        url: qwen.url, proxy: qwen.proxy, model: qwen.model, servers: start.settings.enabled_qwen_servers(), mode: start.mode.to_owned(), cwd: start.cwd.to_owned(), environment: Some(environment),
        wake: wake_command(), home, step_limit: STEP_LIMIT,
    };
    let (qwen, incoming) = QwenConnection::start(options).await.map_err(|error| error.message)?;
    Ok((Connection::Qwen(qwen), incoming))
}

/// `add <url>` or `remove <url>` from `/qwen server …`: one of his own endpoints, beside the PC's services.
fn server_change(argument: &str) -> Option<(&'static str, &str)> {
    let (verb, url) = argument.split_once(' ')?;
    let url = url.trim();
    match verb {
        "add" => Some(("add", url)),
        "remove" | "rm" => Some(("remove", url)),
        _ => None,
    }
    .filter(|(_, url)| !url.is_empty())
}

/// An http or https URL with a host and no credentials, for `/qwen url`.
fn valid_ollama_url(text: &str) -> bool {
    let Some((scheme, rest)) = text.split_once("://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = match authority.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next(),
        None => authority.split(':').next(),
    };
    ["http", "https"].contains(&scheme.to_ascii_lowercase().as_str()) && !authority.contains('@') && host.is_some_and(|host| !host.is_empty())
}

/// Why `/qwen <key> <value>` is not a setting.
fn refusal(key: &str, value: &str) -> Option<&'static str> {
    match key {
        "model" if value.is_empty() => Some("Model names cannot be empty."),
        "host" if !qwen::HOSTS.iter().any(|(host, _, _)| *host == value) => Some("Use /qwen host pc."),
        "url" if !valid_ollama_url(value) => Some("Enter an HTTP or HTTPS Ollama URL without credentials."),
        "server" if !server_change(value).is_some_and(|(_, url)| valid_ollama_url(url)) => Some("Use /qwen server add <url> or /qwen server remove <url>."),
        "proxy" if !value.is_empty() && !matches!(vcx_agents::http::proxy(value), Ok(Some(_))) => Some("Use socks5://host:port without credentials, or none."),
        _ => None,
    }
}

/// Returns whether the settings changed: a server is listed once.
fn change(settings: &mut Settings, key: &str, value: &str) -> bool {
    let mut qwen = settings.qwen();
    match key {
        "host" => {
            settings.set_qwen_host(value);
            return true;
        }
        "model" => {
            settings.set_qwen_model(value);
            return true;
        }
        "server" => {
            let (verb, url) = server_change(value).unwrap_or(("add", ""));
            return if verb == "add" { settings.add_qwen_server(url) } else { settings.remove_qwen_server(url) };
        }
        "url" => {
            // An endpoint set after he deleted Qwen is the one it comes back on.
            settings.restore_account(Provider::Qwen.name());
            qwen.url = value.to_owned();
        }
        _ => qwen.proxy = value.to_owned(),
    }
    settings.set_qwen(&qwen);
    true
}

/// `/qwen url|proxy|model|host|server <value>` changes his Qwen settings; a running Qwen reconnects to them.
async fn configure(backend: &Rc<SessionBackend>, argument: &str) -> Result<Option<String>, String> {
    backend.idle()?;
    let Some((key, given)) = argument.split_once(' ').filter(|(key, _)| SETTINGS.contains(key)) else { return Ok(Some("/qwen ".into())) };
    let value = if given == "none" { "" } else { given };
    if let Some(refusal) = refusal(key, value) {
        return Err(refusal.into());
    }
    let mut changed = true;
    let start = |settings: &Settings| Provider::Qwen.facts().start_settings.map(|start| start(settings));
    let before = start(&backend.settings());
    let after = SettingsFile::new(&backend.config.settings).update(|settings| changed = change(settings, key, value))?;
    if !changed {
        return Err(if argument.starts_with("server remove") { "That server is not listed." } else { "That server is already listed." }.into());
    }
    // A value saved as it was leaves a connected Qwen running.
    let reached = {
        let session = backend.session.borrow();
        session.provider == Provider::Qwen && (!session.ready || start(&after) != before || (key == "model" && session.model != value))
    };
    if reached {
        if key == "model" {
            backend.session.borrow_mut().model = value.to_owned();
        }
        if let Err(error) = backend.reconnect("Qwen settings changed").await {
            backend.session.borrow_mut().notice(&error);
        }
    }
    backend.session.borrow_mut().notice("Qwen setting saved.");
    Ok(None)
}

impl Behaviour for Own {
    fn connect<'a>(&self, start: Start<'a>) -> Boxed<'a, Result<Started, String>> {
        Box::pin(connect(start))
    }

    /// It reads no CLAUDE.md, and the guidance on them is too much for a 35B local model: his Fleet rule and the
    /// project advice.
    fn developer_instructions(&self, _account: &Account, _cwd: &str, home: &Path) -> String {
        joined(&[&fleet_section(&home.join(".claude")), PROJECT_ADVICE, AGENT_INSTRUCTIONS, SESSION_TASKS])
    }

    fn refresh<'a>(&self, _sources: Sources<'a>) -> Boxed<'a, Option<Update>> {
        let update: Update = Box::new(|own| {
            own.hooks = vec!["Not supported by the Qwen adapter".into()];
            own.skills = vec!["No native skill catalog".into()];
            own.mcp = vec!["No MCP servers; run_command is built in".into()];
            own.instructions = vec!["Project instructions are read by Qwen when working".into()];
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
        Some(|backend, argument| Box::pin(async move { configure(backend, argument).await.map(super::CommandReply::Menu) }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_an_ollama_url_only_over_http_with_a_host_and_no_credentials() {
        let accepted = ["http://localhost:11434/api/chat", "https://[::1]:1/x"].map(valid_ollama_url);
        let refused = ["ftp://host", "http://user:pass@host", "http://", "localhost:11434"].map(valid_ollama_url);

        assert_eq!((accepted, refused), ([true, true], [false; 4]));
    }
}
