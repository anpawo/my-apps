//! What filled the disk: an hourly `du` of the folders that hold it, kept a week, and the folders that grew by half a
//! gigabyte or more since about a day ago.

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

const THRESHOLD: i64 = 500_000_000;
const SCAN_EVERY: f64 = 3600.0;
/// Free space swings by the threshold every few minutes (builds, swap), and each scan is a minute of `du`.
const SCAN_AT_MOST_EVERY: f64 = 15.0 * 60.0;
const DAY: f64 = 86_400.0;
const KEPT: f64 = 7.0 * DAY;
/// Kilobytes under which a folder is left out: one that was under it a day ago reads as grown from nothing.
const SMALLEST_KB: i64 = 51_200;
/// How often the app asks whether a scan is due.
pub(crate) const ASK_EVERY: Duration = Duration::from_secs(60);

#[derive(Clone, Default)]
struct Snapshot {
    /// Seconds since 1970.
    at: f64,
    free: i64,
    /// Kilobytes per folder, three levels down.
    kb: BTreeMap<String, i64>,
}

#[derive(Default)]
struct State {
    snapshots: Vec<Snapshot>,
    loaded: bool,
    scanning: bool,
}

#[derive(Default)]
pub(crate) struct Growth {
    file: PathBuf,
    state: Mutex<State>,
}

impl Growth {
    pub(crate) fn kept_in(file: PathBuf) -> Self {
        Self { file, state: Mutex::default() }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if !state.loaded {
            state.loaded = true;
            state.snapshots = fs::read(&self.file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).map(|saved: Value| read(&saved)).unwrap_or_default();
        }
        state
    }

    /// Scans when one is due: about a minute, on its caller's thread.
    pub(crate) fn scan_if_due(&self) {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64());
        let free = i64::try_from(super::disk().0).unwrap_or(i64::MAX);
        {
            let mut state = self.state();
            let (at, was) = state.snapshots.last().map_or((0.0, 0), |last| (last.at, last.free));
            if state.scanning || !due(now - at, free - was) {
                return;
            }
            state.scanning = true;
        }
        let kb = measure();
        let mut state = self.state();
        state.scanning = false;
        if kb.is_empty() {
            return;
        }
        state.snapshots.retain(|snapshot| now - snapshot.at < KEPT);
        state.snapshots.push(Snapshot { at: now, free, kb });
        let saved = write(&state.snapshots).to_string();
        drop(state);
        if let Err(problem) = vcx_config::write_private(&self.file, saved.as_bytes()) {
            eprintln!("vcx-rust: {problem}");
        }
    }

    /// The folders that grew, biggest first, and since when; without `since`, only one reading or none was taken.
    pub(super) fn report(&self) -> Value {
        let state = self.state();
        let Some((now, base)) = state.snapshots.split_last().and_then(|(now, earlier)| {
            Some((now, earlier.iter().rev().find(|snapshot| now.at - snapshot.at >= DAY).or(earlier.first())?))
        }) else {
            return json!({"since": null, "rows": []});
        };
        let home = vcx_config::homes::home_directory();
        let rows: Vec<Value> = grown(&base.kb, &now.kb, base.free - now.free).into_iter().map(|(path, bytes)| {
            let shown = Path::new(&path).strip_prefix(&home).map_or(path.clone(), |inner| format!("~/{}", inner.display()));
            json!({"path": shown, "bytes": bytes})
        }).collect();
        json!({"since": base.at, "rows": rows})
    }
}

fn due(elapsed: f64, free_change: i64) -> bool {
    elapsed >= SCAN_EVERY || (elapsed >= SCAN_AT_MOST_EVERY && free_change.abs() >= THRESHOLD)
}

fn roots() -> [String; 4] {
    [vcx_config::homes::home_directory().to_string_lossy().into_owned(), "/Applications".into(), "/Library".into(), "/private/var".into()]
}

fn measure() -> BTreeMap<String, i64> {
    // Background QoS keeps it on the efficiency cores with throttled I/O; `nice` does neither. `.mounts` is sshfs:
    // remote disks, not this one.
    let output = Command::new("/usr/sbin/taskpolicy").args(["-b", "/usr/bin/du", "-x", "-d", "3", "-k", "-I", ".mounts"]).args(roots()).stderr(Stdio::null()).output();
    let Ok(output) = output else { return BTreeMap::new() };
    String::from_utf8_lossy(&output.stdout).lines().filter_map(|line| {
        let (size, path) = line.split_once('\t')?;
        let size = size.trim().parse().ok().filter(|size| *size >= SMALLEST_KB)?;
        Some((path.to_owned(), size))
    }).collect()
}

/// The deepest folders that grew by the threshold, a parent too when what grew in it outside those is still that much,
/// then whatever the drop in free space leaves unexplained.
fn grown(old: &BTreeMap<String, i64>, new: &BTreeMap<String, i64>, free_drop: i64) -> Vec<(String, i64)> {
    let deltas: BTreeMap<&str, i64> = new.iter().map(|(path, size)| (path.as_str(), (size - old.get(path).unwrap_or(&0)) * 1024)).collect();
    let mut deepest: Vec<_> = deltas.iter().filter(|(_, delta)| **delta >= THRESHOLD).collect();
    deepest.sort_by_key(|(path, _)| std::cmp::Reverse(path.len()));
    let mut kept: Vec<(String, i64)> = Vec::new();
    for (path, delta) in deepest {
        let inside: i64 = kept.iter().filter(|(child, _)| child.strip_prefix(path).is_some_and(|rest| rest.starts_with('/'))).map(|(_, bytes)| bytes).sum();
        if delta - inside >= THRESHOLD {
            kept.push(((*path).to_owned(), delta - inside));
        }
    }
    kept.sort_by_key(|(_, bytes)| std::cmp::Reverse(*bytes));
    let tracked: i64 = roots().iter().filter_map(|root| deltas.get(root.as_str())).sum();
    if free_drop - tracked >= THRESHOLD {
        kept.push(("System, snapshots, other".into(), free_drop - tracked));
    }
    kept
}

fn read(saved: &Value) -> Vec<Snapshot> {
    let snapshot = |value: &Value| Some(Snapshot {
        at: value["at"].as_f64()?,
        free: value["free"].as_i64()?,
        kb: value["kb"].as_object()?.iter().filter_map(|(path, size)| Some((path.clone(), size.as_i64()?))).collect(),
    });
    saved.as_array().into_iter().flatten().filter_map(snapshot).collect()
}

fn write(snapshots: &[Snapshot]) -> Value {
    snapshots.iter().map(|snapshot| json!({"at": snapshot.at, "free": snapshot.free, "kb": snapshot.kb})).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB_IN_KB: i64 = 1_000_000;

    fn sizes(folders: &[(&str, i64)]) -> BTreeMap<String, i64> {
        folders.iter().map(|(path, gb)| ((*path).to_owned(), gb * GB_IN_KB)).collect()
    }

    #[test]
    fn names_the_deepest_folder_that_grew_and_what_no_folder_explains() {
        let old = sizes(&[("/Library", 10), ("/Library/Caches", 4), ("/Applications", 20)]);
        let new = sizes(&[("/Library", 13), ("/Library/Caches", 7), ("/Applications", 20)]);

        let rows = grown(&old, &new, 5 * 1024 * GB_IN_KB);

        assert_eq!(rows, [("/Library/Caches".into(), 3 * 1024 * GB_IN_KB), ("System, snapshots, other".into(), 2 * 1024 * GB_IN_KB)]);
    }

    #[test]
    fn scans_each_hour_or_sooner_when_the_free_space_moved() {
        assert_eq!([due(3601.0, 0), due(1000.0, THRESHOLD), due(1000.0, 0), due(60.0, THRESHOLD)], [true, true, false, false]);
    }

    #[test]
    fn measures_from_the_reading_a_day_before_the_last() {
        let snapshot = |at: f64, gb: i64| Snapshot { at, free: 0, kb: sizes(&[("/Applications", gb)]) };
        let state = State { snapshots: vec![snapshot(0.0, 1), snapshot(DAY, 5), snapshot(2.0 * DAY, 8), snapshot(2.0 * DAY + 60.0, 9)], loaded: true, scanning: false };
        let growth = Growth { file: PathBuf::new(), state: Mutex::new(state) };

        let report = growth.report();

        assert_eq!(report, json!({"since": DAY, "rows": [{"path": "/Applications", "bytes": 4 * 1024 * GB_IN_KB}]}));
        assert_eq!(read(&write(&growth.state().snapshots)).len(), 4, "the readings come back from their file");
    }
}
