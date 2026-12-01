#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde_json::{json, Value};
use std::{
    borrow::Cow,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// Runs on the PC through `ssh <host> python3 -` and prints what it reads there as one JSON object.
const PROBE: &str = include_str!("../../Resources/probe.py");
/// This app's ssh connections share one master through this socket.
const CONTROL_MARKER: &str = "pcmonitor";
const PROBE_TIMEOUT: Duration = Duration::from_secs(40);
const PC_SKILL_TIMEOUT: Duration = Duration::from_secs(20);
const REORDER_TIMEOUT: Duration = Duration::from_secs(20);
/// Where probe.py keeps each finished run's details on the PC (its HISTORY_DIR), one `<id>.txt` each.
const HISTORY_DETAILS: &str = "/mnt/d/pc-history/details";
/// The queue's waiting jobs (~/self/ai-research/pc-big-models/queue) and the idle tasks to run next (idle/bin).
const QUEUE_REORDER: &str = "/srv/queue/reorder";
const PASSIVE_REORDER: &str = "/srv/idle/bin/next-order";
/// Moves a row between the two queues, or takes it out (queue/move).
const QUEUE_MOVE: &str = "/srv/queue/move";
/// Sets how long a row runs: an idle task's minutes or a queue job's limit (queue/set-minutes).
const SET_MINUTES: &str = "/srv/queue/set-minutes";
const POLL: Duration = Duration::from_millis(50);
/// The front is served from this folder while it exists, so an edit shows without restarting the app.
const UI_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../ui");
const UI_WATCH: Duration = Duration::from_millis(700);
/// Ideas to try on the PC later, one per line; read on the Mac, `PC_MONITOR_IDEAS` names another file.
const IDEAS_FILE: &str = "self/ai-research/pc-big-models/ideas.md";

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

/// One reading: the PC's JSON, or why ssh failed and the `pc` skill's layer-by-layer verdict.
fn read() -> Value {
    let host = host();
    let control = format!("ControlPath=/tmp/{CONTROL_MARKER}-%C");
    let ssh = [
        "-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "-o", "ControlMaster=auto", "-o", &control,
        "-o", "ControlPersist=120", &host, "python3", "-",
    ];
    let r = run("/usr/bin/ssh", &ssh, Some(PROBE), PROBE_TIMEOUT);
    let pc: Option<Value> = if r.status == Some(0) { serde_json::from_str(&r.out).ok() } else { None };
    if let Some(pc) = pc {
        return json!({ "host": host, "pc": pc, "ideas": ideas() });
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
    json!({ "host": host, "pc": null, "unreachable": { "reason": reason, "pc": verdict }, "ideas": ideas() })
}

fn ideas() -> Option<String> {
    let path = std::env::var_os("PC_MONITOR_IDEAS")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(IDEAS_FILE)))?;
    std::fs::read_to_string(path).ok()
}

#[tauri::command]
async fn read_pc() -> Value {
    tauri::async_runtime::spawn_blocking(read)
        .await
        .unwrap_or_else(|e| json!({ "host": host(), "pc": null, "unreachable": { "reason": e.to_string(), "pc": [] } }))
}

/// Runs `command` on the PC with these names (a new order after a drag) and returns the lines it prints. The names go
/// through the remote shell, so only systemd's unit characters pass.
fn reorder(command: &str, units: &[String]) -> Value {
    let valid = |u: &String| !u.is_empty() && u.chars().all(|c| c.is_ascii_alphanumeric() || "@._:-".contains(c));
    if units.is_empty() || !units.iter().all(valid) {
        return json!({ "ok": false, "error": "bad unit names" });
    }
    let host = host();
    let control = format!("ControlPath=/tmp/{CONTROL_MARKER}-%C");
    let mut args: Vec<&str> = vec![
        "-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "-o", "ControlMaster=auto", "-o", &control,
        "-o", "ControlPersist=120", &host, command,
    ];
    args.extend(units.iter().map(String::as_str));
    let r = run("/usr/bin/ssh", &args, None, REORDER_TIMEOUT);
    if r.status == Some(0) {
        json!({ "ok": true, "order": r.out.lines().collect::<Vec<_>>() })
    } else {
        json!({ "ok": false, "error": r.err.trim() })
    }
}

async fn reorder_on_pc(command: &'static str, names: Vec<String>) -> Value {
    tauri::async_runtime::spawn_blocking(move || reorder(command, &names))
        .await
        .unwrap_or_else(|e| json!({ "ok": false, "error": e.to_string() }))
}

#[tauri::command]
async fn reorder_queue(names: Vec<String>) -> Value {
    reorder_on_pc(QUEUE_REORDER, names).await
}

#[tauri::command]
async fn reorder_passive(names: Vec<String>) -> Value {
    reorder_on_pc(PASSIVE_REORDER, names).await
}

#[tauri::command]
async fn move_to_priority(name: String, names: Vec<String>) -> Value {
    reorder_on_pc(QUEUE_MOVE, [vec!["priority".into(), name], names].concat()).await
}

#[tauri::command]
async fn move_to_passive(unit: String, names: Vec<String>) -> Value {
    reorder_on_pc(QUEUE_MOVE, [vec!["passive".into(), unit], names].concat()).await
}

#[tauri::command]
async fn remove_row(name: String) -> Value {
    reorder_on_pc(QUEUE_MOVE, vec!["remove".into(), name]).await
}

#[tauri::command]
async fn set_minutes(kind: String, name: String, minutes: u32) -> Value {
    if kind != "task" && kind != "job" {
        return json!({ "ok": false, "error": "bad kind" });
    }
    reorder_on_pc(SET_MINUTES, vec![kind, name, minutes.to_string()]).await
}

/// A history row's details, read from the PC when it is clicked.
#[tauri::command]
async fn history_detail(id: String) -> Value {
    tauri::async_runtime::spawn_blocking(move || {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || "@._-".contains(c)) {
            return json!({ "ok": false, "error": "bad id" });
        }
        let (host, path) = (host(), format!("{HISTORY_DETAILS}/{id}.txt"));
        let control = format!("ControlPath=/tmp/{CONTROL_MARKER}-%C");
        let args = [
            "-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "-o", "ControlMaster=auto", "-o", &control,
            "-o", "ControlPersist=120", &host, "cat", &path,
        ];
        let r = run("/usr/bin/ssh", &args, None, REORDER_TIMEOUT);
        if r.status == Some(0) {
            json!({ "ok": true, "text": r.out })
        } else {
            json!({ "ok": false, "error": r.err.trim() })
        }
    })
    .await
    .unwrap_or_else(|e| json!({ "ok": false, "error": e.to_string() }))
}

/// The files of `ui/` on disk, the copy built into the app for any it lacks.
struct LiveUi {
    dir: PathBuf,
    built: Box<dyn tauri::Assets<tauri::Wry>>,
}

impl tauri::Assets<tauri::Wry> for LiveUi {
    fn get(&self, key: &tauri::utils::assets::AssetKey) -> Option<Cow<'_, [u8]>> {
        let rel = Path::new(key.as_ref().trim_start_matches('/'));
        let inside = rel.components().all(|c| matches!(c, Component::Normal(_)));
        match inside.then(|| std::fs::read(self.dir.join(rel))) {
            Some(Ok(bytes)) => Some(Cow::Owned(bytes)),
            _ => self.built.get(key),
        }
    }
    fn iter(&self) -> Box<tauri::utils::assets::AssetsIter<'_>> {
        self.built.iter()
    }
    fn csp_hashes(&self, path: &tauri::utils::assets::AssetKey) -> Box<dyn Iterator<Item = tauri::utils::assets::CspHash<'_>> + '_> {
        self.built.csp_hashes(path)
    }
}

/// Holds the context's place for the moment the built copy moves into `LiveUi`.
struct NoAssets;

impl tauri::Assets<tauri::Wry> for NoAssets {
    fn get(&self, _: &tauri::utils::assets::AssetKey) -> Option<Cow<'_, [u8]>> {
        None
    }
    fn iter(&self) -> Box<tauri::utils::assets::AssetsIter<'_>> {
        Box::new(std::iter::empty())
    }
    fn csp_hashes(&self, _: &tauri::utils::assets::AssetKey) -> Box<dyn Iterator<Item = tauri::utils::assets::CspHash<'_>> + '_> {
        Box::new(std::iter::empty())
    }
}

/// The newest change time among the front's files.
fn ui_stamp(dir: &Path) -> Option<std::time::SystemTime> {
    std::fs::read_dir(dir).ok()?.flatten().filter_map(|e| e.metadata().ok()?.modified().ok()).max()
}

fn ui_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("PC_MONITOR_UI").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(UI_DIR));
    dir.join("index.html").is_file().then_some(dir)
}

fn main() {
    let mut context = tauri::generate_context!();
    let live = ui_dir();
    if let Some(dir) = &live {
        let built = context.set_assets(Box::new(NoAssets));
        context.set_assets(Box::new(LiveUi { dir: dir.clone(), built }));
    }
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![read_pc, reorder_queue, reorder_passive, move_to_priority, move_to_passive, remove_row, set_minutes, history_detail])
        .setup(move |app| {
            if let Some(dir) = live {
                let handle = app.handle().clone();
                thread::spawn(move || {
                    let mut seen = ui_stamp(&dir);
                    loop {
                        thread::sleep(UI_WATCH);
                        let now = ui_stamp(&dir);
                        if now != seen {
                            seen = now;
                            if let Some(w) = tauri::Manager::get_webview_window(&handle, "main") {
                                let _ = w.eval("location.reload()");
                            }
                        }
                    }
                });
            }
            Ok(())
        })
        .run(context)
        .expect("PC Monitor failed to start");
}
