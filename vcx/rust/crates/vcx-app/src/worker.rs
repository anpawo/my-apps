//! The workers of the app's sessions: one per session, each on its own socket in the app's runtime folder. A worker
//! outlives the app (it calls `setsid`), so a restarted app finds its sessions there again.

use vcx_config::Homes;
use crate::settings::Settings;
use std::fs::{self, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;
use vcx_proto::{AttachRequest, Client, Error, Lease};

/// Unix socket paths are capped near 104 bytes: a socket is named by part of its session id, not all of it.
const SOCKET_NAME_CHARS: usize = 16;
const SOCKET_SUFFIX: &str = ".sock";
/// A worker the app started is reaped when it ends, checked this often.
const REAP_INTERVAL: Duration = Duration::from_secs(5);
/// The start lock is held until the new worker answers, so a second launch does not start another.
const START_WAIT: Duration = Duration::from_secs(15);
const START_POLL: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, PartialEq)]
pub struct Running {
    pub socket: PathBuf,
    pub session_id: String,
    /// Another frontend holds it.
    pub attached: bool,
}

pub fn socket_for(homes: &Homes, session_id: &str) -> PathBuf {
    let name: String = session_id.chars().filter(char::is_ascii_hexdigit).take(SOCKET_NAME_CHARS).collect::<String>().to_lowercase();
    homes.runtime().join(name + SOCKET_SUFFIX)
}

/// `build-stack`'s lock stays with the build that holds it: a worker outlives the app, and two test workers that
/// inherited the descriptor held the queue for every session (26/11). Removing `BUILD_STACK_FD` alone left it open.
pub fn keep_build_lock_out() {
    let Some(fd) = std::env::var("BUILD_STACK_FD").ok().and_then(|fd| fd.parse::<libc::c_int>().ok()) else { return };
    // SAFETY: F_SETFD on a number only changes that descriptor's flags; an fd that is not open fails harmlessly.
    unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
}

/// Starts the worker of `socket` unless one already answers there. Two launches racing for it start one worker.
/// `state` is its state folder: the app's own (`Homes::worker_state`), or the one a reopened window's record is in.
pub fn ensure(settings: &Settings, homes: &Homes, socket: &Path, cwd: &str, state: &Path) -> Result<Option<Child>, String> {
    if UnixStream::connect(socket).is_ok() {
        return Ok(None);
    }
    vcx_config::private_folder(&homes.runtime())?;
    let lock_path = launch_lock(socket);
    let lock = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&lock_path).map_err(|error| format!("Cannot lock the worker's start: {error}."))?;
    // SAFETY: the descriptor is open for as long as `lock` lives; LOCK_NB never blocks.
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        // Another launch is starting it: the link waits for the socket.
        return Ok(None);
    }
    if UnixStream::connect(socket).is_ok() {
        return Ok(None);
    }
    let _ = fs::remove_file(socket);
    let folder = if Path::new(cwd).is_dir() { cwd } else { "/" };
    let mut command = worker_command(&settings.worker);
    #[cfg(feature = "webstone-preview")]
    preview_environment(&mut command, homes, &std::env::current_exe().map_err(|error| error.to_string())?)?;
    let child = command
        .arg("--runtime-worker")
        .arg(socket)
        .args(&settings.worker_arguments)
        .env("VCX_RUNTIME_HOME", homes.runtime())
        .env("VCX_STATE_HOME", state)
        .env("VCX_CONFIG_HOME", homes.worker_config())
        .env_remove("BUILD_STACK_FD")
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Cannot start the session worker {}: {error}.", settings.worker.display()))?;
    let socket = socket.to_owned();
    thread::spawn(move || {
        let polls = START_WAIT.as_millis() / START_POLL.as_millis();
        for _ in 0..polls {
            if UnixStream::connect(&socket).is_ok() {
                break;
            }
            thread::sleep(START_POLL);
        }
        drop(lock);
    });
    Ok(Some(child))
}

fn worker_command(executable: &Path) -> Command {
    let mut command = Command::new(executable);
    command.env_remove("MallocSpaceEfficient");
    command
}

#[cfg(feature = "webstone-preview")]
fn preview_environment(command: &mut Command, homes: &Homes, app: &Path) -> Result<(), String> {
    // The global vcx link opens the regular app. Keep control requests local even if a shell resets PATH.
    command.envs(homes.environment());
    let Some(contents) = app.parent().and_then(Path::parent).filter(|dir| dir.ends_with("Contents")) else { return Ok(()) };
    let bin = contents.join("Resources/bin");
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&inherited).filter(|dir| !dir.as_os_str().is_empty()))).map_err(|error| error.to_string())?;
    command.env("PATH", path);
    Ok(())
}

fn launch_lock(socket: &Path) -> PathBuf {
    PathBuf::from(format!("{}.launch.lock", socket.display()))
}

/// Another launch holds the start lock of `socket`'s worker: it is starting, not gone.
pub fn launching(socket: &Path) -> bool {
    let Ok(lock) = OpenOptions::new().write(true).custom_flags(libc::O_NOFOLLOW).open(launch_lock(socket)) else { return false };
    // SAFETY: the descriptor is open for as long as `lock` lives; LOCK_NB never blocks, and the lock goes with it.
    unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) != 0 }
}

/// Every session the app's workers hold, read by asking each socket in the runtime folder.
pub fn running(homes: &Homes) -> Vec<Running> {
    let Ok(entries) = fs::read_dir(homes.runtime()) else { return Vec::new() };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let socket = entry.path();
        if socket.extension().and_then(|extension| extension.to_str()) != Some(&SOCKET_SUFFIX[1..]) {
            continue;
        }
        let Ok(client) = Client::connect(&socket, |_| {}) else { continue };
        let Ok(sessions) = client.hello().and_then(|_| client.list()) else { continue };
        for session in sessions {
            let (Some(id), ended) = (session["sessionId"].as_str(), session["ended"].as_bool().unwrap_or(false)) else { continue };
            if !ended {
                found.push(Running { socket: socket.clone(), session_id: id.to_owned(), attached: session["attached"].as_bool().unwrap_or(false) });
            }
        }
    }
    found
}

/// Fault codes of a session already gone: its close has nothing left to do.
const GONE: [&str; 2] = ["closed", "unknownSession"];

/// Ends session `session_id` on the worker at `socket`, as a close does.
pub fn end(socket: &Path, session_id: &str, cwd: &str) -> Result<(), String> {
    let attempt = || -> Result<(), Error> {
        let client = Client::connect(socket, |_| {})?;
        client.hello()?;
        let attachment = client.attach(&AttachRequest { session_id: session_id.to_owned(), cwd: cwd.to_owned(), existing_only: true, ..AttachRequest::default() })?;
        Lease::of(&attachment).perform(&client, "close", serde_json::json!({})).map(drop)
    };
    match attempt() {
        Err(Error::Fault(fault)) if GONE.contains(&fault.code.as_str()) => Ok(()),
        result => result.map_err(|error| error.to_string()),
    }
}

/// Waits for the workers the app started, so one that ends leaves no zombie, on one thread for all of them.
pub struct Reaper(Sender<Child>);

impl Reaper {
    pub fn start() -> Self {
        let (sender, children) = mpsc::channel();
        thread::Builder::new().name("vcx-reaper".into()).spawn(move || reap(children)).expect("a thread for the reaper");
        Self(sender)
    }

    pub fn watch(&self, child: Child) {
        let _ = self.0.send(child);
    }
}

fn reap(children: Receiver<Child>) {
    let mut running: Vec<Child> = Vec::new();
    loop {
        match children.recv_timeout(REAP_INTERVAL) {
            Ok(child) => running.push(child),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        running.retain_mut(|child| matches!(child.try_wait(), Ok(None)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "webstone-preview")]
    #[test]
    fn preview_workers_use_the_bundled_command_and_the_previews_control_socket() {
        let homes = Homes::under(Path::new("/private/tmp/preview"));
        let app = Path::new("/VCX Webstone.app/Contents/MacOS/vcx-rust");
        let mut worker = worker_command(Path::new("vcx-worker"));

        preview_environment(&mut worker, &homes, app).unwrap();

        let value = |name: &str| worker.get_envs().find(|(key, _)| *key == name).unwrap().1;
        let first = std::env::split_paths(value("PATH").unwrap()).next().unwrap();
        assert_eq!(first, Path::new("/VCX Webstone.app/Contents/Resources/bin"));
        let cli = Homes::from_lookup(Path::new("/home"), |key| value(key).map(ToOwned::to_owned));
        assert_eq!(cli, homes);
        assert!(value("MallocSpaceEfficient").is_none());
    }

    #[test]
    fn names_a_socket_short_enough_for_a_unix_address() {
        let homes = Homes::under(Path::new("/Users/someone-with-a-long-name/.local/state/vcx-rust"));

        let socket = socket_for(&homes, "6A1F0C3E-9B2D-4E5F-8A7B-1C2D3E4F5A6B");

        assert_eq!(socket.file_name().unwrap(), "6a1f0c3e9b2d4e5f.sock");
        assert!(socket.as_os_str().len() < 104);
    }

    #[test]
    fn finds_no_session_where_no_worker_runs() {
        let homes = Homes::under(&std::env::temp_dir().join(format!("vcx-app-empty-{}", std::process::id())));

        assert_eq!(running(&homes), []);
    }
}
