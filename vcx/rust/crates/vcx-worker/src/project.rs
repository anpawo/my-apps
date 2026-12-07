//! The project a session works in, as the Swift `Session` follows it (Directory.swift): the project a turn edited
//! files in, the folders his Claude settings add, and the project the first prompt of a window opened at `/` or `~`
//! names, by his own table of words. A `cd` is read by `vcx_agents::directory`.

use serde_json::Value;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use vcx_agents::directory::working_directory;

const SELF_FOLDER: &str = "self";
/// His table in the settings folder, one project per line: `folder under ~/self: word, a phrase, …`. It holds names
/// of his own, so it is his file and never this source.
pub const ROUTES_FILE: &str = "routes.txt";
const COMMENT: char = '#';

/// Each project folder with the words that name it, as `spaced` writes them.
pub type Routes = Vec<(String, Vec<String>)>;

/// The folders his Claude settings add (`permissions.additionalDirectories`): Claude Code keeps a `cd` that ends in one.
pub fn added_directories(home: &Path) -> Vec<String> {
    let Some(Value::Object(settings)) = std::fs::read(home.join(".claude/settings.json")).ok().and_then(|data| serde_json::from_slice(&data).ok()) else { return Vec::new() };
    let added = settings.get("permissions").and_then(|permissions| permissions.get("additionalDirectories")).and_then(Value::as_array);
    added.into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

fn standardized(path: &str) -> String {
    let mut parts = PathBuf::from("/");
    for component in Path::new(path).components() {
        match component {
            Component::ParentDir => {
                parts.pop();
            }
            Component::Normal(part) => parts.push(part),
            _ => {}
        }
    }
    parts.to_string_lossy().into_owned()
}

fn parent(path: &str) -> String {
    Path::new(path).parent().map_or_else(String::new, |parent| parent.to_string_lossy().into_owned())
}

/// The nearest folder above `path` holding `.git`, or its `.fleet` sub-folder `path` is in (an empty `.fleet` names
/// the root); none at or above `home`.
fn project_root(path: &str, home: &str) -> Option<String> {
    let mut folder = standardized(path);
    while folder != "/" && folder != home {
        if Path::new(&folder).join(".git").exists() {
            let fleet = std::fs::read_to_string(Path::new(&folder).join(".fleet")).unwrap_or_default();
            let inside = |sub: &String| path == sub || path.starts_with(&format!("{sub}/"));
            let subs: Vec<String> = fleet.split('\n').map(str::trim).filter(|sub| !sub.is_empty()).map(|sub| format!("{folder}/{sub}")).collect();
            return Some(subs.into_iter().find(inside).unwrap_or(folder));
        }
        folder = parent(&folder);
    }
    None
}

/// The project a turn edited files in (`edits`, in order): the git root or `.fleet` sub-folder edited most, the latest
/// on a tie, kept only inside `initial` or an added folder; none when the session already stands in it.
pub fn turn_directory(edits: &[String], current: &str, initial: &str, added: &[String], home: &str) -> Option<String> {
    let (mut counts, mut roots) = (HashMap::<String, (usize, usize)>::new(), HashMap::<String, Option<String>>::new());
    let allowed: Vec<&str> = std::iter::once(initial).chain(added.iter().map(String::as_str)).collect();
    for (index, path) in edits.iter().enumerate() {
        let root = roots.entry(parent(path)).or_insert_with(|| project_root(path, home)).clone();
        let Some(root) = root.filter(|root| allowed.iter().any(|within| working_directory(root, within).is_some())) else { continue };
        let count = counts.entry(root).or_insert((0, index));
        *count = (count.0 + 1, index);
    }
    let best = counts.into_iter().max_by_key(|(_, count)| *count)?.0;
    (current != best && !current.starts_with(&format!("{best}/"))).then_some(best)
}

/// The words of `text` in lowercase, each between two spaces: ` word ` then finds a whole word, wherever it stands.
fn spaced(text: &str) -> String {
    let lowered = text.to_lowercase();
    let words: Vec<&str> = lowered.split(|character: char| !character.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    format!(" {} ", words.join(" "))
}

fn routes(table: &str) -> Routes {
    let lines = table.lines().map(str::trim).filter(|line| !line.starts_with(COMMENT));
    let listed = lines.filter_map(|line| line.split_once(':')).map(|(folder, words)| {
        let words: Vec<String> = words.split(',').map(spaced).filter(|word| !word.trim().is_empty()).collect();
        (folder.trim().trim_matches('/').to_owned(), words)
    });
    listed.filter(|(folder, words)| !folder.is_empty() && !words.is_empty()).collect()
}

/// His table; none while he has written no line of it.
pub fn table(settings: &Path) -> Option<Routes> {
    Some(routes(&std::fs::read_to_string(settings.join(ROUTES_FILE)).ok()?)).filter(|routes| !routes.is_empty())
}

/// How many times `text` holds `word`, both as `spaced` writes them: two in a row share the space between them.
fn occurrences(text: &str, word: &str) -> usize {
    let (mut count, mut from) = (0, 0);
    while let Some(at) = text[from..].find(word) {
        count += 1;
        from += at + word.len() - 1;
    }
    count
}

/// The project `text` names most often; none when it names none, or two as often.
fn named<'a>(routes: &'a Routes, text: &str) -> Option<&'a str> {
    let text = spaced(text);
    let count = |words: &[String]| words.iter().map(|word| occurrences(&text, word)).sum::<usize>();
    let mut counts: Vec<(usize, &str)> = routes.iter().map(|(folder, words)| (count(words), folder.as_str())).filter(|(count, _)| *count > 0).collect();
    counts.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
    match counts.as_slice() {
        [(first, _), (second, _), ..] if first == second => None,
        [(_, folder), ..] => Some(*folder),
        [] => None,
    }
}

/// The existing folder under `~/self` of the project `text` names.
pub fn folder(routes: &Routes, home: &Path, text: &str) -> Option<String> {
    let root = home.join(SELF_FOLDER).to_string_lossy().into_owned();
    let folder = named(routes, text).filter(|folder| !folder.contains(".."))?;
    working_directory(&format!("{root}/{folder}"), &root)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!("vcx-project-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn a_turn_moves_to_the_project_it_edited_most_a_fleet_sub_folder_included() {
        let root = folder("turn");
        let (beta, start) = (root.join("beta"), root.join("start"));
        for path in [beta.join("app/src"), beta.join(".git"), start.clone()] {
            std::fs::create_dir_all(path).unwrap();
        }
        std::fs::write(beta.join(".fleet"), "app\n").unwrap();
        let (root, app, start) = (root.to_string_lossy().into_owned(), beta.join("app").to_string_lossy().into_owned(), start.to_string_lossy().into_owned());
        let edits = vec![format!("{app}/src/new.swift"), format!("{app}/src/other.swift")];

        let moved = turn_directory(&edits, &start, &root, &[], "/nonexistent");
        let inside = turn_directory(&edits, &format!("{app}/src"), &root, &[], "/nonexistent");
        let outside = turn_directory(&edits, &start, &start, &[], "/nonexistent");
        let added = turn_directory(&edits, &start, &start, &[root.clone()], "/nonexistent");

        assert_eq!(moved.as_deref(), Some(app.as_str()));
        assert_eq!((inside, outside), (None, None));
        assert_eq!(added.as_deref(), Some(app.as_str()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_edit_outside_any_repository_moves_nothing() {
        let root = folder("loose");
        let loose = root.to_string_lossy().into_owned();

        let moved = turn_directory(&[format!("{loose}/notes.md")], "/", "/", &[], "/nonexistent");

        assert_eq!(moved, None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_project_named_most_often_is_picked_and_a_tie_or_no_word_picks_none() {
        let routes = routes("# his words\nledger: Ledger, recon, middle office\n\napps/note/: note, one-text\nno words here\nempty:\n");

        let picked = ["Fix the LEDGER's recon, then a note.", "the middle-office mail", "one text, please", "note note"].map(|text| named(&routes, text));
        let none = ["a note on the ledger", "nothing here", "notes and ledgers", ""].map(|text| named(&routes, text));

        assert_eq!(routes.len(), 2);
        assert_eq!(picked, [Some("ledger"), Some("ledger"), Some("apps/note"), Some("apps/note")]);
        assert_eq!(none, [None; 4]);
    }

    #[test]
    fn a_named_project_is_an_existing_folder_under_self_or_nothing() {
        let home = folder("named");
        std::fs::create_dir_all(home.join("self/s14/stele")).unwrap();
        let routes = routes("s14/stele: stele\nmissing: gone\n../etc: etc\n");

        let found = super::folder(&routes, &home, "the stele break");
        let refused = ["gone", "etc", "nothing"].map(|text| super::folder(&routes, &home, text));

        assert_eq!(found, Some(home.join("self/s14/stele").to_string_lossy().into_owned()));
        assert_eq!(refused, [None, None, None]);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn no_table_or_one_without_a_line_routes_nothing() {
        let settings = folder("table");

        let missing = table(&settings);
        std::fs::write(settings.join(ROUTES_FILE), "# folder: words\n").unwrap();
        let empty = table(&settings);
        std::fs::write(settings.join(ROUTES_FILE), "atlas: atlas\n").unwrap();
        let written = table(&settings);

        assert_eq!((missing, empty), (None, None));
        assert_eq!(written, Some(vec![("atlas".to_owned(), vec![" atlas ".to_owned()])]));
        std::fs::remove_dir_all(settings).unwrap();
    }
}
