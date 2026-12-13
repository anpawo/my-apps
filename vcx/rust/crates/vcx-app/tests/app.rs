//! The app run windowless in its own state and config folders, its sessions on Swift workers that talk to the fixture
//! agent: nothing here touches a window or session someone works in.

use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use vcx_cli::control;
use vcx_proto::Client;

/// The Rust worker as the workspace builds it (`cargo build -p vcx-worker`).
const RUST_WORKER: &str = "../../target/debug/vcx-worker";
/// The fixture agent whose conversations a test worker saves as records (see `NATIVE_HISTORY_FLAG`).
const RECORDS_AGENT: &str = "../vcx-worker/tests/records_agent.py";
/// A test worker keeps saved conversations only once its runtime home holds this flag.
const NATIVE_HISTORY_FLAG: &str = "native-history";
const PRIVATE_FILE: u32 = 0o600;
const PRIVATE_FOLDER: u32 = 0o700;
const EXECUTABLE: u32 = 0o755;
const WAIT: Duration = Duration::from_secs(40);
/// Past the watchdog's 3 s, with room for its one-second checks.
const FREEZE_SECONDS: f64 = 6.0;
const POLL: Duration = Duration::from_millis(100);
/// Three ticks of the app's task bar, where a window due a page edit loads it once it may.
const HELD_FOR: Duration = Duration::from_secs(6);
const THIRTEEN: usize = 13;

/// One app's homes, the app process, and every worker it started, all stopped and removed with it.
struct Run {
    root: PathBuf,
    app: Option<Child>,
}

impl Run {
    fn new(name: &str) -> Option<Self> {
        let Some(worker) = vcx_testkit::swift_binary() else {
            eprintln!("skipped: no Swift VCX binary (VCX_SWIFT_BINARY or the installed app) to run sessions on");
            return None;
        };
        Some(Self::on(name, &worker))
    }

    /// The app with its sessions on `worker`.
    fn on(name: &str, worker: &Path) -> Self {
        keep_build_lock_out();
        // Unix socket paths are capped near 104 bytes, so the homes sit in /tmp.
        let root = PathBuf::from(format!("/tmp/vcx-rust-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for folder in ["state", "config"] {
            fs::create_dir_all(root.join(folder)).unwrap();
            fs::set_permissions(root.join(folder), fs::Permissions::from_mode(PRIVATE_FOLDER)).unwrap();
        }
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/fake_agent.py").canonicalize().unwrap();
        let command = root.join("command.json");
        fs::write(&command, json!(["/usr/bin/python3", fixture]).to_string()).unwrap();
        let settings = json!({"worker": worker, "workerArguments": ["--runtime-test", "--runtime-fixture-command", command]});
        fs::write(root.join("config/settings.json"), settings.to_string()).unwrap();
        Self { root, app: None }
    }

    fn folder(&self, name: &str) -> PathBuf {
        let folder = self.root.join("work").join(name);
        fs::create_dir_all(&folder).unwrap();
        folder.canonicalize().unwrap()
    }

    fn command(&self) -> Command {
        // VCX_RUST_APP points the checks at an installed bundle's binary instead of the one just built.
        let mut command = Command::new(std::env::var_os("VCX_RUST_APP").unwrap_or_else(|| env!("CARGO_BIN_EXE_vcx-rust").into()));
        command.envs(vcx_config::Homes::under(&self.root).environment());
        // His own update state stays out of the checks.
        command.env("VCX_UPDATE_STATE", self.root.join("update"));
        // The test may itself run in an agent's window: the app must not take it for the caller.
        command.env_remove("CLAUDE_CODE_SESSION_ID").env_remove("VCX_THREAD_ID");
        command
    }

    fn cli(&self, arguments: &[&str]) -> Output {
        self.command().args(arguments).stdin(Stdio::null()).output().unwrap()
    }

    /// Starts the app windowless and waits for its control socket.
    fn start(&mut self, arguments: &[&str]) {
        let child = self.command().arg("--windowless").args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap();
        self.app = Some(child);
        self.wait_for(|_| true);
    }

    fn ask(&self, body: &Value) -> Option<Value> {
        control::ask(&self.root.join("state/control.sock"), body)
    }

    fn report(&self) -> Option<Value> {
        self.ask(&json!({"report": {}}))
    }

    fn wait_for(&self, done: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + WAIT;
        let mut last = Value::Null;
        while Instant::now() < deadline {
            if let Some(report) = self.report() {
                if done(&report) {
                    return report;
                }
                last = report;
            }
            thread::sleep(POLL);
        }
        panic!("the app never reached the state awaited: {last:#}");
    }

    /// Ends the app as a crash would: its workers stay.
    fn kill_app(&mut self) {
        if let Some(mut app) = self.app.take() {
            let _ = app.kill();
            let _ = app.wait();
        }
    }

    fn wait_for_exit(&mut self) -> bool {
        let Some(app) = &mut self.app else { return true };
        let deadline = Instant::now() + WAIT;
        while Instant::now() < deadline {
            if let Ok(Some(_)) = app.try_wait() {
                self.app = None;
                return true;
            }
            thread::sleep(POLL);
        }
        false
    }

    fn worker_pids(&self) -> Vec<i64> {
        let Ok(entries) = fs::read_dir(self.root.join("state/runtime")) else { return Vec::new() };
        entries.flatten().filter(|entry| entry.path().extension().is_some_and(|extension| extension == "sock")).filter_map(|entry| Client::connect(&entry.path(), |_| {}).ok()?.hello().ok().map(|hello| hello.pid)).collect()
    }

    fn kill_workers(&self) {
        for pid in self.worker_pids() {
            // SAFETY: the pid was named by a worker on this run's own socket.
            unsafe { libc::kill(pid as i32, libc::SIGKILL) };
        }
        // A worker that no longer answers on its socket still names this run's folder in its arguments.
        let _ = Command::new("/usr/bin/pkill").args(["-KILL", "-f", &format!("{}/", self.root.display())]).status();
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        // A new build started by an update runs beside the app, then in its place: it is no child of this test.
        for socket in ["state/control.sock", "state/successor.sock"] {
            if let Some(pid) = control::ask(&self.root.join(socket), &json!({"report": {}})).and_then(|report| report["pid"].as_i64()).filter(|pid| Some(*pid as u32) != self.app.as_ref().map(Child::id)) {
                // SAFETY: the pid answered on this run's own socket.
                unsafe { libc::kill(pid as i32, libc::SIGKILL) };
            }
        }
        self.kill_app();
        self.kill_workers();
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// No process a test starts may keep `build-stack`'s lock once the test is gone (see `worker::keep_build_lock_out`).
fn keep_build_lock_out() {
    let Some(fd) = std::env::var("BUILD_STACK_FD").ok().and_then(|fd| fd.parse::<libc::c_int>().ok()) else { return };
    // SAFETY: F_SETFD on a number only changes that descriptor's flags.
    unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
}

fn rust_worker() -> Option<PathBuf> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(RUST_WORKER);
    path.is_file().then(|| path.canonicalize().unwrap())
}

fn windows(report: &Value) -> &Vec<Value> {
    report["windows"].as_array().unwrap()
}

fn kinds(window: &Value) -> Vec<&str> {
    window["page"]["rows"].as_array().map(|rows| rows.iter().filter_map(|row| row["kind"].as_str()).collect()).unwrap_or_default()
}

/// The fixture agent gives every turn the same item ids, so a later turn redraws the first one's tool call and answer
/// rows: turns are counted by their prompts.
fn drew_turns(window: &Value, turns: usize) -> bool {
    let kinds = kinds(window);
    kinds.iter().filter(|kind| **kind == "user").count() == turns && kinds.contains(&"assistant") && window["idle"] == true
}

fn open(run: &Run, cwd: &Path, prompt: &str) -> String {
    let answer = run.ask(&json!({"open": {"cwd": cwd, "prompt": prompt}})).unwrap();
    answer["sessionId"].as_str().unwrap_or_else(|| panic!("no window opened: {answer}")).to_owned()
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr)
}

#[test]
fn runs_several_session_windows_in_one_process_each_on_its_own_worker() {
    let Some(mut run) = Run::new("several") else { return };
    let (first, second) = (run.folder("first"), run.folder("second"));
    run.start(&["--cwd", first.to_str().unwrap(), "first prompt"]);

    open(&run, &second, "second prompt");

    let report = run.wait_for(|report| windows(report).len() == 2 && windows(report).iter().all(|window| drew_turns(window, 1)));
    let cwds: Vec<&str> = windows(&report).iter().map(|window| window["cwd"].as_str().unwrap()).collect();
    assert_eq!(cwds, [first.to_str().unwrap(), second.to_str().unwrap()]);
    assert!(windows(&report).iter().all(|window| window["visible"] == false), "a check never shows a window");
    assert_eq!(run.worker_pids().len(), 2, "each session has its own worker");
}

#[test]
fn forwards_a_second_launch_to_the_running_app() {
    let Some(mut run) = Run::new("forward") else { return };
    let (first, second) = (run.folder("first"), run.folder("second"));
    run.start(&["--cwd", first.to_str().unwrap()]);

    let launched = run.cli(&["--cwd", second.to_str().unwrap(), "from the command line"]);

    assert!(launched.status.success(), "{}", text(&launched));
    let report = run.wait_for(|report| windows(report).iter().any(|window| window["cwd"] == second.to_str().unwrap() && drew_turns(window, 1)));
    assert_eq!(report["pid"], run.app.as_ref().unwrap().id(), "the window opened in the app already running");
    assert_eq!(windows(&report).len(), 2);
}

#[test]
fn shows_the_first_prompt_while_the_agent_starts_and_keeps_follow_ups_after_it() {
    const GATE_POLL_SECONDS: &str = "0.1";
    let Some(worker) = rust_worker() else {
        return eprintln!("skipped: no Rust worker; build it with cargo build -p vcx-worker");
    };
    let mut run = Run::on("firstprompt", &worker);
    let folder = run.folder("opening");
    let gate = run.root.join("start-agent");
    let command = run.root.join("command.json");
    let fixture: Vec<String> = serde_json::from_slice(&fs::read(&command).unwrap()).unwrap();
    let wait = r#"while [ ! -e "$1" ]; do sleep "$2"; done; shift 2; exec "$@""#;
    let argv = ["/bin/sh", "-c", wait, "fixture", gate.to_str().unwrap(), GATE_POLL_SECONDS];
    fs::write(&command, serde_json::to_string(&argv.into_iter().chain(fixture.iter().map(String::as_str)).collect::<Vec<_>>()).unwrap()).unwrap();

    run.start(&[]);
    let opened = run.cli(&["--cwd", folder.to_str().unwrap(), "--", "first prompt"]);
    assert!(opened.status.success(), "{}", text(&opened));

    let before = run.wait_for(|report| windows(report).iter().any(|win| win["page"]["rows"][0]["text"].as_str().is_some_and(|text| text.contains("first prompt"))));
    let window = &windows(&before)[0];
    assert_eq!(kinds(window), ["user"]);
    assert!(window["threadId"].is_null());
    let id = window["sessionId"].as_str().unwrap();
    let evaluate = |script: &str| run.ask(&json!({"evaluate": {"to": id, "script": script}})).unwrap();
    let enter = "document.getElementById('input').dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', cancelable: true}))";
    evaluate("const input = document.getElementById('input'); input.value = 'follow-up'; input.dispatchEvent(new Event('input'))");
    evaluate(enter);
    run.wait_for(|report| windows(report)[0]["draftGeneration"].as_i64().is_some_and(|generation| generation > 0));
    fs::write(gate, "").unwrap();

    run.wait_for(|report| drew_turns(&windows(report)[0], 1));
    let draft = evaluate("document.getElementById('input').value");
    assert_eq!(serde_json::from_str::<String>(draft["result"].as_str().unwrap()).unwrap(), "follow-up");
    evaluate(enter);
    let after = run.wait_for(|report| {
        let window = &windows(report)[0];
        drew_turns(window, 2) && window["page"]["rows"].as_array().unwrap().iter().any(|row| {
            row["kind"] == "user" && row["text"].as_str().is_some_and(|text| text.contains("follow-up"))
        })
    });
    let users: Vec<&str> = windows(&after)[0]["page"]["rows"].as_array().unwrap().iter()
        .filter(|row| row["kind"] == "user").map(|row| row["text"].as_str().unwrap()).collect();
    assert!(users[0].contains("first prompt") && users[1].contains("follow-up"), "{users:?}");
}

#[test]
fn finds_its_sessions_again_after_the_app_is_killed() {
    let Some(mut run) = Run::new("restart") else { return };
    let folder = run.folder("kept");
    run.start(&["--cwd", folder.to_str().unwrap(), "before the crash"]);
    let before = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    run.kill_app();

    run.start(&[]);

    let after = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    assert_eq!(windows(&after)[0]["sessionId"], windows(&before)[0]["sessionId"]);
    assert_eq!(windows(&after)[0]["cwd"], folder.to_str().unwrap());
}

#[test]
fn runs_its_sessions_on_the_rust_worker_and_finds_them_again_after_a_crash() {
    let Some(worker) = rust_worker() else {
        return eprintln!("skipped: no Rust worker; build it with cargo build -p vcx-worker");
    };
    let mut run = Run::on("rustworker", &worker);
    let folder = run.folder("rust");
    run.start(&["--cwd", folder.to_str().unwrap(), "on the rust worker"]);
    let before = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    let socket = PathBuf::from(windows(&before)[0]["socket"].as_str().unwrap());
    let build = Client::connect(&socket, |_| {}).unwrap().hello().unwrap().build;
    run.kill_app();

    run.start(&[]);

    let after = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    assert!(build.starts_with("rust-"), "the session runs on {build}");
    assert_eq!((&windows(&after)[0]["sessionId"], &windows(&after)[0]["cwd"]), (&windows(&before)[0]["sessionId"], &json!(folder)));
}

#[test]
fn closes_the_window_of_a_session_whose_agent_ended_on_purpose_and_keeps_the_others() {
    let Some(worker) = rust_worker() else {
        return eprintln!("skipped: no Rust worker; build it with cargo build -p vcx-worker");
    };
    let mut run = Run::on("ended", &worker);
    let (staying, ending) = (run.folder("staying"), run.folder("ending"));
    run.start(&["--cwd", staying.to_str().unwrap(), "still here"]);
    run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));

    open(&run, &ending, "close urself fixture:end");

    let report = run.wait_for(|report| windows(report).len() == 1 && run.worker_pids().len() == 1);
    assert_eq!(windows(&report)[0]["cwd"], json!(staying));
}

#[test]
fn moves_its_window_to_the_newly_installed_build_on_the_same_session_when_asked() {
    let Some(mut run) = Run::new("relaunch") else { return };
    let folder = run.folder("relaunch");
    run.start(&["--cwd", folder.to_str().unwrap(), "before the update"]);
    let before = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    let control = vcx_config::Homes::under(&run.root).control();
    let listening = fs::metadata(&control).unwrap().ino();
    let pid = run.app.as_ref().unwrap().id();
    let taken = run.root.join("probe.taken");
    let mut probe = Command::new("/usr/bin/python3").args(["-c", LOCK_PROBE]).arg(vcx_config::Homes::under(&run.root).lock()).arg(&taken).spawn().unwrap();
    while !taken.exists() {
        thread::sleep(POLL);
    }

    // SAFETY: the pid is this run's own app, as build-rust.sh --install signals the installed one.
    unsafe { libc::kill(pid as i32, libc::SIGUSR1) };

    // The new build binds a fresh control socket once the old one has handed it every window and quit.
    let deadline = Instant::now() + WAIT;
    while fs::metadata(&control).map(|info| info.ino()).ok() == Some(listening) {
        assert!(Instant::now() < deadline, "the app never came back as the new build");
        thread::sleep(POLL);
    }
    let after = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    let quit = run.wait_for_exit();
    let _ = probe.kill();
    let _ = probe.wait();
    assert!(quit, "the old build never quit once its window had moved");
    assert_ne!(after["pid"], json!(pid));
    assert_eq!(windows(&after)[0]["sessionId"], windows(&before)[0]["sessionId"]);
    assert_eq!(fs::read_to_string(&taken).unwrap(), "0", "another process took the state folder's lock during the relaunch");
}

#[test]
fn moves_each_window_to_the_new_build_once_its_agent_is_idle_and_quits_once_none_is_left() {
    let Some(mut run) = Run::new("handoff") else { return };
    let (idle, busy) = (run.folder("idle"), run.folder("busy"));
    run.start(&["--cwd", idle.to_str().unwrap(), "answered"]);
    let answered = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1))["windows"][0]["sessionId"].as_str().unwrap().to_owned();
    let held = open(&run, &busy, "fixture:hold");
    run.wait_for(|report| windows(report).iter().any(|window| window["sessionId"] == held && window["state"] == "working"));
    let pid = run.app.as_ref().unwrap().id();
    let successor = run.root.join("state/successor.sock");
    let ids = |report: &Value| -> Vec<String> { let mut ids: Vec<String> = windows(report).iter().filter_map(|window| window["sessionId"].as_str().map(str::to_owned)).collect(); ids.sort(); ids };

    // SAFETY: the pid is this run's own app, as build-rust.sh --install signals the installed one.
    unsafe { libc::kill(pid as i32, libc::SIGUSR1) };

    let deadline = Instant::now() + WAIT;
    let moved = loop {
        let report = control::ask(&successor, &json!({"report": {}}));
        if let Some(report) = report.filter(|report| report["windows"].as_array().is_some_and(|listed| listed.len() == 1 && drew_turns(&listed[0], 1))) {
            break report;
        }
        assert!(Instant::now() < deadline, "the idle window never moved to the new build");
        thread::sleep(POLL);
    };
    thread::sleep(HELD_FOR);
    let both = run.report().unwrap();
    let old_running = run.app.as_mut().unwrap().try_wait().unwrap().is_none();
    let still_one = control::ask(&successor, &json!({"report": {}})).map(|report| ids(&report));
    run.ask(&json!({"evaluate": {"to": held, "script": "window.ipc.postMessage(JSON.stringify({type: 'stop'}))"}}));
    let quit = run.wait_for_exit();
    let after = run.wait_for(|report| windows(report).len() == 2 && windows(report).iter().all(|window| window["idle"] == true));

    assert_eq!(ids(&moved), vec![answered.clone()]);
    assert_eq!(still_one, Some(vec![answered.clone()]), "the busy window moved while its agent worked");
    assert!(old_running, "the old build quit while a window was still busy in it");
    let mut expected = vec![answered, held];
    expected.sort();
    assert_eq!(ids(&both), expected, "a report during the move lists both builds' windows");
    assert!(quit, "the old build never quit once its last window had moved");
    assert_ne!(after["pid"], json!(pid));
    assert_eq!(ids(&after), expected);
}

#[test]
fn keeps_a_window_detached_when_the_live_update_finishes() {
    let Some(worker) = rust_worker() else { return };
    let mut run = Run::on("handoff-close", &worker);
    let (idle, busy) = (run.folder("idle"), run.folder("busy"));
    run.start(&["--cwd", busy.to_str().unwrap(), "fixture:hold"]);
    let before = run.wait_for(|report| windows(report).iter().any(|win| win["state"] == "working"));
    let held = &windows(&before)[0]["sessionId"];
    let closed = open(&run, &idle, "close after moving");
    run.wait_for(|report| windows(report).iter().any(|win| win["sessionId"] == closed && drew_turns(win, 1)));
    let pid = run.app.as_ref().unwrap().id();
    let successor = run.root.join("state/successor.sock");
    let ask = |body: Value| control::ask(&successor, &body);

    // SAFETY: this is the windowless frontend started by this test.
    unsafe { libc::kill(pid as i32, libc::SIGUSR1) };
    let deadline = Instant::now() + WAIT;
    let presence = loop {
        if let Some(report) = ask(json!({"report": {}})).filter(|report| windows(report).iter().any(|win| win["sessionId"] == closed && drew_turns(win, 1))) {
            break run.root.join(format!("state/fleet/{}.json", report["pid"]));
        }
        assert!(Instant::now() < deadline, "the idle window did not move to the new build");
        thread::sleep(POLL);
    };
    post_focus(&closed);
    while !fs::read_to_string(&presence).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).is_some_and(|record| record["sessionId"] == closed) {
        assert!(Instant::now() < deadline, "the moved window did not take focus");
        thread::sleep(POLL);
    }
    assert_eq!(ask(json!({"menu": {"title": "Close Window"}})), Some(json!({"pressed": "Close Window"})));
    assert!(ask(json!({"report": {}})).is_some_and(|report| windows(&report).is_empty()));
    run.ask(&json!({"evaluate": {"to": held, "script": "window.ipc.postMessage(JSON.stringify({type: 'stop'}))"}})).unwrap();
    assert!(run.wait_for_exit(), "the old build did not finish handing over its windows");
    let after = run.wait_for(|report| report["pid"] != pid && windows(report).iter().any(|win| win["sessionId"] == *held && win["idle"] == true));

    assert_eq!(windows(&after).len(), 1, "the closed window reopened after the update");
    let saved: Value = serde_json::from_str(&fs::read_to_string(run.root.join("state/windows.json")).unwrap()).unwrap();
    assert!(saved.as_array().unwrap().iter().any(|win| win["sessionId"] == closed && win["detached"].is_string()));
}

#[test]
fn keeps_its_scroll_details_and_composer_selection_through_a_live_update() {
    let Some(mut run) = Run::new("scrolled") else { return };
    let folder = run.folder("scrolled");
    run.start(&["--cwd", folder.to_str().unwrap(), "fixture:heavy:1"]);
    let id = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1))["windows"][0]["sessionId"].as_str().unwrap().to_owned();
    let number = |script: &str| -> f64 { run.ask(&json!({"evaluate": {"to": id, "script": script}})).and_then(|answer| answer["result"].as_str()?.parse().ok()).unwrap_or(-1.0) };
    let room = number(SCROLL_ROOM);
    assert!(room > SCROLLED_PX * 2.0, "the transcript does not scroll far enough: {room} px");
    // As the reader scrolls: a wheel, then the scroll, which a window drawing no frames does not announce by itself.
    let scrolled = number(&format!("(t => (t.dispatchEvent(new WheelEvent('wheel', {{deltaY: -1}})), t.scrollTop = {SCROLLED_PX}, t.dispatchEvent(new Event('scroll')), t.scrollTop))({SCROLL_TOP})"));
    assert_eq!(number(KEPT_DRAFT), 1.0, "the details or the draft did not take");
    // The composer saves its draft to the worker a moment after the last edit.
    thread::sleep(DRAFT_SETTLE);
    number("(i => i.setSelectionRange(5, 9))(document.getElementById('input'))");
    let control = vcx_config::Homes::under(&run.root).control();
    let listening = fs::metadata(&control).unwrap().ino();

    // SAFETY: the pid is this run's own app, as build-rust.sh --install signals the installed one.
    unsafe { libc::kill(run.app.as_ref().unwrap().id() as i32, libc::SIGUSR1) };

    let deadline = Instant::now() + WAIT;
    while fs::metadata(&control).map(|info| info.ino()).ok() == Some(listening) {
        assert!(Instant::now() < deadline, "the app never came back as the new build");
        thread::sleep(POLL);
    }
    run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    let mut top = number(&format!("{SCROLL_TOP}.scrollTop"));
    while (top - scrolled).abs() > 1.0 && Instant::now() < deadline {
        thread::sleep(POLL);
        top = number(&format!("{SCROLL_TOP}.scrollTop"));
    }
    assert!((top - scrolled).abs() <= 1.0, "scrolled to {scrolled} px before the update, {top} px after");
    let kept: String = serde_json::from_str(run.ask(&json!({"evaluate": {"to": id, "script": KEPT_STATE}})).unwrap()["result"].as_str().unwrap()).unwrap();
    assert_eq!(kept, r#"[true,"keep this draft",5,9]"#);
}

/// Far enough down the transcript to be neither at its top nor at its end.
const SCROLLED_PX: f64 = 2000.0;
const SCROLL_TOP: &str = "document.getElementById('transcript')";
const SCROLL_ROOM: &str = "(t => t.scrollHeight - t.clientHeight)(document.getElementById('transcript'))";
/// Turns details on and types a draft; 1 once both took.
const KEPT_DRAFT: &str = "(() => { const input = document.getElementById('input'); input.focus(); document.execCommand('insertText', false, 'keep this draft'); vcx.toggleDetails(); return Number(vcx.details && input.value === 'keep this draft') })()";
const KEPT_STATE: &str = "(i => JSON.stringify([vcx.details, i.value, i.selectionStart, i.selectionEnd]))(document.getElementById('input'))";
const DRAFT_SETTLE: Duration = Duration::from_secs(1);

#[test]
fn stays_on_its_build_with_every_window_when_the_new_build_cannot_start() {
    let Some(mut run) = Run::new("preflight") else { return };
    let folder = run.folder("preflight");
    let image = run.root.join("bin/vcx-rust");
    fs::create_dir_all(image.parent().unwrap()).unwrap();
    fs::copy(run.command().get_program(), &image).unwrap();
    // The app execs the binary at its own path: this copy is the one the install below replaces.
    let command = run.command();
    let child = Command::new(&image).envs(command.get_envs().filter_map(|(name, value)| Some((name, value?)))).env_remove("CLAUDE_CODE_SESSION_ID").env_remove("VCX_THREAD_ID").args(["--windowless", "--cwd", folder.to_str().unwrap(), "before a broken build"]).stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap();
    run.app = Some(child);
    run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    let control = vcx_config::Homes::under(&run.root).control();
    let listening = fs::metadata(&control).unwrap().ino();
    // Replaced as an install replaces it: a new file renamed over the old one.
    let broken = run.root.join("bin/broken");
    fs::write(&broken, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&broken, fs::Permissions::from_mode(EXECUTABLE)).unwrap();
    fs::rename(&broken, &image).unwrap();

    // SAFETY: the pid is this run's own app, as build-rust.sh --install signals the installed one.
    unsafe { libc::kill(run.app.as_ref().unwrap().id() as i32, libc::SIGUSR1) };

    let report = run.wait_for(|report| windows(report).len() == 1 && windows(report)[0]["page"]["notice"].as_str().is_some_and(|notice| notice.starts_with("Automatic update paused")));
    assert_eq!(windows(&report)[0]["page"]["notice"], json!("Automatic update paused: The new build does not start: exit status: 1."));
    assert_eq!(fs::metadata(&control).unwrap().ino(), listening, "the app left its build");
}

/// A second launch in the same moment, at its most eager: takes the state folder's lock whenever it is free and holds
/// it long enough for the relaunched image to find it taken; writes how many times it got it.
const LOCK_PROBE: &str = "import fcntl, sys, time
lock, taken = open(sys.argv[1], 'a'), sys.argv[2]
got = 0
open(taken, 'w').write('0')
while True:
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        time.sleep(0.0005)
        continue
    got += 1
    open(taken, 'w').write(str(got))
    time.sleep(0.05)
    fcntl.flock(lock, fcntl.LOCK_UN)
";

#[test]
fn keeps_its_window_through_a_live_update_of_the_rust_worker() {
    let Some(worker) = rust_worker() else {
        return eprintln!("skipped: no Rust worker; build it with cargo build -p vcx-worker");
    };
    let mut run = Run::on("swap", &worker);
    let folder = run.folder("swap");
    run.start(&["--cwd", folder.to_str().unwrap(), "before the update"]);
    let before = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    let (id, socket) = (windows(&before)[0]["sessionId"].as_str().unwrap().to_owned(), PathBuf::from(windows(&before)[0]["socket"].as_str().unwrap()));
    let old = Client::connect(&socket, |_| {}).unwrap().hello().unwrap();

    // SAFETY: the pid was named by this run's own worker on its socket.
    unsafe { libc::kill(old.pid as i32, libc::SIGUSR1) };

    let deadline = Instant::now() + WAIT;
    let new = loop {
        if let Some(hello) = Client::connect(&socket, |_| {}).ok().and_then(|client| client.hello().ok()).filter(|hello| hello.instance_id != old.instance_id) {
            break hello;
        }
        assert!(Instant::now() < deadline, "the worker never came back as a new instance");
        thread::sleep(POLL);
    };
    let sent = run.ask(&json!({"send": {"to": id, "text": "after the update", "from": id}})).unwrap();
    let after = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 2));
    assert_eq!(new.pid, old.pid, "the update runs in the same process");
    assert_eq!(windows(&after)[0]["sessionId"], json!(id), "{sent}");
}

#[test]
fn finishes_at_launch_a_close_the_last_run_left_unconfirmed_instead_of_reopening_it() {
    let Some(mut run) = Run::new("closing") else { return };
    let folder = run.folder("closing");
    run.start(&["--cwd", folder.to_str().unwrap(), "closed as the app crashed"]);
    let before = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    let id = windows(&before)[0]["sessionId"].as_str().unwrap().to_owned();
    run.kill_app();
    let list = run.root.join("state/windows.json");
    let mut saved: Value = serde_json::from_str(&fs::read_to_string(&list).unwrap()).unwrap();
    saved[0]["closing"] = json!(true);
    fs::write(&list, saved.to_string()).unwrap();

    run.start(&[]);

    let homes = vcx_config::Homes::under(&run.root);
    let deadline = Instant::now() + WAIT;
    while vcx_app::worker::running(&homes).iter().any(|session| session.session_id == id) || fs::read_to_string(&list).unwrap().trim() != "[]" {
        assert!(Instant::now() < deadline, "the close was never finished: {}", fs::read_to_string(&list).unwrap());
        thread::sleep(POLL);
    }
    assert_eq!(windows(&run.report().unwrap()).len(), 0);
}

#[test]
fn reattaches_a_running_session_even_without_its_window_list() {
    let Some(mut run) = Run::new("unlisted") else { return };
    let folder = run.folder("unlisted");
    run.start(&["--cwd", folder.to_str().unwrap(), "left running"]);
    let before = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    run.kill_app();
    fs::remove_file(run.root.join("state/windows.json")).unwrap();

    run.start(&[]);

    let after = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    assert_eq!(windows(&after)[0]["sessionId"], windows(&before)[0]["sessionId"]);
}

/// The worker gone too: a new one is started on the window's socket and the window comes back in its folder. Which
/// conversation it resumes is `app::plan`'s test: a Swift worker on a fixture agent ignores `resume`.
#[test]
fn starts_a_new_worker_for_a_saved_window_whose_worker_ended_too() {
    let Some(mut run) = Run::new("cold") else { return };
    let folder = run.folder("cold");
    run.start(&["--cwd", folder.to_str().unwrap(), "saved before the reboot"]);
    let before = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1) && !windows(report)[0]["recordID"].is_null());
    let old_workers = run.worker_pids();
    run.kill_app();
    run.kill_workers();

    run.start(&[]);

    let after = run.wait_for(|report| windows(report).len() == 1 && windows(report)[0]["state"] != "pending" && windows(report)[0]["threadId"].is_string());
    let (old, new) = (&windows(&before)[0], &windows(&after)[0]);
    assert_eq!((&new["sessionId"], &new["socket"], &new["cwd"]), (&old["sessionId"], &old["socket"], &json!(folder)));
    let new_workers = run.worker_pids();
    assert!(new_workers.len() == 1 && !old_workers.contains(&new_workers[0]), "{old_workers:?} then {new_workers:?}");
}

/// A Swift window taken over cold (its worker gone with the frontend): the new worker runs in the Swift app's state
/// folder, the one its record names, so the conversation comes back, there again at the next launch.
#[test]
fn reopens_a_window_taken_from_the_swift_app_cold_from_the_state_folder_its_record_is_in() {
    let Some(worker) = rust_worker() else {
        return eprintln!("skipped: no Rust worker (cargo build -p vcx-worker)");
    };
    let mut run = Run::on("swift-state", &worker);
    // A test worker keeps its records in `<runtime home>/test-state`, the stateDirectory it reports: its runtime home
    // is put where the state folder it is handed says, as a real worker keeps its records in that folder.
    let wrapper = run.root.join("worker");
    let place = "case \"$VCX_STATE_HOME\" in */test-state) VCX_RUNTIME_HOME=\"${VCX_STATE_HOME%/test-state}\" ;; *) VCX_RUNTIME_HOME=\"$VCX_STATE_HOME/runtime\" ;; esac";
    fs::write(&wrapper, format!("#!/bin/bash\n{place}\nexport VCX_RUNTIME_HOME\nexec '{}' \"$@\"\n", worker.display())).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(EXECUTABLE)).unwrap();
    let agent = Path::new(env!("CARGO_MANIFEST_DIR")).join(RECORDS_AGENT).canonicalize().unwrap();
    fs::write(run.root.join("command.json"), json!(["/usr/bin/python3", agent]).to_string()).unwrap();
    let settings = json!({"worker": wrapper, "workerArguments": ["--runtime-test", "--runtime-fixture-command", run.root.join("command.json")]});
    fs::write(run.root.join("config/settings.json"), settings.to_string()).unwrap();
    let codex = run.root.join("state/worker/home/.codex");
    for folder in [&codex, &run.root.join("state/runtime"), &run.root.join("state/worker/runtime"), &run.root.join("shared")] {
        fs::create_dir_all(folder).unwrap();
        fs::set_permissions(folder, fs::Permissions::from_mode(PRIVATE_FOLDER)).unwrap();
    }
    fs::set_permissions(run.root.join("state/worker"), fs::Permissions::from_mode(PRIVATE_FOLDER)).unwrap();
    fs::write(run.root.join("state/worker/runtime").join(NATIVE_HISTORY_FLAG), "").unwrap();
    fs::write(run.root.join("shared/settings.json"), json!({"accounts": [{"id": "codex-fixture", "name": "Fixture", "provider": "codex", "home": codex}]}).to_string()).unwrap();
    let folder = run.folder("swift");
    run.start(&["--cwd", folder.to_str().unwrap(), "remember this"]);
    let before = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1) && windows(report)[0]["recordID"].is_string());
    let record = windows(&before)[0]["recordID"].clone();
    run.kill_app();
    run.kill_workers();
    fs::remove_file(run.root.join("state/windows.json")).unwrap();
    let swift_state = run.root.join("swift-state");
    fs::rename(run.root.join("state/worker"), &swift_state).unwrap();
    // The record names the Codex home the conversation ran in, still there at the switch as ~/.codex is.
    fs::create_dir(run.root.join("state/worker")).unwrap();
    std::os::unix::fs::symlink(swift_state.join("home"), run.root.join("state/worker/home")).unwrap();
    let recovery = run.root.join("recovery");
    fs::create_dir_all(&recovery).unwrap();
    fs::set_permissions(&recovery, fs::Permissions::from_mode(PRIVATE_FOLDER)).unwrap();
    let id = vcx_testkit::session_id();
    let entry = recovery.join(format!("{id}.window.json"));
    let state = json!({"cwd": folder, "recordID": record, "stateDirectory": swift_state.join("runtime/test-state")});
    fs::write(&entry, json!({"sessionId": id, "socket": run.root.join("gone.sock"), "ownerPID": 1, "ownerStart": 1, "state": state}).to_string()).unwrap();
    fs::set_permissions(&entry, fs::Permissions::from_mode(PRIVATE_FILE)).unwrap();
    run.start(&[]);

    let taken = run.ask(&json!({"takeOver": {"from": recovery}})).unwrap();

    assert_eq!(taken["taken"].as_array().map(Vec::len), Some(1), "{taken}");
    let reopened = |report: &Value| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1) && windows(report)[0]["recordID"] == record;
    run.wait_for(reopened);
    run.kill_app();
    run.kill_workers();
    run.start(&[]);
    run.wait_for(reopened);
    assert!(!run.root.join("state/worker/runtime").exists(), "the conversation went to VCX Rust's own state folder");
}

#[test]
fn restores_each_window_frame_on_the_next_launch() {
    let Some(mut run) = Run::new("frames") else { return };
    let folder = run.folder("framed");
    run.start(&["--cwd", folder.to_str().unwrap()]);
    let id = run.wait_for(|report| windows(report).len() == 1)["windows"][0]["sessionId"].as_str().unwrap().to_owned();
    let placed = run.ask(&json!({"frame": {"to": id, "frame": [120.0, 140.0, 1020.0, 640.0]}})).unwrap();
    let saved = || fs::read_to_string(run.root.join("state/windows.json")).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let deadline = Instant::now() + WAIT;
    while saved().is_none_or(|list| list[0]["frame"] != placed["frame"]) {
        assert!(Instant::now() < deadline, "the frame was never saved: {placed} {:?}", saved());
        thread::sleep(POLL);
    }
    run.kill_app();

    run.start(&[]);

    let after = run.wait_for(|report| windows(report).len() == 1);
    assert_eq!(windows(&after)[0]["frame"], placed["frame"]);
    assert_eq!(placed["frame"].as_array().unwrap()[2..], [json!(1020.0), json!(640.0)]);
}

/// What Fleet's tile and Watcher's inbox post to raise a VCX window, sent here as they send it.
fn post_focus(session_id: &str) {
    let script = format!("ObjC.import('Foundation'); $.NSDistributedNotificationCenter.defaultCenter.postNotificationNameObjectUserInfoDeliverImmediately('com.mr.vcx.focus', undefined, $({{sessionId: '{session_id}'}}), true)");
    let posted = Command::new("osascript").args(["-l", "JavaScript", "-e", &script]).output().unwrap();
    assert!(posted.status.success(), "{}", String::from_utf8_lossy(&posted.stderr));
}

#[test]
fn raises_the_window_fleet_or_watcher_asks_for() {
    let Some(mut run) = Run::new("raise") else { return };
    let (first, second) = (run.folder("first"), run.folder("second"));
    run.start(&["--cwd", first.to_str().unwrap()]);
    run.wait_for(|report| windows(report).len() == 1);
    assert!(run.cli(&["--cwd", second.to_str().unwrap()]).status.success());
    let report = run.wait_for(|report| windows(report).len() == 2);
    let wanted = windows(&report).iter().find(|window| window["cwd"] == json!(second)).unwrap()["sessionId"].as_str().unwrap().to_owned();
    let presence = run.root.join(format!("state/fleet/{}.json", report["pid"]));
    let in_front = |done: &dyn Fn(&Value) -> bool, what: &str| {
        let deadline = Instant::now() + WAIT;
        while !fs::read_to_string(&presence).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).is_some_and(|record| done(&record)) {
            assert!(Instant::now() < deadline, "Fleet never saw {what}");
            thread::sleep(POLL);
        }
    };
    in_front(&|record| record["sessions"].as_array().is_some_and(|sessions| sessions.len() == 2) && record["sessionId"] != json!(wanted), "the first window in front");

    post_focus(&wanted);

    in_front(&|record| record["sessionId"] == json!(wanted), "the asked window in front");
}

#[test]
fn lists_its_windows_and_publishes_them_to_fleet_under_its_own_folder() {
    let Some(mut run) = Run::new("sessions") else { return };
    let folder = run.folder("listed");
    run.start(&["--cwd", folder.to_str().unwrap(), "list me please"]);
    let report = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    let id = windows(&report)[0]["sessionId"].as_str().unwrap().to_owned();
    let presence = run.root.join(format!("state/fleet/{}.json", report["pid"]));
    let deadline = Instant::now() + WAIT;
    while !fs::read_to_string(&presence).is_ok_and(|text| text.contains("ready")) {
        assert!(Instant::now() < deadline, "no ready presence in {}", presence.display());
        thread::sleep(POLL);
    }

    let listed = run.cli(&["--sessions"]);

    let record: Value = serde_json::from_str(&fs::read_to_string(&presence).unwrap()).unwrap();
    assert_eq!((record["sessionId"].as_str(), record["state"].as_str(), record["cwd"].as_str()), (Some(id.as_str()), Some("ready"), folder.to_str()));
    assert!(record["windowId"].as_i64().is_some_and(|number| number > 0), "Fleet raises the window by its number: {record}");
    let snapshot = PathBuf::from(record["snapshotPath"].as_str().unwrap_or_default());
    let worker_state = snapshot.parent().and_then(Path::parent).filter(|native| native.ends_with("native")).and_then(Path::parent);
    assert!(worker_state.is_some_and(|state| state.join("conversations.sqlite").is_file()), "Fleet reads the project from the worker's saved conversation: {record}");
    let line = text(&listed);
    // The window's name is its prompt's words that carry meaning.
    assert!(line.contains(&id[..8]) && line.trim_end().ends_with("\tlist") && line.contains(folder.to_str().unwrap()), "{line}");
}

#[test]
fn brings_up_the_window_holding_a_conversation_when_another_record_of_it_is_resumed() {
    let Some(worker) = rust_worker() else {
        return eprintln!("skipped: no Rust worker; build it with cargo build -p vcx-worker");
    };
    let mut run = Run::on("resumed", &worker);
    let folder = run.folder("resumed");
    run.start(&["--cwd", folder.to_str().unwrap(), "hold this conversation"]);
    let report = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    let id = windows(&report)[0]["sessionId"].as_str().unwrap().to_owned();
    let presence = run.root.join(format!("state/fleet/{}.json", report["pid"]));
    let deadline = Instant::now() + WAIT;
    let mut thread_id = None;
    while thread_id.is_none() {
        assert!(Instant::now() < deadline, "no thread in {}", presence.display());
        thread::sleep(POLL);
        let record = fs::read_to_string(&presence).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
        thread_id = record.and_then(|record| record["threadId"].as_str().map(str::to_owned));
    }
    // A Watcher follow-up's own record of the same thread, as its headless run leaves it in the worker's state.
    let follow_up = "0CB1D55B-CCE0-4F04-94A8-79DCA7253FE1";
    let records = run.root.join("state/worker/native/elsewhere");
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join(format!("{follow_up}.json")), json!({"threadId": thread_id, "rows": []}).to_string()).unwrap();

    let answer = run.ask(&json!({"open": {"cwd": folder, "resume": format!("native:{follow_up}"), "focus": true}})).unwrap();

    assert_eq!(answer["sessionId"], json!(id), "{answer}");
    assert_eq!(windows(&run.report().unwrap()).len(), 1, "no second window on the conversation");
}

/// The run panel's heading and output, read in the page.
const RUN_PANEL: &str = "[document.querySelector('#run .bar p')?.textContent, document.querySelector('#run pre.output')?.textContent].join('|')";

#[test]
fn runs_a_command_offered_in_the_run_panel_and_shows_its_output_and_exit_code() {
    let Some(mut run) = Run::new("panel") else { return };
    let folder = run.folder("panel");
    run.start(&["--cwd", folder.to_str().unwrap(), "run something"]);
    let id = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1))["windows"][0]["sessionId"].as_str().unwrap().to_owned();
    let evaluate = |script: &str| run.ask(&json!({"evaluate": {"to": id, "script": script}})).unwrap();

    let offered = evaluate("vcxRun.offer('echo vcx-run-ok'); document.querySelector('#run .ub.primary').click(); vcxRun.open");

    assert_eq!(offered["result"], "true", "{offered}");
    let deadline = Instant::now() + WAIT;
    let mut panel = String::new();
    while !panel.starts_with("Done") {
        assert!(Instant::now() < deadline, "the run never finished: {panel}");
        thread::sleep(POLL);
        panel = serde_json::from_str(evaluate(RUN_PANEL)["result"].as_str().unwrap()).unwrap();
    }
    assert_eq!(panel.trim_end(), "Done \u{b7} exit 0|vcx-run-ok");
}

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() { copy_folder(&path, &target) } else { fs::copy(&path, &target).map(drop).unwrap() }
    }
}

/// The installed page's own mark, read in the page; `none` on the built-in copy.
const PAGE_MARK: &str = "document.querySelector('meta[name=vcx-page]')?.content ?? 'none'";

#[test]
fn retry_template_reads_the_folder_again_and_keeps_the_session_and_unsent_draft() {
    let Some(worker) = rust_worker() else { return eprintln!("skipped: build vcx-worker first") };
    let mut run = Run::on("retry", &worker);
    // Missing at launch, so no file watcher can recover this page on the button's behalf.
    let page = run.root.join("template");
    let settings = run.root.join("config/settings.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    config["template"] = json!(page);
    fs::write(settings, config.to_string()).unwrap();
    run.start(&["--cwd", run.folder("retry").to_str().unwrap(), "keep this turn"]);
    let before = run.wait_for(|r| windows(r).first().is_some_and(|w| drew_turns(w, 1) && w["page"]["notice"].is_string()));
    let id = &windows(&before)[0]["sessionId"];
    let evaluate = |script: &str| run.ask(&json!({"evaluate": {"to": id, "script": script}})).unwrap();
    let click = "document.querySelector('#notice .b-default').click()";

    evaluate(click);
    run.wait_for(|r| windows(r)[0]["page"]["notice"].as_str().is_some_and(|text| text.contains("Could not reload")));
    copy_folder(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../template"), &page);
    let script = page.join("app.js");
    let good = fs::read_to_string(&script).unwrap();
    fs::remove_file(&script).unwrap();
    evaluate(click);
    run.wait_for(|r| windows(r)[0]["page"]["notice"].as_str().is_some_and(|text| text.contains("Could not load app.js")));
    fs::write(script, good + "\nwindow.recovered = true;").unwrap();
    evaluate(&format!("const field = document.getElementById('input'); field.value = 'unsent'; field.dispatchEvent(new Event('input')); {click}"));

    let after = run.wait_for(|r| drew_turns(&windows(r)[0], 1) && windows(r)[0]["page"]["notice"].is_null());
    assert_eq!(&windows(&after)[0]["sessionId"], id);
    // The draft comes back through the worker, which can be after the page drew.
    run.wait_for(|_| evaluate("window.recovered && document.getElementById('input').value === 'unsent'")["result"] == "true");
}

#[test]
fn shows_the_installed_page_and_reloads_it_in_place_when_the_folder_changes() {
    let Some(mut run) = Run::new("page") else { return };
    let page = vcx_config::Homes::under(&run.root).page();
    copy_folder(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../template"), &page);
    let index = fs::read_to_string(page.join("index.html")).unwrap();
    let marked = |mark: &str| index.replacen("<head>", &format!("<head>\n<meta name=\"vcx-page\" content=\"{mark}\">"), 1);
    fs::write(page.join("index.html"), marked("one")).unwrap();
    let folder = run.folder("page");
    run.start(&["--cwd", folder.to_str().unwrap(), "show the page"]);
    let before = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    let id = windows(&before)[0]["sessionId"].as_str().unwrap().to_owned();
    // A page still loading answers no script: that read counts as no mark yet.
    let mark = || -> String { run.ask(&json!({"evaluate": {"to": id, "script": PAGE_MARK}})).and_then(|answer| serde_json::from_str(answer["result"].as_str()?).ok()).unwrap_or_default() };
    let shown = mark();

    fs::write(page.join("index.html"), marked("two")).unwrap();

    let deadline = Instant::now() + WAIT;
    while mark() != "two" {
        assert!(Instant::now() < deadline, "the window never showed the edited page");
        thread::sleep(POLL);
    }
    let after = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    assert_eq!(shown, "one");
    assert_eq!((&after["pid"], &windows(&after)[0]["sessionId"]), (&before["pid"], &windows(&before)[0]["sessionId"]));
}

/// The status bar's progress chip, read in the page; empty while none shows.
const PROGRESS_CHIP: &str = "document.querySelector('[data-chip=progress]:not([data-ghost])')?.textContent ?? ''";

#[test]
fn shows_what_the_agent_waits_on_in_the_status_bar_and_hides_it_once_the_file_goes() {
    let Some(mut run) = Run::new("progress") else { return };
    let folder = run.folder("progress");
    run.start(&["--cwd", folder.to_str().unwrap(), "wait for something"]);
    let report = run.wait_for(|report| windows(report).len() == 1 && windows(report)[0]["progressFile"].is_string() && drew_turns(&windows(report)[0], 1));
    let (id, file) = (windows(&report)[0]["sessionId"].as_str().unwrap().to_owned(), PathBuf::from(windows(&report)[0]["progressFile"].as_str().unwrap()));
    let read = |script: &str| -> String { serde_json::from_str(run.ask(&json!({"evaluate": {"to": id, "script": script}})).unwrap()["result"].as_str().unwrap()).unwrap() };
    let until = |done: &dyn Fn(&str) -> bool| {
        let deadline = Instant::now() + WAIT;
        loop {
            let shown = read(PROGRESS_CHIP);
            if done(&shown) {
                return shown;
            }
            assert!(Instant::now() < deadline, "the progress chip stayed at {shown:?}");
            thread::sleep(POLL);
        }
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    fs::create_dir_all(file.parent().unwrap()).unwrap();

    fs::write(&file, format!("Fetching weights\t{now}\t600\n")).unwrap();
    let shown = until(&|shown| shown.contains("Fetching weights"));
    let timer = "document.querySelector('#status-pill + #status-elapsed').textContent";
    let remaining = read(timer);
    fs::remove_file(&file).unwrap();
    let hidden = until(&|shown| shown.is_empty());

    assert_eq!(shown, "Fetching weights");
    assert!(remaining.ends_with(" min left"), "{remaining}");
    assert_eq!(hidden, "");
    assert_eq!(read(timer), "");
}

/// The status bar's updating chip, read in the page; empty while none shows.
const UPDATE_CHIP: &str = "document.querySelector('[data-chip=update]:not([data-ghost])')?.textContent ?? ''";

#[test]
fn shows_the_update_being_built_in_every_window_and_hides_it_once_the_build_ends() {
    let Some(mut run) = Run::new("update") else { return };
    let folder = run.folder("update");
    let state = run.root.join("update");
    fs::create_dir_all(&state).unwrap();
    run.start(&["--cwd", folder.to_str().unwrap()]);
    let report = run.wait_for(|report| windows(report).len() == 1);
    let id = windows(&report)[0]["sessionId"].as_str().unwrap().to_owned();
    let chip = || -> String { serde_json::from_str(run.ask(&json!({"evaluate": {"to": id, "script": UPDATE_CHIP}})).unwrap()["result"].as_str().unwrap()).unwrap() };
    let until = |done: &dyn Fn(&str) -> bool| {
        let deadline = Instant::now() + WAIT;
        loop {
            let shown = chip();
            if done(&shown) {
                return shown;
            }
            assert!(Instant::now() < deadline, "the updating chip stayed at {shown:?}");
            thread::sleep(POLL);
        }
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();

    fs::write(state.join("building"), format!("{now}\tfix: the task bar\n")).unwrap();
    let shown = until(&|shown| !shown.is_empty());
    fs::remove_file(state.join("building")).unwrap();
    let hidden = until(&|shown| shown.is_empty());

    assert!(shown.contains("fix: the task bar"), "{shown}");
    assert_eq!(hidden, "");
}

/// Each action fold of the transcript: open or not.
const ACTION_FOLDS: &str = "[...document.querySelectorAll('details.action')].map(fold => fold.open).join(',')";

#[test]
fn opens_every_action_on_details_and_folds_them_again_on_focus_without_asking_the_agent() {
    let Some(mut run) = Run::new("details") else { return };
    let folder = run.folder("details");
    run.start(&["--cwd", folder.to_str().unwrap(), "show the details"]);
    let id = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1))["windows"][0]["sessionId"].as_str().unwrap().to_owned();
    let evaluate = |script: &str| -> String { serde_json::from_str(run.ask(&json!({"evaluate": {"to": id, "script": script}})).unwrap()["result"].as_str().unwrap()).unwrap() };
    let command = |text: &str| evaluate(&format!("vcx.post({{type: 'command', text: '{text}'}}); ''"));
    let wait_for_folds = |wanted: bool| -> String {
        let deadline = Instant::now() + WAIT;
        loop {
            let folds = evaluate(ACTION_FOLDS);
            if !folds.is_empty() && folds.split(',').all(|open| open == wanted.to_string()) {
                return folds;
            }
            assert!(Instant::now() < deadline, "the action folds never turned open={wanted}: {folds}");
            thread::sleep(POLL);
        }
    };
    let before = evaluate(ACTION_FOLDS);

    command("/details");
    let opened = wait_for_folds(true);
    command("/focus");
    let folded = wait_for_folds(false);

    let report = run.report().unwrap();
    let actions = opened.split(',').count();
    assert!(before.is_empty(), "a shut block already drew its actions: {before}");
    assert_eq!((opened.matches("true").count(), folded.matches("false").count()), (actions, actions));
    assert!(drew_turns(&windows(&report)[0], 1), "a command reached the agent: {report:#}");
}

/// Control-held mouse events on words of the fixture's answer ("Done with **bold** text."), each at the middle of its
/// word, as WebKit hands a Control-click to the page; the drag's last event is the release.
fn control_mouse(steps: &[(&str, &str)]) -> String {
    let steps: Vec<String> = steps.iter().map(|(kind, word)| format!("['{kind}', '{word}']")).collect();
    format!("(() => {{
        const at = word => {{
            const walker = document.createTreeWalker(document.getElementById('rows'), NodeFilter.SHOW_TEXT);
            for (let node; (node = walker.nextNode());) {{
                const index = node.data.indexOf(word);
                if (index < 0) continue;
                node.parentElement.scrollIntoView({{block: 'center'}});
                const range = document.createRange();
                range.setStart(node, index);
                range.setEnd(node, index + word.length);
                const box = range.getBoundingClientRect();
                return [box.x + box.width / 2, box.y + box.height / 2];
            }}
        }};
        for (const [kind, word] of [{}]) {{
            const [x, y] = at(word);
            document.elementFromPoint(x, y).dispatchEvent(new MouseEvent(kind, {{bubbles: true, cancelable: true, ctrlKey: true, button: 0, clientX: x, clientY: y}}));
        }}
        return '';
    }})()", steps.join(", "))
}

const LAST_PROMPT: &str = "[...document.querySelectorAll('.row[data-kind=\"user\"] .message')].pop()?.innerText ?? ''";

fn asked_after_control(name: &str, steps: &[(&str, &str)]) -> Option<String> {
    let mut run = Run::new(name)?;
    let folder = run.folder(name);
    run.start(&["--cwd", folder.to_str().unwrap(), "explain the answer"]);
    let id = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1))["windows"][0]["sessionId"].as_str().unwrap().to_owned();
    let evaluate = |script: &str| -> String { serde_json::from_str(run.ask(&json!({"evaluate": {"to": id, "script": script}})).unwrap()["result"].as_str().unwrap()).unwrap() };

    evaluate(&control_mouse(steps));

    run.wait_for(|report| drew_turns(&windows(report)[0], 2));
    Some(evaluate(LAST_PROMPT))
}

#[test]
fn asks_the_agent_to_define_the_word_control_clicked_in_the_answer() {
    let Some(asked) = asked_after_control("define", &[("mousedown", "Done"), ("mouseup", "Done")]) else { return };

    assert!(asked == "Define \"Done\" as used here, in at most 3 short lines.", "{asked}");
}

#[test]
fn asks_about_every_word_a_control_drag_crosses() {
    let Some(asked) = asked_after_control("definedrag", &[("mousedown", "Done"), ("mousemove", "bold"), ("mouseup", "bold")]) else { return };

    assert!(asked == "Define \"Done with bold\" as used here, in at most 3 short lines.", "{asked}");
}

#[test]
fn closes_the_front_session_on_command_q_and_offers_the_file_menu() {
    let Some(mut run) = Run::new("menus") else { return };
    run.start(&[]);

    let menus = run.wait_for(|report| report["menus"].is_array())["menus"].clone();

    let items = |title: &str| menus.as_array().unwrap().iter().find(|menu| menu["title"] == title).map(|menu| menu["items"].as_array().unwrap().clone()).unwrap_or_default();
    let application = menus[0]["items"].as_array().unwrap();
    let on_q: Vec<&Value> = application.iter().filter(|item| item["key"] == "q").collect();
    assert_eq!(on_q, [&json!({"title": "Close Session", "key": "q", "action": "closeWindow:"})], "{menus}");
    let on_k: Vec<&Value> = application.iter().filter(|item| item["key"] == "k").collect();
    assert_eq!(on_k, [&json!({"title": "Close Session", "key": "k", "action": "closeNow:", "hidden": true})], "{menus}");
    assert_eq!(application[0], json!({"title": "About Vibe Code X", "key": "", "action": "orderFrontStandardAboutPanel:"}), "{menus}");
    assert!(application.iter().all(|item| item["action"] != "terminate:"), "{menus}");
    let file = items("File");
    let file: Vec<(&str, &str)> = file.iter().map(|item| (item["title"].as_str().unwrap(), item["action"].as_str().unwrap())).collect();
    assert_eq!(file, [("New Window", "newWindow:"), ("Open Project…", "openProject:"), ("Close Window", "detachWindow:")]);
    // AppKit appends items of its own (Emoji & Symbols) to an Edit menu: Find follows the last of the app's.
    let edit = items("Edit");
    assert_eq!(edit.iter().skip_while(|item| item["title"] != "Select All").nth(1), Some(&json!({"title": "Find", "key": "f", "action": "toggleFind:"})), "{menus}");
}

#[test]
fn opens_the_find_bar_from_the_edit_menu_and_closes_it_from_there_again() {
    let Some(mut run) = Run::new("find") else { return };
    let folder = run.folder("find");
    run.start(&["--cwd", folder.to_str().unwrap(), "find me"]);
    let id = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1))["windows"][0]["sessionId"].as_str().unwrap().to_owned();
    let hidden = || run.ask(&json!({"evaluate": {"to": id, "script": "document.getElementById('find').hidden"}})).unwrap()["result"].clone();
    let until = |wanted: &str| {
        let deadline = Instant::now() + WAIT;
        while hidden() != wanted {
            assert!(Instant::now() < deadline, "the find bar's hidden never became {wanted}");
            thread::sleep(POLL);
        }
    };
    until("true");

    let pressed = run.ask(&json!({"menu": {"title": "Find"}}));

    assert_eq!(pressed, Some(json!({"pressed": "Find"})));
    until("false");
    run.ask(&json!({"menu": {"title": "Find"}}));
    until("true");
}

#[test]
fn says_no_window_is_open_when_no_app_runs() {
    let Some(run) = Run::new("none") else { return };

    let listed = run.cli(&["--sessions"]);
    let sent = run.cli(&["--send", "anyone", "hello"]);

    assert_eq!(text(&listed).trim(), "No VCX Rust window is open.");
    assert!(!sent.status.success() && text(&sent).contains("No VCX Rust app is running."), "{}", text(&sent));
}

#[test]
fn delivers_a_message_from_one_window_to_another_naming_its_sender() {
    let Some(mut run) = Run::new("send") else { return };
    let (sender, receiver) = (run.folder("sender"), run.folder("receiver"));
    run.start(&["--cwd", sender.to_str().unwrap(), "sender window"]);
    let to = open(&run, &receiver, "receiver window");
    let from = run.wait_for(|report| windows(report).len() == 2 && windows(report).iter().all(|window| drew_turns(window, 1)))["windows"][0]["sessionId"].as_str().unwrap().to_owned();

    let sent = run.cli(&["--send", &to[..8], "--from", &from, "are", "you", "done?"]);

    assert!(sent.status.success(), "{}", text(&sent));
    let report = run.wait_for(|report| windows(report).iter().any(|window| window["sessionId"] == to.as_str() && drew_turns(window, 2)));
    let window = windows(&report).iter().find(|window| window["sessionId"] == to.as_str()).unwrap();
    let message = window["page"]["rows"].as_array().unwrap().iter().rfind(|row| row["kind"] == "user").unwrap()["text"].as_str().unwrap();
    assert!(message.contains("sender window") && message.contains("are you done?"), "{message}");
}

#[test]
fn links_live_sessions_only_shows_the_host_and_routes_questions_and_reports() {
    let worker = rust_worker().expect("build vcx-worker before running linked session checks");
    let mut run = Run::on("linked", &worker);
    let (project, worktree) = (run.folder("sweep"), run.folder("worktree"));
    run.start(&["--cwd", project.to_str().unwrap(), "S14 sweep"]);
    let source = open(&run, &worktree, "fixture:approve");
    let before = run.wait_for(|report| windows(report).iter().any(|win| win["sessionId"] == source && win["state"] == "waiting"));
    let host = windows(&before).iter().find(|win| win["sessionId"] != source).unwrap()["sessionId"].as_str().unwrap();
    let socket = PathBuf::from(windows(&before).iter().find(|win| win["sessionId"] == source).unwrap()["socket"].as_str().unwrap());
    let pid = || Client::connect(&socket, |_| {}).unwrap().hello().unwrap().pid;
    let original_pid = pid();

    let linked = run.cli(&["--link-session", &source, host]);
    let started = run.cli(&["--start-linked", host, worktree.to_str().unwrap(), "fixture:echo", "independent work"]);
    assert!(linked.status.success() && started.status.success(), "{} {}", text(&linked), text(&started));
    let page = |run: &Run, script: &str| run.ask(&json!({"evaluate": {"to": host, "script": script}}))
        .and_then(|answer| answer["result"].as_str().map(str::to_owned));
    let has_approval = "!document.querySelector('#permission').hidden";
    run.wait_for(|report| windows(report).len() == 1 && page(&run, has_approval).as_deref() == Some("true"));
    assert_eq!(pid(), original_pid);

    run.kill_app();
    run.start(&[]);
    let restored = run.wait_for(|report| windows(report).len() == 1 && page(&run, has_approval).as_deref() == Some("true"));
    assert_eq!(windows(&restored)[0]["sessionId"], host);
    assert_eq!(pid(), original_pid);
    let listed = run.cli(&["--linked-sessions", host]);
    assert_eq!(serde_json::from_slice::<Vec<Value>>(&listed.stdout).unwrap().len(), 2);

    page(&run, "document.querySelector('#permission button[data-decision=accept]').click(), true");
    let reports = "[...document.querySelectorAll('[data-kind=linked] .prose')].map(node => node.textContent).join(' ')";
    run.wait_for(|_| page(&run, reports).is_some_and(|text| text.contains("approved") && text.contains("independent work")));
    assert_eq!(page(&run, "document.querySelectorAll('#session-steps-list li').length").as_deref(), Some("2"));
    assert_eq!(pid(), original_pid);
}

#[test]
fn links_an_existing_claude_session_and_delivers_follow_ups_to_it() {
    let worker = rust_worker().expect("build vcx-worker before running linked session checks");
    let mut run = Run::on("linked-claude", &worker);
    let folder = run.folder("project");
    run.start(&["--cwd", folder.to_str().unwrap(), "S14 sweep"]);
    let host = windows(&run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1)))[0]["sessionId"].as_str().unwrap().to_owned();

    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/native_peer.py").canonicalize().unwrap();
    let command = run.root.join("claude.json");
    fs::write(&command, json!(["/usr/bin/python3", fixture, "claude", "--echo-prompt"]).to_string()).unwrap();
    let settings = json!({"worker": worker, "workerArguments": ["--runtime-test", "--runtime-fixture-command", command, "--runtime-fixture-provider", "claude"]});
    fs::write(run.root.join("config/settings.json"), settings.to_string()).unwrap();
    let task = "```session-tasks\n[{\"id\":\"verified\",\"title\":\"Confirmed Claude work\",\"status\":\"done\"}]\n```";
    let source = open(&run, &folder, &format!("Original Claude prompt\n\n{task}"));
    let find_source = |report: &Value| windows(report).iter().find(|win| win["sessionId"] == source).cloned();
    let before = find_source(&run.wait_for(|report| find_source(report).is_some_and(|win| drew_turns(&win, 1)))).unwrap();

    assert!(run.cli(&["--link-session", &source, &host]).status.success());
    run.wait_for(|report| windows(report).len() == 1 && kinds(&windows(report)[0]).contains(&"linked"));
    let counts = |expected: &str| {
        let script = format!("(document.querySelector('[data-chip=agents]:not([data-ghost])')?.textContent || '') === {}", json!(expected));
        run.ask(&json!({"evaluate": {"to": host, "script": script}})).is_some_and(|value| value["result"] == "true")
    };
    run.wait_for(|_| counts("1 Claude, 1 GPT"));
    let task = run.ask(&json!({"evaluate": {"to": host, "script": "document.querySelector('#session-steps-list li[data-status=done]')?.textContent"}})).unwrap();
    assert!(task["result"].as_str().is_some_and(|text| text.contains("Confirmed Claude work")), "{task}");
    let panel: Vec<Value> = serde_json::from_slice(&run.cli(&["--tasks", &host]).stdout).unwrap();
    let linked = panel.iter().find(|task| task["id"] == "verified").unwrap_or_else(|| panic!("{panel:?}"));
    assert_eq!((&linked["status"], &linked["source"]["sessionId"], &linked["source"]["linked"]), (&json!("done"), &json!(source), &json!(true)));
    assert!(run.cli(&["--send", &source, "--from", &host, "Follow up"]).status.success());
    run.wait_for(|report| windows(report)[0]["page"]["rows"].as_array().is_some_and(|rows| {
        rows.iter().any(|row| row["kind"] == "linked" && row["text"].as_str().is_some_and(|text| text.contains("Follow up")))
    }));
    // The full transcript can be opened again when needed.
    assert!(run.cli(&["--unlink-session", &source]).status.success());
    let after = find_source(&run.wait_for(|report| find_source(report).is_some_and(|win| drew_turns(&win, 2)))).unwrap();

    run.wait_for(|_| counts(""));
    run.wait_for(|_| serde_json::from_slice::<Vec<Value>>(&run.cli(&["--tasks", &host]).stdout).is_ok_and(|panel| panel.iter().all(|task| task["id"] != "verified")));
    assert_eq!(after["threadId"], before["threadId"]);
    assert_eq!(after["socket"], before["socket"]);
    assert!(after["page"]["rows"].to_string().contains("Follow up"));
}

#[test]
fn prints_a_window_tasks_panel_in_its_order_todo_before_done() {
    let worker = rust_worker().expect("build vcx-worker before running task panel checks");
    let mut run = Run::on("tasks", &worker);
    let folder = run.folder("project");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/native_peer.py").canonicalize().unwrap();
    let command = run.root.join("claude.json");
    fs::write(&command, json!(["/usr/bin/python3", fixture, "claude", "--echo-prompt"]).to_string()).unwrap();
    let settings = json!({"worker": worker, "workerArguments": ["--runtime-test", "--runtime-fixture-command", command, "--runtime-fixture-provider", "claude"]});
    fs::write(run.root.join("config/settings.json"), settings.to_string()).unwrap();
    let tasks = r#"[{"id":"built","title":"Build it","status":"done"},{"id":"ship","title":"Ship it","status":"todo","next":"Ship the build?"}]"#;
    run.start(&["--cwd", folder.to_str().unwrap(), &format!("Plan\n\n```session-tasks\n{tasks}\n```")]);
    let window = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1))["windows"][0].clone();
    let id = window["sessionId"].as_str().unwrap();

    let listed = run.cli(&["--tasks", &id[..8]]);

    let panel: Vec<Value> = serde_json::from_slice(&listed.stdout).unwrap_or_else(|_| panic!("{}", text(&listed)));
    let shown: Vec<(&Value, &Value, &Value)> = panel.iter().map(|task| (&task["id"], &task["status"], &task["next"])).collect();
    assert_eq!(shown, [(&json!("ship"), &json!("todo"), &json!("Ship the build?")), (&json!("built"), &json!("done"), &Value::Null)]);
    assert_eq!((&panel[0]["source"]["sessionId"], &panel[0]["source"]["linked"]), (&json!(id), &json!(false)));
}

#[test]
fn moves_a_window_to_another_folder() {
    let Some(mut run) = Run::new("setdir") else { return };
    let (before, after) = (run.folder("before"), run.folder("after"));
    run.start(&["--cwd", before.to_str().unwrap(), "move me"]);
    let id = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1))["windows"][0]["sessionId"].as_str().unwrap().to_owned();

    let moved = run.cli(&["--set-dir", &id, after.to_str().unwrap()]);

    assert!(moved.status.success(), "{}", text(&moved));
    run.wait_for(|report| windows(report)[0]["cwd"] == after.to_str().unwrap());
    let deadline = Instant::now() + WAIT;
    while !fs::read_to_string(run.root.join("state/windows.json")).unwrap_or_default().contains(after.to_str().unwrap()) {
        assert!(Instant::now() < deadline, "the new folder was never saved");
        thread::sleep(POLL);
    }
}

#[test]
fn shows_each_window_its_task_else_its_first_prompt_and_marks_its_own_card_current() {
    let Some(mut run) = Run::new("tasks") else { return };
    let folder = run.folder("tasked");
    run.start(&["--cwd", folder.to_str().unwrap(), "give me a task"]);
    let report = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1) && windows(report)[0]["taskFile"].is_string());
    let task_file = PathBuf::from(windows(&report)[0]["taskFile"].as_str().unwrap());
    // A worker with no Fleet folder handed in gives the session a temporary one of its own (Swift `Session.fleetContextFile`).
    let own = task_file.parent().and_then(Path::file_name).is_some_and(|folder| folder.to_string_lossy().starts_with("vcx-fleet-"));
    assert!(own && !task_file.exists(), "{} is not this session's own new task file", task_file.display());
    let card_reads = |report: &Value, words: &str| windows(report)[0]["page"]["tasks"][0]["text"].as_str().is_some_and(|text| text.contains(words));
    let untasked = run.wait_for(|report| card_reads(report, "give task"));
    assert_eq!(windows(&untasked)[0]["page"]["tasks"].as_array().map(Vec::len), Some(1), "a window whose agent wrote no task still has its card");

    fs::write(&task_file, "Add a task bar to VCX\n").unwrap();

    // The card is named by the goal's first words.
    let report = run.wait_for(|report| card_reads(report, "Add a task"));
    fs::remove_file(&task_file).unwrap();
    let card = &windows(&report)[0]["page"]["tasks"][0];
    assert_eq!(card["text"], "Add a task", "{card}");
    assert_eq!((card["state"].as_str(), card["current"].as_bool()), (Some("ready"), Some(true)), "an idle session with no prompt open is ready, done or not");
}

#[test]
fn focuses_the_session_named_by_an_id_in_an_answer() {
    let Some(worker) = rust_worker() else {
        return eprintln!("skipped: build vcx-worker to run the session-link test");
    };
    let mut run = Run::on("sessionlink", &worker);
    let (target, source) = (run.folder("target"), run.folder("source"));
    run.start(&["--cwd", target.to_str().unwrap(), "stay open"]);
    let report = run.wait_for(|report| windows(report).iter().any(|window| drew_turns(window, 1)));
    let target = windows(&report)[0]["sessionId"].as_str().unwrap();
    let short = target.split('-').next().unwrap();
    let lower = short.to_ascii_lowercase();
    let source = open(&run, &source, &format!("fixture:echo {short} `{lower}` {target} x{short} [web {short}](https://example.com/)"));
    let presence = run.root.join(format!("state/fleet/{}.json", report["pid"]));
    let focused = |id: &str| fs::read_to_string(&presence).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).is_some_and(|record| record["sessionId"] == id);
    run.wait_for(|report| windows(report).iter().any(|window| window["sessionId"] == source && drew_turns(window, 1)));
    post_focus(&source);
    run.wait_for(|_| focused(&source));

    let script = "(() => { const links = [...document.querySelectorAll('.prose a[data-session-id]')]; links[1]?.click(); return links.map(link => link.textContent); })()";
    let clicked = run.ask(&json!({"evaluate": {"to": source, "script": script}})).unwrap();

    assert_eq!(serde_json::from_str::<Value>(clicked["result"].as_str().unwrap()).unwrap(), json!([short, lower, target]));
    let after = run.wait_for(|_| focused(target));
    assert_eq!(windows(&after).len(), 2);
}

#[test]
fn keeps_the_session_of_a_closed_window_running_and_brings_it_back_from_its_task_card() {
    let Some(mut run) = Run::new("detach") else { return };
    let (kept, closed) = (run.folder("kept"), run.folder("closed"));
    run.start(&["--cwd", kept.to_str().unwrap(), "stay open"]);
    let gone = open(&run, &closed, "close my window");
    let report = run.wait_for(|report| windows(report).len() == 2 && windows(report).iter().all(|window| drew_turns(window, 1)));
    let socket = PathBuf::from(windows(&report).iter().find(|window| window["sessionId"] == json!(gone)).unwrap()["socket"].as_str().unwrap());
    let presence = run.root.join(format!("state/fleet/{}.json", report["pid"]));
    post_focus(&gone);
    let deadline = Instant::now() + WAIT;
    while !fs::read_to_string(&presence).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).is_some_and(|record| record["sessionId"] == json!(gone)) {
        assert!(Instant::now() < deadline, "the window to close never came to the front");
        thread::sleep(POLL);
    }

    let pressed = run.ask(&json!({"menu": {"title": "Close Window"}}));
    let card = |report: &Value| windows(report).first().and_then(|window| window["page"]["tasks"].as_array().cloned()).unwrap_or_default().into_iter().find(|card| card["state"] == "detached");
    let listed = run.wait_for(|report| windows(report).len() == 1 && card(report).is_some());
    // Past the worker's idle grace: a worker whose session had ended would have stopped listening by now.
    thread::sleep(HELD_FOR);
    let listening = std::os::unix::net::UnixStream::connect(&socket).is_ok();
    let saved = fs::read_to_string(run.root.join("state/windows.json")).unwrap();
    run.ask(&json!({"evaluate": {"to": windows(&listed)[0]["sessionId"], "script": format!("document.querySelector('#tasks .card[data-id=\"{gone}\"]').click(), true")}}));
    let back = run.wait_for(|report| windows(report).iter().any(|window| window["sessionId"] == json!(gone) && drew_turns(window, 1)));

    assert_eq!(pressed, Some(json!({"pressed": "Close Window"})));
    assert!(listening, "the closed window's worker stopped");
    assert!(saved.contains("\"detached\""), "the detached session is not saved for the next launch: {saved}");
    assert_eq!(windows(&back).len(), 2, "{back:#}");
}

#[test]
fn drops_a_closed_window_from_the_other_task_bars_without_waiting_for_the_tick() {
    // Under the 2 s task tick, so only the close itself can have redrawn the bar.
    const REDRAWN_WITHIN: Duration = Duration::from_millis(1200);
    let Some(mut run) = Run::new("taskclose") else { return };
    let (kept, closed) = (run.folder("kept"), run.folder("closed"));
    run.start(&["--cwd", kept.to_str().unwrap(), "stay open"]);
    let gone = open(&run, &closed, "close me");
    let cards = |window: &Value| window["page"]["tasks"].as_array().map_or(0, Vec::len);
    run.wait_for(|report| windows(report).len() == 2 && windows(report).iter().all(|window| cards(window) == 2));

    let asked = run.ask(&json!({"close": {"to": gone}})).unwrap();

    let deadline = Instant::now() + REDRAWN_WITHIN;
    let mut last = Value::Null;
    while Instant::now() < deadline {
        last = run.report().unwrap_or(Value::Null);
        if windows(&last).len() == 1 && cards(&windows(&last)[0]) == 1 {
            break;
        }
        thread::sleep(POLL);
    }
    assert_eq!(asked["closed"], json!(true));
    assert_eq!(windows(&last).iter().map(cards).collect::<Vec<_>>(), [1], "{last:#}");
}

#[test]
fn turns_the_task_card_to_working_as_a_prompt_is_sent_without_waiting_for_the_tick() {
    // Under the 2 s task tick, so only the state change itself can have redrawn the card.
    const REDRAWN_WITHIN: Duration = Duration::from_millis(1200);
    let Some(mut run) = Run::new("taskstate") else { return };
    let folder = run.folder("asked");
    run.start(&["--cwd", folder.to_str().unwrap(), "first turn"]);
    let state = |report: &Value| windows(report).first().and_then(|window| window["page"]["tasks"][0]["state"].as_str()).map(str::to_owned);
    let id = run.wait_for(|report| drew_turns(&windows(report)[0], 1) && state(report).as_deref() == Some("ready"))["windows"][0]["sessionId"].as_str().unwrap().to_owned();

    let sent = run.ask(&json!({"send": {"to": id, "from": id, "text": "fixture:hold"}})).unwrap();

    let deadline = Instant::now() + REDRAWN_WITHIN;
    let mut last = Value::Null;
    while Instant::now() < deadline {
        last = run.report().unwrap_or(Value::Null);
        if state(&last).as_deref() == Some("working") {
            break;
        }
        thread::sleep(POLL);
    }
    assert!(sent.get("error").is_none(), "{sent}");
    assert_eq!(state(&last).as_deref(), Some("working"), "{last:#}");
}

#[test]
fn gives_a_page_reloaded_by_a_page_install_its_sessions_list_again() {
    let Some(mut run) = Run::new("taskreload") else { return };
    let page = vcx_config::Homes::under(&run.root).page();
    let template = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../template");
    fs::create_dir_all(page.parent().unwrap()).unwrap();
    assert!(Command::new("cp").arg("-R").arg(&template).arg(&page).status().unwrap().success());
    let folder = run.folder("reloaded");
    run.start(&["--cwd", folder.to_str().unwrap(), "keep my card"]);
    let cards = |report: &Value| windows(report).first().and_then(|window| window["page"]["tasks"].as_array()).map_or(0, Vec::len);
    let id = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1) && cards(report) == 1)["windows"][0]["sessionId"].as_str().unwrap().to_owned();
    let script = page.join("chrome.js");

    fs::write(&script, fs::read_to_string(&script).unwrap() + "\nwindow.reloadedByTest = true;\n").unwrap();

    let reloaded = || run.ask(&json!({"evaluate": {"to": id, "script": "String(window.reloadedByTest === true)"}})).is_some_and(|answer| answer["result"].as_str().is_some_and(|result| result.contains("true")));
    let deadline = Instant::now() + WAIT;
    while !reloaded() {
        assert!(Instant::now() < deadline, "the page never reloaded after its script changed");
        thread::sleep(POLL);
    }
    run.wait_for(|report| cards(report) == 1);
}

#[test]
fn holds_a_page_edit_while_the_agent_works_and_keeps_the_page_on_screen() {
    let script = PathBuf::from(format!("/tmp/vcx-rust-{}-holdpage.py", std::process::id()));
    fs::write(&script, REFUSING_WORKER).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(EXECUTABLE)).unwrap();
    let mut run = Run::on("holdpage", &script);
    let mut settings: Value = serde_json::from_str(&fs::read_to_string(run.root.join("config/settings.json")).unwrap()).unwrap();
    settings["workerArguments"] = json!([json!({"busy": true}).to_string()]);
    fs::write(run.root.join("config/settings.json"), settings.to_string()).unwrap();
    let page = vcx_config::Homes::under(&run.root).page();
    copy_folder(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../template"), &page);
    let folder = run.folder("holdpage");
    run.start(&["--cwd", folder.to_str().unwrap()]);
    let id = run.wait_for(|report| windows(report).len() == 1 && windows(report)[0]["state"] == "working")["windows"][0]["sessionId"].as_str().unwrap().to_owned();
    let page_script = page.join("chrome.js");

    fs::write(&page_script, fs::read_to_string(&page_script).unwrap() + "\nwindow.reloadedByTest = true;\n").unwrap();

    run.wait_for(|report| windows(report)[0]["pageDue"] == true);
    thread::sleep(HELD_FOR);
    let reloaded = run.ask(&json!({"evaluate": {"to": id, "script": "String(window.reloadedByTest === true)"}})).unwrap();
    let still_due = windows(&run.report().unwrap())[0]["pageDue"].clone();
    let _ = fs::remove_file(&script);
    assert!(reloaded["result"].as_str().unwrap().contains("false"), "{reloaded}");
    assert_eq!(still_due, json!(true));
}

#[test]
fn ends_its_sessions_and_clears_its_list_when_asked_to_quit() {
    let Some(mut run) = Run::new("quit") else { return };
    let folder = run.folder("quit");
    run.start(&["--cwd", folder.to_str().unwrap(), "then quit"]);
    run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));

    run.ask(&json!({"quit": {}}));

    assert!(run.wait_for_exit(), "the app did not end");
    assert_eq!(fs::read_to_string(run.root.join("state/windows.json")).unwrap().trim(), "[]");
    assert!(!run.root.join("state/control.sock").exists());
}

/// A worker that holds its sessions in state `{state}` and refuses to close any, as one that cannot save the
/// conversation does.
const REFUSING_WORKER: &str = r#"#!/usr/bin/python3
import json, os, socket, sys, threading
path = sys.argv[sys.argv.index('--runtime-worker') + 1]
server = socket.socket(socket.AF_UNIX)
server.bind(path)
os.chmod(path, 0o600)
server.listen()
def answer(request):
    method, params = request.get('method'), request.get('params', {})
    if method == 'hello':
        return {'result': {'protocol': 1, 'build': 'refusing', 'pid': os.getpid()}}
    if method == 'attach':
        return {'result': {'sessionId': params['sessionId'], 'lease': 'L', 'revision': 1, 'state': {'cwd': params['cwd'], 'ready': True, **json.loads(sys.argv[-1])}}}
    if method == 'perform' and params.get('action') == 'close':
        return {'error': {'code': 'actionFailed', 'message': 'Could not save the current conversation.'}}
    return {'result': {}}
def serve(connection):
    for line in connection.makefile():
        request = json.loads(line)
        connection.sendall((json.dumps({**answer(request), 'id': request['id']}) + '\n').encode())
while True:
    threading.Thread(target=serve, args=(server.accept()[0],), daemon=True).start()
"#;

fn refusing_worker(name: &str, state: Value) -> (Run, PathBuf) {
    let script = PathBuf::from(format!("/tmp/vcx-rust-{}-{name}.py", std::process::id()));
    fs::write(&script, REFUSING_WORKER).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(EXECUTABLE)).unwrap();
    let run = Run::on(name, &script);
    let mut settings: Value = serde_json::from_str(&fs::read_to_string(run.root.join("config/settings.json")).unwrap()).unwrap();
    settings["workerArguments"] = json!([state.to_string()]);
    fs::write(run.root.join("config/settings.json"), settings.to_string()).unwrap();
    (run, script)
}

fn on_refusing_worker(name: &str, state: Value) -> (Run, PathBuf) {
    let (mut run, script) = refusing_worker(name, state);
    let folder = run.folder(name);
    run.start(&["--cwd", folder.to_str().unwrap()]);
    (run, script)
}

#[test]
fn keeps_the_caret_where_the_user_types_while_retrying_a_scroll_restore() {
    let (mut run, worker) = refusing_worker("caret", json!({"draft": [{"type": "text", "text": "abc"}], "draftGeneration": 7}));
    let homes = vcx_config::Homes::under(&run.root);
    let id = "caret-test";
    let saved = json!([{"sessionId": id, "recordID": id, "cwd": run.folder("caret"), "socket": homes.runtime().join("caret.sock"),
        "scroll": {"row": "no-longer-drawn", "offset": 0, "selection": [1, 1], "draftLength": 3}}]);
    fs::create_dir_all(homes.runtime()).unwrap();
    fs::set_permissions(homes.runtime(), fs::Permissions::from_mode(PRIVATE_FOLDER)).unwrap();
    fs::write(homes.windows(), saved.to_string()).unwrap();
    run.start(&[]);
    let page = |script: &str| run.ask(&json!({"evaluate": {"to": id, "script": script}})).and_then(|answer| answer["result"].as_str().map(str::to_owned));
    let caret = || page("document.getElementById('input').selectionStart");
    run.wait_for(|_| caret().as_deref() == Some("1"));
    let _ = fs::remove_file(worker);

    let typed = page("(() => { const i = document.getElementById('input'); i.focus(); return document.execCommand('insertText', false, 'X'); })()");
    assert_eq!(typed.as_deref(), Some("true"));
    assert_eq!(caret().as_deref(), Some("2"));
    page("(() => { document.addEventListener('vcx:reading', () => { window.retriedAnchor = true; }, { once: true }); vcx.receive({ type: 'patch', serial: 1000, meta: { ready: true } }); return true; })()");
    run.wait_for(|_| page("window.retriedAnchor === true").as_deref() == Some("true"));

    assert_eq!(caret().as_deref(), Some("2"));
}

#[test]
fn closes_the_callers_own_window_once_its_turn_is_over() {
    let Some(mut run) = Run::new("ownclose") else { return };
    let folder = run.folder("own");
    run.start(&["--cwd", folder.to_str().unwrap(), "close yourself"]);
    let report = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1) && windows(report)[0]["threadId"].is_string());
    let (id, thread) = (windows(&report)[0]["sessionId"].clone(), windows(&report)[0]["threadId"].clone());

    let asked = run.ask(&json!({"close": {"to": "self", "threads": [thread]}})).unwrap();

    assert_eq!(asked["closed"], json!(true), "{asked}");
    run.wait_for(|report| !windows(report).iter().any(|window| window["sessionId"] == id));
}

#[test]
fn keeps_the_callers_own_window_open_while_it_holds_a_draft_and_refuses_another_with_one() {
    let (run, script) = on_refusing_worker("draft", json!({"threadID": "codex:T", "draft": [{"type": "text", "text": "unsent"}]}));
    let report = run.wait_for(|report| windows(report).len() == 1 && windows(report)[0]["threadId"] == "codex:T");
    let id = windows(&report)[0]["sessionId"].clone();

    let own = run.ask(&json!({"close": {"to": id, "threads": ["codex:T"]}})).unwrap();
    let drafted = run.ask(&json!({"close": {"to": id}})).unwrap();

    let _ = fs::remove_file(&script);
    assert_eq!((own["closed"].as_bool(), own["closing"].as_bool()), (Some(false), Some(true)), "{own}");
    assert!(drafted["error"].as_str().unwrap().ends_with("stays open: the composer holds a draft."), "{drafted}");
    assert_eq!(windows(&run.report().unwrap()).len(), 1);
}

#[test]
fn refuses_to_close_a_window_whose_agent_waits_on_a_permission() {
    let (run, script) = on_refusing_worker("permission", json!({"permissions": [{"id": "P"}]}));
    let report = run.wait_for(|report| windows(report).len() == 1);

    let asked = run.ask(&json!({"close": {"to": windows(&report)[0]["sessionId"]}})).unwrap();

    let _ = fs::remove_file(&script);
    assert!(asked["error"].as_str().unwrap().ends_with("stays open: a decision is pending."), "{asked}");
}

#[test]
fn closes_a_window_whose_connection_failed() {
    let (run, script) = on_refusing_worker("failed", json!({"ready": false, "status": "Connection failed"}));
    let report = run.wait_for(|report| windows(report).len() == 1);

    let asked = run.ask(&json!({"close": {"to": windows(&report)[0]["sessionId"]}})).unwrap();

    let _ = fs::remove_file(&script);
    assert_eq!(asked["closed"], json!(true), "{asked}");
}

#[test]
fn keeps_a_window_whose_worker_cannot_save_its_session_and_says_why() {
    let (run, script) = on_refusing_worker("refusing", json!({}));
    let report = run.wait_for(|report| windows(report).len() == 1);
    let id = windows(&report)[0]["sessionId"].clone();

    let asked = run.ask(&json!({"close": {"to": id}}));

    let report = run.wait_for(|report| windows(report).len() == 1 && windows(report)[0]["page"]["notice"].as_str().is_some_and(|notice| notice.starts_with("Cannot close")));
    let _ = fs::remove_file(&script);
    assert_eq!(asked.unwrap()["closed"], json!(true));
    assert_eq!(windows(&report)[0]["sessionId"], id);
    assert_eq!(windows(&report)[0]["page"]["notice"], json!("Cannot close before saving the draft: Could not save the current conversation."));
}

/// What the Dock's Quit and a logout send: a quit Apple event, which AppKit turns into `terminate:`.
fn send_quit_event(pid: u32) {
    let script = format!("ObjC.import('AppKit'); const app = $.NSRunningApplication.runningApplicationWithProcessIdentifier({pid}); app.isNil() ? 'unlisted' : String(app.terminate)");
    // Under load the app answers its socket before it is listed as a running application, which the Dock needs too.
    let deadline = Instant::now() + WAIT;
    let sent = loop {
        let sent = Command::new("osascript").args(["-l", "JavaScript", "-e", &script]).output().unwrap();
        if String::from_utf8_lossy(&sent.stdout).trim() != "unlisted" || Instant::now() > deadline {
            break sent;
        }
        thread::sleep(POLL);
    };
    assert_eq!(String::from_utf8_lossy(&sent.stdout).trim(), "true", "the quit event was not sent: {}", String::from_utf8_lossy(&sent.stderr));
}

#[test]
fn leaves_its_sessions_running_and_keeps_its_windows_for_the_next_launch_when_quit_from_the_dock_or_at_logout() {
    let Some(mut run) = Run::new("dockquit") else { return };
    let folder = run.folder("dockquit");
    run.start(&["--cwd", folder.to_str().unwrap(), "then quit from the dock"]);
    let report = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    let (id, socket) = (windows(&report)[0]["sessionId"].as_str().unwrap().to_owned(), PathBuf::from(windows(&report)[0]["socket"].as_str().unwrap()));

    send_quit_event(run.app.as_ref().unwrap().id());

    assert!(run.wait_for_exit(), "the app did not end");
    assert!(fs::read_to_string(run.root.join("state/windows.json")).unwrap().contains(&id), "the window is not kept for the next launch");
    assert!(std::os::unix::net::UnixStream::connect(&socket).is_ok(), "the session's worker ended with the app");
    assert!(!run.root.join("state/control.sock").exists());
}

#[test]
fn reads_its_settings_file_and_says_what_is_wrong_in_it() {
    let Some(mut run) = Run::new("settings") else { return };
    let folder = run.folder("settings");
    let mut settings: Value = serde_json::from_str(&fs::read_to_string(run.root.join("config/settings.json")).unwrap()).unwrap();
    settings["windowSize"] = json!([1040, 600]);
    settings["template"] = json!(run.root.join("no-such-template"));
    fs::write(run.root.join("config/settings.json"), settings.to_string()).unwrap();

    run.start(&["--cwd", folder.to_str().unwrap()]);

    let report = run.wait_for(|report| windows(report).len() == 1 && windows(report)[0]["page"]["notice"].is_string());
    assert_eq!(windows(&report)[0]["frame"].as_array().unwrap()[2..], [json!(1040.0), json!(600.0)]);
    assert!(windows(&report)[0]["page"]["notice"].as_str().unwrap().contains("built-in template"), "{:#}", windows(&report)[0]["page"]);
}

#[test]
fn hands_print_mode_to_the_background_runner_with_its_own_homes() {
    let Some(run) = Run::new("print") else { return };
    let runner = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../background.py");

    let printed = run.command().env("VCX_RUST_BACKGROUND", runner).args(["-p", "--help"]).output().unwrap();

    assert!(printed.status.success() && text(&printed).contains("usage: vcx -p"), "{}", text(&printed));
}

/// The measure the design rests on: thirteen windows in one process, two turns each, with the threads, memory and
/// delay from a worker revision to the page drawing it. Run with `--ignored --nocapture`.
#[test]
#[ignore = "a measure, not a check: about a minute of thirteen sessions"]
fn measures_thirteen_windows_in_one_process() {
    let Some(mut run) = Run::new("thirteen") else { return };
    let folders: Vec<PathBuf> = (0..THIRTEEN).map(|index| run.folder(&format!("window-{index}"))).collect();
    run.start(&[]);
    let idle = run.report().unwrap();
    let ids: Vec<String> = folders.iter().map(|folder| open(&run, folder, "first round")).collect();
    run.wait_for(|report| windows(report).len() == THIRTEEN && windows(report).iter().all(|window| drew_turns(window, 1)));

    for id in &ids {
        run.ask(&json!({"send": {"to": id, "from": id, "text": "second round"}})).unwrap();
    }
    let report = run.wait_for(|report| windows(report).iter().all(|window| drew_turns(window, 2)));

    println!("idle app: {:#}", idle["metrics"]);
    println!("thirteen windows: {:#}", json!({"metrics": report["metrics"], "delays": report["delays"]}));
    assert!(report["metrics"]["webContent"]["processes"].as_u64().unwrap() >= THIRTEEN as u64, "{:#}", report["metrics"]);
}

/// A headless Swift frontend holding `id` in a window of its own (its `--frontend-handoff-fixture`), as when he
/// leaves the Swift app with windows open; its recovery entry is what the switch reads.
fn swift_frontend(worker: &vcx_testkit::SwiftWorker, id: &str) -> Child {
    keep_build_lock_out();
    let runtime = worker.directory.join(vcx_testkit::RUNTIME);
    fs::create_dir_all(&runtime).unwrap();
    fs::set_permissions(&runtime, fs::Permissions::from_mode(PRIVATE_FOLDER)).unwrap();
    let ticket = runtime.join(format!("{}.restore.json", vcx_testkit::session_id()));
    let windows = json!({"windows": [{"cwd": worker.directory, "sessionId": id, "socket": worker.socket, "windowState": {}}]});
    fs::write(&ticket, windows.to_string()).unwrap();
    fs::set_permissions(&ticket, fs::Permissions::from_mode(0o600)).unwrap();
    worker.app().args(["--frontend-handoff-fixture", ticket.to_str().unwrap(), "success"]).stdin(Stdio::null()).spawn().unwrap()
}

#[test]
fn takes_over_a_window_the_swift_app_left_and_keeps_it_on_that_worker_after_a_relaunch() {
    let Some(worker) = vcx_testkit::SwiftWorker::start("takeover-app") else {
        return eprintln!("skipped: no Swift VCX binary (VCX_SWIFT_BINARY or the installed app)");
    };
    let id = vcx_testkit::session_id();
    let request = vcx_proto::AttachRequest { session_id: id.clone(), cwd: worker.directory.to_string_lossy().into_owned(), prompt: "left in the swift app".into(), ..Default::default() };
    let client = Client::connect(&worker.socket, |_| {}).unwrap();
    client.hello().unwrap();
    client.attach(&request).unwrap();
    drop(client);
    let mut frontend = swift_frontend(&worker, &id);
    let entry = worker.directory.join(vcx_testkit::RUNTIME).join("recovery").join(format!("{id}.window.json"));
    let deadline = Instant::now() + WAIT;
    let owner = || serde_json::from_slice::<Value>(&fs::read(&entry).ok()?).ok().map(|listed| listed["ownerPID"].clone());
    while owner() != Some(json!(frontend.id())) {
        assert!(Instant::now() < deadline, "the Swift frontend never listed its window for recovery");
        thread::sleep(POLL);
    }
    frontend.kill().unwrap();
    frontend.wait().unwrap();
    let mut run = Run::new("takeover").unwrap();
    run.start(&[]);

    let taken = run.ask(&json!({"takeOver": {"from": entry.parent().unwrap()}})).unwrap();

    let after = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    run.kill_app();
    run.start(&[]);
    let relaunched = run.wait_for(|report| windows(report).len() == 1 && drew_turns(&windows(report)[0], 1));
    assert_eq!(taken, json!({"taken": [{"from": id, "sessionId": id, "cwd": worker.directory}]}));
    for window in [&windows(&after)[0], &windows(&relaunched)[0]] {
        assert_eq!((&window["sessionId"], &window["socket"]), (&json!(id), &json!(worker.socket)));
    }
    assert!(run.worker_pids().is_empty(), "the app started a worker of its own for a session the Swift worker holds");
}

#[test]
fn samples_the_process_into_its_freezes_folder_when_the_main_thread_spins_for_seconds() {
    let Some(mut run) = Run::new("freeze") else { return };
    let folder = run.folder("freeze");
    run.start(&["--cwd", folder.to_str().unwrap(), "then freeze"]);
    let freezes = run.root.join("state/freezes");

    let stalled = run.ask(&json!({"stall": {"seconds": FREEZE_SECONDS}}));

    assert_eq!(stalled.map(|reply| reply["stalled"].clone()), Some(json!(FREEZE_SECONDS)));
    let deadline = Instant::now() + WAIT;
    let report = loop {
        let names: Vec<String> = fs::read_dir(&freezes).into_iter().flatten().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
        let report = names.iter().find(|name| !name.contains(".sample")).filter(|name| names.contains(&name.replace(".txt", ".sample.txt")));
        if let Some(report) = report {
            break fs::read_to_string(freezes.join(report)).unwrap();
        }
        assert!(Instant::now() < deadline, "no freeze report and sample in {}: {names:?}", freezes.display());
        thread::sleep(POLL);
    };
    assert!(report.starts_with("The main thread did not beat for "), "{report}");
}
