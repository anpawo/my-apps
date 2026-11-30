//! The task bar (Swift `TaskBoard`): the task of every window of the app, as its agent wrote it to $VCX_TASK_FILE,
//! grouped by project; each page gets the list with its own window marked current.

use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::time::Duration;

/// The agent is asked for at most this many characters; a longer line is cut, as the Swift bar cuts it.
pub const LONGEST_TASK: usize = 40;
/// How often the task files are read again (Swift `progressTick`).
pub const TICK: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    pub group: String,
    pub task: String,
    pub state: &'static str,
}

/// The first line of the task file, trimmed and cut; `None` while the agent has written none.
pub fn task(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let line = text.lines().next()?.trim();
    (!line.is_empty()).then(|| line.chars().take(LONGEST_TASK).collect())
}

/// The window's one name (`vcx_cli::fleet::name`), from its Fleet label, its task goal and its first prompt.
pub fn name(summary: &vcx_shell::summary::Summary) -> String {
    let goal = summary.task_file.as_ref().and_then(|file| task(Path::new(file)));
    vcx_cli::fleet::name(summary.context.as_deref(), goal.as_deref(), summary.first_prompt.as_deref())
}

/// His projects' root: a task anywhere inside one of its folders is filed under that top folder.
const SELF_FOLDER: &str = "self";

/// The project a task is filed under: its folder with links resolved, cut to its top folder under ~/self.
pub fn group(cwd: &str) -> String {
    group_under(cwd, &vcx_config::homes::home_directory().join(SELF_FOLDER))
}

fn group_under(cwd: &str, root: &Path) -> String {
    let folder = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.into());
    let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_owned());
    let top = folder.strip_prefix(&root).ok().and_then(|inner| inner.components().next());
    top.map_or(folder.clone(), |top| root.join(top)).to_string_lossy().into_owned()
}

/// One list for both apps of an update, the older app's windows first, so a card keeps its place whichever app draws the bar.
pub fn merge(own: Vec<Entry>, peers: Vec<Entry>, peer_is_older: bool) -> Vec<Entry> {
    let (first, last) = if peer_is_older { (peers, own) } else { (own, peers) };
    first.into_iter().chain(last).collect()
}

/// The message one page gets: every entry, its own window's marked current.
pub fn message(entries: &[Entry], current: &str) -> Value {
    let entries: Vec<Value> = entries.iter().map(|entry| json!({"id": entry.id, "group": entry.group, "task": entry.task, "state": entry.state, "current": entry.id == current})).collect();
    json!({"type": "tasks", "entries": entries})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_first_line_of_the_task_file_trimmed_and_cut() {
        let folder = std::env::temp_dir().join(format!("vcx-app-tasks-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (short, long, blank) = (folder.join("short"), folder.join("long"), folder.join("blank"));
        fs::write(&short, "  Add a task bar to VCX  \nmore\n").unwrap();
        fs::write(&long, "x".repeat(LONGEST_TASK + 5)).unwrap();
        fs::write(&blank, "\n").unwrap();

        let read = [task(&short), task(&long).map(|task| task.len().to_string()), task(&blank), task(&folder.join("missing"))];

        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(read, [Some("Add a task bar to VCX".into()), Some(LONGEST_TASK.to_string()), None, None]);
    }

    #[test]
    fn files_a_task_under_its_top_folder_in_self() {
        let root = Path::new("/nonexistent-self");

        let groups = [group_under("/nonexistent-self/money/passive-income", root), group_under("/nonexistent-self/money", root), group_under("/nonexistent-self", root), group_under("/elsewhere/x", root)];

        assert_eq!(groups, ["/nonexistent-self/money", "/nonexistent-self/money", "/nonexistent-self", "/elsewhere/x"]);
    }

    #[test]
    fn lists_the_older_apps_windows_first_in_both_apps() {
        let entry = |id: &str| Entry { id: id.into(), group: "/p".into(), task: id.into(), state: "ready" };

        let in_old = merge(vec![entry("old")], vec![entry("new")], false);
        let in_new = merge(vec![entry("new")], vec![entry("old")], true);

        assert_eq!(in_old, in_new);
        assert_eq!(in_old.iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>(), ["old", "new"]);
    }

    #[test]
    fn marks_only_the_receiving_window_current() {
        let entries = [Entry { id: "A".into(), group: "/p".into(), task: "one".into(), state: "working" }, Entry { id: "B".into(), group: "/q".into(), task: "two".into(), state: "ready" }];

        let sent = message(&entries, "B");

        assert_eq!(sent["type"], "tasks");
        assert_eq!(sent["entries"].as_array().unwrap().iter().map(|entry| entry["current"].as_bool().unwrap()).collect::<Vec<_>>(), [false, true]);
        assert_eq!(sent["entries"][1], json!({"id": "B", "group": "/q", "task": "two", "state": "ready", "current": true}));
    }
}
