//! Programs put before another one, and the lock prober.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

const TEST_STATE: &str = "test-state";
const POLL: Duration = Duration::from_millis(20);
const LOCK_POLL: Duration = Duration::from_micros(500);
const LOCK_HELD: Duration = Duration::from_millis(50);

/// `once-present <file> <command…>`: becomes the command once the file exists.
pub fn once_present(arguments: &[String]) -> ExitCode {
    while !Path::new(&arguments[0]).exists() {
        std::thread::sleep(POLL);
    }
    become_command(&arguments[1..])
}

/// `unless-present <file> <attempts> <command…>`: adds a line to `attempts`, then becomes the command, or fails while
/// the file exists.
pub fn unless_present(arguments: &[String]) -> ExitCode {
    let mut attempts = OpenOptions::new().append(true).create(true).open(&arguments[1]).unwrap();
    writeln!(attempts, "started").unwrap();
    if Path::new(&arguments[0]).exists() {
        return ExitCode::FAILURE;
    }
    become_command(&arguments[2..])
}

/// `after-failing-once <flag> <error> <command…>`: the first time, creates `flag` and fails with `error`; after that,
/// becomes the command.
pub fn after_failing_once(arguments: &[String]) -> ExitCode {
    if !Path::new(&arguments[0]).exists() {
        fs::write(&arguments[0], "").unwrap();
        eprintln!("{}", arguments[1]);
        return ExitCode::FAILURE;
    }
    become_command(&arguments[2..])
}

/// The worker beside this program, its runtime home put where the state folder it is handed says. A test worker keeps its
/// records in `<runtime home>/test-state`, the state folder it reports, where a real one keeps them in that folder itself.
pub fn state_folder_worker(arguments: &[String]) -> ExitCode {
    let state = PathBuf::from(std::env::var_os("VCX_STATE_HOME").unwrap());
    let runtime = if state.ends_with(TEST_STATE) { state.parent().unwrap().to_owned() } else { state.join("runtime") };
    let worker = std::env::current_exe().unwrap().canonicalize().unwrap().with_file_name("vcx-worker");
    eprintln!("{}", Command::new(worker).args(arguments).env("VCX_RUNTIME_HOME", runtime).exec());
    ExitCode::FAILURE
}

fn become_command(command: &[String]) -> ExitCode {
    eprintln!("{}", Command::new(&command[0]).args(&command[1..]).exec());
    ExitCode::FAILURE
}

/// What VCX asks of `open`, without LaunchServices: starts the app of the bundle windowless, in a session of its own.
pub fn open_windowless(arguments: &[String]) -> ExitCode {
    let after = |flag: &str| arguments.iter().position(|argument| argument == flag).map(|at| &arguments[at + 1..]).unwrap();
    let mut app = Command::new(Path::new(&after("-a")[0]).join("Contents/MacOS/vcx-rust"));
    app.arg("--windowless").args(after("--args")).current_dir("/").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // SAFETY: setsid is async-signal-safe, and nothing else runs in the child before exec.
    unsafe { app.pre_exec(|| if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) }) };
    app.spawn().map_or(ExitCode::FAILURE, |_| ExitCode::SUCCESS)
}

/// `hold-lock <lock> <taken>`: takes the lock whenever it is free, for a moment, and keeps in `taken` how many times it
/// did.
pub fn hold_lock(arguments: &[String]) -> ExitCode {
    let lock = OpenOptions::new().append(true).create(true).open(&arguments[0]).unwrap();
    let mut taken = 0;
    let count = |taken: u32| fs::write(&arguments[1], taken.to_string()).unwrap();
    count(taken);
    loop {
        if hold(&lock) {
            taken += 1;
            count(taken);
            std::thread::sleep(LOCK_HELD);
            lock.unlock().unwrap();
        }
        std::thread::sleep(LOCK_POLL);
    }
}

fn hold(lock: &File) -> bool {
    match lock.try_lock() {
        Ok(()) => true,
        Err(TryLockError::WouldBlock) => false,
        Err(TryLockError::Error(error)) => panic!("{error}"),
    }
}
