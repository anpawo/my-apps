//! The todo button at the top of the window (`todos.js`): the phone's open todos that name the window's project, and a
//! new one added from it. Both go through the scripts every session uses (`~/self/my-setup/macos/todo`); a todo belongs
//! to a project when its text names the project's folder, as Fleet files a todo (`VCX.folder(for:)`), so a todo added
//! here starts with that name unless the text already says it.
//!
//! The page posts `todos {cwd}` and `todoAdd {cwd, text}`; it hears back `todos {project, items: [{id, text, due,
//! allDay}], error}`, `project` null outside his projects.

use crate::outbox::{self, Emit};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

/// Under the home folder.
const PROJECTS: &str = "self";
const SCRIPTS: &str = "self/my-setup/macos/todo";
/// A hover within this long of the last read shows that read: each read signs in to Firebase and spends Firestore reads.
const FRESH_FOR: Duration = Duration::from_secs(120);
/// Fleet's rule: a shorter folder name would match ordinary words.
const SHORTEST_NAME: usize = 3;
/// A project name this short is an acronym (VCX, S14, CER) and is written in capitals.
const LONGEST_ACRONYM: usize = 4;
/// `list.mjs` exits with this when the Firebase login from the keychain fails.
const SIGN_IN_REFUSED: i32 = 4;

#[derive(Clone)]
struct Todo {
    id: String,
    text: String,
    due: Value,
    all_day: bool,
}

/// The last read of the whole open list, shared by every window, and when it was made.
static LIST: Mutex<Option<(Instant, Vec<Todo>)>> = Mutex::new(None);
/// One read at a time: windows hovered together wait for the same read instead of each starting one.
static READING: Mutex<()> = Mutex::new(());

/// Serves `todos` and `todoAdd` off the main thread; `cwd` is the window's folder when the page sends none.
pub fn handle(message: Value, cwd: PathBuf, emit: Emit) {
    thread::spawn(move || {
        let cwd = message["cwd"].as_str().filter(|cwd| !cwd.is_empty()).map_or(cwd, PathBuf::from);
        let Ok(home) = home() else { return emit(json!({"type": "todos", "project": null, "items": []})) };
        let Some(names) = project(&cwd, &home.join(PROJECTS)) else { return emit(json!({"type": "todos", "project": null, "items": []})) };
        let reply = |list: &[Todo], error: Option<String>| emit(json!({"type": "todos", "project": label(&names[0]), "items": items(list, &names), "error": error}));
        match message["type"].as_str() {
            Some("todos") => {
                let held = LIST.lock().unwrap().clone();
                if let Some((at, list)) = &held {
                    reply(list, None);
                    if at.elapsed() < FRESH_FOR {
                        return;
                    }
                }
                match read(&home, held.map(|(at, _)| at)) {
                    Ok(list) => reply(&list, None),
                    Err(error) => reply(&cached(), Some(error)),
                }
            }
            Some("todoAdd") => {
                let text = message["text"].as_str().unwrap_or_default().trim().to_owned();
                if text.is_empty() {
                    return;
                }
                if let Err(error) = add(&home, &titled(&text, &names)) {
                    return reply(&cached(), Some(error));
                }
                match read(&home, None) {
                    Ok(list) => reply(&list, None),
                    Err(error) => reply(&cached(), Some(error)),
                }
            }
            _ => {}
        }
    });
}

fn home() -> Result<PathBuf, ()> {
    std::env::var_os("HOME").map(PathBuf::from).ok_or(())
}

fn cached() -> Vec<Todo> {
    LIST.lock().unwrap().as_ref().map(|(_, list)| list.clone()).unwrap_or_default()
}

/// Reads the open list again unless another window did since `since`.
fn read(home: &Path, since: Option<Instant>) -> Result<Vec<Todo>, String> {
    let _reading = READING.lock().unwrap();
    if let Some((at, list)) = LIST.lock().unwrap().as_ref()
        && since.is_none_or(|since| *at > since) && at.elapsed() < FRESH_FOR {
        return Ok(list.clone());
    }
    let output = script(home, "list.mjs", &["--json"])?;
    let rows: Vec<Value> = serde_json::from_slice(&output).map_err(|error| format!("The todo list is not JSON: {error}"))?;
    let list: Vec<Todo> = rows.iter().map(|row| Todo {
        id: row["id"].as_str().unwrap_or_default().to_owned(),
        text: row["name"].as_str().unwrap_or_default().to_owned(),
        due: row["due"].clone(),
        all_day: row["dueAllDay"].as_bool().unwrap_or(false),
    }).collect();
    *LIST.lock().unwrap() = Some((Instant::now(), list.clone()));
    Ok(list)
}

fn add(home: &Path, text: &str) -> Result<(), String> {
    script(home, "add.mjs", &[text]).map(drop)?;
    *LIST.lock().unwrap() = None;
    Ok(())
}

fn script(home: &Path, name: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new(outbox::node()?).arg(home.join(SCRIPTS).join(name)).args(args).stdin(Stdio::null()).output()
        .map_err(|error| format!("{name} did not start: {error}"))?;
    if output.status.code() == Some(SIGN_IN_REFUSED) {
        return Err("The Firebase sign-in from the keychain was refused.".into());
    }
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        return Err(said.lines().find(|line| !line.trim().is_empty()).unwrap_or("the todo script failed").trim().to_owned());
    }
    Ok(output.stdout)
}

/// The names a todo of the project in `cwd` goes by, the most precise first: the sub-project (the deepest repository or
/// folder a `.fleet` names, as Fleet's cards), then the top folder under `root`. `None` outside `root` or at it.
fn project(cwd: &Path, root: &Path) -> Option<Vec<String>> {
    let folder = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_owned());
    let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_owned());
    let parts: Vec<String> = folder.strip_prefix(&root).ok()?.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
    let top = parts.first()?.clone();
    let mut sub = None;
    for depth in 2..=parts.len() {
        let dir = root.join(parts[..depth].iter().collect::<PathBuf>());
        let named = (1..depth).any(|above| {
            let base = root.join(parts[..above].iter().collect::<PathBuf>());
            fs::read_to_string(base.join(".fleet")).is_ok_and(|text| text.lines().map(str::trim).any(|name| !name.is_empty() && base.join(name) == dir))
        });
        if named || dir.join(".git").exists() {
            sub = Some(parts[depth - 1].clone());
        }
    }
    let mut names: Vec<String> = sub.into_iter().chain([top]).map(|name| name.to_lowercase()).filter(|name| name.chars().count() >= SHORTEST_NAME).collect();
    names.dedup();
    (!names.is_empty()).then_some(names)
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|character: char| !character.is_alphanumeric() && character != '-').filter(|word| !word.is_empty()).map(str::to_owned).collect()
}

fn names_any(text: &str, names: &[String]) -> bool {
    let said = words(text);
    names.iter().any(|name| said.contains(name))
}

fn items(list: &[Todo], names: &[String]) -> Vec<Value> {
    list.iter().filter(|todo| names_any(&todo.text, names)).map(|todo| {
        let first = todo.text.lines().next().unwrap_or_default().trim();
        json!({"id": todo.id, "text": first, "due": todo.due, "allDay": todo.all_day})
    }).collect()
}

/// How the project is written in a todo: `VCX`, `S14`, `Stele`.
fn label(name: &str) -> String {
    if name.chars().count() <= LONGEST_ACRONYM {
        return name.to_uppercase();
    }
    let mut letters = name.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// The text with the project's name in front, so the todo is found under this project again.
fn titled(text: &str, names: &[String]) -> String {
    if names_any(text, names) { text.to_owned() } else { format!("{}: {text}", label(&names[0])) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn todo(text: &str) -> Todo {
        Todo { id: text.into(), text: text.into(), due: Value::Null, all_day: false }
    }

    fn folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("vcx-todos-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn names_the_sub_project_a_fleet_file_lists_before_its_top_folder() {
        let root = folder("fleet");
        fs::create_dir_all(root.join("my-apps/.git")).unwrap();
        fs::create_dir_all(root.join("my-apps/vcx/rust")).unwrap();
        fs::write(root.join("my-apps/.fleet"), "fleet\nvcx\n").unwrap();

        let names = project(&root.join("my-apps/vcx/rust"), &root);

        assert_eq!(names, Some(vec!["vcx".to_owned(), "my-apps".to_owned()]));
    }

    #[test]
    fn has_no_project_outside_his_projects_or_at_their_root() {
        let root = folder("outside");

        assert_eq!(project(&root, &root), None);
        assert_eq!(project(Path::new("/tmp"), &root), None);
    }

    #[test]
    fn keeps_only_the_todos_that_name_the_project() {
        let names = vec!["vcx".to_owned(), "my-apps".to_owned()];
        let list = [todo("Migrate VCX to Rust"), todo("S14: ask Bas"), todo("vcx's task bar\nsecond line"), todo("Fix vcxlike words")];

        let shown = items(&list, &names);

        let texts: Vec<&str> = shown.iter().map(|item| item["text"].as_str().unwrap()).collect();
        assert_eq!(texts, ["Migrate VCX to Rust", "vcx's task bar"]);
    }

    #[test]
    fn puts_the_project_in_front_of_a_todo_that_does_not_name_it() {
        let names = vec!["stele".to_owned(), "s14".to_owned()];

        assert_eq!(titled("Read the swap terms", &names), "Stele: Read the swap terms");
        assert_eq!(titled("S14 recon: rerun", &names), "S14 recon: rerun");
        assert_eq!(label("vcx"), "VCX");
    }
}
