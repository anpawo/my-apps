//! The task bar: the task of every window of the app, as its agent wrote it to $VCX_TASK_FILE,
//! grouped by project; each page gets the list with its own window marked current.

use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// The agent is asked for at most this many characters; a longer line is cut.
pub const LONGEST_TASK: usize = 40;
/// How often the task files are read again.
pub const TICK: Duration = Duration::from_secs(2);
/// The state of a session whose window he closed and that still runs: its card brings the window back.
pub const DETACHED: &str = "detached";
/// The state of a window whose own turn is over while sessions linked to it still work (17/12: "u shouldn't be
/// showing green when ur sessions are working").
pub const LINKED: &str = "linked";

/// The state a window shows: its own, unless it is ready and a linked session still works (`LINKED`) or waits on
/// an approval (`waiting`).
pub fn shown_state(own: &'static str, linked: impl IntoIterator<Item = &'static str>) -> &'static str {
    if own != "ready" {
        return own;
    }
    let mut shown = own;
    for state in linked {
        match state {
            "waiting" => return "waiting",
            "working" | "pending" | "fresh" => shown = LINKED,
            _ => {}
        }
    }
    shown
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    pub group: String,
    /// The sub-project inside `group` (`sub`), empty for the group's own folder.
    pub sub: String,
    pub task: String,
    pub state: &'static str,
    /// Filed by its folder for want of a better place (a worktree, or the group's own folder): `refile` may move it.
    pub loose: bool,
    /// How far the work the session waits on is, from 0 to 1 ($VCX_PROGRESS_FILE).
    pub progress: Option<f64>,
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

/// The group and sub-project of a task in `cwd`, and whether it is loose (see `Entry::loose`).
pub fn placement(cwd: &str) -> (String, String, bool) {
    placement_under(cwd, &vcx_config::homes::home_directory().join(SELF_FOLDER))
}

fn placement_under(cwd: &str, root: &Path) -> (String, String, bool) {
    let folder = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.into());
    let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_owned());
    let repo = folder.ancestors().take_while(|dir| *dir != root).find(|dir| dir.join(".git").exists())
        .and_then(worktree_repository).filter(|repo| repo.starts_with(&root));
    let folder = repo.as_deref().unwrap_or(&folder);
    let top = folder.strip_prefix(&root).ok().and_then(|inner| inner.components().next());
    let group = top.map_or_else(|| folder.to_owned(), |top| root.join(top));
    let sub = sub_under(folder, &root);
    let loose = repo.is_some() || sub.is_empty();
    (group.to_string_lossy().into_owned(), sub, loose)
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|character: char| !character.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_owned).collect()
}

/// Puts each loose card in the sub-project of its group, among those the bar shows, that its name names most (a
/// `acmecapital` worktree named "Stele …" under `stele`, "Recon merge" at `s14` under `trade-recon`); a tie or no
/// match leaves it where its folder put it.
pub fn refile(mut entries: Vec<Entry>) -> Vec<Entry> {
    let shown: Vec<(String, String)> = entries.iter().filter(|entry| !entry.sub.is_empty()).map(|entry| (entry.group.clone(), entry.sub.clone())).collect();
    for entry in entries.iter_mut().filter(|entry| entry.loose) {
        let named = words(&entry.task);
        let mut subs: Vec<&str> = shown.iter().filter(|(group, _)| *group == entry.group).map(|(_, sub)| sub.as_str()).collect();
        subs.sort_unstable();
        subs.dedup();
        let mut scored: Vec<(usize, &str)> = subs.into_iter().map(|sub| (words(sub).iter().filter(|word| named.contains(word)).count(), sub)).filter(|(score, _)| *score > 0).collect();
        scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        match scored.as_slice() {
            [(first, _), (second, _), ..] if first == second => {}
            [(_, sub), ..] => entry.sub = (*sub).to_owned(),
            [] => {}
        }
    }
    entries
}

/// The sub-project a task is filed under inside its group, named as Fleet names a card (`Session.project`): the
/// sub-folder a `.fleet` file names, else the nearest git repository, a worktree standing for the repository it was cut
/// from; empty when that is the group's own folder.
fn sub_under(folder: &Path, root: &Path) -> String {
    let Ok(inner) = folder.strip_prefix(root) else { return String::new() };
    let parts: Vec<String> = inner.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
    let name = project(&parts, root, true).unwrap_or_default();
    if parts.first() == Some(&name) { String::new() } else { name }
}

fn worktree_repository(folder: &Path) -> Option<PathBuf> {
    let pointer = fs::read_to_string(folder.join(".git")).ok()?;
    let (main, _) = pointer.trim().strip_prefix("gitdir: ")?.split_once("/.git/worktrees/")?;
    let repo = folder.join(main);
    Some(fs::canonicalize(&repo).unwrap_or(repo))
}

/// `follow`: a worktree is followed to its repository once, so a repository pointing back at a worktree cannot loop.
fn project(parts: &[String], root: &Path, follow: bool) -> Option<String> {
    let dir = |depth: usize| root.join(parts[..depth].iter().collect::<PathBuf>());
    for depth in (1..=parts.len()).rev() {
        let Ok(text) = fs::read_to_string(dir(depth).join(".fleet")) else { continue };
        let names: Vec<&str> = text.lines().map(str::trim).filter(|name| !name.is_empty()).collect();
        if names.is_empty() {
            return Some(parts[depth - 1].clone());
        }
        for name in names {
            let sub: Vec<&str> = name.split('/').filter(|part| !part.is_empty()).collect();
            if !sub.is_empty() && parts.len() - depth >= sub.len() && parts[depth..depth + sub.len()].iter().zip(&sub).all(|(part, wanted)| part == wanted) {
                return sub.last().map(|last| (*last).to_owned());
            }
        }
    }
    for depth in (1..=parts.len()).rev() {
        let folder = dir(depth);
        if folder.join(".git").is_dir() {
            return Some(parts[depth - 1].clone());
        }
        let Some(repo) = worktree_repository(&folder) else { continue };
        return match repo.strip_prefix(root) {
            Ok(inner) if follow => project(&inner.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>(), root, false),
            _ => repo.file_name().map(|name| name.to_string_lossy().into_owned()),
        };
    }
    parts.first().cloned()
}

/// One list for every app of an update, the older apps' windows first, so a card keeps its place whichever app draws the bar.
pub fn merge(older: Vec<Entry>, own: Vec<Entry>, newer: Vec<Entry>) -> Vec<Entry> {
    older.into_iter().chain(own).chain(newer).collect()
}

/// How long a card missing from an update's lists stays drawn: a window handed from one app to the other is in
/// neither app's list for about a tick (the old app dropped it, the new one has no summary or record for it yet), and
/// its card blinked out and back in every bar for each window handed over (18/12: "les tabs ... ne fait que bouger").
pub const HANDOVER_GRACE: Duration = Duration::from_secs(6);

/// The cards last seen, and when, so `hold` can keep one that a handover drops for a moment.
pub type Seen = HashMap<String, (Entry, Instant)>;

/// During an update (`updating`), adds back each card seen within `HANDOVER_GRACE` that `entries` lacks; outside one, a
/// card that is gone is gone at once.
pub fn hold(mut entries: Vec<Entry>, seen: &mut Seen, now: Instant, updating: bool) -> Vec<Entry> {
    seen.retain(|_, (_, at)| updating && now.duration_since(*at) < HANDOVER_GRACE);
    let kept: Vec<Entry> = seen.iter().filter(|(id, _)| !entries.iter().any(|entry| entry.id == **id)).map(|(_, (entry, _))| entry.clone()).collect();
    for entry in &entries {
        seen.insert(entry.id.clone(), (entry.clone(), now));
    }
    entries.extend(kept);
    entries
}

/// How many gone cards keep their place, so a window reopened from its card, or after a relaunch, comes back where it was.
const REMEMBERED: usize = 200;

/// Where a card sits in the bar, kept across closes and launches.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub id: String,
    pub group: String,
    pub sub: String,
}

/// Puts the cards in the places they already hold, so closing a window moves no other card or group. A new card, or one
/// whose folder moved, goes after the last card of its sub-project, else of its project, else at the end.
pub fn arrange(mut entries: Vec<Entry>, places: &mut Vec<Place>) -> Vec<Entry> {
    for entry in &entries {
        let known = places.iter().position(|place| place.id == entry.id);
        if known.is_some_and(|at| places[at].group == entry.group && places[at].sub == entry.sub) {
            continue;
        }
        if let Some(at) = known {
            places.remove(at);
        }
        let after = |same: &dyn Fn(&Place) -> bool| places.iter().rposition(same).map(|at| at + 1);
        let at = after(&|place| place.group == entry.group && place.sub == entry.sub).or_else(|| after(&|place| place.group == entry.group)).unwrap_or(places.len());
        places.insert(at, Place { id: entry.id.clone(), group: entry.group.clone(), sub: entry.sub.clone() });
    }
    while places.len() > REMEMBERED {
        let Some(gone) = places.iter().position(|place| !entries.iter().any(|entry| entry.id == place.id)) else { break };
        places.remove(gone);
    }
    entries.sort_by_key(|entry| places.iter().position(|place| place.id == entry.id));
    entries
}

pub fn read_places(file: &Path) -> Vec<Place> {
    let Ok(text) = fs::read_to_string(file) else { return Vec::new() };
    let Ok(Value::Array(places)) = serde_json::from_str(&text) else { return Vec::new() };
    places.iter().filter_map(|place| Some(Place { id: place["id"].as_str()?.into(), group: place["group"].as_str()?.into(), sub: place["sub"].as_str()?.into() })).collect()
}

pub fn write_places(file: &Path, places: &[Place]) -> Result<(), String> {
    if let Some(folder) = file.parent() {
        vcx_config::private_folder(folder)?;
    }
    let places: Vec<Value> = places.iter().map(|place| json!({"id": place.id, "group": place.group, "sub": place.sub})).collect();
    vcx_config::write_private(file, (serde_json::to_string_pretty(&places).expect("JSON values") + "\n").as_bytes())
}

/// Whether a card goes in the bar of a window on desktops `desk` (macOS Spaces): its window shares one, or either side's
/// desktop is unknown (a minimized window, a windowless app), so it is listed everywhere.
pub fn same_desk(card: &[u64], desk: &[u64]) -> bool {
    card.is_empty() || desk.is_empty() || card.iter().any(|space| desk.contains(space))
}

/// The message one page gets: every entry, its own window's marked current, and those of another desktop (`here` false)
/// marked elsewhere: the bar lists them only while it is expanded.
pub fn message(entries: &[Entry], current: &str, here: impl Fn(&str) -> bool) -> Value {
    let entries: Vec<Value> = entries.iter().map(|entry| json!({"id": entry.id, "group": entry.group, "sub": entry.sub, "task": entry.task, "state": entry.state, "current": entry.id == current, "progress": entry.progress, "elsewhere": !here(&entry.id)})).collect();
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

        let groups = ["/nonexistent-self/money/passive-income", "/nonexistent-self/money", "/nonexistent-self", "/elsewhere/x"].map(|cwd| placement_under(cwd, root).0);

        assert_eq!(groups, ["/nonexistent-self/money", "/nonexistent-self/money", "/nonexistent-self", "/elsewhere/x"]);
    }

    #[test]
    fn groups_a_worktree_outside_self_with_its_repository() {
        let folder = std::env::temp_dir().join(format!("vcx-app-worktree-{}", std::process::id()));
        let root = folder.join("self");
        let repo = root.join("labs/clients/abc");
        let worktree = folder.join("abc-student-colors");
        let cwd = worktree.join("src");
        fs::create_dir_all(repo.join(".git/worktrees/abc-student-colors")).unwrap();
        fs::create_dir_all(&cwd).unwrap();
        fs::write(worktree.join(".git"), format!("gitdir: {}/.git/worktrees/abc-student-colors\n", repo.display())).unwrap();

        let placement = placement_under(&cwd.to_string_lossy(), &root);
        let group = fs::canonicalize(root.join("labs")).unwrap().to_string_lossy().into_owned();

        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(placement, (group, "abc".into(), true));
    }

    #[test]
    fn names_the_sub_project_as_fleet_does() {
        let root = std::env::temp_dir().join(format!("vcx-app-subs-{}", std::process::id()));
        for folder in ["apps/vcx/rust", "apps/fleet", "labs/clients/abc/abc-os", "labs/clients/abc/.git", "labs/clients/abc/abc-os/.git", "labs/worktrees/abc-fix", "notes/a"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        fs::write(root.join("apps/.fleet"), "vcx\nfleet\n").unwrap();
        fs::write(root.join("labs/worktrees/abc-fix/.git"), format!("gitdir: {}/labs/clients/abc/.git/worktrees/abc-fix\n", root.display())).unwrap();
        let sub = |cwd: &str| placement_under(&root.join(cwd).to_string_lossy(), &root).1;

        let subs = ["apps/vcx/rust", "apps/fleet", "apps", "labs/clients/abc", "labs/clients/abc/abc-os", "labs/worktrees/abc-fix", "notes/a"].map(sub);

        fs::remove_dir_all(&root).unwrap();
        assert_eq!(subs, ["vcx", "fleet", "", "abc", "abc-os", "abc", ""]);
    }

    #[test]
    fn moves_a_loose_card_into_the_shown_sub_project_its_name_names_most() {
        let loose = |id: &str, sub: &str, task: &str| Entry { task: task.into(), loose: true, ..card(id, "/s14", sub) };
        let entries = vec![card("a", "/s14", "stele"), card("b", "/s14", "trade-recon"), card("c", "/other", "recon"), loose("w", "trade-recon", "everywhere stele change"), loose("r", "", "Recon merge"), loose("t", "", "stele recon tie"), loose("n", "", "Fix bubble"), Entry { task: "stele".into(), ..card("f", "/s14", "trade-recon") }];

        let subs: Vec<String> = refile(entries).into_iter().map(|entry| entry.sub).collect();

        assert_eq!(subs, ["stele", "trade-recon", "recon", "stele", "trade-recon", "", "", "trade-recon"]);
    }

    #[test]
    fn shows_a_ready_window_purple_while_a_linked_session_works_and_waiting_while_one_asks() {
        let cases = [("ready", vec!["working", "ready"]), ("ready", vec!["ready", "waiting", "working"]), ("ready", vec!["ready", "failed"]), ("working", vec!["waiting"]), ("ready", vec![])];

        let shown: Vec<&str> = cases.into_iter().map(|(own, linked)| shown_state(own, linked)).collect();

        assert_eq!(shown, [LINKED, "waiting", "ready", "working", "ready"]);
    }

    #[test]
    fn lists_the_older_apps_windows_first_in_both_apps() {
        let entry = |id: &str| Entry { id: id.into(), group: "/p".into(), sub: String::new(), task: id.into(), state: "ready", loose: false, progress: None };

        let in_old = merge(Vec::new(), vec![entry("old")], vec![entry("new")]);
        let in_new = merge(vec![entry("old")], vec![entry("new")], Vec::new());

        assert_eq!(in_old, in_new);
        assert_eq!(in_old.iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>(), ["old", "new"]);
    }

    fn card(id: &str, group: &str, sub: &str) -> Entry {
        Entry { id: id.into(), group: group.into(), sub: sub.into(), task: id.into(), state: "ready", loose: false, progress: None }
    }

    #[test]
    fn keeps_a_card_a_handover_drops_for_a_tick_in_its_place() {
        let (mut seen, start) = (Seen::new(), Instant::now());
        let mut places = Vec::new();
        arrange(hold(vec![card("a", "/p", ""), card("b", "/p", ""), card("c", "/p", "")], &mut seen, start, true), &mut places);

        let shown = arrange(hold(vec![card("a", "/p", ""), card("c", "/p", "")], &mut seen, start + TICK, true), &mut places);

        assert_eq!(shown.iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
    }

    #[test]
    fn drops_a_gone_card_at_once_outside_an_update_and_after_the_grace_during_one() {
        let (mut seen, start) = (Seen::new(), Instant::now());
        hold(vec![card("a", "/p", ""), card("b", "/p", "")], &mut seen, start, true);

        let late = hold(vec![card("a", "/p", "")], &mut seen, start + HANDOVER_GRACE, true);
        hold(vec![card("a", "/p", ""), card("b", "/p", "")], &mut seen, start, false);
        let calm = hold(vec![card("a", "/p", "")], &mut seen, start + TICK, false);

        assert_eq!((late.len(), calm.len()), (1, 1));
    }

    fn ids(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.id.as_str()).collect()
    }

    #[test]
    fn keeps_every_card_and_group_in_place_when_a_window_closes_or_detaches() {
        let mut places = Vec::new();
        arrange(vec![card("a", "/p", ""), card("b", "/q", ""), card("c", "/p", "")], &mut places);

        let closed = arrange(vec![card("b", "/q", ""), card("c", "/p", "")], &mut places);
        let detached_last = arrange(vec![card("c", "/p", ""), card("b", "/q", ""), card("a", "/p", "")], &mut places);

        assert_eq!(ids(&closed), ["c", "b"]);
        assert_eq!(ids(&detached_last), ["a", "c", "b"]);
    }

    #[test]
    fn puts_a_new_card_after_the_last_of_its_sub_project_else_its_project_else_at_the_end() {
        let mut places = Vec::new();
        arrange(vec![card("a", "/p", "x"), card("b", "/p", "y"), card("c", "/q", "")], &mut places);

        let added = arrange(vec![card("a", "/p", "x"), card("b", "/p", "y"), card("c", "/q", ""), card("d", "/p", "x"), card("e", "/p", "z"), card("f", "/r", "")], &mut places);

        assert_eq!(ids(&added), ["a", "d", "b", "e", "c", "f"]);
    }

    #[test]
    fn moves_a_card_whose_folder_changed_into_its_new_project() {
        let mut places = Vec::new();
        arrange(vec![card("a", "/p", ""), card("b", "/q", ""), card("c", "/q", "")], &mut places);

        let moved = arrange(vec![card("a", "/q", ""), card("b", "/q", ""), card("c", "/q", "")], &mut places);

        assert_eq!(ids(&moved), ["b", "c", "a"]);
    }

    #[test]
    fn reads_back_the_places_it_wrote() {
        let file = std::env::temp_dir().join(format!("vcx-app-places-{}/places.json", std::process::id()));
        let places = vec![Place { id: "a".into(), group: "/p".into(), sub: "x".into() }];

        write_places(&file, &places).unwrap();
        let read = read_places(&file);

        fs::remove_dir_all(file.parent().unwrap()).unwrap();
        assert_eq!(read, places);
    }

    #[test]
    fn lists_only_the_cards_on_the_windows_desktop_and_those_with_none() {
        let desk = [2];

        let listed = [&[2][..], &[1, 2], &[1], &[]].map(|card| same_desk(card, &desk));

        assert_eq!(listed, [true, true, false, true]);
        assert!(same_desk(&[1], &[]));
    }

    #[test]
    fn marks_only_the_receiving_window_current_and_gives_each_its_progress() {
        let entries = [Entry { id: "A".into(), group: "/p".into(), sub: String::new(), task: "one".into(), state: "working", loose: false, progress: Some(0.4) }, Entry { id: "B".into(), group: "/q".into(), sub: "app".into(), task: "two".into(), state: "ready", loose: false, progress: None }];

        let sent = message(&entries, "B", |id| id == "B");

        assert_eq!(sent["type"], "tasks");
        assert_eq!(sent["entries"].as_array().unwrap().iter().map(|entry| entry["current"].as_bool().unwrap()).collect::<Vec<_>>(), [false, true]);
        assert_eq!(sent["entries"][1], json!({"id": "B", "group": "/q", "sub": "app", "task": "two", "state": "ready", "current": true, "progress": null, "elsewhere": false}));
        assert_eq!(sent["entries"][0]["elsewhere"], true);
        assert_eq!(sent["entries"][0]["progress"], 0.4);
    }
}
