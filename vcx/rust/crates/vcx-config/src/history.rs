//! His history import (my-setup's `dream.py`), told of each conversation VCX saves or archives.

use crate::homes::home_directory;
use std::fs::{self, OpenOptions};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

const IMPORT: &str = "self/my-setup/macos/dream/dream.py";
const PYTHON: &str = "/usr/bin/python3";
const STATE: &str = ".local/state";

/// Starts the import of `path` (a snapshot, or the archive with the conversation's id) and leaves it. Only the app's own
/// worker folder is told of, so a test's never is. A missed call is made up for by the import's own schedule.
pub fn notify(path: &Path, record: Option<&str>) {
    notify_from(&home_directory(), path, record);
}

fn notify_from(home: &Path, path: &Path, record: Option<&str>) {
    let (state, script) = (home.join(STATE), home.join(IMPORT));
    if !path.starts_with(state.join("vcx-rust/worker")) || !script.is_file() {
        return;
    }
    let logs = state.join("dream");
    let Ok(log) = fs::create_dir_all(&logs).and_then(|()| OpenOptions::new().append(true).create(true).open(logs.join("dream.log"))) else { return };
    let Ok(errors) = log.try_clone() else { return };
    let mut command = Command::new(PYTHON);
    command.args(["-u", "-I"]).arg(script).arg("sync-vcx").arg(path).args(record);
    command.env_remove("CLAUDE_PID").stdin(Stdio::null()).stdout(log).stderr(errors);
    // setsid is safe between fork and exec.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    if let Ok(mut child) = command.spawn() {
        std::thread::spawn(move || child.wait());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    const WAIT: Duration = Duration::from_secs(20);

    /// A home whose import prints its arguments, which land in the import's log.
    fn home(name: &str) -> std::path::PathBuf {
        let home = std::env::temp_dir().join(format!("vcx-history-{name}-{}", std::process::id()));
        let script = home.join(IMPORT);
        fs::create_dir_all(script.parent().unwrap()).unwrap();
        fs::write(script, "import sys\nprint(*sys.argv[1:])\n").unwrap();
        home
    }

    #[test]
    fn tells_the_import_which_conversation_of_the_archive_changed() {
        let home = home("archive");
        let archive = home.join(".local/state/vcx-rust/worker/conversations.sqlite");

        notify_from(&home, &archive, Some("id-1"));

        let started = Instant::now();
        let expected = format!("sync-vcx {} id-1\n", archive.display());
        while fs::read_to_string(home.join(".local/state/dream/dream.log")).unwrap_or_default() != expected {
            assert!(started.elapsed() < WAIT, "the import never logged {expected}");
            std::thread::sleep(Duration::from_millis(20));
        }
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn tells_nothing_of_a_folder_that_is_not_the_apps() {
        let home = home("elsewhere");

        notify_from(&home, &home.join("other/conversations.sqlite"), None);

        assert!(!home.join(".local/state/dream").exists());
        fs::remove_dir_all(home).unwrap();
    }
}
