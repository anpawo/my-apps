//! Isolated runtime workers for tests: each has its own runtime, config and state folders, and the
//! fixture agent in place of `codex app-server`, so a test never attaches to a session someone is working in.

use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Once};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const SOCKET_WAIT: Duration = Duration::from_secs(15);
const POLL: Duration = Duration::from_millis(20);
const BUILT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/debug/vcx-worker");
const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/debug/vcx-fixture");
const STREAMS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/streams");
const PRIVATE_FOLDER: u32 = 0o700;
/// Apps the tests run at once, over every suite on the Mac. The test runner starts one per core, and the Mac's guard
/// (`mac-guard.sh`) stops six copies of a program under one parent for minutes: their tests then timed out.
const APPS_AT_ONCE: usize = 4;
const APP_SLOTS: &str = "/tmp/vcx-rust-app-slots";
const SLOT_POLL: Duration = Duration::from_millis(100);

/// Written into a worker's folder once its process has ended, with its exit code: a test reads an exit from
/// `Target.directory` alone, where `kill(pid, 0)` would still find the child until it is reaped.
pub const EXIT_MARKER: &str = "worker.exited";

pub fn has_exited(directory: &Path) -> bool {
    directory.join(EXIT_MARKER).exists()
}

/// Waits for one of the `APPS_AT_ONCE` places, held until the file drops. The lock goes with its process, so a killed
/// run leaves none taken.
pub fn app_slot() -> fs::File {
    fs::create_dir_all(APP_SLOTS).unwrap();
    let places: Vec<fs::File> = (0..APPS_AT_ONCE).map(|place| fs::File::options().create(true).append(true).open(Path::new(APP_SLOTS).join(place.to_string())).unwrap()).collect();
    loop {
        if let Some(free) = places.iter().position(|place| place.try_lock().is_ok()) {
            return places.into_iter().nth(free).unwrap();
        }
        std::thread::sleep(SLOT_POLL);
    }
}

/// The worker under test, in a folder of its own. With a history file, the fixture agent keeps its turns
/// there, so a worker killed and started again can reopen the conversation from the agent's history.
pub struct RustWorker {
    process: Process,
    binary: PathBuf,
    command: PathBuf,
    provider: Option<String>,
    pub directory: PathBuf,
    pub socket: PathBuf,
}

impl RustWorker {
    /// `binary` is the `vcx-worker` executable (`env!("CARGO_BIN_EXE_vcx-worker")` in its own tests).
    pub fn start(binary: &Path, name: &str) -> Self {
        Self::start_in(binary, private_folder("rust", name), false)
    }

    pub fn start_with_history(binary: &Path, name: &str) -> Self {
        Self::start_in(binary, private_folder("rust", name), true)
    }

    /// A worker whose sessions speak `provider` through `command` (a replayed recording; Qwen runs none), with
    /// `settings` as his settings file and a home of its own, so the agent reads and writes nothing of his.
    pub fn start_provider(binary: &Path, name: &str, provider: &str, command: &[String], settings: &Value) -> Self {
        let directory = private_folder("rust", name);
        let path = directory.join("command.json");
        if !command.is_empty() {
            fs::write(&path, json!(command).to_string()).unwrap();
        }
        // The worker writes his settings (an account's usage limit) only in a folder no one else can read.
        for folder in [CONFIG, HOME] {
            fs::create_dir(directory.join(folder)).unwrap();
            fs::set_permissions(directory.join(folder), fs::Permissions::from_mode(PRIVATE_FOLDER)).unwrap();
        }
        fs::write(directory.join(CONFIG).join("settings.json"), settings.to_string()).unwrap();
        Self::launched(binary, directory, path, Some(provider.to_owned()))
    }

    fn start_in(binary: &Path, directory: PathBuf, history: bool) -> Self {
        let command = fixture_command(&directory, history.then(|| directory.join("history.json")));
        Self::launched(binary, directory, command, None)
    }

    fn launched(binary: &Path, directory: PathBuf, command: PathBuf, provider: Option<String>) -> Self {
        assert!(binary.exists(), "no Rust worker at {}", binary.display());
        let process = Process::watch(launch(binary, &directory, &command, provider.as_deref()), &directory);
        let worker = Self { process, binary: binary.to_owned(), command, provider, socket: directory.join(SOCKET), directory };
        wait_for_socket(&worker.socket, "the Rust worker never opened its socket");
        worker
    }

    pub fn pid(&self) -> i64 {
        i64::from(self.process.pid)
    }

    /// Kills the worker with SIGKILL, as a crash would, and starts a new one on the same folder and socket.
    pub fn restart_after_kill(&mut self) {
        self.process.kill();
        let _ = fs::remove_file(self.directory.join(EXIT_MARKER));
        self.process = Process::watch(launch(&self.binary, &self.directory, &self.command, self.provider.as_deref()), &self.directory);
        let deadline = Instant::now() + SOCKET_WAIT;
        while serves(&self.socket).is_none() {
            assert!(Instant::now() < deadline, "the restarted Rust worker never served its socket");
            std::thread::sleep(POLL);
        }
    }
}

impl Drop for RustWorker {
    fn drop(&mut self) {
        self.process.kill();
        let _ = fs::remove_dir_all(&self.directory);
    }
}

const SOCKET: &str = "worker.sock";
const CONFIG: &str = "config";
/// The runtime folder inside a worker's folder: recovery entries and frontend tickets live there.
pub const RUNTIME: &str = "runtime";
const HOME: &str = "home";

/// A worker process reaped by its own thread, which writes the exit marker.
struct Process {
    pid: u32,
    ended: Arc<AtomicBool>,
    waiter: Option<JoinHandle<()>>,
}

impl Process {
    fn watch(mut child: Child, directory: &Path) -> Self {
        let pid = child.id();
        let ended = Arc::new(AtomicBool::new(false));
        let (flag, marker) = (Arc::clone(&ended), directory.join(EXIT_MARKER));
        let waiter = std::thread::spawn(move || {
            let code = child.wait().ok().and_then(|status| status.code());
            let _ = fs::write(marker, json!({"code": code}).to_string());
            flag.store(true, Ordering::SeqCst);
        });
        Process { pid, ended, waiter: Some(waiter) }
    }

    /// SIGKILL, as a crash would, unless the process already ended, then waits for its marker.
    fn kill(&mut self) {
        if !self.ended.load(Ordering::SeqCst) {
            unsafe { libc::kill(self.pid as libc::pid_t, libc::SIGKILL) };
        }
        if let Some(waiter) = self.waiter.take() {
            let _ = waiter.join();
        }
    }
}

// Unix socket paths are capped near 104 bytes, so the folder sits in /tmp.
fn private_folder(kind: &str, name: &str) -> PathBuf {
    let directory = PathBuf::from(format!("/tmp/vcx-{kind}-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir(&directory).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(PRIVATE_FOLDER)).unwrap();
    directory
}

fn fixture_command(directory: &Path, history: Option<PathBuf>) -> PathBuf {
    let mut command = fake(&["codex"]);
    if let Some(history) = history {
        command.extend(["--history".to_owned(), history.to_string_lossy().into_owned()]);
    }
    let path = directory.join("command.json");
    fs::write(&path, json!(command).to_string()).unwrap();
    path
}

fn launch(binary: &Path, directory: &Path, command: &Path, provider: Option<&str>) -> Child {
    let mut worker = Command::new(binary);
    worker.args(["--runtime-worker", directory.join(SOCKET).to_str().unwrap(), "--runtime-test"]);
    isolate(&mut worker, directory);
    // Made before the worker starts, as the app does: no request finds it missing or not private yet.
    fs::create_dir_all(directory.join(RUNTIME)).unwrap();
    fs::set_permissions(directory.join(RUNTIME), fs::Permissions::from_mode(PRIVATE_FOLDER)).unwrap();
    // A provider with no command of its own (Qwen speaks HTTP) is started without one.
    if command.exists() {
        worker.args(["--runtime-fixture-command", command.to_str().unwrap()]);
    }
    if let Some(provider) = provider {
        // A login shell (Qwen's commands) reads no profile of his in a home of its own.
        worker.args(["--runtime-fixture-provider", provider]).env("HOME", directory.join(HOME)).env("ZDOTDIR", directory.join(HOME));
    }
    worker
        .env_remove("MallocSpaceEfficient")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

/// Its runtime, config and state folders are the worker folder's own, never his.
fn isolate(command: &mut Command, directory: &Path) {
    command
        .env("VCX_RUNTIME_HOME", directory.join(RUNTIME))
        .env("VCX_CONFIG_HOME", directory.join(CONFIG))
        .env("VCX_STATE_HOME", directory.join("state"));
}

/// Until the socket answers: its file appears at `bind`, a moment before the worker listens on it.
fn wait_for_socket(socket: &Path, failure: &str) {
    let deadline = Instant::now() + SOCKET_WAIT;
    while serves(socket).is_none() {
        assert!(Instant::now() < deadline, "{failure}");
        std::thread::sleep(POLL);
    }
}

/// The socket answers a connection (a killed worker's socket file stays behind until the next one replaces it).
fn serves(socket: &Path) -> Option<()> {
    std::os::unix::net::UnixStream::connect(socket).ok().map(drop)
}

/// The worker as the workspace builds it. A test that needs it fails without it: skipping would pass unchecked.
pub fn built_worker() -> PathBuf {
    Path::new(BUILT).canonicalize().unwrap_or_else(|_| panic!("no worker at {BUILT}; build it with cargo build -p vcx-worker"))
}

/// The made-up agents (`src/bin/vcx-fixture`), built when a lone crate's tests run before the workspace's did.
pub fn fixture() -> PathBuf {
    static BUILD: Once = Once::new();
    BUILD.call_once(|| {
        if !Path::new(FIXTURE).exists() {
            let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
            let built = Command::new(cargo).args(["build", "-q", "-p", "vcx-testkit", "--bin", "vcx-fixture"]).current_dir(env!("CARGO_MANIFEST_DIR")).status();
            assert!(built.is_ok_and(|status| status.success()), "cargo could not build vcx-fixture");
        }
    });
    Path::new(FIXTURE).canonicalize().unwrap()
}

/// The command that starts a made-up agent: its name in `vcx-fixture`, then its arguments.
pub fn fake(words: &[&str]) -> Vec<String> {
    std::iter::once(fixture().to_string_lossy().into_owned()).chain(words.iter().map(|word| (*word).to_owned())).collect()
}

/// A program in `folder` that runs the made-up `name`, for a setting that takes a program without arguments.
pub fn installed_fake(name: &str, folder: &Path) -> PathBuf {
    let program = folder.join(name);
    std::os::unix::fs::symlink(fixture(), &program).unwrap();
    program
}

/// The recorded agent sessions.
pub fn streams() -> PathBuf {
    Path::new(STREAMS).canonicalize().unwrap()
}

/// The command of an agent that plays the recording `name`.
pub fn replay(name: &str) -> Vec<String> {
    fake(&["replay", streams().join(name).to_str().unwrap()])
}

/// A session id in the form the worker prints them.
pub fn session_id() -> String {
    uuid::Uuid::new_v4().to_string().to_uppercase()
}
