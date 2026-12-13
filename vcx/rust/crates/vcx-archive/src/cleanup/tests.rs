use crate::probe::Step;
use crate::tests::{Fixture, VERSION, codex_history, fail_once, subagent};
use serde_json::json;
use std::fs::{self, File};
use std::path::PathBuf;
use uuid::Uuid;

#[test]
fn a_cleanup_cut_short_is_finished_without_capturing_again() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    let (original, extra) = (fs::read(&main).unwrap(), subagent(&main));
    let kept = extra.clone();
    let interrupted = fail_once(move |step| step == Step::Removing(&kept));

    let first = fixture.archive(json!({}));
    drop(interrupted);
    let left = (first.is_err(), main.exists(), extra.exists());
    fixture.archive(json!({})).unwrap();
    fixture.restore().unwrap();

    assert_eq!(left, (true, false, true));
    assert_eq!(fs::read(&main).unwrap(), original);
    assert!(extra.exists());
}

#[test]
fn a_database_and_its_wal_come_back_whole_after_only_the_first_was_removed() {
    let fixture = Fixture::new();
    let main = fixture.conversation("agy");
    let wal = PathBuf::from(format!("{}-wal", main.display()));
    fs::write(&wal, "fixture wal byte exact").unwrap();
    let (original, kept) = (fs::read(&main).unwrap(), wal.clone());
    let interrupted = fail_once(move |step| step == Step::Removing(&kept));

    let first = fixture.archive(json!({}));
    drop(interrupted);
    let left = (first.is_err(), main.exists(), wal.exists());
    fixture.archive(json!({})).unwrap();
    fixture.restore().unwrap();

    assert_eq!(left, (true, false, true));
    assert_eq!((fs::read(&main).unwrap(), fs::read_to_string(&wal).unwrap()), (original, "fixture wal byte exact".to_owned()));
}

#[test]
fn a_cleanup_cut_short_after_the_record_went_is_finished_from_the_manifest() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    let (snapshot, folder) = (fixture.snapshot.clone(), fixture.snapshot.parent().unwrap().to_owned());
    let interrupted = fail_once(move |step| step == Step::Syncing(&folder) && !snapshot.exists());

    let first = fixture.archive(json!({}));
    drop(interrupted);
    fixture.archive(json!({})).unwrap();
    fixture.restore().unwrap();

    assert!(first.is_err());
    assert!(main.exists() && fixture.snapshot.exists());
}

#[test]
fn a_draft_saved_after_the_seal_is_taken_in_with_the_sealed_history() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    fixture.seal();
    let draft = fs::read_to_string(&fixture.snapshot).unwrap() + " ";
    fs::write(&fixture.snapshot, &draft).unwrap();

    fixture.archive(json!({})).unwrap();
    fixture.restore().unwrap();

    assert!(main.exists());
    assert_eq!(fs::read_to_string(&fixture.snapshot).unwrap(), draft);
}

#[test]
fn a_draft_with_another_thread_waits_until_the_sealed_files_are_back() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    fixture.seal();
    fs::remove_file(&main).unwrap();
    let mut record = fixture.record();
    let thread = format!("claude:{}", Uuid::new_v4());
    let mut source = fixture.source("claude", &thread);
    source["pendingCreation"] = json!(true);
    record["nativeSources"].as_array_mut().unwrap().push(source);
    record["threadId"] = json!(thread);
    fixture.write(&record);
    let draft = fs::read(&fixture.snapshot).unwrap();

    let refused = fixture.archive(json!({}));
    fixture.call("restore", json!({"preserveDraft": true})).unwrap();
    let restored = (main.exists(), fs::read(&fixture.snapshot).unwrap());
    fixture.archive(json!({})).unwrap();

    assert_eq!(refused.unwrap_err().to_string(), "New draft changes native sources; committed generation and draft retained");
    assert_eq!(restored, (true, draft));
    assert_eq!(fixture.call("read", json!({})).unwrap()["record"]["threadId"], json!(thread));
    assert!(!fixture.snapshot.exists());
}

#[test]
fn a_native_file_that_appeared_after_the_seal_stops_the_cleanup() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    fixture.seal();
    let extra = subagent(&main).with_file_name("new-agent.jsonl");
    fs::write(&extra, "new native data").unwrap();

    let archived = fixture.archive(json!({}));

    assert_eq!(archived.unwrap_err().to_string(), "Native history gained files; sealed generation and newer files kept");
    assert!(main.exists() && extra.exists());
}

#[test]
fn a_native_file_written_to_after_the_seal_stops_the_cleanup() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    fixture.seal();
    fs::write(&main, "newer").unwrap();

    let archived = fixture.archive(json!({}));

    assert_eq!(archived.unwrap_err().to_string(), "Native history changed; the sealed generation and newer files are kept");
    assert_eq!(fs::read_to_string(&main).unwrap(), "newer");
    assert!(fixture.snapshot.exists());
}

#[test]
fn a_blob_the_manifest_lacks_stops_the_cleanup_of_every_file() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    fixture.seal();
    let database = fixture.database();
    database.execute_batch("PRAGMA foreign_keys=OFF; DELETE FROM blobs WHERE hash=(SELECT hash FROM artifacts WHERE root='claude' LIMIT 1);").unwrap();
    drop(database);

    let archived = fixture.archive(json!({}));

    assert_eq!(archived.unwrap_err().to_string(), "Archive manifest references missing or invalid content");
    assert!(main.exists() && fixture.snapshot.exists());
}

#[test]
fn native_files_go_only_for_a_certified_provider_and_a_source_the_window_owns() {
    let fixture = Fixture::new();
    let main = fixture.conversation("codex");
    fixture.call("archive", json!({})).unwrap();
    let uncertified = main.exists();
    fixture.restore().unwrap();
    fixture.certify("codex", VERSION);
    fixture.call("archive", json!({"ownedSources": []})).unwrap();
    let unowned = main.exists();
    fixture.restore().unwrap();

    fixture.call("archive", json!({})).unwrap();

    assert!(uncertified && unowned);
    assert!(!main.exists());
}

#[test]
fn without_a_certification_a_conversation_is_copied_and_its_record_moved() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");

    fixture.call("archive", json!({})).unwrap();

    assert!(main.exists());
    assert!(!fixture.snapshot.exists());
}

#[test]
fn an_upgraded_client_keeps_its_files_until_it_is_certified_again() {
    let fixture = Fixture::new();
    let main = fixture.conversation("codex");
    fixture.certify("codex", "previous-version");

    fixture.call("archive", json!({})).unwrap();

    assert!(main.exists());
}

#[test]
fn a_client_of_unknown_version_keeps_its_files() {
    let fixture = Fixture::new();
    let main = fixture.conversation("codex");

    fixture.archive(json!({"clientVersions": {}})).unwrap();

    assert!(main.exists());
}

#[test]
fn a_thread_written_by_another_version_keeps_its_files() {
    let fixture = Fixture::new();
    let main = fixture.conversation("codex");
    let mut record = fixture.record();
    record["nativeSources"][0]["clientVersion"] = json!("historical-version");
    fixture.write(&record);

    fixture.archive(json!({})).unwrap();

    assert!(main.exists());
}

#[test]
fn only_the_owned_thread_goes_when_two_share_a_home() {
    let fixture = Fixture::new();
    let first = fixture.conversation("codex");
    let other = Uuid::new_v4().to_string();
    let second = first.with_file_name(format!("rollout-fixture-{other}.jsonl"));
    fs::write(&second, codex_history(&other, "unowned")).unwrap();
    let owned = fixture.source("codex", &fixture.native);
    let mut record = fixture.record();
    record["nativeSources"] = json!([owned, fixture.source("codex", &other)]);
    fixture.write(&record);

    fixture.archive(json!({"ownedSources": [owned]})).unwrap();

    assert!(!first.exists());
    assert_eq!(fs::read_to_string(&second).unwrap(), codex_history(&other, "unowned"));
}

#[test]
fn a_record_from_before_sources_were_kept_has_its_history_copied_only() {
    let fixture = Fixture::new();
    let main = fixture.conversation("codex");
    let mut record = fixture.record();
    record.as_object_mut().unwrap().remove("nativeSources");
    fixture.write(&record);

    fixture.archive(json!({})).unwrap();

    assert!(main.exists());
    assert!(!fixture.snapshot.exists());
}

#[test]
fn the_agents_log_goes_only_once_the_agent_has_exited() {
    let fixture = Fixture::new();
    fixture.conversation("claude");
    let log = fixture.state.join("logs").join(format!("{}.log", fixture.key));
    fs::create_dir(log.parent().unwrap()).unwrap();
    fs::write(&log, "fixture stderr context\n").unwrap();

    fixture.archive(json!({"childExited": false})).unwrap();
    let while_running = log.exists();
    fixture.archive(json!({"childExited": true})).unwrap();
    let after = log.exists();
    fixture.restore().unwrap();

    assert_eq!((while_running, after), (true, false));
    assert_eq!(fs::read_to_string(&log).unwrap(), "fixture stderr context\n");
    let roots: String = fixture.database().query_row("SELECT group_concat(root) FROM (SELECT root FROM artifacts WHERE root IN ('state','vcxLogs') ORDER BY root)", [], |row| row.get(0)).unwrap();
    assert_eq!(roots, "state,vcxLogs");
}

#[test]
fn a_log_still_open_stops_the_archive() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    let log = fixture.state.join("logs").join(format!("{}.log", fixture.key));
    fs::create_dir(log.parent().unwrap()).unwrap();
    fs::write(&log, "fixture active stderr").unwrap();
    let held = File::open(&log).unwrap();

    let archived = fixture.archive(json!({"childExited": true}));
    drop(held);

    assert!(archived.is_err());
    assert!(log.exists() && main.exists());
}
