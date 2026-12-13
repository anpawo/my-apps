//! Who has a file open, as `lsof` tells it: a file a process may still write is neither archived nor removed.

use crate::error::{Error, Result, refuse};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const LSOF: &str = "/usr/sbin/lsof";
const HISTORY_TIMEOUT: Duration = Duration::from_secs(30);
const TRACE_TIMEOUT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(2);
/// What `lsof` exits with when nothing has the files open, and also when it failed, which its error output tells.
const NONE_OPEN: i32 = 1;

fn lsof(arguments: &[&str], paths: &[&Path], timeout: Duration) -> Result<Output> {
    let mut child = Command::new(LSOF).args(arguments).arg("--").args(paths).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let deadline = Instant::now() + timeout;
    while child.try_wait()?.is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return refuse("lsof did not answer in time");
        }
        std::thread::sleep(POLL);
    }
    Ok(child.wait_with_output()?)
}

pub(crate) fn none_open(paths: &[&Path]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let output = lsof(&["-t"], paths, HISTORY_TIMEOUT)?;
    if output.status.code() != Some(NONE_OPEN) || !output.stdout.is_empty() || !output.stderr.is_empty() {
        return refuse("Native history may still be open; source files kept");
    }
    Ok(())
}

pub(crate) fn trace_is_open(path: &Path) -> Result<bool> {
    let output = lsof(&["-F", "f"], &[path], TRACE_TIMEOUT)?;
    let code = output.status.code().filter(|code| [0, NONE_OPEN].contains(code) && output.stderr.is_empty());
    let code = code.ok_or_else(|| Error::new("Trace source handles could not be checked"))?;
    Ok(code == 0 || !output.stdout.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Fixture;

    #[test]
    fn a_file_is_open_while_a_process_holds_it_and_free_after() {
        let fixture = Fixture::new();
        let path = fixture.root.join("held");
        let held = std::fs::File::create(&path).unwrap();

        let (while_held, traced) = (none_open(&[&path]), trace_is_open(&path).unwrap());
        drop(held);

        assert_eq!(while_held.unwrap_err().to_string(), "Native history may still be open; source files kept");
        assert!(traced);
        assert!(none_open(&[&path]).is_ok());
        assert!(!trace_is_open(&path).unwrap());
    }

    #[test]
    fn a_file_that_cannot_be_checked_is_not_called_free() {
        let fixture = Fixture::new();

        assert!(none_open(&[&fixture.root.join("missing")]).is_err());
        assert!(trace_is_open(&fixture.root.join("missing")).is_err());
    }
}
