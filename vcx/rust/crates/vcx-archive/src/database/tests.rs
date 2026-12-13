use super::{FILE, LOCK, SIDECARS, archive, beside, writer};
use crate::tests::{Fixture, fail_once};
use crate::probe::Step;
use rusqlite::Connection;
use serde_json::json;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

#[test]
fn a_backup_that_fails_publishes_no_part_of_itself() {
    let fixture = Fixture::new();
    fixture.conversation("claude");
    fixture.archive(json!({})).unwrap();
    let target = fixture.root.join("backup.sqlite");
    let full = fail_once(|step| matches!(step, Step::Syncing(_)));

    let copied = fixture.call("backup", json!({"destination": target}));
    drop(full);

    assert!(copied.is_err() && !target.exists());
    assert_eq!(fixture.named(&fixture.root, ".archive-backup-"), 0);
}

#[test]
fn a_backup_never_replaces_a_file() {
    let fixture = Fixture::new();
    let target = fixture.root.join("backup.sqlite");
    fs::write(&target, "kept").unwrap();

    let copied = fixture.call("backup", json!({"destination": target}));

    assert!(copied.is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), "kept");
    assert_eq!(fixture.named(&fixture.root, ".archive-backup-"), 0);
}

#[test]
fn another_programs_database_is_refused_and_left_as_it_was() {
    let fixture = Fixture::new();
    fs::create_dir(&fixture.state).unwrap();
    let path = fixture.state.join(FILE);
    Connection::open(&path).unwrap().execute_batch("CREATE TABLE foreign_data(value TEXT); INSERT INTO foreign_data VALUES ('fixture');").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let original = fs::read(&path).unwrap();

    let refusal = archive(&fixture.state).err().unwrap().to_string();

    assert_eq!(refusal, "Archive database identity is not recognized");
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(SIDECARS.iter().all(|suffix| !beside(&path, suffix).exists()));
}

#[test]
fn a_database_others_may_read_is_refused() {
    let fixture = Fixture::new();
    drop(archive(&fixture.state).unwrap());
    fs::set_permissions(fixture.state.join(FILE), fs::Permissions::from_mode(0o644)).unwrap();

    assert_eq!(archive(&fixture.state).err().unwrap().to_string(), "Archive database or lock permissions are unsafe");
    assert!(fixture.call("list", json!({})).is_err());
}

#[test]
fn a_database_or_a_lock_behind_a_link_is_refused_and_its_target_left_alone() {
    for name in [FILE, LOCK] {
        let fixture = Fixture::new();
        fs::create_dir(&fixture.state).unwrap();
        let target = fixture.root.join("foreign");
        fs::write(&target, "foreign content").unwrap();
        symlink(&target, fixture.state.join(name)).unwrap();

        assert!(archive(&fixture.state).is_err(), "{name}");
        assert_eq!(fs::read_to_string(&target).unwrap(), "foreign content");
    }
}

#[test]
fn a_database_the_traces_started_takes_conversations_later() {
    let fixture = Fixture::new();
    writer(&fixture.state).unwrap().execute_batch("CREATE TABLE events(id INTEGER PRIMARY KEY,payload BLOB)").unwrap();
    let before = fixture.listed("");
    fixture.conversation("claude");

    fixture.archive(json!({})).unwrap();

    assert_eq!((before.len(), fixture.listed("").len()), (0, 1));
}

#[test]
fn an_archive_of_the_first_versions_gains_the_columns_it_lacks() {
    let fixture = Fixture::new();
    writer(&fixture.state).unwrap().execute_batch("CREATE TABLE conversations (id BLOB PRIMARY KEY, record BLOB NOT NULL, updated_at INTEGER NOT NULL, native_thread TEXT NOT NULL, status TEXT NOT NULL); INSERT INTO conversations VALUES (zeroblob(16), x'00', 5, '', 'archived');").unwrap();
    let before = fixture.listed("");

    drop(archive(&fixture.state).unwrap());

    assert_eq!((before[0]["summary"].clone(), before[0]["updated_at"].clone()), (json!({}), json!(5)));
    assert_eq!(fixture.listed(""), before);
    assert_eq!(fixture.database().query_row("SELECT recent_summary FROM conversations", [], |row| row.get::<_, String>(0)).unwrap(), "{}");
}

#[test]
fn a_closed_archive_keeps_the_wal_file_the_history_import_looks_for() {
    let fixture = Fixture::new();

    drop(archive(&fixture.state).unwrap());

    assert!(beside(&fixture.state.join(FILE), "-wal").exists());
}

#[test]
fn a_second_writer_waits_for_the_first() {
    let fixture = Fixture::new();
    let first = archive(&fixture.state).unwrap();
    let state = fixture.state.clone();
    let (sender, receiver) = std::sync::mpsc::channel();
    let second = std::thread::spawn(move || sender.send(archive(&state).map(drop).is_ok()));

    let blocked = receiver.recv_timeout(std::time::Duration::from_millis(50)).is_err();
    drop(first);

    second.join().unwrap().unwrap();
    assert!(blocked && receiver.recv().unwrap());
}
