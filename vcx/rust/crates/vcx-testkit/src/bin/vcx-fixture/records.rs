//! The fixture agent as Codex keeps a saved conversation: `codex --history` behind UUID thread ids and a rollout file.
//!
//! The conversation archive takes only UUID threads whose history file exists, so each `fixture-thread-<12 hex>` goes
//! out as `00000000-0000-4000-8000-<12 hex>` and comes back translated, and a thread started or resumed gets
//! `$CODEX_HOME/sessions/rollout-<uuid>.jsonl` with Codex's `session_meta` header, its path in `thread.path`. The
//! history file and the Codex home sit in the test worker's own folder (the parent of `VCX_RUNTIME_HOME`), never his.

use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::{Arc, Mutex};

const OWN: &str = "fixture-thread-";
const SHOWN: &str = "00000000-0000-4000-8000-";

pub fn run(_: &[String]) -> ExitCode {
    let folder = Path::new(&std::env::var_os("VCX_RUNTIME_HOME").unwrap()).parent().unwrap().to_path_buf();
    let mut agent = Command::new(std::env::current_exe().unwrap())
        .args(["codex", "--history"]).arg(folder.join("history.json"))
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut requests = agent.stdin.take().unwrap();
    let answers = BufReader::new(agent.stdout.take().unwrap());
    let opening = Arc::new(Mutex::new(HashSet::new()));
    let (asked, shared) = (Arc::clone(&opening), folder);
    std::thread::spawn(move || {
        for line in answers.lines().map_while(Result::ok) {
            println!("{}", answer(&line.replace(OWN, SHOWN), &asked, &shared));
        }
        // The agent ended, by itself or on a crash: so does its stand-in, with the same status.
        std::process::exit(agent.wait().ok().and_then(|status| status.code()).unwrap_or(1));
    });
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let message: Value = serde_json::from_str(&line).unwrap();
        if matches!(message["method"].as_str(), Some("thread/start" | "thread/resume")) {
            opening.lock().unwrap().insert(message["id"].to_string());
        }
        if writeln!(requests, "{}", line.replace(SHOWN, OWN)).is_err() {
            break;
        }
    }
    drop(requests);
    // Left to the relay, which exits with the agent.
    loop {
        std::thread::park();
    }
}

fn answer(line: &str, opening: &Mutex<HashSet<String>>, folder: &Path) -> String {
    let mut message: Value = serde_json::from_str(line).unwrap();
    let thread = message["result"]["thread"]["id"].as_str().filter(|id| id.starts_with(SHOWN)).map(str::to_owned);
    let Some(thread) = thread.filter(|_| opening.lock().unwrap().remove(&message["id"].to_string())) else { return line.to_owned() };
    message["result"]["thread"]["path"] = json!(rollout(&thread, folder));
    message.to_string()
}

fn rollout(thread: &str, folder: &Path) -> PathBuf {
    let home = std::env::var_os("CODEX_HOME").filter(|home| !home.is_empty()).map_or_else(|| folder.join("home/.codex"), PathBuf::from);
    let sessions = home.join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    assert!(sessions.canonicalize().unwrap().starts_with(folder.canonicalize().unwrap()), "CODEX_HOME is outside the test folder");
    let path = sessions.join(format!("rollout-{thread}.jsonl"));
    if !path.exists() {
        fs::write(&path, format!("{}\n", json!({"type": "session_meta", "payload": {"id": thread}}))).unwrap();
    }
    path
}
