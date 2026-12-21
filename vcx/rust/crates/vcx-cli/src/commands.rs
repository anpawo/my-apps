//! Every command but `App`, run against the homes of the Rust app. Output goes to the writers the caller hands in,
//! so tests read what the user would see.

use crate::parse::{Command, USAGE};
use crate::{chart, control, fleet};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use vcx_config::{Homes, Provider};

pub const VERSION: &str = concat!("vcx-rust ", env!("CARGO_PKG_VERSION"), " (VCX Rust)");
/// The control socket's version.
pub const PROTOCOL: u32 = 1;
pub const USAGE_CODE: u8 = 2;

/// What a command reads besides its words.
pub struct Context {
    pub homes: Homes,
    /// The caller's own agent threads, so `self` and the sender's name are found.
    pub threads: Vec<String>,
    pub home: PathBuf,
}

impl Context {
    pub fn from_env() -> Self {
        let set = |variable: &str| std::env::var(variable).ok().filter(|value| !value.is_empty());
        let own = Provider::ALL.into_iter().filter_map(|provider| Some(provider.native_thread(&set(provider.facts().environment.thread?)?)));
        let threads = own.chain(set("VCX_THREAD_ID")).collect();
        Self { homes: Homes::from_env(), threads, home: vcx_config::homes::home_directory() }
    }
}

/// Runs `command`; `App` is the app's own and answers a usage error here.
pub fn run(command: Command, context: &Context, stdin: &mut dyn Read, out: &mut dyn Write, err: &mut dyn Write) -> ExitCode {
    let result = match command {
        Command::Help => say(out, &USAGE),
        Command::Version => say(out, VERSION),
        Command::RuntimeProtocol => say(out, &PROTOCOL.to_string()),
        Command::Sessions => sessions(context, out),
        Command::Send { to, from, text } => send(context, &to, from, &text, stdin, out),
        Command::SetDir { to, path } => ask(context, json!({"setDir": {"to": to, "path": path, "threads": context.threads}})).and_then(|answer| {
            say(out, &format!("{} now works in {}.", answer["name"].as_str().unwrap_or(&to), tilde(&path.to_string_lossy(), &context.home)))
        }),
        Command::SetModel { to, provider, model, effort } => {
            let body = json!({"setModel": {"to": to, "provider": provider, "model": model, "effort": effort, "threads": context.threads}});
            ask(context, body).and_then(|answer| match answer["set"].as_array() {
                Some(set) => every_model(set, answer["skipped"].as_array().map_or(&[], Vec::as_slice), out),
                None => say(out, &format!("{} set.", answer["name"].as_str().unwrap_or(&to))),
            })
        }
        Command::SetAccount { to, account, prompt } => set_account(context, &to, &account, prompt.as_deref(), stdin, out),
        Command::Close { to } => ask(context, json!({"close": {"to": to, "threads": context.threads}})).and_then(|answer| {
            let name = answer["name"].as_str().unwrap_or(&to);
            say(out, &if answer["closing"] == true { format!("{name} closes once this turn ends.") } else { format!("Closed {name}.") })
        }),
        Command::LinkSession { source, host } => {
            session_action(context, json!({"linkSession": {"source": source, "host": host, "threads": context.threads}}), out)
        }
        Command::StartLinked { host, cwd, prompt } => read_message(&prompt, stdin).and_then(|prompt| {
            session_action(context, json!({"startLinked": {"host": host, "cwd": cwd, "prompt": prompt, "threads": context.threads}}), out)
        }),
        Command::LinkedSessions { host } => ask(context, json!({"linkedSessions": {"host": host, "threads": context.threads}}))
            .and_then(|answer| say(out, &answer["sessions"].to_string())),
        Command::Tasks { to } => ask(context, json!({"tasks": {"to": to, "threads": context.threads}}))
            .and_then(|answer| say(out, &answer["tasks"].to_string())),
        Command::UnlinkSession { id } => session_action(context, json!({"unlinkSession": {"id": id}}), out),
        // A run keeps the process to itself, its own stdin and output too.
        Command::Background(arguments) => return vcx_headless::run(&context.homes.worker(), &arguments),
        Command::Chart(arguments) => return chart::run(&context.homes.chart_pages(), &arguments, out, err),
        Command::App { .. } => {
            let _ = writeln!(err, "vcx-rust: the app opens windows itself.");
            return ExitCode::from(USAGE_CODE);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            let _ = writeln!(err, "vcx-rust: {problem}");
            ExitCode::FAILURE
        }
    }
}

fn say(out: &mut dyn Write, text: &str) -> Result<(), String> {
    writeln!(out, "{text}").map_err(|error| error.to_string())
}

fn ask(context: &Context, body: Value) -> Result<Value, String> {
    control::request(&context.homes.control(), &body)
}

/// One line per window asked, then an error naming those left as they were.
fn every_model(set: &[Value], skipped: &[Value], out: &mut dyn Write) -> Result<(), String> {
    for name in set.iter().filter_map(Value::as_str) {
        say(out, &format!("{name} set."))?;
    }
    if skipped.is_empty() {
        return Ok(());
    }
    let names: Vec<&str> = skipped.iter().filter_map(Value::as_str).collect();
    Err(format!("Not changed, the model is not in the window's list or does not take its effort: {}.", names.join(", ")))
}

fn session_action(context: &Context, request: Value, out: &mut dyn Write) -> Result<(), String> {
    let answer = ask(context, request)?;
    say(out, answer["sessionId"].as_str().ok_or("VCX did not return a session ID.")?)
}

/// One line per window: id8, provider, state, folder, name.
fn sessions(context: &Context, out: &mut dyn Write) -> Result<(), String> {
    let listed = fleet::list(&context.homes.fleet());
    if listed.is_empty() {
        return say(out, "No VCX Rust window is open.");
    }
    for session in listed {
        let id: String = session.id.chars().take(8).collect();
        say(out, &format!("{id}\t{}\t{}\t{}\t{}", session.provider, session.state, tilde(&session.cwd, &context.home), session.name))?;
    }
    Ok(())
}

fn send(context: &Context, to: &str, from: Option<String>, text: &str, stdin: &mut dyn Read, out: &mut dyn Write) -> Result<(), String> {
    let text = read_message(text, stdin)?;
    let answer = ask(context, json!({"send": {"to": to, "from": from, "text": text, "threads": context.threads}}))?;
    let name = answer["name"].as_str().unwrap_or(to);
    match answer["sent"] == true {
        true => say(out, &format!("Sent to {name}.")),
        false => say(out, &format!("Queued for {name}: it goes once that session is idle.")),
    }
}

/// An account his settings do not hold is refused here, with the ones they do, so the caller learns it at once.
fn set_account(context: &Context, to: &str, account: &str, prompt: Option<&str>, stdin: &mut dyn Read, out: &mut dyn Write) -> Result<(), String> {
    let accounts = context.homes.shared_settings().load()?.accounts();
    let Some(known) = accounts.iter().find(|known| known.id == account || known.name.eq_ignore_ascii_case(account)) else {
        let names: Vec<String> = accounts.iter().map(|known| format!("{} ({})", known.name, known.id)).collect();
        return Err(format!("No account {account}. Known accounts: {}.", names.join(", ")));
    };
    let prompt = prompt.map(|prompt| read_message(prompt, stdin)).transpose()?;
    let answer = ask(context, json!({"setAccount": {"to": to, "account": known.id, "prompt": prompt, "threads": context.threads}}))?;
    let name = answer["name"].as_str().unwrap_or(to);
    let when = if answer["waits"] == true { " once its turn ends" } else { "" };
    let then = if prompt.is_some() { ", then gets the prompt" } else { "" };
    say(out, &format!("{name} moves to {}{when}{then}.", known.name))
}

fn read_message(text: &str, stdin: &mut dyn Read) -> Result<String, String> {
    let mut text = text.to_owned();
    if text == "-" {
        text.clear();
        stdin.read_to_string(&mut text).map_err(|_| "Cannot read the message from standard input.")?;
    }
    if text.trim().is_empty() {
        return Err("Empty message.".into());
    }
    Ok(text)
}

fn tilde(path: &str, home: &Path) -> String {
    let home = home.to_string_lossy();
    match path.strip_prefix(home.as_ref()) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => format!("~{rest}"),
        _ => path.to_owned(),
    }
}
