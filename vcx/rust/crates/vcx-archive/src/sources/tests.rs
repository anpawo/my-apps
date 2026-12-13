use crate::tests::{Fixture, codex_history, subagent};
use serde_json::{Value, json};
use std::fs;
use uuid::Uuid;

#[test]
fn a_codex_hint_for_another_thread_captures_and_removes_nothing() {
    let fixture = Fixture::new();
    let main = fixture.conversation("codex");
    let other = Uuid::new_v4().to_string();
    let hinted = main.with_file_name(format!("rollout-fixture-{other}.jsonl"));
    fs::write(&hinted, codex_history(&other, "unowned thread")).unwrap();
    let mut record = fixture.record();
    record["nativeSources"][0]["nativeHistoryPath"] = json!(hinted);
    fixture.write(&record);

    let archived = fixture.archive(json!({}));

    assert_eq!(archived.unwrap_err().to_string(), "Codex history identity does not match its source");
    assert_eq!(fixture.listed(""), Vec::<Value>::new());
    assert!(main.exists() && hinted.exists());
}

#[test]
fn a_rolled_back_codex_transcript_is_known_by_its_header_not_its_name() {
    let fixture = Fixture::new();
    let main = fixture.conversation("codex");
    let renamed = main.with_file_name(format!("rollback-{}.jsonl", Uuid::new_v4()));
    fs::rename(&main, &renamed).unwrap();
    let original = fs::read(&renamed).unwrap();
    let mut record = fixture.record();
    record["nativeSources"][0]["nativeHistoryPath"] = json!(renamed);
    fixture.write(&record);

    fixture.archive(json!({})).unwrap();
    let absent = !renamed.exists();
    fixture.restore().unwrap();

    assert!(absent);
    assert_eq!(fs::read(&renamed).unwrap(), original);
}

#[test]
fn a_codex_transcript_whose_header_names_no_thread_or_another_is_refused() {
    let fixture = Fixture::new();
    let main = fixture.conversation("codex");
    for content in ["malformed\n".to_owned(), "{\"type\":\"event_msg\"}\n".to_owned(), codex_history(&Uuid::new_v4().to_string(), "fixture")] {
        fs::write(&main, &content).unwrap();

        let archived = fixture.archive(json!({}));

        assert!(archived.is_err(), "{content}");
        assert!(main.exists());
        assert_eq!(fixture.listed(""), Vec::<Value>::new());
    }
}

#[test]
fn the_files_of_a_source_are_listed_whole_without_creating_an_archive() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    let source = fixture.record()["nativeSources"][0].clone();

    let listed = fixture.call("sourceFiles", json!({"sources": [source]})).unwrap();

    assert_eq!(listed, json!({"paths": [&main, &subagent(&main)]}));
    assert!(!fixture.state.join(crate::database::FILE).exists());
}

#[test]
fn a_thread_is_the_same_however_its_id_is_written() {
    let id = Uuid::new_v4();
    let written = [id.to_string(), id.to_string().to_uppercase(), id.simple().to_string(), id.urn().to_string(), id.braced().to_string()];

    assert!(written.iter().all(|text| super::identifier(text).is_ok_and(|read| read == id)));
    assert!(["", "last", "+0000000000000000000000000000000"].iter().all(|text| super::identifier(text).is_err()));
}
