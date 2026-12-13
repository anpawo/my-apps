//! Docker's leftovers, only when it already runs: nothing here starts it.

use super::command::{GIT, output, output_within};
use super::files::entries;
use super::{DAY, Sweep};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const FALLBACK: &str = "/usr/local/bin/docker";
const INFO_TIMEOUT: Duration = Duration::from_secs(10);
const PRUNE_TIMEOUT: Duration = Duration::from_secs(300);
const PRUNES: [&[&str]; 3] = [&["image", "prune", "-f"], &["builder", "prune", "-f", "--filter", "until=72h"], &["volume", "prune", "-f"]];
const FOLDER_LABEL: &str = "com.docker.compose.project.working_dir";
const VOLUME_LABEL: &str = "com.docker.compose.volume";
/// A branch committed within this still needs the volumes its compose files declare.
const RECENT_BRANCH: Duration = Duration::from_secs(7 * DAY.as_secs());

impl Sweep {
    pub fn docker(&mut self) {
        let docker = program();
        if output_within(Command::new(&docker).args(["info", "--format", "{{.ServerVersion}}"]), INFO_TIMEOUT).unwrap_or_default().is_empty() {
            return;
        }
        let prunes = if self.dry { &[][..] } else { &PRUNES };
        for prune in prunes {
            let printed = output_within(Command::new(&docker).args(*prune), PRUNE_TIMEOUT).unwrap_or_default();
            if printed.contains("reclaimed") {
                self.note(0, format!("docker {}", prune[..2].join(" ")), printed.lines().last().unwrap_or_default());
            }
        }
        for name in output(Command::new(&docker).args(["volume", "ls", "-q", "--filter", "dangling=true"])).lines() {
            if orphaned(&docker, name) && (self.dry || output_within(Command::new(&docker).args(["volume", "rm", name]), INFO_TIMEOUT).is_some()) {
                self.note(0, format!("docker volume {name}"), "orphaned compose volume (no recent branch declares it)");
            }
        }
    }
}

fn program() -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).map(|folder| folder.join("docker")).find(|file| file.is_file()).unwrap_or_else(|| FALLBACK.into())
}

fn orphaned(docker: &Path, volume: &str) -> bool {
    let inspected: Value = serde_json::from_str(&output(Command::new(docker).args(["volume", "inspect", volume]))).unwrap_or_default();
    let label = |name: &str| inspected[0]["Labels"][name].as_str().filter(|value| !value.is_empty());
    let (Some(folder), Some(key)) = (label(FOLDER_LABEL), label(VOLUME_LABEL)) else { return false };
    !Path::new(folder).is_dir() || !declared(key, Path::new(folder))
}

/// Whether a compose file declares `volume`, in `folder` as it stands or on one of its recent branches.
pub fn declared(volume: &str, folder: &Path) -> bool {
    let here = entries(folder).into_iter().filter(|entry| compose(&entry.file_name().to_string_lossy()));
    here.into_iter().any(|entry| std::fs::read(entry.path()).is_ok_and(|text| names(&String::from_utf8_lossy(&text), volume))) || declared_on_a_branch(volume, folder)
}

fn declared_on_a_branch(volume: &str, folder: &Path) -> bool {
    let git = |arguments: &[&str]| output(Command::new(GIT).arg("-C").arg(folder).args(arguments));
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().saturating_sub(RECENT_BRANCH).as_secs();
    let branches = git(&["for-each-ref", "--format=%(committerdate:unix) %(refname)", "refs/heads"]);
    let recent = branches.lines().filter_map(|line| line.split_once(' ')).filter(|(stamp, _)| stamp.parse::<u64>().is_ok_and(|stamp| stamp >= since));
    recent.into_iter().any(|(_, branch)| {
        let files = git(&["ls-tree", "--name-only", branch]);
        files.lines().filter(|name| compose(name)).any(|name| names(&git(&["show", &format!("{branch}:{name}")]), volume))
    })
}

fn compose(name: &str) -> bool {
    name.contains("compose") && (name.ends_with(".yml") || name.ends_with(".yaml"))
}

fn names(text: &str, volume: &str) -> bool {
    text.lines().map(str::trim).any(|line| line.trim_end_matches(':') == volume || line.strip_prefix(volume).is_some_and(|rest| rest.starts_with(':')))
}
