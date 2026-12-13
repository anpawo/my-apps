//! A run as a process: what it streams as it goes, and how it ends when it is stopped.

use crate::scratch::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read};
use std::process::Child;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(10);
const CLOSED_OUTPUT: i32 = 120;

fn hanging(events: &[Value]) -> Value {
    let mut out = vec![json!({"type": "thread.started", "thread_id": "codex-thread"})];
    out.extend_from_slice(events);
    json!({"codex": [{"out": out, "hangs": true}], "claude": [claude("Done")]})
}

fn wait_for<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(found) = found() {
            return found;
        }
        assert!(Instant::now() < deadline, "never came: {what}");
        std::thread::sleep(POLL);
    }
}

fn signal(child: &Child, signal: i32) {
    // SAFETY: the child is not reaped yet, so its id is its own.
    unsafe { libc::kill(child.id().cast_signed(), signal) };
}

fn gone(process: i64) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc::kill(i32::try_from(process).unwrap(), 0) == -1 }
}

#[test]
fn a_stopped_run_stops_its_provider_and_that_ones_child_and_runs_no_other() {
    for (name, number) in [("sigterm", libc::SIGTERM), ("sigint", libc::SIGINT)] {
        let scratch = Scratch::new(name, hanging(&[]));
        let child = scratch.command(&["-p", "--provider", "codex", "--output-format", "stream-json", "Task"]).spawn().unwrap();
        let hanging = scratch.home.join("hanging");
        let processes = wait_for("the provider", || hanging.exists().then(|| read(&hanging)));

        signal(&child, number);
        let output = child.wait_with_output().unwrap();

        assert_eq!(output.status.code(), Some(128 + number), "{}", text(&output.stderr));
        assert_eq!(scratch.called(), ["codex"]);
        for process in processes.as_array().unwrap() {
            wait_for("the end of a process", || gone(process.as_i64().unwrap()).then_some(()));
        }
    }
}

#[test]
fn a_tool_is_streamed_as_it_runs_and_a_run_stopped_after_it_is_still_saved() {
    let scratch = Scratch::new("stream", hanging(&codex_tool()));
    let mut child = scratch.command(&["-p", "--provider", "codex", "--output-format", "stream-json", "Task"]).spawn().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let events: Vec<Value> = (0..2).map(|_| {
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }).collect();
    let hanging = scratch.home.join("hanging");
    wait_for("the provider to wait", || hanging.exists().then_some(()));

    signal(&child, libc::SIGTERM);
    let mut rest = String::new();
    output.read_to_string(&mut rest).unwrap();
    let status = child.wait().unwrap();

    let told: Value = serde_json::from_str(rest.lines().last().unwrap()).unwrap();
    let record = scratch.record(session(&told));
    assert_eq!((events[0]["message"]["content"][0]["type"].as_str(), events[1]["message"]["content"][0]["content"].as_str()), (Some("tool_use"), Some("SENT_ONCE")));
    assert_eq!((status.code(), &told["is_error"]), (Some(128 + libc::SIGTERM), &json!(true)));
    assert_eq!(record["threadId"], "codex-thread");
    assert!(record.to_string().contains("SENT_ONCE"));
}

#[test]
fn a_stream_tells_the_tools_then_the_answer_then_the_result() {
    let scratch = Scratch::new("order-of-events", json!({"codex": [codex_after(&codex_tool(), "Answer")]}));

    let output = scratch.run(&["-p", "--provider", "codex", "--output-format", "stream-json", "Task"]);

    let kinds: Vec<Value> = text(&output.stdout).lines().map(|line| serde_json::from_str::<Value>(line).unwrap()["type"].clone()).collect();
    assert_eq!(kinds, ["assistant", "user", "assistant", "result"]);
}

#[test]
fn a_reader_that_left_gives_a_status_of_its_own_once_the_run_is_saved() {
    let scratch = Scratch::new("closed", json!({"claude": [claude("Done")]}));
    let mut child = scratch.command(&["-p", "Task"]).spawn().unwrap();

    drop(child.stdout.take());

    assert_eq!(child.wait().unwrap().code(), Some(CLOSED_OUTPUT));
    assert_eq!(scratch.snapshots().len(), 1);
}
