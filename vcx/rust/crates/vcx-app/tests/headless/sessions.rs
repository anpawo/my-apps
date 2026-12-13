//! The conversations runs save, and how a later one goes on from them.

use crate::scratch::*;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;

fn codex_first(name: &str) -> Scratch {
    let scratch = Scratch::new(name, json!({"claude": [claude("Done")], "codex": [codex("DONE")]}));
    scratch.settings(json!({"defaultProvider": "codex"}));
    scratch
}

#[test]
fn a_saved_run_is_resumed_by_its_provider_and_forked_without_touching_it() {
    let scratch = codex_first("fork");
    let (_, first) = scratch.told(&[]);
    let saved = fs::read(scratch.snapshot(session(&first))).unwrap();

    let (_, fork) = scratch.told(&["--resume", session(&first), "--fork-session"]);
    let forked = scratch.arguments();
    let (_, again) = scratch.told(&["--resume", session(&fork)]);
    let resumed = scratch.arguments();

    assert_eq!(scratch.called(), ["codex"; 3]);
    assert_ne!(fork["session_id"], first["session_id"]);
    assert_eq!(fs::read(scratch.snapshot(session(&first))).unwrap(), saved);
    assert_eq!(forked[..3], ["exec", "fork", "codex-thread"]);
    assert_eq!(again["session_id"], fork["session_id"]);
    assert_eq!(resumed[..3], ["exec", "resume", "codex-thread"]);
}

#[test]
fn a_conversation_someone_holds_is_not_resumed_but_can_be_forked() {
    let scratch = codex_first("held");
    let (_, first) = scratch.told(&[]);
    let (session, saved) = (session(&first), fs::read(scratch.snapshot(session(&first))).unwrap());
    let lock = File::options().append(true).open(scratch.lock(session)).unwrap();
    lock.lock().unwrap();

    let (busy, refused) = scratch.told(&["--resume", session]);
    let calls = scratch.calls().len();
    let (status, fork) = scratch.told(&["--resume", session, "--fork-session"]);
    lock.unlock().unwrap();
    let (_, resumed) = scratch.told(&["--resume", session]);

    assert_eq!((busy, &refused["is_error"], calls), (1, &json!(true), 1));
    assert_eq!(status, 0);
    assert_ne!(fork["session_id"], first["session_id"]);
    assert_eq!(resumed["session_id"], first["session_id"]);
    assert_ne!(fs::read(scratch.snapshot(session)).unwrap(), saved, "the resumed turn is saved in it");
}

#[test]
fn a_program_that_asked_for_bare_ids_resumes_with_one() {
    let scratch = Scratch::new("bare", json!({"claude": [claude("Done")]}));
    let (_, first) = scratch.told(&["--session-id-format", "uuid"]);

    let (_, second) = scratch.told(&["--session-id-format", "uuid", "--resume", session(&first)]);

    assert!(!session(&first).starts_with("native:"));
    assert_eq!(second["session_id"], first["session_id"]);
    assert_eq!(after(&scratch.arguments(), "--resume"), Some("claude-thread"));
}

#[test]
fn a_providers_own_session_id_goes_to_the_provider_asked_for() {
    let scratch = Scratch::new("own-id", json!({"claude": [claude("Done")], "codex": [codex("DONE")]}));

    scratch.told(&["--provider", "codex", "--resume", THREAD]);
    let codex = scratch.arguments();
    scratch.told(&["--resume", THREAD]);

    assert_eq!(codex[..3], ["exec", "resume", THREAD]);
    assert_eq!(after(&scratch.arguments(), "--resume"), Some(THREAD));
    assert_eq!(scratch.called(), ["codex", "claude"]);
}

#[test]
fn an_empty_session_id_starts_a_conversation() {
    let scratch = Scratch::new("empty-id", json!({"claude": [claude("Done")]}));

    let (status, _) = scratch.told(&["--resume", ""]);

    assert_eq!((status, after(&scratch.arguments(), "--resume")), (0, None));
}

#[test]
fn a_run_that_saves_nothing_tells_its_next_message_what_was_said() {
    let scratch = Scratch::new("unsaved", json!({"claude": [claude("First reply")]}));
    let messages = ["Remember this", "Continue"].map(|said| format!("{}\n", json!({"type": "user", "message": {"role": "user", "content": said}}))).concat();

    scratch.run_with(&["-p", "--no-session-persistence", "--input-format", "stream-json"], &messages);

    let calls = scratch.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[1]["input"].as_str().unwrap().contains("Remember this"), "{calls:?}");
    assert_eq!(after(&scratch.arguments(), "--resume"), None);
    assert!(scratch.snapshots().is_empty());
}

#[test]
fn a_message_line_may_hold_a_bare_text_and_one_that_is_no_message_fails() {
    let scratch = Scratch::new("messages", json!({"claude": [claude("Answer")]}));
    let words = ["-p", "--input-format", "stream-json", "--output-format", "json"];

    let (status, _) = result(&scratch.run_with(&words, "{\"type\":\"control\"}\n{\"type\":\"user\",\"message\":{\"content\":\"Question\"}}\n"));
    let (refused, said) = result(&scratch.run_with(&words, "[]\n"));

    let input: Value = serde_json::from_str(scratch.calls()[0]["input"].as_str().unwrap()).unwrap();
    assert_eq!((status, scratch.calls().len()), (0, 1));
    assert_eq!(input["message"]["content"], json!([{"type": "text", "text": "Question"}]));
    assert_eq!((refused, &said["is_error"]), (1, &json!(true)));
}

#[test]
fn the_prompt_is_its_words_then_its_input_byte_for_byte() {
    let scratch = Scratch::new("prompt", json!({"claude": [claude("Answer")]}));

    scratch.run_with(&["-p", "Read", "this:"], "one\r\ntwo\n");

    let input: Value = serde_json::from_str(scratch.calls()[0]["input"].as_str().unwrap()).unwrap();
    assert_eq!(input["message"]["content"][0]["text"], "Read this:\none\r\ntwo\n");
}

#[test]
fn a_run_uses_the_folders_the_app_would_use() {
    let scratch = Scratch::new("homes", json!({"claude": [claude("Done")], "codex": [codex("DONE")]}));
    let (shared, state) = (scratch.home.join("shared"), scratch.home.join("state"));
    for folder in [&shared, &state] {
        fs::create_dir(folder).unwrap();
        fs::set_permissions(folder, fs::Permissions::from_mode(PRIVATE_FOLDER)).unwrap();
    }
    fs::write(shared.join("settings.json"), json!({"defaultProvider": "codex"}).to_string()).unwrap();

    let ran = scratch.command(&["-p", "Task"]).env("VCX_CONFIG_HOME", &shared).env("VCX_RUST_STATE_HOME", &state).output().unwrap();

    assert_eq!((text(&ran.stdout).as_str(), scratch.called()), ("DONE\n", vec!["codex".to_owned()]));
    assert!(state.join("worker/native").is_dir() && scratch.snapshots().is_empty());
}
