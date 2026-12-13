//! Each part of VCX upgraded on its own, on a scratch install with isolated homes: the installed app, its state and the
//! `vcx` command are never touched. The scratch app runs windowless, its session on the scratch bundle's worker talking
//! to a made-up agent. A part is made to differ by changing its installed copy, so no source is edited.
//!
//! It builds in release, so it runs on request: `cargo test -p vcx-bundle -- --ignored`.

use serde_json::{Value, json};
use std::fs::{self, File};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use vcx_cli::control;

const PATIENCE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(200);
const TEMPLATE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../template");
const PAGE_MARK: &str = "document.querySelector('meta[name=vcx-page]')?.content ?? 'none'";

/// What a part's upgrade may change: each running image (its pid, its file) and the app's control socket, a new one once
/// a new build took over.
#[derive(Debug, Clone, PartialEq)]
struct State {
    app: (u32, u64),
    worker: (u32, u64),
    control: u64,
    session: String,
}

struct Scratch {
    root: PathBuf,
    app: Option<Child>,
}

impl Scratch {
    fn start() -> Self {
        // A Unix socket's path is capped near 104 bytes: the folders sit in /tmp.
        let root = PathBuf::from(format!("/private/tmp/vcxb-{}", std::process::id()));
        let mut scratch = Scratch { root, app: None };
        for name in ["Applications", "shared", "config", "state", "work"] {
            fs::DirBuilder::new().recursive(true).mode(0o700).create(scratch.root.join(name)).unwrap();
        }
        assert!(scratch.install(&[]).contains("installed /private/tmp"));
        let command = scratch.root.join("command.json");
        fs::write(&command, json!(vcx_testkit::fake(&["codex"])).to_string()).unwrap();
        let settings = json!({"worker": scratch.worker(), "workerArguments": ["--runtime-test", "--runtime-fixture-command", command]});
        fs::write(scratch.root.join("config/settings.json"), settings.to_string()).unwrap();
        let log = File::create(scratch.root.join("app.log")).unwrap();
        let mut app = scratch.isolated(&scratch.frontend());
        app.args(["--windowless", "--cwd"]).arg(scratch.root.join("work")).arg("hello");
        scratch.app = Some(app.stdin(Stdio::null()).stdout(log.try_clone().unwrap()).stderr(log).spawn().unwrap());
        scratch
    }

    fn bundle(&self) -> PathBuf {
        self.root.join("Applications/VCX Rust.app")
    }

    fn worker(&self) -> PathBuf {
        self.bundle().join("Contents/MacOS/vcx-worker")
    }

    fn frontend(&self) -> PathBuf {
        self.bundle().join("Contents/MacOS/vcx-rust")
    }

    fn command(&self) -> PathBuf {
        self.root.join("bin/vcx")
    }

    fn control(&self) -> PathBuf {
        self.root.join("state/control.sock")
    }

    fn isolated(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        for (name, _) in std::env::vars().filter(|(name, _)| name.starts_with("VCX_") || name.starts_with("CLAUDE_CODE_SESSION_ID")) {
            command.env_remove(name);
        }
        let homes = [
            ("VCX_RUST_INSTALL_DIR", "Applications"),
            ("VCX_RUST_BIN_DIR", "bin"),
            ("VCX_CONFIG_HOME", "shared"),
            ("VCX_RUST_CONFIG_HOME", "config"),
            ("VCX_RUST_STATE_HOME", "state"),
            ("VCX_RUST_RUNTIME_HOME", "state/runtime"),
            ("VCX_STATE_HOME", "worker-state"),
            ("VCX_RUNTIME_HOME", "worker-runtime"),
        ];
        command.envs(homes.map(|(name, folder)| (name, self.root.join(folder))));
        command
    }

    /// Runs an install of `parts` and returns what it printed.
    fn install(&self, parts: &[&str]) -> String {
        let started = Instant::now();
        let output = self.isolated(Path::new(env!("CARGO_BIN_EXE_vcx-bundle"))).arg("--install").args(parts).output().unwrap();
        let printed = String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{printed}");
        println!("--install {}: {:.1} s", parts.join(" "), started.elapsed().as_secs_f32());
        printed
    }

    fn until<T>(&self, what: &str, mut look: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + PATIENCE;
        while Instant::now() < deadline {
            if let Some(found) = look() {
                return found;
            }
            std::thread::sleep(POLL);
        }
        panic!("never reached: {what}; app log: {}", fs::read_to_string(self.root.join("app.log")).unwrap_or_default());
    }

    fn state(&self) -> State {
        let session = self.until("one window with its session", || {
            let report = control::ask(&self.control(), &json!({"report": {}}))?;
            let windows = report["windows"].as_array()?;
            (windows.len() == 1).then(|| windows[0]["sessionId"].as_str().map(str::to_owned))?
        });
        State { app: image(&self.frontend()), worker: image(&self.worker()), control: inode(&self.control()), session }
    }

    fn page_mark(&self, session: &str) -> Option<String> {
        let answer = control::ask(&self.control(), &json!({"evaluate": {"to": session, "script": PAGE_MARK}}))?;
        serde_json::from_str::<Value>(answer["result"].as_str()?).ok()?.as_str().map(str::to_owned)
    }

    fn verify_signature(&self) {
        let check = Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(self.bundle()).output().unwrap();
        assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        control::ask(&self.control(), &json!({"quit": {}}));
        if let Some(app) = &mut self.app {
            let _ = app.kill();
            let _ = app.wait();
        }
        // The workers the app started: every process whose command line names this run's folder.
        let _ = Command::new("/usr/bin/pkill").args(["-9", "-f"]).arg(&self.root).status();
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn inode(path: &Path) -> u64 {
    fs::metadata(path).unwrap().ino()
}

fn running(program: &Path) -> Vec<u32> {
    let output = Command::new("ps").args(["-axo", "pid=,comm="]).output().unwrap();
    let lines = String::from_utf8_lossy(&output.stdout).into_owned();
    lines.lines().filter_map(|line| line.trim().split_once(' ')).filter(|(_, image)| Path::new(image.trim()) == program).map(|(pid, _)| pid.parse().unwrap()).collect()
}

/// The pid of the one running process of `program`, and the inode of the file it was started from.
fn image(program: &Path) -> (u32, u64) {
    let pids = running(program);
    assert_eq!(pids.len(), 1, "{} runs as {pids:?}", program.display());
    let output = Command::new("lsof").args(["-a", "-p", &pids[0].to_string(), "-d", "txt", "-F", "in"]).output().unwrap();
    let fields = String::from_utf8_lossy(&output.stdout).into_owned();
    let fields: Vec<&str> = fields.lines().collect();
    let at = fields.iter().position(|field| field.strip_prefix('n') == program.to_str()).expect("the program's own file");
    (pids[0], fields[at - 1][1..].parse().unwrap())
}

fn files(folder: &Path) -> Vec<(PathBuf, u64)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap().map(Result::unwrap) {
        match entry.file_type().unwrap().is_dir() {
            true => found.extend(files(&entry.path())),
            false => found.push((entry.path(), entry.metadata().unwrap().ino())),
        }
    }
    found.sort();
    found
}

/// Writes a new file over `path` by a rename, as an install does: a running process keeps its image.
fn replace(path: &Path, bytes: &[u8]) {
    let new = path.with_extension("test");
    fs::write(&new, bytes).unwrap();
    fs::set_permissions(&new, fs::metadata(path).unwrap().permissions()).unwrap();
    fs::rename(new, path).unwrap();
}

fn sign_as_another(program: &Path, identifier: &str) {
    let signed = Command::new("codesign").args(["--force", "--sign", "-", "--identifier", identifier]).arg(program).output().unwrap();
    assert!(signed.status.success(), "{}", String::from_utf8_lossy(&signed.stderr));
}

fn changed_once(bytes: Vec<u8>, from: &[u8], to: &[u8]) -> Vec<u8> {
    let at = bytes.windows(from.len()).position(|window| window == from).expect("the text to change");
    [&bytes[..at], to, &bytes[at + from.len()..]].concat()
}

/// One test, so that its steps run in order on one install.
#[test]
#[ignore = "builds VCX in release; run it with --ignored"]
fn each_part_is_upgraded_without_touching_the_others() {
    let scratch = Scratch::start();
    unchanged_parts_replace_and_signal_nothing(&scratch);
    a_page_reaches_the_running_window_without_a_build_or_a_restart(&scratch);
    a_worker_updates_only_the_workers(&scratch);
    the_app_s_resources_alone_restart_nothing(&scratch);
    another_vcx_command_gives_way_to_the_link(&scratch);
    a_new_app_takes_the_window_and_leaves_the_workers(&scratch);
}

fn unchanged_parts_replace_and_signal_nothing(scratch: &Scratch) {
    let (before, installed) = (scratch.state(), files(&scratch.bundle()));

    let printed = scratch.install(&[]);

    for line in ["page: unchanged", "worker: unchanged", "app: unchanged", "vcx command: unchanged", "\n0 files replaced"] {
        assert!(printed.contains(line), "no {line:?} in {printed}");
    }
    assert!(!printed.contains("updating"), "{printed}");
    assert_eq!((files(&scratch.bundle()), scratch.state()), (installed, before));
}

fn a_page_reaches_the_running_window_without_a_build_or_a_restart(scratch: &Scratch) {
    let before = scratch.state();
    let page = scratch.root.join("config/page");
    let index = page.join("index.html");
    let marked = fs::read_to_string(&index).unwrap().replacen("<head>", "<head>\n<meta name=\"vcx-page\" content=\"stale\">", 1);
    replace(&index, marked.as_bytes());
    fs::write(page.join("gone.css"), "").unwrap();
    scratch.until("the marked page", || (scratch.page_mark(&before.session)? == "stale").then_some(()));

    let printed = scratch.install(&["page"]);

    assert!(printed.contains("page: installed") && !printed.contains("Compiling") && !printed.contains("Finished"), "{printed}");
    scratch.until("the page as built", || (scratch.page_mark(&before.session)? == "none").then_some(()));
    assert!(Command::new("diff").arg("-rq").arg(TEMPLATE).arg(&page).status().unwrap().success());
    assert_eq!(scratch.state(), before);
}

fn a_worker_updates_only_the_workers(scratch: &Scratch) {
    let before = scratch.state();
    replace(&scratch.worker(), &fs::read(scratch.worker()).unwrap());
    sign_as_another(&scratch.worker(), "vcx-worker-stale");

    let printed = scratch.install(&["worker"]);

    assert!(printed.contains("worker: replaced") && printed.contains(&format!("updating worker {}", before.worker.0)), "{printed}");
    assert!(!printed.contains("updating app"), "{printed}");
    let installed = inode(&scratch.worker());
    let after = scratch.until("the worker on its new file", || Some(scratch.state()).filter(|state| state.worker.1 == installed));
    assert_eq!(after, State { worker: (before.worker.0, installed), ..before });
    scratch.verify_signature();
}

fn the_app_s_resources_alone_restart_nothing(scratch: &Scratch) {
    let before = scratch.state();
    let resources = scratch.bundle().join("Contents/Resources");
    replace(&resources.join("template/chrome.css"), b"/* stale */");
    fs::create_dir(resources.join("removed")).unwrap();
    fs::write(resources.join("removed/script.py"), "").unwrap();

    let printed = scratch.install(&["app"]);

    assert!(printed.contains("app: unchanged") && !printed.contains("updating"), "{printed}");
    assert_eq!(fs::read(resources.join("template/chrome.css")).unwrap(), fs::read(Path::new(TEMPLATE).join("chrome.css")).unwrap());
    assert!(!resources.join("removed").exists(), "a file this build no longer ships stays");
    assert_eq!(scratch.state(), before);
    scratch.verify_signature();
}

fn another_vcx_command_gives_way_to_the_link(scratch: &Scratch) {
    let (before, command) = (scratch.state(), scratch.command());
    let kept = command.with_file_name("kept");
    fs::remove_file(&command).unwrap();
    fs::write(&command, "another command").unwrap();
    fs::hard_link(&command, &kept).unwrap();

    let printed = scratch.install(&["app"]);

    assert!(printed.contains("vcx command: installed"), "{printed}");
    assert_eq!(fs::read_link(&command).unwrap(), scratch.frontend());
    assert_eq!(fs::read_to_string(&kept).unwrap(), "another command", "a process reading the old command saw it change");
    assert_eq!(files(command.parent().unwrap()).len(), 2);
    assert_eq!(scratch.state(), before);
}

fn a_new_app_takes_the_window_and_leaves_the_workers(scratch: &Scratch) {
    let before = scratch.state();
    // A byte inside the code, not after it: removing the signature would also drop a byte appended at the end.
    let changed = changed_once(fs::read(scratch.frontend()).unwrap(), b"Cannot find the installed build", b"Cannot find the installed buile");
    replace(&scratch.frontend(), &changed);
    sign_as_another(&scratch.frontend(), "vcx-rust-stale");

    let printed = scratch.install(&["app"]);

    assert!(printed.contains("app: replaced") && printed.contains(&format!("updating app {}", before.app.0)), "{printed}");
    assert!(!printed.contains("updating worker"), "{printed}");
    scratch.until("the new app alone", || matches!(running(&scratch.frontend())[..], [pid] if pid != before.app.0).then_some(()));
    let after = scratch.state();
    assert_eq!((after.app.1, after.worker, &after.session), (inode(&scratch.frontend()), before.worker, &before.session));
    assert_ne!(after.control, before.control);
    scratch.verify_signature();
}
