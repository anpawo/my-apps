use super::*;
use crate::files::PRIVATE_FILE;
use crate::probe;
use crate::tests::{Fixture, codex_history, fail_once, subagent};
use rusqlite::types::Value as SqlValue;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::fs::{self, File};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::rc::Rc;

#[test]
fn closed_native_files_are_removed_only_once_the_archive_holds_them() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    let original = fs::read(&main).unwrap();

    fixture.archive(json!({})).unwrap();
    let absent = !main.exists() && !subagent(&main).exists() && !fixture.snapshot.exists();
    let listed = fixture.listed("");
    fixture.restore().unwrap();

    assert!(absent);
    assert_eq!(listed[0]["id"], fixture.key);
    assert_eq!((fs::read(&main).unwrap(), subagent(&main).exists()), (original, true));
    let database = fixture.database();
    let mut query = database.prepare("SELECT role,sequence,length(id),length(conversation_id) FROM messages ORDER BY sequence").unwrap();
    let messages: Vec<(String, i64, i64, i64)> = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))).unwrap().map(std::result::Result::unwrap).collect();
    assert_eq!(messages, [("user".to_owned(), 1, 16, 16), ("assistant".to_owned(), 2, 16, 16)]);
}

#[test]
fn his_history_import_is_told_once_of_a_conversation_it_can_already_read() {
    let fixture = Fixture::new();
    fixture.conversation("codex");
    let told = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&told);
    let notifying = probe::on(move |step| {
        if let Step::Notifying(path, record) = step {
            let status: String = Connection::open(path)?.query_row("SELECT status FROM conversations", [], |row| row.get(0))?;
            seen.borrow_mut().push((record.to_owned(), status));
        }
        Ok(())
    });

    fixture.archive(json!({})).unwrap();

    drop(notifying);
    assert_eq!(*told.borrow(), [(fixture.key.clone(), "archived".to_owned())]);
}

#[test]
fn a_failed_verification_keeps_every_source_file() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");

    fixture.seal();

    assert!(main.exists() && subagent(&main).exists() && fixture.snapshot.exists());
}

#[test]
fn a_file_a_process_has_open_is_not_archived() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    let held = File::open(&main).unwrap();

    let archived = fixture.archive(json!({}));
    drop(held);

    assert_eq!(archived.unwrap_err().to_string(), "Native history may still be open; source files kept");
    assert!(main.exists() && fixture.snapshot.exists());
}

#[test]
fn a_transaction_that_fails_publishes_no_part_of_the_conversation() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    let failing = fail_once(|step| step == Step::Projecting);

    let archived = fixture.archive(json!({}));
    drop(failing);

    assert!(archived.is_err());
    assert_eq!(fixture.listed(""), Vec::<Value>::new());
    assert!(main.exists());
}

#[test]
fn closing_again_after_a_resume_replaces_the_messages_without_repeating_them() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    fixture.archive(json!({})).unwrap();
    fixture.restore().unwrap();
    let grown = fs::read_to_string(&main).unwrap() + "{\"next\":\"turn\"}\n";
    fs::write(&main, &grown).unwrap();

    fixture.archive(json!({})).unwrap();
    fixture.restore().unwrap();

    let database = fixture.database();
    let read = |query: &str| database.query_row(query, [], |row| row.get::<_, SqlValue>(0));
    assert_eq!(fs::read_to_string(&main).unwrap(), grown);
    assert_eq!(read("SELECT count(*) FROM messages").unwrap(), SqlValue::from(2_i64));
    assert_eq!(read("PRAGMA integrity_check").unwrap(), SqlValue::from("ok".to_owned()));
    assert!(read("PRAGMA foreign_key_check").is_err());
}

#[test]
fn a_missing_old_source_keeps_the_archive_from_an_incomplete_generation() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    fixture.archive(json!({})).unwrap();
    fixture.restore().unwrap();
    fs::remove_file(&main).unwrap();

    let archived = fixture.archive(json!({}));
    fixture.restore().unwrap();

    assert_eq!(archived.unwrap_err().to_string(), "Native history is missing; source files kept");
    assert!(main.exists());
}

#[test]
fn a_thread_still_being_created_archives_before_its_first_turn() {
    let fixture = Fixture::new();
    fs::remove_file(fixture.conversation("codex")).unwrap();
    let mut record = fixture.record();
    record["nativeSources"] = json!([{"provider": "codex", "home": fixture.home("codex"), "threadId": fixture.native, "pendingCreation": true}]);
    fixture.write(&record);

    fixture.archive(json!({})).unwrap();
    fixture.restore().unwrap();

    assert!(fixture.snapshot.exists());
}

#[test]
fn a_source_that_never_wrote_history_does_not_block_the_archive() {
    let fixture = Fixture::new();
    let main = fixture.conversation("codex");
    let mut record = fixture.record();
    let silent = json!({"provider": "claude", "home": fixture.home("claude"), "threadId": format!("claude:{}", Uuid::new_v4()), "pendingCreation": false});
    record["nativeSources"].as_array_mut().unwrap().insert(0, silent);
    fixture.write(&record);

    fixture.archive(json!({})).unwrap();
    fixture.restore().unwrap();

    assert_eq!(fs::read_to_string(&main).unwrap(), codex_history(&fixture.native, "fixture"));
}

#[test]
fn a_history_of_many_chunks_comes_back_byte_for_byte() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    let original = "fixture native row\n".repeat(200_000);
    fs::write(&main, &original).unwrap();

    fixture.archive(json!({})).unwrap();
    fixture.restore().unwrap();

    assert!(fs::read_to_string(&main).unwrap() == original);
}

#[test]
fn a_file_written_to_between_its_capture_and_the_commit_rolls_the_archive_back() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    let captured = main.clone();
    let writing = probe::on(move |step| {
        if step == Step::Captured(&captured) {
            fs::write(&captured, "new native generation")?;
        }
        Ok(())
    });

    let archived = fixture.archive(json!({}));
    drop(writing);

    assert_eq!(archived.unwrap_err().to_string(), "Native history changed during capture; source files kept");
    assert_eq!(fixture.listed(""), Vec::<Value>::new());
    assert_eq!(fs::read_to_string(&main).unwrap(), "new native generation");
    assert!(fixture.snapshot.exists());
}

#[test]
fn a_codex_transcript_is_identified_on_the_descriptor_it_is_captured_from() {
    let fixture = Fixture::new();
    let main = fixture.conversation("codex");
    let (replaced, other) = (main.clone(), codex_history(&Uuid::new_v4().to_string(), "fixture"));
    let replacing = probe::on(move |step| if step == Step::Discovered { Ok(fs::write(&replaced, &other)?) } else { Ok(()) });

    let archived = fixture.archive(json!({}));
    drop(replacing);

    assert_eq!(archived.unwrap_err().to_string(), "Codex history identity does not match its source");
    assert_eq!(fixture.listed(""), Vec::<Value>::new());
    assert!(main.exists());
}

#[test]
fn each_message_keeps_the_client_provider_and_model_it_came_from() {
    let fixture = Fixture::new();
    fixture.conversation("claude");
    let mut record = fixture.record();
    record["model"] = json!("last-selected-model");
    record["rows"][0]["items"][0]["archiveOrigin"] = json!({"client": "codex", "provider": "openai", "model": "first-model", "source": fixture.source("codex", &fixture.native)});
    fixture.write(&record);

    fixture.archive(json!({})).unwrap();

    let database = fixture.database();
    let mut query = database.prepare("SELECT client,provider,model,metadata FROM messages ORDER BY sequence").unwrap();
    let rows: Vec<[String; 4]> = query.query_map([], |row| Ok([row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?])).unwrap().map(std::result::Result::unwrap).collect();
    assert_eq!(rows[0][..3], ["codex", "openai", "first-model"]);
    // One from before origins were kept does not take the model selected last.
    assert_eq!(rows[1][..3], ["", "", ""]);
    let metadata: Value = serde_json::from_str(&rows[0][3]).unwrap();
    assert_eq!(metadata["archiveOrigin"]["source"]["threadId"], fixture.native);
}

#[test]
fn a_linked_folder_of_native_history_is_refused_before_any_capture() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    let (project, outside) = (main.parent().unwrap(), fixture.root.join("outside"));
    fs::rename(project, &outside).unwrap();
    symlink(&outside, project).unwrap();

    let archived = fixture.archive(json!({}));

    assert_eq!(archived.unwrap_err().to_string(), "Symlink archive path is unsafe");
    assert!(main.exists());
    assert_eq!(fixture.listed(""), Vec::<Value>::new());
}

#[test]
fn a_state_folder_reached_through_a_link_is_the_same_archive() {
    let fixture = Fixture::new();
    fixture.conversation("claude");
    let alias = fixture.root.join("alias");
    symlink(&fixture.state, &alias).unwrap();

    fixture.archive(json!({"state": alias, "recordPath": alias.join(fixture.snapshot.strip_prefix(&fixture.state).unwrap())})).unwrap();

    assert_eq!(fixture.listed("").len(), 1);
}

#[test]
fn a_stored_row_is_the_text_and_the_bytes_the_first_archives_hold() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    fs::set_permissions(&main, fs::Permissions::from_mode(PRIVATE_FILE)).unwrap();
    let mut record = fixture.record();
    record["title"] = json!("Réparé 🚀");
    record["rows"] = json!([{"kind": "activity", "items": [{"text": "", "content": ["é", 1.5], "sentAt": 1.25}]}]);
    fixture.write(&record);

    fixture.archive(json!({})).unwrap();

    let database = fixture.database();
    let read = |query: &str| database.query_row(query, [], |row| row.get::<_, String>(0)).unwrap();
    let thread = format!("claude:{}", fixture.native);
    assert_eq!(read("SELECT recent_summary FROM conversations"), format!(r#"{{"title": "R\u00e9par\u00e9 \ud83d\ude80", "fleetContext": "", "hasRows": true, "threadId": "{thread}"}}"#));
    assert_eq!(read("SELECT role||' '||message_id||' '||created_at||' '||content FROM messages"), r#"tool 1 1250 ["é", 1.5]"#);
    assert_eq!(read("SELECT root||' '||path||' '||mode FROM artifacts WHERE source_key<>'' AND path LIKE '%'||(SELECT substr(alias,8) FROM aliases WHERE alias LIKE 'claude:%')||'.jsonl'"), format!("claude projects/project/{}.jsonl {PRIVATE_FILE}", fixture.native));
}
