use super::MAX_RECENT;
use crate::database::archive;
use crate::error::refuse;
use crate::probe::{self, Step};
use crate::tests::Fixture;
use rusqlite::params;
use serde_json::{Value, json};
use uuid::Uuid;

#[test]
fn the_list_takes_no_lock_and_inflates_no_record() {
    let fixture = Fixture::new();
    fixture.conversation("claude");
    let mut record = fixture.record();
    record["recentSummary"] = json!({"title": "latest answer", "hasRows": true, "threadId": record["threadId"], "other": 1});
    fixture.write(&record);
    fixture.archive(json!({})).unwrap();
    let watched = probe::on(|step| if matches!(step, Step::Locking | Step::Inflating) { refuse("the list must not") } else { Ok(()) });

    let listed = fixture.listed("");
    drop(watched);

    assert_eq!(listed[0]["summary"], json!({"title": "latest answer", "hasRows": true, "threadId": record["threadId"]}));
    assert_eq!(listed[0].get("record"), None);
}

#[test]
fn a_search_finds_a_title_older_than_the_ones_the_list_returns() {
    let fixture = Fixture::new();
    let database = archive(&fixture.state).unwrap();
    for age in 0..=i64::try_from(MAX_RECENT).unwrap() {
        let oldest = age == i64::try_from(MAX_RECENT).unwrap();
        let summary = if oldest { json!({"title": "Réparé the oldest", "fleetContext": "Dock", "hasRows": true}) } else { json!({"title": "other", "hasRows": true}) };
        database.execute("INSERT INTO conversations (id,record,updated_at,native_thread,status,recent_summary) VALUES (?,x'',?,'','archived',?)", params![Uuid::new_v4().as_bytes(), -age, summary.to_string()]).unwrap();
    }
    drop(database);
    let titles = |query| fixture.listed(query).iter().map(|row| row["summary"]["title"].clone()).collect::<Vec<Value>>();

    let (recent, found) = (titles(""), titles("dock: RÉPARÉ"));

    assert_eq!((recent.len(), recent.contains(&json!("Réparé the oldest"))), (MAX_RECENT, false));
    assert_eq!(found, [json!("Réparé the oldest")]);
}

#[test]
fn a_conversation_is_found_by_its_id_its_threads_and_as_the_last_one() {
    let fixture = Fixture::new();
    fixture.conversation("codex");
    fixture.archive(json!({})).unwrap();
    let found = |id: String| fixture.call("resolve", json!({"id": id})).unwrap()["id"].clone();

    let names = [fixture.key.to_lowercase(), fixture.native.to_uppercase(), format!("CODEX:{}", fixture.native), "last".to_owned()];

    assert!(names.iter().all(|name| found(name.clone()) == json!(fixture.key)));
    // A thread named with another provider is another thread.
    assert_eq!(found(format!("claude:{}", fixture.native)), Value::Null);
    assert_eq!(found("no id".to_owned()), Value::Null);
}

#[test]
fn an_earlier_thread_of_a_conversation_resolves_to_its_own_source() {
    let fixture = Fixture::new();
    fixture.conversation("codex");
    let mut record = fixture.record();
    let requested = record["nativeSources"][0].clone();
    let thread = format!("claude:{}", Uuid::new_v4());
    record["nativeSources"].as_array_mut().unwrap().push(json!({"provider": "claude", "home": fixture.home("claude"), "threadId": thread, "pendingCreation": true}));
    (record["provider"], record["threadId"]) = (json!("claude"), json!(thread));
    fixture.write(&record);
    fixture.archive(json!({})).unwrap();

    let by_thread = fixture.call("resolve", json!({"id": format!("codex:{}", fixture.native)})).unwrap();
    let by_id = fixture.call("resolve", json!({})).unwrap();

    assert_eq!(by_thread["source"], requested);
    assert_eq!(by_thread["record"]["threadId"], json!(thread));
    assert_eq!((by_id["source"].clone(), by_id["status"].clone()), (Value::Null, json!("archived")));
}

#[test]
fn a_thread_two_conversations_share_names_neither() {
    let fixture = Fixture::new();
    fixture.conversation("codex");
    fixture.archive(json!({})).unwrap();
    let database = fixture.database();
    let other = Uuid::new_v4();
    database.execute("INSERT INTO conversations (id,record,updated_at,native_thread,status) VALUES (?,x'',0,'','archived')", [other.as_bytes()]).unwrap();
    database.execute("INSERT INTO aliases VALUES (?,?)", params![fixture.native, other.as_bytes()]).unwrap();

    assert_eq!(fixture.call("resolve", json!({"id": fixture.native})).unwrap(), json!({"id": null}));
}

#[test]
fn a_folder_without_an_archive_reads_as_empty() {
    let fixture = Fixture::new();

    assert_eq!(fixture.listed(""), Vec::<Value>::new());
    assert_eq!(fixture.call("read", json!({})).unwrap(), json!({"record": null}));
    assert_eq!(fixture.call("resolve", json!({})).unwrap(), json!({"id": null}));
    assert!(!fixture.state.exists());
}
