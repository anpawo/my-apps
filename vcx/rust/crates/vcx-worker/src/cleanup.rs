//! Frees the disk space agent sessions leave behind. A worker starts it as a child of its own program after a turn (at
//! most hourly per project) and when a session closes: `vcx-worker cleanup <cwd> [--force] [--dry-run]`.
//!
//! Removed, each only when nothing was written inside it for its idle time and no process works in it:
//! - scratch over 100 MB in /tmp (any name, idle 24 h), VCX's own check and render folders (`vcx-*`) at any size, and
//!   mktemp's `tmp.*` in `$TMPDIR`; other small files are left to reboots;
//! - Rust incremental caches (`target/**/incremental/<crate>`, idle 24 h): a rebuild only recompiles the workspace crates;
//! - `target/` and `.build/` of the project's other git worktrees (idle 3 days);
//! - with Docker already running: dangling images, build cache over 3 days, anonymous unused volumes, and named compose
//!   volumes no container uses that no compose file declares, on the working tree or a branch committed in the last
//!   7 days (the database an upgrade or a branch left behind).

mod command;
mod docker;
mod files;
mod sweeps;

use command::{GIT, output};
use files::{real, size_kb, written_within};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

pub const COMMAND: &str = "cleanup";
/// A test worker writes the arguments of each run here, in its runtime home: the real sweep goes through his /tmp.
pub const TEST_LOG: &str = "cleanup.log";
const FORCE: &str = "--force";
const DRY_RUN: &str = "--dry-run";
const DISABLED: &str = "VCX_NO_CLEANUP";
const STATE_VARIABLE: &str = "VCX_CLEANUP_STATE";
const STATE: &str = ".local/state/vcx-cleanup";
const TEMPORARY: &str = "/private/tmp";
const THROTTLE: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);
const KB_PER_GB: f64 = 1_048_576.0;

/// What a session's end of turn does about the disk.
#[derive(Debug, Clone)]
pub enum Cleanup {
    Sweep,
    Recorded(PathBuf),
}

impl Cleanup {
    /// Starts the sweep at background priority and leaves it; nothing waits on it but a thread that reaps it.
    pub fn start(&self, cwd: &str, force: bool) {
        let mut arguments = vec![cwd.to_owned()];
        if force {
            arguments.push(FORCE.into());
        }
        match self {
            Self::Recorded(log) => {
                let line = serde_json::json!(arguments);
                let _ = OpenOptions::new().append(true).create(true).open(log).and_then(|mut log| writeln!(log, "{line}"));
            }
            Self::Sweep if std::env::var_os(DISABLED).is_some() => {}
            Self::Sweep => spawn(&arguments),
        }
    }
}

fn spawn(arguments: &[String]) {
    let Ok(program) = std::env::current_exe() else { return };
    let mut command = Command::new(program);
    command.arg(COMMAND).args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::process::CommandExt;
        // setpriority is safe between fork and exec.
        unsafe {
            command.pre_exec(|| {
                libc::setpriority(libc::PRIO_DARWIN_PROCESS, 0, libc::PRIO_DARWIN_BG);
                Ok(())
            });
        }
    }
    if let Ok(mut child) = command.spawn() {
        std::thread::spawn(move || child.wait());
    }
}

/// What one run removes, or would.
#[derive(Default)]
struct Sweep {
    dry: bool,
    freed: Vec<Freed>,
}

struct Freed {
    kb: u64,
    what: String,
    why: String,
}

impl Sweep {
    fn remove(&mut self, path: &Path, why: &str, kb: u64) {
        self.note(kb, path.to_string_lossy().into_owned(), why);
        if !self.dry {
            files::remove(path);
        }
    }

    fn note(&mut self, kb: u64, what: String, why: &str) {
        self.freed.push(Freed { kb, what, why: why.to_owned() });
    }

    fn lines(&self) -> Vec<String> {
        let (now, verb) = (jiff::Zoned::now().strftime("%Y-%m-%d %H:%M"), if self.dry { "would free" } else { "freed" });
        self.freed.iter().map(|freed| format!("{now} {verb} {:.2} GB {} ({})", freed.kb as f64 / KB_PER_GB, freed.what, freed.why)).collect()
    }
}

/// `vcx-worker cleanup`.
pub fn run(arguments: &[String]) -> i32 {
    // An install signals every process of this image: only a worker answers, and a sweep it cut would not retry for an hour.
    // SAFETY: no handler is installed, the signal is only ignored.
    unsafe { libc::signal(libc::SIGUSR1, libc::SIG_IGN) };
    let has = |flag: &str| arguments.iter().any(|argument| argument == flag);
    let named = arguments.iter().find(|argument| !argument.starts_with("--")).map(PathBuf::from);
    let Some(cwd) = named.or_else(|| std::env::current_dir().ok()) else { return 1 };
    let home = vcx_config::homes::home_directory();
    let state = std::env::var_os(STATE_VARIABLE).map_or_else(|| home.join(STATE), PathBuf::from);
    match sweep(&real(&cwd), &home, &state, has(FORCE), has(DRY_RUN)) {
        Ok(text) => {
            print!("{text}");
            0
        }
        Err(error) => {
            eprintln!("cleanup: {error}");
            1
        }
    }
}

fn sweep(cwd: &Path, home: &Path, state: &Path, force: bool, dry: bool) -> std::io::Result<String> {
    fs::create_dir_all(state)?;
    let lock = File::create(state.join("lock"))?;
    if lock.try_lock().is_err() {
        return Ok(String::new());
    }
    let mut sweep = Sweep { dry, ..Sweep::default() };
    let force = force || dry;
    let working = command::working_folders();
    if !throttled(state, "_global", force)? {
        sweep.temporary(&[(Path::new(TEMPORARY), ""), (&std::env::temp_dir(), "tmp.")], &working, sweeps::SCRATCH);
        sweep.docker();
    }
    let repository = output(Command::new(GIT).arg("-C").arg(cwd).args(["rev-parse", "--show-toplevel"]));
    if !repository.is_empty() && Path::new(&repository) != home && !throttled(state, &repository, force)? {
        let repository = Path::new(&repository);
        let shared = output(Command::new(GIT).arg("-C").arg(repository).args(["rev-parse", "--git-common-dir"]));
        sweep.incremental(repository, DAY);
        if let Some(main) = real(&repository.join(shared)).parent() {
            sweep.worktrees(main, repository, &working);
        }
    }
    let lines = sweep.lines();
    if !lines.is_empty() && !dry {
        writeln!(OpenOptions::new().append(true).create(true).open(state.join("log"))?, "{}", lines.join("\n"))?;
    }
    let total = sweep.freed.iter().map(|freed| freed.kb).sum::<u64>() as f64 / KB_PER_GB;
    Ok(lines.into_iter().chain([format!("total {total:.2} GB")]).map(|line| line + "\n").collect())
}

/// Whether `key` was swept within the hour; otherwise its hour starts now.
fn throttled(state: &Path, key: &str, force: bool) -> std::io::Result<bool> {
    let name = key.trim_matches('/').replace('/', "_");
    let stamp = state.join(if name.is_empty() { "root" } else { &name });
    let swept = fs::metadata(&stamp).and_then(|info| info.modified());
    if !force && swept.is_ok_and(|at| at.elapsed().unwrap_or_default() < THROTTLE) {
        return Ok(true);
    }
    File::create(&stamp)?.set_modified(SystemTime::now())?;
    Ok(false)
}

#[cfg(test)]
mod tests;
