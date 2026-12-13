//! A home of its own for each test, with a made-up `claude` and `codex` as his own commands and a Qwen server.

use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};

pub const PRIVATE_FOLDER: u32 = 0o700;
const PROGRAM: u32 = 0o755;
const CONFIG: &str = "Library/Application Support/VCX";
const STATE: &str = ".local/state/vcx-rust/worker";
pub const THREAD: &str = "019a3c1e-7f2b-7c40-9d1e-5b2a8c4f6e10";
/// A reset no limit of these tests outlives.
pub const FAR: i64 = 4_102_444_800;

pub struct Scratch {
    pub home: PathBuf,
}

impl Scratch {
    pub fn new(name: &str, plan: Value) -> Self {
        let home = std::env::temp_dir().join(format!("vcx-headless-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        for folder in ["work", ".local/bin", CONFIG, STATE] {
            fs::create_dir_all(home.join(folder)).unwrap();
            fs::set_permissions(home.join(folder), fs::Permissions::from_mode(PRIVATE_FOLDER)).unwrap();
        }
        let scratch = Self { home: home.canonicalize().unwrap() };
        for provider in ["claude", "codex"] {
            scratch.install(provider);
        }
        scratch.plan(plan);
        scratch
    }

    fn install(&self, provider: &str) {
        let program = self.home.join(".local/bin").join(provider);
        fs::write(&program, format!("#!/bin/sh\nexec '{}' planned {provider} \"$@\"\n", vcx_testkit::fixture().display())).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(PROGRAM)).unwrap();
    }

    pub fn uninstall(&self, provider: &str) {
        fs::remove_file(self.home.join(".local/bin").join(provider)).unwrap();
    }

    pub fn plan(&self, plan: Value) {
        self.write("plan.json", &plan.to_string());
    }

    pub fn write(&self, path: &str, text: &str) -> PathBuf {
        let path = self.home.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    pub fn settings(&self, settings: Value) {
        self.write(&format!("{CONFIG}/settings.json"), &settings.to_string());
    }

    pub fn limits(&self) -> Value {
        let settings = fs::read_to_string(self.home.join(CONFIG).join("settings.json")).unwrap_or_else(|_| "{}".into());
        serde_json::from_str::<Value>(&settings).unwrap()["limits"].take()
    }

    pub fn usage(&self, usage: Value) {
        self.write(&format!("{STATE}/usage.json"), &usage.to_string());
    }

    /// The command line under test, in the home's `work` folder and in no environment of the test's own.
    pub fn command(&self, words: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_vcx-rust"));
        command.args(words).current_dir(self.home.join("work")).env_clear().env("HOME", &self.home).env("PATH", "/usr/bin:/bin").env("LANG", "en_US.UTF-8");
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        command
    }

    pub fn run(&self, words: &[&str]) -> Output {
        self.command(words).output().unwrap()
    }

    pub fn run_with(&self, words: &[&str], input: &str) -> Output {
        let mut child = self.command(words).stdin(Stdio::piped()).spawn().unwrap();
        // A run that refuses its options leaves before it reads.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        child.wait_with_output().unwrap()
    }

    /// `-p --output-format json` with these words and the prompt `Task`: its exit status and what it told.
    pub fn told(&self, words: &[&str]) -> (i32, Value) {
        let words: Vec<&str> = ["-p", "--output-format", "json"].iter().chain(words).chain(&["Task"]).copied().collect();
        result(&self.run(&words))
    }

    /// Every call the made-up commands had.
    pub fn calls(&self) -> Vec<Value> {
        let calls = fs::read_to_string(self.home.join("calls.jsonl")).unwrap_or_default();
        calls.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    pub fn called(&self) -> Vec<String> {
        self.calls().iter().map(|call| call["name"].as_str().unwrap().to_owned()).collect()
    }

    /// The arguments of the last call.
    pub fn arguments(&self) -> Vec<String> {
        self.calls().last().unwrap()["arguments"].as_array().unwrap().iter().map(|word| word.as_str().unwrap().to_owned()).collect()
    }

    pub fn lock(&self, session: &str) -> PathBuf {
        self.home.join(STATE).join("locks").join(format!("{}.lock", session.trim_start_matches("native:")))
    }

    /// The saved conversations, whatever folder they were had in.
    pub fn snapshots(&self) -> Vec<PathBuf> {
        let folders = fs::read_dir(self.home.join(STATE).join("native")).into_iter().flatten().flatten();
        folders.flat_map(|folder| fs::read_dir(folder.path()).unwrap()).map(|entry| entry.unwrap().path()).collect()
    }

    pub fn snapshot(&self, session: &str) -> PathBuf {
        let name = format!("{}.json", session.trim_start_matches("native:"));
        self.snapshots().into_iter().find(|path| path.ends_with(&name)).unwrap_or_else(|| panic!("no snapshot {name}"))
    }

    pub fn record(&self, session: &str) -> Value {
        read(&self.snapshot(session))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.home);
    }
}

pub fn read(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// The exit status of a run and the JSON of its last line.
pub fn result(output: &Output) -> (i32, Value) {
    let told = text(&output.stdout);
    let last = told.lines().last().unwrap_or_else(|| panic!("nothing told: {}", text(&output.stderr)));
    (output.status.code().unwrap(), serde_json::from_str(last).unwrap_or_else(|_| panic!("{told}")))
}

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

pub fn session(told: &Value) -> &str {
    told["session_id"].as_str().unwrap()
}

/// The word after `flag`.
pub fn after<'a>(arguments: &'a [String], flag: &str) -> Option<&'a str> {
    Some(arguments.get(arguments.iter().position(|word| word == flag)? + 1)?.as_str())
}

pub fn holds(arguments: &[String], word: &str) -> bool {
    arguments.iter().any(|argument| argument == word)
}

/// What Claude tells of one answer.
pub fn claude(said: &str) -> Value {
    json!({"out": [{"type": "result", "result": said, "session_id": "claude-thread", "is_error": false}]})
}

pub fn claude_failed(said: &str) -> Value {
    json!({"out": [{"type": "result", "result": said, "session_id": "claude-thread", "is_error": true}], "exit": 1})
}

/// What Codex tells of one answer.
pub fn codex(said: &str) -> Value {
    codex_after(&[], said)
}

pub fn codex_after(events: &[Value], said: &str) -> Value {
    let mut out = vec![json!({"type": "thread.started", "thread_id": "codex-thread"})];
    out.extend_from_slice(events);
    out.push(json!({"type": "item.completed", "item": {"id": "answer", "type": "agent_message", "text": said}}));
    json!({"out": out})
}

pub fn codex_failed(events: &[Value], said: &str) -> Value {
    let mut out = vec![json!({"type": "thread.started", "thread_id": "codex-thread"})];
    out.extend_from_slice(events);
    out.push(json!({"type": "turn.failed", "error": {"message": said}}));
    json!({"out": out, "exit": 1})
}

/// A command Claude ran, then one Codex ran.
pub fn claude_tool() -> [Value; 2] {
    [
        json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "once", "name": "Bash", "input": {"command": "send_once"}}]}}),
        json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "once", "content": "SENT_ONCE"}]}}),
    ]
}

pub fn codex_tool() -> [Value; 2] {
    [
        json!({"type": "item.started", "item": {"id": "once", "type": "command_execution", "command": "send_once"}}),
        json!({"type": "item.completed", "item": {"id": "once", "type": "command_execution", "command": "send_once", "status": "completed", "aggregated_output": "SENT_ONCE"}}),
    ]
}

/// A Qwen server on this Mac: its health, then an answer per request, the last one given again.
pub struct Server {
    port: u16,
    asked: Arc<Mutex<Vec<Value>>>,
}

impl Server {
    pub fn start(answers: Vec<(u16, String)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let (port, asked) = (listener.local_addr().unwrap().port(), Arc::new(Mutex::new(Vec::new())));
        let kept = Arc::clone(&asked);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let _ = serve(stream.unwrap(), &answers, &kept);
            }
        });
        Self { port, asked }
    }

    /// The settings that send Qwen here, to one of its two APIs.
    pub fn settings(&self, route: &str) -> Value {
        json!({"qwenURL": format!("http://127.0.0.1:{}{route}", self.port), "qwenProxy": ""})
    }

    pub fn asked(&self) -> Vec<Value> {
        self.asked.lock().unwrap().clone()
    }
}

fn serve(mut stream: TcpStream, answers: &[(u16, String)], asked: &Mutex<Vec<Value>>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let (mut first, mut length) = (String::new(), 0);
    reader.read_line(&mut first)?;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header)?;
        if header.trim().is_empty() {
            break;
        }
        if let Some(value) = header.to_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let (status, answer) = if first.starts_with("GET") {
        (200, "{}".to_owned())
    } else {
        let mut asked = asked.lock().unwrap();
        asked.push(serde_json::from_slice(&body)?);
        answers.get(asked.len() - 1).or(answers.last()).cloned().unwrap()
    };
    write!(stream, "HTTP/1.1 {status} -\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len())
}
