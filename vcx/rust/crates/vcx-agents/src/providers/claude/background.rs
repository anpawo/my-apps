//! `vcx -p` on Claude: one `claude -p` per turn, its events told as they come.

use super::subscription;
use crate::background::command::{Call, Output};
use crate::background::{Background, Environment, Failure, Run, Task, Turn, bypass, events, object, read_json, text, truthy};
use std::time::Duration;
use vcx_config::homes::home_directory;
use vcx_config::{Json, Provider};

/// The weekly limit his Claude status line wrote before VCX kept usage itself.
const LEGACY_USAGE: &str = ".local/state/claude-usage.json";
const ARCHIVE: &str = "self/my-setup/macos/dream/chats.py";
const RESTORE_LIMIT: Duration = Duration::from_secs(60);

pub(super) const BACKGROUND: Background = Background {
    shortcut: None,
    replacement_servers: None,
    restricted_tools: true,
    web_tools: true,
    kept_until_limit: true,
    environment_prefix: Some("CLAUDE"),
    settings: &[],
    signed_in: Some(signed_in),
    limited_elsewhere: Some(limited_elsewhere),
    ready: None,
    run,
};

fn signed_in(environment: &Environment) -> Result<bool, Failure> {
    let command = subscription::STATUS.map(str::to_owned);
    let output = Call { environment: Some(environment), limit: Some(subscription::LIMIT), ..Call::new(&command) }.run()?;
    Ok(output.status == 0 && subscription::holds(&Json::loads_bytes(&output.out)?.to_value()))
}

fn limited_elsewhere(account: &str, windows: &Json, now: f64) -> bool {
    if account != format!("{}-default", Provider::Claude) || windows.get("secondary").is_some() {
        return false;
    }
    let legacy = read_json(&home_directory().join(LEGACY_USAGE));
    truthy(legacy.get("weeklyLimitReached")) && legacy.get("weeklyLimitResetAt").and_then(Json::as_f64).is_some_and(|reset| reset > now)
}

fn run(run: &mut Run, content: &[Json], resume: Option<&str>) -> Result<Turn, Failure> {
    if let Some(session) = resume.filter(|_| !truthy(run.account.get("home"))) {
        restore(session)?;
    }
    let message = object([("role", "user".into()), ("content", Json::Array(content.to_vec()))]);
    let input = object([("type", "user".into()), ("message", message)]).dumps() + "\n";
    let (command, environment) = (arguments(run, resume), run.environment.clone());
    let mut told = Vec::new();
    let output = Call { input: Some(input.as_bytes()), environment: Some(&environment), ..Call::new(&command) }.read(&mut |line| receive(run, &mut told, line))?;
    Ok(outcome(run, &output, told))
}

/// A closed session's transcript is deleted once his chats archive holds it exact: written back before the resume.
fn restore(session: &str) -> Result<(), Failure> {
    let archive = home_directory().join(ARCHIVE).to_string_lossy().into_owned();
    let command = ["/usr/bin/python3", "-I", &archive, "restore", session].map(str::to_owned);
    Call { limit: Some(RESTORE_LIMIT), ..Call::new(&command) }.run().map(drop)
}

fn arguments(run: &Run, resume: Option<&str>) -> Vec<String> {
    let task = run.task;
    let mut command: Vec<String> = ["claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose"].map(str::to_owned).to_vec();
    let given = Task::given;
    // An empty list of tools or setting sources means none, where the other options are then left out.
    let values = [
        ("--model", given(&task.model)), ("--system-prompt", Some(task.system_prompt.as_str()).filter(|text| !text.is_empty())),
        ("--append-system-prompt", Some(task.append_system_prompt.as_str()).filter(|text| !text.is_empty())), ("--json-schema", given(&task.json_schema)),
        ("--tools", task.tools.as_deref()), ("--allowedTools", given(&task.allowed_tools)), ("--disallowedTools", given(&task.disallowed_tools)),
        ("--setting-sources", task.setting_sources.as_deref()), ("--settings", given(&task.settings)), ("--permission-mode", given(&task.permission_mode)),
        ("--effort", given(&task.effort)), ("--session-id", given(&task.session_id)),
    ];
    for (flag, value) in values {
        command.extend(value.into_iter().flat_map(|value| [flag.to_owned(), value.to_owned()]));
    }
    let switches = [
        ("--strict-mcp-config", task.strict_mcp_config), ("--disable-slash-commands", task.disable_slash_commands), ("--no-session-persistence", task.no_session_persistence),
        ("--dangerously-skip-permissions", task.dangerously_skip_permissions), ("--restricted", task.restricted), ("--fork-session", task.fork_session),
    ];
    command.extend(switches.into_iter().filter(|(_, on)| *on).map(|(flag, _)| flag.to_owned()));
    let mut add = |flag: &str, value: &str| command.extend([flag.to_owned(), value.to_owned()]);
    // Uncapped unless asked, as claude -p: a 30-turn default cut the watch audit and checker follow-ups.
    if let Some(turns) = task.max_turns {
        add("--max-turns", &turns.to_string());
    }
    if Task::given(&task.permission_mode).is_none() && !task.dangerously_skip_permissions {
        // Claude Code 2.1.318 refuses bypassPermissions under --restricted; default denies WebFetch in -p, auto allows it.
        let freest = if task.restricted { "auto" } else { "bypassPermissions" };
        add("--permission-mode", if bypass(run.settings) { freest } else { "default" });
    }
    task.add_dir.iter().for_each(|folder| add("--add-dir", folder));
    task.mcp_config.iter().for_each(|config| add("--mcp-config", config));
    if let Some(session) = resume {
        add("--resume", session);
    }
    command
}

fn receive(run: &mut Run, told: &mut Vec<Json>, line: &[u8]) -> Result<(), Failure> {
    let Some(event) = events::parse(line)? else { return Ok(()) };
    if let Some(session) = text(&event, "session_id").filter(|session| !session.is_empty()) {
        run.session = Some(session.to_owned());
    }
    told.push(event);
    let event = &told[told.len() - 1];
    let uses = |piece: &Json| matches!(text(piece, "type"), Some("tool_use" | "tool_result"));
    if events::block(event).is_some_and(uses) || events::content(event).iter().any(uses) {
        run.activity = events::activity(told);
    }
    if text(event, "type") == Some("result") { Ok(()) } else { run.stream(event) }
}

fn outcome(run: &Run, output: &Output, told: Vec<Json>) -> Turn {
    let last = told.iter().rev().find(|event| text(event, "type") == Some("result")).cloned();
    let refused = |event: &&Json| text(event, "type") == Some("rate_limit_event") && event.get("rate_limit_info").is_some_and(|info| text(info, "status") == Some("rejected"));
    let limit = told.iter().rev().find(refused).and_then(|event| event.get("rate_limit_info")).cloned();
    let mut result = last.unwrap_or_else(|| {
        let said = String::from_utf8_lossy(&output.err).into_owned();
        let said = if said.is_empty() { format!("Claude exited without a result ({}).", output.status) } else { said };
        object([("is_error", true.into()), ("result", said.into())])
    });
    if output.status != 0 || result.get("is_error").is_none() {
        result.set("is_error", (output.status != 0).into());
    }
    let limit = limit.filter(|_| truthy(result.get("is_error")));
    Turn { rows: events::activity(&told), result, events: Some(told), streamed: run.task.streams, limit }
}

