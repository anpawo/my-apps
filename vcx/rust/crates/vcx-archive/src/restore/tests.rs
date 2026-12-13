use crate::probe::{self, Step};
use crate::tests::{Fixture, codex_history};
use crate::error::refuse;
use serde_json::json;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[test]
fn a_backup_restores_into_a_new_state_and_new_homes_without_the_originals() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    let original = fs::read(&main).unwrap();
    fixture.archive(json!({})).unwrap();
    let (state, home) = (fixture.root.join("recovered-state"), fixture.root.join("recovered-claude"));
    fs::create_dir(&state).unwrap();
    fixture.call("backup", json!({"destination": state.join(crate::database::FILE)})).unwrap();

    fixture.call("restore", json!({"state": state, "homes": {"claude": home}, "relocateHomes": true})).unwrap();

    assert_eq!(fs::read(home.join(main.strip_prefix(fixture.root.join("claude")).unwrap())).unwrap(), original);
    assert!(!main.exists());
    assert!(state.join(fixture.snapshot.strip_prefix(&fixture.state).unwrap()).exists());
}

#[test]
fn the_files_of_every_provider_come_back_byte_for_byte_with_their_mode() {
    for provider in ["claude", "codex", "agy"] {
        let fixture = Fixture::new();
        let main = fixture.conversation(provider);
        fs::set_permissions(&main, fs::Permissions::from_mode(0o640)).unwrap();
        let original = fs::read(&main).unwrap();

        fixture.archive(json!({})).unwrap();
        let absent = !main.exists();
        fixture.restore().unwrap();

        assert!(absent, "{provider}");
        assert_eq!(fs::read(&main).unwrap(), original, "{provider}");
        assert_eq!(fs::metadata(&main).unwrap().mode() & 0o777, 0o640, "{provider}");
    }
}

#[test]
fn newer_native_history_is_never_overwritten() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    fixture.archive(json!({})).unwrap();
    fs::write(&main, "newer state").unwrap();

    let restored = fixture.restore();

    assert_eq!(restored.unwrap_err().to_string(), "Newer native history exists; refusing to overwrite it");
    assert_eq!(fs::read_to_string(&main).unwrap(), "newer state");
    assert!(!fixture.snapshot.exists());
}

#[test]
fn a_restore_cut_short_puts_no_record_back_and_the_next_one_completes_it() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    fixture.archive(json!({})).unwrap();
    let mut published = 0;
    let full = probe::on(move |step| {
        published += usize::from(matches!(step, Step::Publishing(_)));
        if published == 2 { refuse("fixture disk full") } else { Ok(()) }
    });

    let first = fixture.restore();
    drop(full);
    let between = fixture.snapshot.exists();
    fixture.restore().unwrap();

    assert!(first.is_err() && !between);
    assert!(main.exists() && fixture.snapshot.exists());
}

#[test]
fn a_restored_conversation_gets_a_file_it_lost_back() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    fixture.archive(json!({})).unwrap();
    fixture.restore().unwrap();
    fs::remove_file(&main).unwrap();

    fixture.restore().unwrap();

    assert!(main.exists());
}

#[test]
fn a_newer_database_receives_no_journal_of_the_old_one() {
    let fixture = Fixture::new();
    let main = fixture.conversation("agy");
    let journal = PathBuf::from(format!("{}-journal", main.display()));
    fs::write(&journal, "fixture journal").unwrap();
    fixture.archive(json!({})).unwrap();
    fixture.restore().unwrap();
    fs::write(&main, "new materialized database").unwrap();
    fs::remove_file(&journal).unwrap();

    let restored = fixture.restore();

    assert!(restored.is_err() && !journal.exists());
    assert_eq!(fs::read_to_string(&main).unwrap(), "new materialized database");
}

#[test]
fn every_profile_of_a_conversation_comes_back_to_its_own_home() {
    let fixture = Fixture::new();
    let first = fixture.conversation("codex");
    let (other, home) = (Uuid::new_v4().to_string(), fixture.root.join("second-codex"));
    let second = home.join("sessions").join(format!("{other}.jsonl"));
    fs::create_dir_all(second.parent().unwrap()).unwrap();
    fs::write(&second, codex_history(&other, "second profile")).unwrap();
    let mut profile = fixture.source("codex", &other);
    profile["home"] = json!(home);
    let sources = json!([fixture.source("codex", &fixture.native), profile]);
    let mut record = fixture.record();
    record["nativeSources"] = sources.clone();
    fixture.write(&record);

    fixture.archive(json!({"ownedSources": sources})).unwrap();
    let absent = !first.exists() && !second.exists();
    fixture.restore().unwrap();

    assert!(absent && first.exists());
    assert_eq!(fs::read_to_string(&second).unwrap(), codex_history(&other, "second profile"));
}

#[test]
fn a_manifest_that_climbs_out_of_its_root_publishes_nothing() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    fixture.archive(json!({})).unwrap();
    fixture.database().execute("UPDATE artifacts SET path='../escape' WHERE rowid=(SELECT rowid FROM artifacts WHERE root='claude' LIMIT 1)", []).unwrap();

    let restored = fixture.restore();

    assert_eq!(restored.unwrap_err().to_string(), "Unsafe archive artifact path");
    assert!(!main.exists() && !fixture.root.join("escape").exists());
}

#[test]
fn a_link_where_a_file_belongs_is_refused_and_its_target_left_alone() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    fixture.archive(json!({})).unwrap();
    let target = fixture.root.join("unrelated");
    fs::write(&target, "unrelated native data").unwrap();
    symlink(&target, &main).unwrap();

    let restored = fixture.restore();

    assert_eq!(restored.unwrap_err().to_string(), "Symlink archive path is unsafe");
    assert_eq!(fs::read_to_string(&target).unwrap(), "unrelated native data");
}

#[test]
fn a_restore_goes_back_to_the_recorded_home_whatever_the_current_one() {
    let fixture = Fixture::new();
    let main = fixture.conversation("codex");
    fixture.archive(json!({})).unwrap();
    let other = fixture.root.join("different-profile");

    fixture.call("restore", json!({"homes": {"codex": other}})).unwrap();

    assert!(main.exists() && !Path::new(&other).exists());
}

#[test]
fn a_name_the_archive_does_not_know_restores_nothing() {
    let fixture = Fixture::new();

    assert_eq!(fixture.restore().unwrap(), json!({"restored": false}));
}
