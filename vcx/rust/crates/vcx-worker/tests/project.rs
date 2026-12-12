//! The session follows its project as the Swift `Session` does: a `cd` during the first prompt, the project a turn
//! edited files in, the folder a frontend moves it to, and the project the first prompt of a window at `~` or `/` is
//! names by his word table: in its words, the text of its picture, then the words of the first answer. The fixture
//! agent stands in for every agent.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use vcx_conformance::Target;
use vcx_conformance::peer::{Held, Peer, answered, prompt, request_for, user_rows};
use vcx_model::SessionState;
use vcx_proto::AttachRequest;
use vcx_testkit::RustWorker;

const CD_THERE: &str = ": cd there before working on it.";
const SETTINGS_FOLDER: &str = "config";
const NO_PROJECT: &str = "No project found";
/// A word of the fixture agent's usual answer ("Done with **bold** text.") that no test prompt holds.
const ANSWER_WORD: &str = "bold";

fn target(worker: &RustWorker) -> Target {
    Target { socket: worker.socket.clone(), directory: worker.directory.clone(), pid: worker.pid() }
}

fn meta<'a>(state: &'a SessionState, key: &str) -> &'a Value {
    state.meta.get(key).unwrap_or(&Value::Null)
}

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn start(name: &str) -> RustWorker {
    RustWorker::start(Path::new(env!("CARGO_BIN_EXE_vcx-worker")), name)
}

/// A worker whose home is its own `home` folder, so `~` and `~/self` are the test's.
fn with_home(name: &str) -> RustWorker {
    let agent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/fake_agent.py").canonicalize().unwrap();
    let command = vec!["/usr/bin/python3".to_owned(), agent.to_string_lossy().into_owned()];
    RustWorker::start_provider(Path::new(env!("CARGO_BIN_EXE_vcx-worker")), name, "codex", &command, &json!({}))
}

fn open_in(worker: &RustWorker, cwd: &Path) -> Held {
    let target = target(worker);
    let request = AttachRequest { cwd: text(cwd).to_owned(), ..request_for(&target, &vcx_testkit::session_id()) };
    let mut held = Held::attach(Peer::greeted(&target), &request);
    held.follow(|state| meta(state, "ready") == &json!(true));
    held
}

/// Sends the prompt and follows the session until its `prompts`-th turn is answered.
fn turn(held: &mut Held, text: &str, prompts: usize) {
    held.lease.perform(&held.peer.client, "send", prompt(text)).expect("the worker takes the prompt");
    held.follow(|state| user_rows(state) == prompts && answered(state));
}

/// What the fixture echoed of the turn `fixture:echo` started: its `cwd` and its whole input.
fn echoed(state: &SessionState) -> Vec<Value> {
    let answers = state.items.values().filter(|item| item.get("type") == Some(&json!("agentMessage")));
    answers.filter_map(|item| serde_json::from_str::<Value>(item.get("text")?.as_str()?).ok()).filter(|echo| echo.get("input").is_some()).collect()
}

/// Writes the word table the worker routes by.
fn routes(worker: &RustWorker, table: &str) {
    std::fs::write(worker.directory.join(SETTINGS_FOLDER).join(vcx_worker::project::ROUTES_FILE), table).unwrap();
}

/// The notices saying the chat found no project.
fn no_project(state: &SessionState) -> usize {
    let notices = state.items.values().filter(|item| item.get("type") == Some(&json!("notice")));
    notices.filter(|item| item.get("text").and_then(Value::as_str).is_some_and(|text| text.starts_with(NO_PROJECT))).count()
}

fn folder(path: PathBuf) -> PathBuf {
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn a_cd_during_the_first_prompt_moves_the_session_and_a_later_one_does_not() {
    let worker = start("project-cd");
    let atlas = folder(worker.directory.join("atlas"));
    let mut held = open_in(&worker, &worker.directory);

    turn(&mut held, &format!("fixture:cd:{}", text(&atlas)), 1);
    let moved = meta(held.replica.state().unwrap(), "cwd").clone();
    turn(&mut held, &format!("fixture:cd:{}", text(&worker.directory)), 2);

    let state = held.replica.state().unwrap();
    assert_eq!(moved, json!(text(&atlas)));
    assert_eq!(meta(state, "cwd"), text(&atlas));
    assert_eq!(meta(state, "conversationDirectory"), text(&worker.directory));
}

#[test]
fn a_turn_that_edits_files_in_another_project_moves_the_session_there() {
    let worker = start("project-turn");
    let atlas = folder(worker.directory.join("atlas"));
    let status = Command::new("/usr/bin/git").args(["-c", "core.hooksPath=/dev/null", "init", "-b", "main"]).arg(&atlas).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap();
    assert!(status.success());
    let mut held = open_in(&worker, &worker.directory);

    turn(&mut held, &format!("fixture:edit:{}/notes/todo.md", text(&atlas)), 1);

    held.follow(|state| meta(state, "cwd") == text(&atlas) && meta(state, "repository") == "atlas");
}

#[test]
fn a_frontend_moves_the_session_to_an_existing_folder_only() {
    let worker = start("project-move");
    let atlas = folder(worker.directory.join("atlas"));
    let mut held = open_in(&worker, &worker.directory);

    let moved = held.lease.perform(&held.peer.client, "moveDirectory", json!({"path": format!("{}/../atlas/", text(&atlas))}));
    let missing = held.lease.perform(&held.peer.client, "moveDirectory", json!({"path": format!("{}/missing", text(&atlas))}));

    held.follow(|state| meta(state, "cwd") == text(&atlas));
    assert!(moved.is_ok());
    assert!(missing.is_err_and(|error| error.to_string().contains("Directory does not exist.")));
}

#[test]
fn the_first_prompt_of_a_window_at_home_starts_in_the_project_its_words_name_its_row_kept() {
    let worker = with_home("project-route");
    let home = worker.directory.join("home");
    let (atlas, _other) = (folder(home.join("self/atlas")), folder(home.join("self/other")));
    routes(&worker, "other: fixture board\natlas: atlas, the map\n");
    let mut held = open_in(&worker, &home);

    turn(&mut held, "fixture:echo fix the Atlas fixture, on the map", 1);

    let state = held.replica.state().unwrap();
    assert_eq!((meta(state, "cwd"), meta(state, "conversationDirectory")), (&json!(text(&atlas)), &json!(text(&atlas))));
    let echo = echoed(state);
    assert_eq!(echo.len(), 1);
    assert_eq!(echo[0]["cwd"], json!(text(&atlas)));
    assert!(!echo[0]["input"].as_str().unwrap().contains(CD_THERE));
    assert_eq!(no_project(state), 0);
}

#[test]
fn a_first_prompt_that_names_no_project_starts_in_the_one_the_text_of_its_picture_names() {
    let worker = with_home("project-route-picture");
    let atlas = folder(worker.directory.join("home/self/atlas"));
    let picture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/picture-words.png");
    routes(&worker, "atlas: atlas\n");
    let mut held = open_in(&worker, Path::new("/"));

    held.lease.perform(&held.peer.client, "send", json!({"text": "fixture:echo why is this broken", "images": [text(&picture)]})).unwrap();
    held.follow(|state| user_rows(state) == 1 && answered(state));

    let state = held.replica.state().unwrap();
    assert_eq!(meta(state, "cwd"), text(&atlas));
    assert_eq!(echoed(state)[0]["cwd"], text(&atlas));
}

#[test]
fn a_project_the_first_answer_names_moves_the_session_there_and_the_next_prompt_tells_the_agent_once() {
    let worker = with_home("project-route-answer");
    let home = worker.directory.join("home");
    let atlas = folder(home.join("self/atlas"));
    routes(&worker, &format!("atlas: {ANSWER_WORD}\n"));
    let mut held = open_in(&worker, &home);

    turn(&mut held, "what time is it", 1);
    held.follow(|state| meta(state, "cwd") == text(&atlas));
    let started = meta(held.replica.state().unwrap(), "conversationDirectory").clone();
    turn(&mut held, "fixture:echo now fix it", 2);
    turn(&mut held, "fixture:echo and again", 3);

    let echo = echoed(held.replica.state().unwrap());
    let holding = |words: &str| echo.iter().find(|echo| echo["input"].as_str().unwrap().contains(words)).unwrap();
    let (next, last) = (holding("now fix it"), holding("and again"));
    assert_eq!(started, json!("/"));
    assert_eq!((&next["cwd"], &last["cwd"]), (&json!(text(&atlas)), &json!(text(&atlas))));
    let note = format!("VCX note, not part of the request: This chat's project folder is {}{CD_THERE}", text(&atlas));
    assert!(next["input"].as_str().unwrap().ends_with(&note), "{next}");
    assert!(!last["input"].as_str().unwrap().contains(CD_THERE));
    assert_eq!(no_project(held.replica.state().unwrap()), 0);
}

#[test]
fn a_window_whose_prompt_and_first_answer_name_no_project_stays_at_the_root_says_so_once_and_gives_up() {
    let worker = with_home("project-route-none");
    let home = worker.directory.join("home");
    folder(home.join("self/atlas"));
    routes(&worker, "atlas: atlas\n");
    let mut held = open_in(&worker, &home);

    turn(&mut held, "fixture:echo what time is it", 1);
    held.follow(|state| no_project(state) == 1);
    let unrouted = meta(held.replica.state().unwrap(), "cwd").clone();
    turn(&mut held, "fixture:echo now fix atlas", 2);

    let state = held.replica.state().unwrap();
    assert_eq!(unrouted, json!("/"));
    assert_eq!(meta(state, "cwd"), "/");
    let later = echoed(state).into_iter().find(|echo| echo["input"].as_str().unwrap().contains("now fix")).unwrap();
    assert_eq!(later["cwd"], json!("/"));
    assert!(!later["input"].as_str().unwrap().contains(CD_THERE));
    assert_eq!(no_project(state), 1);
}

#[test]
fn a_window_stays_where_it_opened_and_says_nothing_while_no_word_table_is_written() {
    let worker = with_home("project-route-off");
    let home = worker.directory.join("home");
    folder(home.join("self/atlas"));
    let mut held = open_in(&worker, &home);

    turn(&mut held, "fixture:echo fix atlas", 1);

    let state = held.replica.state().unwrap();
    assert_eq!(meta(state, "cwd"), text(&home));
    assert_eq!(echoed(state)[0]["cwd"], text(&home));
    assert_eq!(no_project(state), 0);
}
