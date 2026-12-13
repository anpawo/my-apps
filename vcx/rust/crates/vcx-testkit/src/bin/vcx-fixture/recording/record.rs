//! `vcx-fixture record codex|claude <project folder> <raw output.jsonl>`: one real turn, as VCX's adapters speak to the
//! agent. It spends the account's quota, and the raw file holds account names, ids and paths: it stays outside the repo.
//! Each line is `{"t": milliseconds since the start, "dir": "send"|"recv"|"stderr", "message": …}`.

use super::{Recorded, recorded};
use serde_json::{Value, json};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, ExitCode, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const PROMPT: &str = "Run the shell command `echo vcx` once, then reply with the single word: done.";
pub const TURN_TIMEOUT: Duration = Duration::from_secs(300);
/// How long an agent whose input closed has to leave, before it is ended.
const LEAVE_TIMEOUT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(50);

pub fn run(arguments: &[String]) -> ExitCode {
    let [name, project, output] = arguments else { return usage() };
    let Some(provider) = recorded(name) else { return usage() };
    let words = (provider.command)();
    let mut command = Command::new(&words[0]);
    command.args(&words[1..]).current_dir(project).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().unwrap_or_else(|error| panic!("{}: {error}", words[0]));
    let agent = Agent::new(child.stdin.take().unwrap(), File::create(output).unwrap());
    let readers = [agent.read(child.stdout.take().unwrap(), provider), agent.read_errors(child.stderr.take().unwrap())];

    (provider.converse)(&agent, project);

    *agent.input.lock().unwrap() = None;
    leave(&mut child);
    readers.into_iter().for_each(|reader| reader.join().unwrap());
    ExitCode::SUCCESS
}

fn usage() -> ExitCode {
    eprintln!("usage: vcx-fixture record codex|claude <project folder> <raw output.jsonl>");
    ExitCode::FAILURE
}

fn leave(child: &mut Child) {
    let deadline = Instant::now() + LEAVE_TIMEOUT;
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            child.kill().unwrap();
        }
        std::thread::sleep(POLL);
    }
}

/// The agent being recorded, shared by the conversation and the thread that reads what it says.
#[derive(Clone)]
pub struct Agent {
    input: Arc<Mutex<Option<ChildStdin>>>,
    tape: Arc<(Mutex<Tape>, Condvar)>,
}

struct Tape {
    start: Instant,
    output: File,
    received: Vec<Value>,
}

impl Tape {
    fn log(&mut self, direction: &str, message: &Value) {
        writeln!(self.output, "{}", json!({"t": self.start.elapsed().as_millis() as u64, "dir": direction, "message": message})).unwrap();
    }
}

impl Agent {
    fn new(input: ChildStdin, output: File) -> Self {
        let tape = Tape { start: Instant::now(), output, received: Vec::new() };
        Agent { input: Arc::new(Mutex::new(Some(input))), tape: Arc::new((Mutex::new(tape), Condvar::new())) }
    }

    pub fn send(&self, message: &Value) {
        let mut input = self.input.lock().unwrap();
        self.tape.0.lock().unwrap().log("send", message);
        writeln!(input.as_mut().unwrap(), "{message}").unwrap();
    }

    /// The first message received, now or earlier, that `wanted` takes.
    pub fn wait(&self, timeout: Duration, wanted: impl Fn(&Value) -> bool) -> Value {
        let (tape, arrived) = &*self.tape;
        let found = |tape: &Tape| tape.received.iter().find(|message| wanted(message)).cloned();
        let (tape, _) = arrived.wait_timeout_while(tape.lock().unwrap(), timeout, |tape| found(tape).is_none()).unwrap();
        found(&tape).expect("the agent answers in time")
    }

    fn read(&self, output: impl std::io::Read + Send + 'static, provider: &'static Recorded) -> std::thread::JoinHandle<()> {
        let agent = self.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok).filter(|line| !line.trim().is_empty()) {
                let message = serde_json::from_str(&line).unwrap_or_else(|_| json!({"unparsed": line}));
                let mut tape = agent.tape.0.lock().unwrap();
                tape.log("recv", &message);
                tape.received.push(message.clone());
                drop(tape);
                agent.tape.1.notify_all();
                if let Some(answer) = (provider.answer)(&message) {
                    agent.send(&answer);
                }
            }
        })
    }

    fn read_errors(&self, errors: impl std::io::Read + Send + 'static) -> std::thread::JoinHandle<()> {
        let agent = self.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(errors).lines().map_while(Result::ok) {
                agent.tape.0.lock().unwrap().log("stderr", &json!(line));
            }
        })
    }
}
