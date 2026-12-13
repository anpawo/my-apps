//! What the sweep reads of a folder before it removes one. No link is followed.

use super::command::output_within;
use std::fs::{self, DirEntry};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

const DU: &str = "/usr/bin/du";
const DU_TIMEOUT: Duration = Duration::from_secs(300);

/// `path` with its links resolved, or as given when it is gone.
pub fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

pub fn entries(folder: &Path) -> Vec<DirEntry> {
    fs::read_dir(folder).into_iter().flatten().flatten().collect()
}

/// The folders in `folder`, links left out.
pub fn folders(folder: &Path) -> Vec<PathBuf> {
    entries(folder).into_iter().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path()).collect()
}

/// Whether anything in `path` was written in the last `idle`; a path that cannot be read counts as just written.
pub fn written_within(path: &Path, idle: Duration) -> bool {
    let Some(cutoff) = SystemTime::now().checked_sub(idle) else { return true };
    let after = |path: &Path| fs::symlink_metadata(path).and_then(|info| info.modified()).map(|at| at > cutoff);
    after(path).unwrap_or(true) || holds(path, &|entry| after(entry).unwrap_or(false))
}

fn holds(folder: &Path, test: &impl Fn(&Path) -> bool) -> bool {
    entries(folder).into_iter().any(|entry| test(&entry.path()) || (entry.file_type().is_ok_and(|kind| kind.is_dir()) && holds(&entry.path(), test)))
}

pub fn size_kb(path: &Path) -> u64 {
    let printed = output_within(Command::new(DU).arg("-sk").arg(path), DU_TIMEOUT).unwrap_or_default();
    printed.split_whitespace().next().and_then(|kb| kb.parse().ok()).unwrap_or(0)
}

/// Removes all of `path` it can: a file that refuses keeps its folders, the rest goes.
pub fn remove(path: &Path) {
    if fs::symlink_metadata(path).is_ok_and(|info| info.is_dir()) {
        entries(path).iter().for_each(|entry| remove(&entry.path()));
        let _ = fs::remove_dir(path);
    } else {
        let _ = fs::remove_file(path);
    }
}
