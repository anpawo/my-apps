//! `vcx -p` on Codex: one `codex exec` per turn, its events told again in the shape `claude -p` streams.

mod arguments;

use crate::background::command::{Call, Output};
use crate::background::{Background, Environment, Failure, Run, Turn, content_text, events, fresh_id, object, text};
use crate::background::events::UNKNOWN_OUTCOME;
use std::collections::HashSet;
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::time::Duration;
use vcx_config::Json;
use vcx_config::homes::PRIVATE_FOLDER;

const STATUS_LIMIT: Duration = Duration::from_secs(10);
/// Items that are no tool's.
const SPOKEN: [&str; 3] = ["agent_message", "reasoning", "error"];

pub(super) const BACKGROUND: Background = Background {
    shortcut: Some("--codex"),
    replacement_servers: Some("--codex-mcp-config"),
    restricted_tools: false,
    web_tools: true,
    kept_until_limit: false,
    environment_prefix: Some("CODEX"),
    settings: &[],
    signed_in: Some(signed_in),
    limited_elsewhere: None,
    ready: None,
    run,
};

fn signed_in(environment: &Environment) -> Result<bool, Failure> {
    let command = ["codex", "login", "status"].map(str::to_owned);
    let output = Call { environment: Some(environment), limit: Some(STATUS_LIMIT), ..Call::new(&command) }.run()?;
    let said = String::from_utf8_lossy(&[output.out, output.err].concat()).to_lowercase();
    Ok(output.status == 0 && said.contains("logged in using chatgpt"))
}

fn run(run: &mut Run, content: &[Json], resume: Option<&str>) -> Result<Turn, Failure> {
    let sealed = run.task.tools.is_some();
    let hooks = arguments::guarded_hooks(run.task)?;
    if let Some(refused) = arguments::refused(run.task)? {
        return Ok(Turn::failed(refused, Vec::new()));
    }
    let mut command = arguments::command(run, resume, &hooks)?;
    let folder = InputFolder::create()?;
    command.extend(arguments::input(run.task, content, &folder.0)?);
    command.push("-".into());
    let (asked, environment) = (content_text(content), run.environment.clone());
    let mut stream = Stream::default();
    let call = Call { input: Some(asked.as_bytes()), environment: Some(&environment), cwd: sealed.then_some(&folder.0), ..Call::new(&command) };
    let output = call.read(&mut |line| stream.receive(run, line))?;
    Ok(stream.outcome(run, &output, resume))
}

/// The images and the schema of one turn, and where a sealed one works; gone with it.
struct InputFolder(PathBuf);

impl InputFolder {
    fn create() -> Result<Self, Failure> {
        let folder = std::env::temp_dir().join(format!("vcx-input-{}", fresh_id()));
        std::fs::DirBuilder::new().mode(PRIVATE_FOLDER).create(&folder).map_err(|error| Failure::file(&error, &folder))?;
        Ok(Self(folder))
    }
}

impl Drop for InputFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct Stream {
    received: Vec<Json>,
    emitted: Vec<Json>,
    started: HashSet<String>,
    activity: Vec<(String, Json)>,
}

impl Stream {
    fn receive(&mut self, run: &mut Run, line: &[u8]) -> Result<(), Failure> {
        let Some(event) = events::parse(line)? else { return Ok(()) };
        if let Some(thread) = text(&event, "thread_id").filter(|thread| text(&event, "type") == Some("thread.started") && !thread.is_empty()) {
            run.session = Some(thread.to_owned());
        }
        let complete = text(&event, "type") == Some("item.completed");
        if let Some(item) = event.get("item").filter(|_| complete || text(&event, "type") == Some("item.started")) {
            self.keep(run, item, complete);
            for told in self.told(item, complete) {
                run.stream(&told)?;
                self.emitted.push(told);
            }
        }
        self.received.push(event);
        Ok(())
    }

    fn keep(&mut self, run: &mut Run, item: &Json, complete: bool) {
        let Some(kind) = text(item, "type").filter(|kind| !SPOKEN.contains(kind)) else { return };
        let id = text(item, "id").map_or_else(fresh_id, str::to_owned);
        let command = text(item, "command").unwrap_or(kind);
        let row = if complete {
            let output = item.get("aggregated_output").cloned().unwrap_or_else(|| item.dumps().into());
            events::row(&id, command, output, text(item, "status").unwrap_or("completed"))
        } else {
            events::row(&id, command, UNKNOWN_OUTCOME, "failed")
        };
        match self.activity.iter_mut().find(|(known, _)| *known == id) {
            Some((_, kept)) => *kept = row,
            None => self.activity.push((id, row)),
        }
        run.activity = self.activity.iter().map(|(_, row)| row.clone()).collect();
    }

    fn told(&mut self, item: &Json, complete: bool) -> Vec<Json> {
        let mut told = Vec::new();
        match (text(item, "type"), text(item, "id")) {
            (Some("command_execution"), Some(id)) => {
                if self.started.insert(id.to_owned()) {
                    told.push(events::tool_use(id, text(item, "command").unwrap_or_default()));
                }
                if complete {
                    told.push(events::tool_result(id, item.get("aggregated_output").cloned().unwrap_or_else(|| "".into()), text(item, "status") == Some("failed")));
                }
            }
            (Some("agent_message"), _) if complete => told.push(events::said(text(item, "text").unwrap_or_default())),
            _ => {}
        }
        told
    }

    fn outcome(self, run: &Run, output: &Output, resume: Option<&str>) -> Turn {
        let of = |kind: &'static str| self.received.iter().filter(move |event| text(event, "type") == Some(kind));
        let answers = of("item.completed").filter_map(|event| event.get("item")).filter(|item| text(item, "type") == Some("agent_message"));
        let answer = answers.filter_map(|item| text(item, "text")).last();
        let failed = of("turn.failed").map(|event| event.get("error").and_then(|error| text(error, "message")).unwrap_or("Codex turn failed")).last();
        // Codex reports a lost connection it then recovers from the same way: an error counts only without an answer.
        let failure = failed.or_else(|| of("error").filter_map(|event| text(event, "message")).last().filter(|_| answer.is_none()));
        let stderr = String::from_utf8_lossy(&output.err);
        let said = failure.or(answer).unwrap_or(if stderr.is_empty() { "Codex returned no answer." } else { &stderr });
        let session = of("thread.started").find_map(|event| text(event, "thread_id")).or(resume);
        let result = object([
            ("is_error", (output.status != 0 || failure.is_some() || answer.is_none()).into()),
            ("result", said.into()),
            ("session_id", session.map_or(Json::Null, Json::from)),
            ("usage", usage(of("turn.completed").last().and_then(|event| event.get("usage")))),
        ]);
        let streams = run.task.streams;
        Turn { events: streams.then_some(self.emitted), streamed: streams, ..Turn::new(result, run.activity.clone()) }
    }
}

/// Codex counts the cached tokens among the input's, the shape told here beside them.
fn usage(reported: Option<&Json>) -> Json {
    let count = |key: &str| reported.and_then(|usage| usage.get(key)).and_then(Json::as_f64).unwrap_or_default() as i64;
    let cached = count("cached_input_tokens");
    object([("input_tokens", (count("input_tokens") - cached).max(0).into()), ("cache_read_input_tokens", cached.into()), ("output_tokens", count("output_tokens").into())])
}
