#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// Runs on the PC through `ssh <host> python3 -` and prints what it reads there as one JSON object.
const PROBE: &str = include_str!("../../Resources/probe.py");
/// This app's ssh connections share one master through this socket, and its name keeps them out of the Mac list.
const CONTROL_MARKER: &str = "pcmonitor";
const PROBE_TIMEOUT: Duration = Duration::from_secs(40);
const PC_SKILL_TIMEOUT: Duration = Duration::from_secs(20);
const PS_TIMEOUT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(50);

struct Output {
    status: Option<i32>,
    out: String,
    err: String,
}

/// Runs a program to its end, killed after `timeout`. Both pipes are drained while it runs: one that fills at 64 KB
/// would block the child.
fn run(path: &str, args: &[&str], input: Option<&str>, timeout: Duration) -> Output {
    let spawned = Command::new(path)
        .args(args)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => return Output { status: None, out: String::new(), err: format!("{path}: {e}") },
    };
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        let text = text.to_owned();
        thread::spawn(move || {
            let _ = stdin.write_all(text.as_bytes());
        });
    }
    let drain = |mut pipe: Box<dyn Read + Send>| {
        thread::spawn(move || {
            let mut s = String::new();
            let _ = pipe.read_to_string(&mut s);
            s
        })
    };
    let out = drain(Box::new(child.stdout.take().expect("stdout is piped")));
    let err = drain(Box::new(child.stderr.take().expect("stderr is piped")));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s.code(),
            Ok(None) if Instant::now() < deadline => thread::sleep(POLL),
            _ => {
                let _ = child.kill();
                break child.wait().ok().and_then(|s| s.code());
            }
        }
    };
    Output { status, out: out.join().unwrap_or_default(), err: err.join().unwrap_or_default() }
}

fn host() -> String {
    std::env::var("PC_MONITOR_HOST").unwrap_or_else(|_| "mr-pc".into())
}

/// One reading: the PC's JSON, or why ssh failed and the `pc` skill's layer-by-layer verdict; and this Mac's
/// processes, which the page sorts itself.
fn read() -> Value {
    let host = host();
    let control = format!("ControlPath=/tmp/{CONTROL_MARKER}-%C");
    let ssh = [
        "-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "-o", "ControlMaster=auto", "-o", &control,
        "-o", "ControlPersist=120", &host, "python3", "-",
    ];
    let r = run("/usr/bin/ssh", &ssh, Some(PROBE), PROBE_TIMEOUT);
    let ps = run("/bin/ps", &["-axo", "pid=,etime=,comm=,args="], None, PS_TIMEOUT).out;
    let pc: Option<Value> = if r.status == Some(0) { serde_json::from_str(&r.out).ok() } else { None };
    if let Some(pc) = pc {
        return json!({ "host": host, "pc": pc, "ps": ps, "marker": CONTROL_MARKER });
    }
    let why = r.err.trim();
    let reason = if why.is_empty() {
        format!("ssh {host} exited {}", r.status.map_or("on a signal".into(), |s| s.to_string()))
    } else {
        why.to_string()
    };
    let skill = PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".claude/skills/pc/pc.py");
    let verdict: Vec<String> = if skill.exists() {
        let p = run("/usr/bin/python3", &["-I", &skill.to_string_lossy()], None, PC_SKILL_TIMEOUT);
        p.out.lines().map(String::from).collect()
    } else {
        vec![]
    };
    json!({ "host": host, "pc": null, "unreachable": { "reason": reason, "pc": verdict }, "ps": ps, "marker": CONTROL_MARKER })
}

#[tauri::command]
async fn read_pc() -> Value {
    tauri::async_runtime::spawn_blocking(read)
        .await
        .unwrap_or_else(|e| json!({ "host": host(), "pc": null, "unreachable": { "reason": e.to_string(), "pc": [] }, "ps": "" }))
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![read_pc])
        .run(tauri::generate_context!())
        .expect("PC Monitor failed to start");
}
