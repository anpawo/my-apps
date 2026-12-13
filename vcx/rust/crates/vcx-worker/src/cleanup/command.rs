//! The commands the sweep asks: an absent, failing or stuck one answers nothing, and what depends on it is left alone.

use super::files::real;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

pub const GIT: &str = "/usr/bin/git";
const LSOF: &str = "/usr/sbin/lsof";
const TIMEOUT: Duration = Duration::from_secs(60);
const LSOF_TIMEOUT: Duration = Duration::from_secs(30);

pub fn output(command: &mut Command) -> String {
    output_within(command, TIMEOUT).unwrap_or_default()
}

/// What `command` printed, trimmed; `None` unless it succeeded within `limit`.
pub fn output_within(command: &mut Command, limit: Duration) -> Option<String> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut printed = child.stdout.take()?;
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = printed.read_to_end(&mut bytes);
        let _ = sender.send(bytes);
    });
    let Ok(bytes) = receiver.recv_timeout(limit) else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    child.wait().ok().filter(|status| status.success())?;
    Some(String::from_utf8_lossy(&bytes).trim().to_owned())
}

/// The folder each running process works in.
pub fn working_folders() -> Vec<PathBuf> {
    let listed = output_within(Command::new(LSOF).args(["-n", "-d", "cwd", "-Fn"]), LSOF_TIMEOUT).unwrap_or_default();
    listed.lines().filter_map(|line| line.strip_prefix('n')).filter(|path| path.starts_with('/')).map(|path| real(path.as_ref())).collect()
}
