//! The Todos panel (`todos.js`): the open items of the window project's `TODO.md`, and a new one added from it. The
//! project is the deepest repository or `.fleet` sub-project holding the window's folder, a worktree standing for the
//! repository of its group its name names, else the one it was cut from, else its top folder under `~/self`, as Fleet names a card. An open item is a top-level `- [ ] ` line; a new one goes after the last of them,
//! or starts the file. A row shows the item's description: its leading bold part, else its text up to the first
//! sentence end or colon outside parentheses.
//!
//! The page posts `todos {cwd}` and `todoAdd {cwd, text}`; it hears back `todos {project, file, items: [{id, text}],
//! error}`, `project` null outside his projects.

use crate::outbox::Emit;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

/// Under the home folder.
const PROJECTS: &str = "self";
const FILE: &str = "TODO.md";
const OPEN: [&str; 2] = ["- [ ] ", "* [ ] "];
/// Markdown marks dropped from a row: the panel shows plain text.
const MARKS: [&str; 3] = ["**", "__", "`"];
const BOLD: &str = "**";
/// Where an item's description ends, outside parentheses: the rest is its detail.
const BREAKS: [&str; 3] = [": ", ". ", "; "];
/// A project name this short is an acronym (VCX, S14, CER) and is written in capitals.
const LONGEST_ACRONYM: usize = 4;
/// How deep under a group's top folder a worktree's name is matched against repositories (`s14/scient/trade-recon`).
const SUB_PROJECT_DEPTH: usize = 3;

/// Serves `todos` and `todoAdd` off the main thread; `cwd` is the window's folder when the page sends none.
pub fn handle(message: Value, cwd: PathBuf, emit: Emit) {
    thread::spawn(move || {
        let cwd = message["cwd"].as_str().filter(|cwd| !cwd.is_empty()).map_or(cwd, PathBuf::from);
        let root = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(PROJECTS));
        let Some(folder) = root.and_then(|root| project(&cwd, &root).map(|found| checkout(found, &root))) else { return emit(json!({"type": "todos", "project": null, "items": []})) };
        let file = todo_file(&folder);
        let name = label(&folder.file_name().unwrap_or_default().to_string_lossy());
        let mut error = None;
        if message["type"] == "todoAdd" {
            let text = message["text"].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
            if !text.is_empty() && let Err(problem) = add(&file, &name, &text) {
                error = Some(problem);
            }
        }
        let items = fs::read_to_string(&file).map(|text| open_items(&text)).unwrap_or_default();
        emit(json!({"type": "todos", "project": name, "file": file, "items": items, "error": error}));
    });
}

/// The project folder of `cwd`: the deepest repository or folder a `.fleet` names, below the top folder under `root`,
/// else that top folder. `None` outside `root` or at it.
fn project(cwd: &Path, root: &Path) -> Option<PathBuf> {
    let folder = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_owned());
    let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_owned());
    let parts: Vec<String> = folder.strip_prefix(&root).ok()?.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
    let at = |depth: usize| root.join(parts[..depth].iter().collect::<PathBuf>());
    let mut found = (!parts.is_empty()).then(|| at(1))?;
    for depth in 2..=parts.len() {
        let dir = at(depth);
        let named = (1..depth).any(|above| {
            let base = at(above);
            fs::read_to_string(base.join(".fleet")).is_ok_and(|text| text.lines().map(str::trim).any(|name| !name.is_empty() && base.join(name) == dir))
        });
        if named || dir.join(".git").exists() {
            found = dir;
        }
    }
    Some(found)
}

/// A worktree's project: the repository of its group (the top folder under `root`) whose whole name its folder and
/// branch name (`scientcapital-local-stele` on `local/scient-with-stele` is `stele`), the one naming most words; on a
/// tie or none, the repository it was cut from, as Fleet files it. `found` when it is no linked worktree.
fn checkout(found: PathBuf, root: &Path) -> PathBuf {
    let pointer = fs::read_to_string(found.join(".git")).unwrap_or_default();
    let Some(gitdir) = pointer.trim().strip_prefix("gitdir: ") else { return found };
    let Some((main, _)) = gitdir.split_once("/.git/worktrees/") else { return found };
    let repository = project(&found.join(main), root).unwrap_or_else(|| found.clone());
    let branch = fs::read_to_string(found.join(gitdir).join("HEAD")).unwrap_or_default();
    let named = words(&format!("{} {branch}", found.file_name().unwrap_or_default().to_string_lossy()));
    named_repository(&repository, root, &named).unwrap_or(repository)
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_owned).collect()
}

fn named_repository(repository: &Path, root: &Path, named: &[String]) -> Option<PathBuf> {
    let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_owned());
    let top = root.join(repository.strip_prefix(&root).ok()?.components().next()?);
    let mut scored: Vec<(usize, PathBuf)> = repositories(&top, SUB_PROJECT_DEPTH).into_iter().filter_map(|folder| {
        let own = words(&folder.file_name()?.to_string_lossy());
        (!own.is_empty() && own.iter().all(|word| named.contains(word))).then_some((own.len(), folder))
    }).collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    match scored.as_slice() {
        [(first, _), (second, _), ..] if first == second => None,
        [(_, folder), ..] => Some(folder.clone()),
        [] => None,
    }
}

/// The repositories (a `.git` folder, not a worktree's `.git` file) below `folder`, down to `depth` levels.
fn repositories(folder: &Path, depth: usize) -> Vec<PathBuf> {
    if depth == 0 {
        return Vec::new();
    }
    let children = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    children.filter(|path| path.is_dir() && !path.file_name().is_some_and(|name| name.to_string_lossy().starts_with('.'))).flat_map(|path| {
        let own = path.join(".git").is_dir().then(|| path.clone());
        own.into_iter().chain(repositories(&path, depth - 1))
    }).collect()
}

/// The folder's todo file whatever its case (`todo.md`), else the `TODO.md` a first todo creates.
fn todo_file(folder: &Path) -> PathBuf {
    fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path())
        .find(|path| path.is_file() && path.file_name().is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(FILE)))
        .unwrap_or_else(|| folder.join(FILE))
}

fn open_text(line: &str) -> Option<&str> {
    OPEN.iter().find_map(|mark| line.strip_prefix(mark))
}

fn open_items(text: &str) -> Vec<Value> {
    text.lines().enumerate().filter_map(|(index, line)| {
        let item = description(open_text(line)?);
        (!item.is_empty()).then(|| json!({"id": index + 1, "text": item}))
    }).collect()
}

fn description(item: &str) -> String {
    let item = item.trim();
    let lead = item.strip_prefix(BOLD).and_then(|rest| rest.split_once(BOLD)).map(|(bold, _)| bold);
    let plain = MARKS.iter().fold(lead.unwrap_or(item).to_owned(), |text, mark| text.replace(mark, ""));
    let mut depth = 0usize;
    let end = plain.char_indices().find(|&(at, letter)| {
        match letter {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0 && BREAKS.iter().any(|stop| plain[at..].starts_with(stop))
    });
    let cut = end.map_or(plain.as_str(), |(at, _)| &plain[..at]);
    cut.trim().trim_end_matches(['.', ':', ';']).trim_end().to_owned()
}

/// Puts `- [ ] text` after the last open item and the lines indented under it; at the end of a file with none; in a new
/// file titled after the project when there is none.
fn add(file: &Path, name: &str, text: &str) -> Result<(), String> {
    let line = format!("{}{text}", OPEN[0]);
    let written = match fs::read_to_string(file) {
        Err(_) => format!("# {name}: todo\n\n{line}\n"),
        Ok(current) => {
            let mut lines: Vec<&str> = current.lines().collect();
            let place = match lines.iter().rposition(|line| open_text(line).is_some()) {
                Some(last) => last + 1 + lines[last + 1..].iter().take_while(|line| line.starts_with([' ', '\t'])).count(),
                None => lines.len(),
            };
            lines.insert(place, &line);
            lines.join("\n") + "\n"
        }
    };
    fs::write(file, written).map_err(|error| format!("{} could not be written: {error}", file.display()))
}

/// How the project is written: `VCX`, `S14`, `Stele`.
fn label(name: &str) -> String {
    if name.chars().count() <= LONGEST_ACRONYM {
        return name.to_uppercase();
    }
    let mut letters = name.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("vcx-todos-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn picks_the_sub_project_a_fleet_file_lists_over_its_top_folder() {
        let root = folder("fleet");
        fs::create_dir_all(root.join("my-apps/.git")).unwrap();
        fs::create_dir_all(root.join("my-apps/vcx/rust")).unwrap();
        fs::write(root.join("my-apps/.fleet"), "fleet\nvcx\n").unwrap();

        let found = project(&root.join("my-apps/vcx/rust"), &root);

        assert_eq!(found, Some(fs::canonicalize(root.join("my-apps/vcx")).unwrap()));
    }

    fn worktree(root: &Path, name: &str, branch: &str) -> PathBuf {
        let gitdir = root.join("s14/scient/trade-recon/.git/worktrees").join(name);
        fs::create_dir_all(&gitdir).unwrap();
        fs::write(gitdir.join("HEAD"), format!("ref: refs/heads/{branch}\n")).unwrap();
        let folder = root.join("s14/worktrees").join(name);
        fs::create_dir_all(folder.join("src")).unwrap();
        fs::write(folder.join(".git"), format!("gitdir: {}\n", gitdir.display())).unwrap();
        folder.join("src")
    }

    #[test]
    fn reads_a_worktree_todos_from_the_repository_its_name_names_else_the_one_it_was_cut_from() {
        let root = folder("worktree");
        for repository in ["s14/stele/.git", "s14/fix-gateway/.git", "s14/scient/trade-recon/.git"] {
            fs::create_dir_all(root.join(repository)).unwrap();
        }
        let stele = worktree(&root, "scientcapital-local-stele", "local/scient-with-stele");
        let cash = worktree(&root, "scientcapital-fix-historical-cash", "fix/historical-cash");

        let found = |cwd: &Path| project(cwd, &root).map(|found| checkout(found, &root));

        assert_eq!(found(&stele), Some(fs::canonicalize(root.join("s14/stele")).unwrap()));
        assert_eq!(found(&cash), Some(fs::canonicalize(root.join("s14/scient/trade-recon")).unwrap()));
    }

    #[test]
    fn has_no_project_outside_his_projects_or_at_their_root() {
        let root = folder("outside");

        assert_eq!(project(&root, &root), None);
        assert_eq!(project(Path::new("/tmp"), &root), None);
    }

    #[test]
    fn lists_only_the_top_level_open_items_in_plain_text() {
        let text = "# Todo\n\n## Now\n\n- [x] Done one\n- [ ] **Bas**: the `recon` rows\n  - [ ] a nested step\n* [ ] Second\n";

        let items = open_items(text);

        assert_eq!(items, vec![json!({"id": 6, "text": "Bas"}), json!({"id": 8, "text": "Second"})]);
    }

    #[test]
    fn shows_only_the_description_before_an_item_detail() {
        let items = [
            "**BofA's daily statement as a second check** (noted 2026-12-10, Marius: not yet). v0 compares",
            "Pass the director a provisional password: administrator login director@example.fr, and",
            "Replace the 15 s revision polling with Realtime.",
            "The client's answers on the rules (asked 01/12: twice). Then the prices",
            "Read the terms of https://filings.xbrl.org before any script touches it.",
        ];

        let descriptions: Vec<String> = items.iter().map(|item| description(item)).collect();

        assert_eq!(descriptions, [
            "BofA's daily statement as a second check",
            "Pass the director a provisional password",
            "Replace the 15 s revision polling with Realtime",
            "The client's answers on the rules (asked 01/12: twice)",
            "Read the terms of https://filings.xbrl.org before any script touches it",
        ]);
    }

    #[test]
    fn adds_a_todo_after_the_last_open_item_and_its_indented_lines() {
        let file = folder("add").join(FILE);
        fs::write(&file, "# Todo\n\n- [ ] First\n  detail\n- [x] Done\n\n## Parked\n\nNotes\n").unwrap();

        add(&file, "VCX", "Second").unwrap();

        assert_eq!(fs::read_to_string(&file).unwrap(), "# Todo\n\n- [ ] First\n  detail\n- [ ] Second\n- [x] Done\n\n## Parked\n\nNotes\n");
    }

    #[test]
    fn starts_a_todo_file_titled_after_the_project_when_there_is_none() {
        let dir = folder("new");

        add(&todo_file(&dir), &label("cer"), "Fix the planning").unwrap();

        assert_eq!(fs::read_to_string(dir.join(FILE)).unwrap(), "# CER: todo\n\n- [ ] Fix the planning\n");
    }

    #[test]
    fn finds_a_lowercase_todo_file() {
        let dir = folder("case");
        fs::write(dir.join("todo.md"), "- [ ] One\n").unwrap();

        assert_eq!(todo_file(&dir).file_name().unwrap(), "todo.md");
    }
}
