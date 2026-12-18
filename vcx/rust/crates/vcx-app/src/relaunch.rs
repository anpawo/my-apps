//! The app moving to a newly installed build window by window: `cargo bundle --install` sends SIGUSR1, and the app
//! starts the binary now at its own path beside itself. That
//! successor holds the state folder's lock from birth, handed over open, so no other launch slips in between; each
//! window then moves to it once its agent is idle (`app/handoff.rs`), and the app quits once it has none left.

use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// The state folder's lock goes to the successor open and held, under this name. Closed and taken again, it was still
/// held for a few milliseconds after the new image asked for it (3.8 and 6.3 ms measured under load, no other process
/// holding it): the new image quit as if another app ran, and every window stayed closed.
pub const LOCK_VARIABLE: &str = "VCX_RUST_APP_LOCK_FD";
/// The successor learns which app it takes the windows over from under this name.
const PREDECESSOR_VARIABLE: &str = "VCX_RUST_PREDECESSOR";
/// The socket the successor answers its predecessor on, chosen by the predecessor; a build older than 18/12 sets none
/// and asks the legacy name (`handoff::legacy_socket`).
const SOCKET_VARIABLE: &str = "VCX_RUST_SUCCESSOR_SOCKET";
/// `proc_bsdinfo.pbi_status` of a process that exited and was not reaped yet.
const ZOMBIE_STATUS: u32 = 5;

/// How long the new build has to answer `--version` before the app stays on its current one.
const PREFLIGHT_WAIT: Duration = Duration::from_secs(10);
const PREFLIGHT_POLL: Duration = Duration::from_millis(20);

static ASKED: AtomicBool = AtomicBool::new(false);

extern "C" fn asked(_: libc::c_int) {
    ASKED.store(true, Ordering::SeqCst);
}

/// From now on SIGUSR1 asks for the move to the installed build, which the app's next tick starts.
pub fn listen() {
    let handler: extern "C" fn(libc::c_int) = asked;
    // SAFETY: the handler only stores to an atomic, which is async-signal-safe.
    unsafe { libc::signal(libc::SIGUSR1, handler as libc::sighandler_t) };
}

pub fn requested() -> bool {
    ASKED.swap(false, Ordering::SeqCst)
}

/// Starts the build at the app's own path as its successor, handing it `lock`, once it answers `--version`.
pub fn spawn_successor(windowless: bool, lock: &File, socket: &Path) -> Result<Child, String> {
    let image = std::env::current_exe().map_err(|error| format!("Cannot find the installed build: {error}."))?;
    preflight(&image)?;
    let descriptor = lock.as_raw_fd();
    let mut command = Command::new(&image);
    if windowless {
        command.arg("--windowless");
    }
    command.env(LOCK_VARIABLE, descriptor.to_string()).env(PREDECESSOR_VARIABLE, std::process::id().to_string()).env(SOCKET_VARIABLE, socket).stdin(Stdio::null());
    // SAFETY: the closure runs in the child between fork and exec and only clears the lock's close-on-exec flag.
    unsafe {
        command.pre_exec(move || if libc::fcntl(descriptor, libc::F_SETFD, 0) == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
    }
    command.spawn().map_err(|error| format!("Cannot start {}: {error}.", image.display()))
}

/// The pid of the app this image takes the windows over from, when it is a successor; called before any thread.
pub fn predecessor() -> Option<i32> {
    let pid = std::env::var(PREDECESSOR_VARIABLE).ok()?.parse().ok()?;
    // SAFETY: called before the app starts a thread, so nothing reads the environment meanwhile.
    unsafe { std::env::remove_var(PREDECESSOR_VARIABLE) };
    Some(pid)
}

/// The socket the predecessor asks this successor on, when it named one; called before any thread.
pub fn successor_socket() -> Option<std::path::PathBuf> {
    let socket = std::env::var_os(SOCKET_VARIABLE)?;
    // SAFETY: called before the app starts a thread, so nothing reads the environment meanwhile.
    unsafe { std::env::remove_var(SOCKET_VARIABLE) };
    Some(socket.into())
}

/// Whether `pid` still runs: one that exited stays listed until its parent reaps it.
pub fn alive(pid: i32) -> bool {
    // SAFETY: proc_bsdinfo is plain data; zeroed is a valid value for it.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: the buffer is a proc_bsdinfo of exactly `size` bytes, which PROC_PIDTBSDINFO fills.
    let filled = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    filled == size && info.pbi_status != ZOMBIE_STATUS
}

/// The new build must start before any window moves to it.
fn preflight(image: &Path) -> Result<(), String> {
    let mut check = Command::new(image).arg("--version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|error| format!("The new build does not start: {error}."))?;
    let deadline = Instant::now() + PREFLIGHT_WAIT;
    loop {
        match check.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(format!("The new build does not start: {status}.")),
            Ok(None) if Instant::now() < deadline => thread::sleep(PREFLIGHT_POLL),
            _ => {
                let _ = check.kill();
                let _ = check.wait();
                return Err(format!("The new build did not answer within {} s.", PREFLIGHT_WAIT.as_secs()));
            }
        }
    }
}

/// The lock the previous app handed over, still held, when this image is its successor and the descriptor is the
/// lock at `path`; called before the app starts any thread.
pub fn inherited_lock(path: &Path) -> Option<File> {
    let descriptor: RawFd = std::env::var(LOCK_VARIABLE).ok()?.parse().ok()?;
    // SAFETY: `run` calls this before it starts a thread, so nothing reads the environment meanwhile; the app's
    // children never see the number.
    unsafe { std::env::remove_var(LOCK_VARIABLE) };
    let expected = std::fs::metadata(path).ok()?;
    // SAFETY: fstat writes only into `status`; a descriptor that is not open fails.
    let mut status: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(descriptor, &mut status) } != 0 || status.st_dev as u64 != expected.dev() || status.st_ino != expected.ino() {
        return None;
    }
    // SAFETY: the descriptor is open on the lock file and nothing else in this image owns it.
    unsafe { libc::fcntl(descriptor, libc::F_SETFD, libc::FD_CLOEXEC) };
    Some(unsafe { File::from_raw_fd(descriptor) })
}
