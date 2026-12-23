//! The shell run with `--check`: its window is never shown, and what the page drew is read from the report it writes.

use serde_json::{Value, json};
use std::fs;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use vcx_testkit::{RustWorker, app_slot, built_worker};

const CHECK_TIMEOUT_SECONDS: &str = "40";
const REPORT_WAIT: Duration = Duration::from_secs(30);
const REPORT_POLL: Duration = Duration::from_millis(50);
/// The rows the demo session draws: its tool activity is a shut block, whose actions are not rows until it opens.
const DEMO_ROWS: usize = 4;

/// A test's folder, and its place among the apps running at once: each test here runs one shell at a time.
struct Scratch(PathBuf, #[allow(dead_code)] fs::File);

impl Scratch {
    fn new(name: &str) -> Self {
        let slot = app_slot();
        let path = std::env::temp_dir().join(format!("vcx-shell-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path, slot)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn source(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(relative)
}

/// The whole built-in template, every file its page loads, into `folder`.
fn copy_template(folder: &Path) {
    let status = Command::new("/bin/cp").arg("-R").arg(source("template")).arg(folder).status().unwrap();
    assert!(status.success(), "cannot copy the template");
}

/// A worker, and a client it keeps while connected: alone for 5 s it exits, and a shell can take longer to start.
fn kept_worker(name: &str) -> (RustWorker, UnixStream) {
    let worker = RustWorker::start(&built_worker(), name);
    let client = UnixStream::connect(&worker.socket).unwrap();
    (worker, client)
}

/// Runs the shell windowless and gives back the report of what its page drew.
fn check(scratch: &Path, arguments: &[&str]) -> Value {
    let report = scratch.join("report.json");
    let output = Command::new(env!("CARGO_BIN_EXE_vcx-shell")).args(arguments).arg("--check").arg(&report).args(["--check-timeout", CHECK_TIMEOUT_SECONDS]).stdin(Stdio::null()).output().unwrap();
    assert!(output.status.success(), "the shell ended with {}: {}", output.status, String::from_utf8_lossy(&output.stderr));
    serde_json::from_str(&fs::read_to_string(report).unwrap()).unwrap()
}

/// A shell left running by a failed test is stopped with it.
struct Shell(Child);

impl Drop for Shell {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Waits for the report the shell writes once its page took `edits` template edits.
fn report_after(report: &Path, edits: u64) -> Value {
    let deadline = Instant::now() + REPORT_WAIT;
    loop {
        let read: Option<Value> = fs::read_to_string(report).ok().and_then(|text| serde_json::from_str(&text).ok());
        match read {
            Some(read) if read["edits"] == edits => return read,
            _ if Instant::now() > deadline => panic!("no report after {edits} template edits"),
            _ => thread::sleep(REPORT_POLL),
        }
    }
}

fn append(file: &Path, text: &str) {
    fs::write(file, fs::read_to_string(file).unwrap() + text).unwrap();
}

fn kinds(report: &Value) -> Vec<&str> {
    report["rows"].as_array().unwrap().iter().map(|row| row["kind"].as_str().unwrap()).collect()
}

#[test]
fn draws_a_saved_session_in_a_window_that_is_never_shown() {
    let scratch = Scratch::new("saved");
    let picture = scratch.0.join("page.png");

    let report = check(&scratch.0, &["--demo", source("fixtures/demo_state.json").to_str().unwrap(), "--picture", picture.to_str().unwrap()]);

    assert_eq!(report["visibility"], "hidden");
    // Tool activity shows as its count on the turn's line; its actions are drawn only in the popup it opens.
    assert_eq!(kinds(&report), ["user", "assistant", "notice", "user"]);
    assert!(report["html"].as_str().unwrap().contains(r#">3 actions</button>"#));
    assert_eq!(report["status"], "Ready");
    assert_eq!(report["chrome"]["chips"][0]["kind"], "settings");
    assert_eq!(report["chips"][1], "~/projects/vcx", "the folder chip comes first after the settings icon");
    let html = report["html"].as_str().unwrap();
    assert!(html.contains("<table") && !html.contains("<script>alert"), "the answer's Markdown is drawn and its raw HTML is not");
    let widest = report["viewport"][0].as_i64().unwrap();
    for row in report["rows"].as_array().unwrap() {
        let (left, width, height) = (row["box"][0].as_i64().unwrap(), row["box"][2].as_i64().unwrap(), row["box"][3].as_i64().unwrap());
        assert!(height > 0 && left >= 0 && left + width <= widest, "row {} is laid out inside the page: {}", row["id"], row["box"]);
    }
    assert_eq!(fs::read(&picture).unwrap()[..8], *b"\x89PNG\r\n\x1a\n");
}

#[test]
fn draws_a_turn_from_prompt_to_answer() {
    let scratch = Scratch::new("turn");
    let (worker, _client) = kept_worker("shell");

    let report = check(&scratch.0, &["--socket", worker.socket.to_str().unwrap(), "--cwd", worker.directory.to_str().unwrap(), "--prompt", "hello from the shell"]);

    assert_eq!(kinds(&report), ["user", "assistant"], "{:#}", report["rows"]);
    assert_eq!(report["rows"][0]["text"].as_str().unwrap().trim(), "hello from the shell");
    assert!(report["html"].as_str().unwrap().contains(">1 action in "), "the fixture's one action is counted on its shut block");
    assert!(report["rows"][1]["text"].as_str().unwrap().contains("Fixture answer"));
    assert!(report["html"].as_str().unwrap().contains("<strong>bold</strong>"));
    assert_eq!(report["notice"], Value::Null);
}

#[test]
fn takes_real_keys_and_a_real_click_in_a_window_that_is_never_shown() {
    const TYPED: &str = "typed with real keys 42";
    let scratch = Scratch::new("keys");
    let (worker, _client) = kept_worker("keys");

    let report = check(&scratch.0, &["--socket", worker.socket.to_str().unwrap(), "--cwd", worker.directory.to_str().unwrap(), "--check-type", TYPED]);

    assert_eq!(kinds(&report), ["user", "assistant"], "{:#}", report["rows"]);
    assert_eq!(report["rows"][0]["text"].as_str().unwrap().trim(), TYPED, "the worker got the keys in order, sent by the click");
    assert!(report["rows"][1]["text"].as_str().unwrap().contains("Fixture answer"));
}

#[test]
fn takes_text_composed_by_an_input_method_in_a_window_that_is_never_shown() {
    const COMPOSED: &str = "かな変換é";
    let scratch = Scratch::new("ime");
    let (worker, _client) = kept_worker("ime");

    let report = check(&scratch.0, &["--socket", worker.socket.to_str().unwrap(), "--cwd", worker.directory.to_str().unwrap(), "--check-type", COMPOSED]);

    assert_eq!(report["rows"][0]["text"].as_str().unwrap().trim(), COMPOSED);
    assert!(report["html"].as_str().unwrap().contains(r#"data-composed="5""#), "each character went through a composition");
    assert_eq!(kinds(&report), ["user", "assistant"], "the marked text sent nothing before the click: {:#}", report["rows"]);
}

#[test]
fn returns_to_the_built_in_template_when_the_folder_one_never_starts() {
    let scratch = Scratch::new("broken");
    let folder = scratch.0.join("template");
    copy_template(&folder);
    fs::write(folder.join("manifest.json"), r#"{"name": "broken edit", "contract": 1}"#).unwrap();
    fs::write(folder.join("app.js"), "throw new Error('a broken edit');").unwrap();

    let report = check(&scratch.0, &["--demo", source("fixtures/demo_state.json").to_str().unwrap(), "--template", folder.to_str().unwrap()]);

    assert_eq!(report["template"], "VCX default");
    assert!(report["notice"].as_str().unwrap().contains("did not start"), "{}", report["notice"]);
    let html = report["html"].as_str().unwrap();
    for detail in ["broken edit", "3 s", "app.js:1", "a broken edit", "Retry template"] {
        assert!(html.contains(detail), "missing {detail} in {}", report["notice"]);
    }
    assert_eq!(kinds(&report).len(), DEMO_ROWS);
}

#[test]
fn applies_template_edits_to_the_open_page_and_survives_a_broken_one() {
    const EDITED_BACKGROUND: &str = "rgb(1, 2, 3)";
    let scratch = Scratch::new("edits");
    let folder = scratch.0.join("template");
    copy_template(&folder);
    let report = scratch.0.join("report.json");
    let demo = source("fixtures/demo_state.json");
    let arguments = ["--demo", demo.to_str().unwrap(), "--template", folder.to_str().unwrap(), "--check", report.to_str().unwrap(), "--check-after-edits", "3", "--check-timeout", CHECK_TIMEOUT_SECONDS];
    let mut shell = Shell(Command::new(env!("CARGO_BIN_EXE_vcx-shell")).args(arguments).spawn().unwrap());

    let opened = report_after(&report, 0);
    append(&folder.join("style.css"), &format!("\nbody {{ background: {EDITED_BACKGROUND}; }}\n"));
    let restyled = report_after(&report, 1);
    append(&folder.join("app.js"), "\ndocument.body.dataset.edited = 'yes';\n");
    let reloaded = report_after(&report, 2);
    fs::write(folder.join("app.js"), "throw new Error('a broken edit');").unwrap();
    let status = shell.0.wait().unwrap();
    let broken = report_after(&report, 3);

    assert!(status.success(), "the shell ended with {status}");
    assert_ne!(opened["background"], EDITED_BACKGROUND);
    let script_edited = |report: &Value| report["html"].as_str().unwrap().contains(r#"data-edited="yes""#);
    assert_eq!((&restyled["background"], &restyled["reloads"], script_edited(&restyled)), (&json!(EDITED_BACKGROUND), &json!(0), false), "a style edit is applied without loading the page again");
    assert_eq!((&reloaded["background"], &reloaded["reloads"], script_edited(&reloaded)), (&json!(EDITED_BACKGROUND), &json!(1), true));
    assert_eq!(kinds(&reloaded).len(), DEMO_ROWS, "the page loaded again shows the session again");
    assert_eq!((script_edited(&broken), kinds(&broken).len()), (true, DEMO_ROWS), "the broken edit gave way to the page before it");
    assert!(broken["notice"].as_str().unwrap().contains("did not start"), "{}", broken["notice"]);
}

/// The WebContent processes launchd runs for `host`, read from its XPC service list.
fn web_content_pids(host: u32) -> Vec<String> {
    let output = Command::new("/bin/launchctl").arg("print").arg(format!("pid/{host}")).output().unwrap();
    let listing = String::from_utf8_lossy(&output.stdout);
    let pids = listing.lines().filter(|line| line.contains("com.apple.WebKit.WebContent.")).filter_map(|line| line.split_whitespace().next());
    pids.filter(|pid| pid.parse::<u32>().is_ok_and(|pid| pid != 0)).map(str::to_owned).collect()
}

#[test]
fn loads_the_page_again_when_its_web_process_is_killed() {
    const RESTYLED: &str = "rgb(4, 5, 6)";
    let scratch = Scratch::new("crash");
    let folder = scratch.0.join("template");
    copy_template(&folder);
    let report = scratch.0.join("report.json");
    let demo = source("fixtures/demo_state.json");
    let arguments = ["--demo", demo.to_str().unwrap(), "--template", folder.to_str().unwrap(), "--check", report.to_str().unwrap(), "--check-after-edits", "1", "--check-timeout", CHECK_TIMEOUT_SECONDS];
    let mut shell = Shell(Command::new(env!("CARGO_BIN_EXE_vcx-shell")).args(arguments).spawn().unwrap());
    let opened = report_after(&report, 0);
    let pids = web_content_pids(shell.0.id());
    assert_eq!(pids.len(), 1, "one page process: {pids:?}");

    let killed = Command::new("/bin/kill").args(["-KILL", &pids[0]]).status().unwrap();
    assert!(killed.success());
    let deadline = Instant::now() + REPORT_WAIT;
    while web_content_pids(shell.0.id()).iter().all(|pid| *pid == pids[0]) && Instant::now() < deadline {
        thread::sleep(REPORT_POLL);
    }
    append(&folder.join("style.css"), &format!("\nbody {{ background: {RESTYLED}; }}\n"));
    let after = report_after(&report, 1);
    let status = shell.0.wait().unwrap();

    assert!(status.success(), "the shell ended with {status}");
    assert_eq!((&after["background"], &after["reloads"]), (&json!(RESTYLED), &json!(1)), "the killed page was loaded once more");
    assert_eq!(kinds(&after).len(), kinds(&opened).len(), "the page loaded again shows the session again");
}
