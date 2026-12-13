//! Background runs (`vcx -p`): one turn, or one per line of stdin, on the first account that can take it. Each provider
//! runs its own command (`vcx_agents::background`); here is what a run is around it: the options, the account and the
//! fallback to another, the limits it writes to his settings, the conversation it saves, and what it prints.

mod accounts;
mod arguments;
mod options;
mod output;
mod runner;

use arguments::Stop;
use options::{Options, Refusal};
use runner::Runner;
use std::io::{BufRead, IsTerminal, Read};
use std::process::ExitCode;
use vcx_agents::background::guard::{self, ALLOWED_FLAG, DENIED_FLAG};
use vcx_agents::background::{Background, Failure, Ready, command, preferences, text, truthy, worded};
use vcx_config::json::decoded;
use vcx_config::{Json, Provider, WorkerHomes};

const FAILED: u8 = 1;
const REFUSED: u8 = 2;
/// The status of a provider's `Ready::flag` when its machine is at work on something VCX never waits for.
const BUSY: u8 = 3;
/// Python's status when its output is closed before it is all written.
const CLOSED_OUTPUT: u8 = 120;
const FIRST_INHERITED: i32 = 3;

/// The providers a background run knows, in VCX's order.
pub fn background_providers() -> impl Iterator<Item = (Provider, &'static Background)> {
    Provider::ALL.into_iter().filter_map(|provider| Some((provider, vcx_agents::background(provider)?)))
}

/// The flags that each ask whether one provider can serve now.
pub fn ready_flags() -> impl Iterator<Item = &'static str> {
    background_providers().filter_map(|(_, background)| background.ready.as_ref()).map(|ready| ready.flag)
}

/// Whether these words are a provider's permission hook asking about the tool it was told of on stdin.
pub fn asks_permission(line: &[String]) -> bool {
    line.len() == 2 && [DENIED_FLAG, ALLOWED_FLAG].contains(&line[0].as_str())
}

/// Runs `line` in the folders of `homes`. The process is the run's own from here: its signals, its working folder and
/// its output.
pub fn run(homes: &WorkerHomes, line: &[String]) -> ExitCode {
    command::stop_on_signals();
    keep_inherited_files();
    let status = match answer(homes, line) {
        Ok(status) => Ok(status),
        Err(Failure::Cancelled(status)) => Ok(status_code(status)),
        Err(failure) => {
            let result = Json::from([("type", "result".into()), ("is_error", true.into()), ("result", failure.to_string().into())]);
            output::event(&result).map(|()| FAILED)
        }
    };
    ExitCode::from(status.unwrap_or(CLOSED_OUTPUT))
}

fn status_code(status: i32) -> u8 {
    u8::try_from(status).unwrap_or(FAILED)
}

/// A file the caller left open here is not handed on to what the run starts.
fn keep_inherited_files() {
    let open: Vec<i32> = std::fs::read_dir("/dev/fd").into_iter().flatten().flatten().filter_map(|entry| entry.file_name().to_str()?.parse().ok()).collect();
    for file in open.into_iter().filter(|file| *file >= FIRST_INHERITED) {
        // SAFETY: a descriptor closed since only makes the call fail.
        unsafe { libc::fcntl(file, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
}

fn answer(homes: &WorkerHomes, line: &[String]) -> Result<u8, Failure> {
    if asks_permission(line) {
        return permission(&line[0], &line[1]);
    }
    if let [flag] = line
        && let Some(ready) = background_providers().filter_map(|(_, background)| background.ready.as_ref()).find(|ready| ready.flag == flag)
    {
        return readiness(ready, homes);
    }
    match options::read(line) {
        Ok(options) => turns(options, homes),
        Err(Refusal::Failed(failure)) => Err(failure),
        Err(Refusal::Stop(Stop::Help(page))) => Ok(output::line(page.trim_end_matches('\n')).map_or(CLOSED_OUTPUT, |()| 0)),
        Err(Refusal::Stop(Stop::Refused(problem))) => {
            eprint!("{problem}");
            Ok(REFUSED)
        }
    }
}

/// Answers a provider's hook: 2 and a reason on stderr refuse the tool.
fn permission(flag: &str, names: &str) -> Result<u8, Failure> {
    let payload = Json::loads_text(&input()?)?;
    let reason = if flag == DENIED_FLAG {
        guard::denied(&payload, names).then(|| "This tool invocation is denied by the task.".to_owned())
    } else {
        guard::refused(&payload, names).map(|tool| format!("This task does not allow tool {tool}."))
    };
    Ok(reason.map_or(0, |reason| {
        eprintln!("{reason}");
        REFUSED
    }))
}

fn readiness(ready: &Ready, homes: &WorkerHomes) -> Result<u8, Failure> {
    let (reason, status) = match (ready.check)(&preferences(&homes.settings)) {
        Ok(()) => return Ok(0),
        Err(Failure::Busy(reason)) => (reason, BUSY),
        Err(Failure::Unavailable(reason)) => (reason, FAILED),
        Err(failure) => return Err(failure),
    };
    output::line(&reason).map(|()| status)
}

fn input() -> Result<String, Failure> {
    let mut bytes = Vec::new();
    std::io::stdin().read_to_end(&mut bytes).map_err(|error| Failure::Failed(worded(&error)))?;
    Ok(decoded(&bytes)?.to_owned())
}

fn turns(options: Options, homes: &WorkerHomes) -> Result<u8, Failure> {
    let cwd = &options.task.cwd;
    std::env::set_current_dir(cwd).map_err(|error| Failure::Failed(format!("{}: '{cwd}'", worded(&error))))?;
    let (reads_stream, output, mut prompt) = (options.reads_stream, options.output, options.prompt.clone());
    let mut runner = Runner::open(options, homes.clone())?;
    let mut turn = |content: &[Json]| {
        let told = runner.turn(content);
        command::turn_saved();
        let told = told?;
        output::tell(&told, output)?;
        Ok::<u8, Failure>(command::stop_status().map_or(u8::from(truthy(told.result.get("is_error"))), status_code))
    };
    if reads_stream {
        return messages(turn);
    }
    if !std::io::stdin().is_terminal() {
        prompt.push_str(if prompt.is_empty() { "" } else { "\n" });
        prompt.push_str(&input()?);
    }
    if prompt.trim().is_empty() {
        return Err(Failure::Failed("A background prompt is required.".into()));
    }
    turn(&[said(&prompt)])
}

fn said(prompt: &str) -> Json {
    Json::from([("type", "text".into()), ("text", prompt.into())])
}

/// One turn for each message of stdin, as it comes, until a signal.
fn messages(mut turn: impl FnMut(&[Json]) -> Result<u8, Failure>) -> Result<u8, Failure> {
    let mut status = 0;
    for line in std::io::stdin().lock().split(b'\n') {
        let mut line = line.map_err(|error| Failure::Failed(worded(&error)))?;
        line.push(b'\n');
        let value = Json::loads_text(decoded(&line)?)?;
        if !matches!(value, Json::Object(_)) {
            return Err(Failure::Failed("A line of the stream is not a message.".into()));
        }
        if text(&value, "type") != Some("user") {
            continue;
        }
        status = match value.get("message").and_then(|message| message.get("content")) {
            Some(Json::String(prompt)) => turn(&[said(prompt.as_str())])?,
            Some(Json::Array(content)) => turn(content)?,
            _ => return Err(Failure::Failed("A message of the stream has no content.".into())),
        };
        if command::stop_status().is_some() {
            break;
        }
    }
    Ok(status)
}
