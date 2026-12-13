//! The archive's operations, each run by this worker's own image in a process of its own, with one of the flags below
//! and its request on standard input. An operation moves provider history for seconds: the worker goes on serving
//! meanwhile, and one that replaces its image (`swap.rs`) or crashes neither cuts it half way nor drops its file locks, as
//! it would those of a thread.

use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

pub const ARCHIVE: &str = "--archive";
pub const TRACES: &str = "--archive-traces";

pub fn command(flag: &str) -> io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command.arg(flag).stdin(Stdio::piped()).stderr(Stdio::null());
    // An update signals every process of this image, and only the worker answers it.
    // SAFETY: signal is safe between fork and exec, which keeps an ignored signal ignored.
    unsafe {
        command.pre_exec(|| {
            libc::signal(libc::SIGUSR1, libc::SIG_IGN);
            Ok(())
        });
    }
    Ok(command)
}

/// Runs the operation these arguments name and prints its answer; `None` when they start a worker.
pub fn run(args: &[String]) -> Option<i32> {
    let flag = args.first().filter(|flag| [ARCHIVE, TRACES].contains(&flag.as_str()))?;
    let mut request = Vec::new();
    // A request cut short is not JSON: the operation refuses it.
    let _ = io::stdin().read_to_end(&mut request);
    let answer = if flag == ARCHIVE { vcx_archive::conversations(&request) } else { Ok(vcx_archive::traces(&request)) };
    let (text, status) = answer.map_or_else(|failure| (failure, 1), |answer| (answer, 0));
    // The worker that asked may be gone since.
    let _ = writeln!(io::stdout(), "{text}");
    Some(status)
}
