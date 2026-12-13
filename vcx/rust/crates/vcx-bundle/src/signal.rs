//! Tells this bundle's running processes that their program changed.

use crate::Outcome;
use crate::places::program;
use std::path::Path;
use std::process::Command;

pub fn update(installed: &Path, worker: bool, app: bool) -> Outcome {
    if !worker && !app {
        return Ok(());
    }
    let output = Command::new("/bin/ps").args(["-axo", "pid=,comm="]).output().map_err(|error| format!("cannot run ps: {error}"))?;
    // ~/Applications can be a link to the folder the app was opened from: ps names it by either path.
    let resolved = installed.canonicalize().unwrap_or_else(|_| installed.to_owned());
    for (pid, image) in String::from_utf8_lossy(&output.stdout).lines().filter_map(|line| line.trim().split_once(' ')) {
        let runs = |name: &str| [installed, &resolved].iter().any(|bundle| program(bundle, name) == Path::new(image.trim()));
        let part = match () {
            () if worker && runs("vcx-worker") => "worker",
            () if app && runs("vcx-rust") => "app",
            () => continue,
        };
        // SAFETY: the pid runs a program of this bundle, which takes SIGUSR1 as "the build at your path changed".
        if pid.parse().is_ok_and(|pid| unsafe { libc::kill(pid, libc::SIGUSR1) } == 0) {
            println!("updating {part} {pid}");
        }
    }
    Ok(())
}
