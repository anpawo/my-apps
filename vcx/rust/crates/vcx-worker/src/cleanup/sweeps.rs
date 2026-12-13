//! Idle scratch, Rust incremental caches and the builds of other worktrees.

use super::command::{GIT, output};
use super::files::{entries, folders, real};
use super::{DAY, Sweep, size_kb, written_within};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const KEPT: [&str; 8] = ["claude", "com.apple", "tmux-", "launch-", "ssh-", "fleet", "powerlog", "."];
const OWN: &str = "vcx-";
const BUILD_FOLDERS: [&str; 2] = ["target", ".build"];
const WORKTREE_IDLE: Duration = Duration::from_secs(3 * DAY.as_secs());
const CARGO_TAG: &str = "CACHEDIR.TAG";
const NOT_SEARCHED: [&str; 3] = [".git", "node_modules", ".build"];
/// How deep in a repository a `target` is looked for, and an `incremental` in a target.
const TARGET_DEPTH: usize = 3;
const INCREMENTAL_DEPTH: usize = 3;

/// How long scratch stays untouched, and the size it must reach, before it goes.
pub struct Scratch {
    pub idle: Duration,
    pub least_kb: u64,
}

pub const SCRATCH: Scratch = Scratch { idle: DAY, least_kb: 100 * 1024 };

impl Sweep {
    /// The idle entries of each folder whose name starts with its prefix.
    pub fn temporary(&mut self, roots: &[(&Path, &str)], working: &[PathBuf], limits: Scratch) {
        // SAFETY: getuid has no preconditions.
        let account = unsafe { libc::getuid() };
        for (root, prefix) in roots {
            for entry in entries(root) {
                let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
                let Ok(info) = entry.metadata() else { continue };
                let kept = KEPT.iter().any(|kept| name.starts_with(kept)) || !name.starts_with(prefix);
                if kept || info.uid() != account || !(info.is_dir() || info.is_file()) || written_within(&path, limits.idle) || busy(&path, working) {
                    continue;
                }
                let kb = size_kb(&path);
                if kb >= limits.least_kb || name.starts_with(OWN) {
                    self.remove(&path, "idle scratch", kb);
                }
            }
        }
    }

    pub fn incremental(&mut self, repository: &Path, idle: Duration) {
        let mut caches = Vec::new();
        for target in targets(repository, TARGET_DEPTH) {
            incremental_folders(&target, INCREMENTAL_DEPTH, &mut caches);
        }
        for cache in caches.iter().flat_map(|folder| folders(folder)) {
            if !written_within(&cache, idle) {
                self.remove(&cache, "idle Rust incremental cache", size_kb(&cache));
            }
        }
    }

    pub fn worktrees(&mut self, repository: &Path, own: &Path, working: &[PathBuf]) {
        let git = |arguments: &[&str]| output(Command::new(GIT).arg("-C").arg(repository).arg("worktree").args(arguments));
        git(&["prune"]);
        let listed = git(&["list", "--porcelain"]);
        for tree in listed.lines().filter_map(|line| line.strip_prefix("worktree ")).map(Path::new) {
            if real(tree) == real(own) {
                continue;
            }
            for build in BUILD_FOLDERS.map(|name| tree.join(name)) {
                if build.is_dir() && !busy(tree, working) && !written_within(&build, WORKTREE_IDLE) {
                    self.remove(&build, "idle build folder of another worktree", size_kb(&build));
                }
            }
        }
    }
}

fn busy(path: &Path, working: &[PathBuf]) -> bool {
    let path = real(path);
    working.iter().any(|folder| folder.starts_with(&path))
}

/// Cargo's target folders in `folder`, down to `depth` folders below it.
fn targets(folder: &Path, depth: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for child in folders(folder) {
        let name = child.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if name == "target" && child.join(CARGO_TAG).exists() {
            found.push(child);
        } else if depth > 0 && !NOT_SEARCHED.contains(&name.as_str()) {
            found.extend(targets(&child, depth - 1));
        }
    }
    found
}

fn incremental_folders(folder: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    if folder.file_name().is_some_and(|name| name == "incremental") {
        found.push(folder.to_path_buf());
    } else if depth > 0 {
        folders(folder).iter().for_each(|child| incremental_folders(child, depth - 1, found));
    }
}
