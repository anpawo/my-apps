use super::*;
use crate::database::FILE;
use crate::probe;
use crate::tests::{Fixture, fail_once};
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::time::Duration;

const LINE: &str = "{\"time\": \"2026-11-25T10:00:00Z\", \"type\": \"sample\", \"text\": \"synthetic diagnostic\"}\n";
const DONE: Migration = Migration { migrated: 1, pending: 0, errors: 0 };
const KEPT: Migration = Migration { migrated: 0, pending: 1, errors: 1 };
const CONTENTION: Duration = Duration::from_millis(50);

fn traced(content: &str) -> Fixture {
    let fixture = Fixture::new();
    fs::create_dir(&fixture.state).unwrap();
    fs::write(fixture.state.join("trace.jsonl"), content).unwrap();
    fixture
}

/// The bytes of every imported trace, in the order they were stored.
fn imported(fixture: &Fixture) -> String {
    let database = fixture.database();
    let mut query = database.prepare("SELECT payload FROM events WHERE EXISTS (SELECT 1 FROM trace_imports WHERE name=legacy_file) ORDER BY id").unwrap();
    let rows: Vec<Vec<u8>> = query.query_map([], |row| row.get(0)).unwrap().map(std::result::Result::unwrap).collect();
    String::from_utf8(rows.concat()).unwrap()
}

#[test]
fn the_exact_bytes_of_a_trace_are_in_the_archive_before_its_file_goes() {
    let content = format!("{LINE}unfinished trailing bytes");
    let fixture = traced(&content);

    let result = migrate(&fixture.state).unwrap();

    assert_eq!(result, DONE);
    assert_eq!(imported(&fixture), content);
    assert!(!fixture.state.join("trace.jsonl").exists() && pending(&fixture.state).unwrap().is_empty());
}

#[test]
fn an_events_time_session_thread_and_type_are_its_columns_and_a_broken_line_is_legacy() {
    let fixture = traced("{\"time\": \"t\", \"record\": \"r\", \"thread\": 1, \"type\": \"notice\"}\nbroken\n[1]\n");

    migrate(&fixture.state).unwrap();

    let database = fixture.database();
    let mut query = database.prepare("SELECT ifnull(time,'-')||ifnull(session,'-')||ifnull(thread,'-')||' '||type||' '||legacy_offset FROM events ORDER BY id").unwrap();
    let rows: Vec<String> = query.query_map([], |row| row.get(0)).unwrap().map(std::result::Result::unwrap).collect();
    assert_eq!(rows, ["tr- notice 0", "--- legacy 60", "--- legacy 67"]);
}

#[test]
fn a_trace_larger_than_a_batch_is_imported_whole() {
    let content = LINE.repeat(BATCH_BYTES * 2 / LINE.len() + 3);
    let fixture = traced(&content);

    let result = migrate(&fixture.state).unwrap();

    assert_eq!(result, DONE);
    assert!(imported(&fixture) == content);
}

#[test]
fn a_trace_a_process_still_has_open_waits_with_what_it_writes_meanwhile() {
    let fixture = traced(LINE);
    let mut held = OpenOptions::new().append(true).open(fixture.state.join("trace.jsonl")).unwrap();

    let first = migrate(&fixture.state).unwrap();
    held.write_all(b"late event\n").unwrap();
    drop(held);
    let second = migrate(&fixture.state).unwrap();

    assert_eq!(first, Migration { migrated: 0, pending: 1, errors: 0 });
    assert_eq!(second, DONE);
    assert_eq!(imported(&fixture), format!("{LINE}late event\n"));
}

#[test]
fn a_migration_cut_short_after_its_commit_resumes_without_repeating_an_event() {
    let fixture = traced(LINE);
    let interrupted = fail_once(|step| step == Step::Committed);

    let first = migrate(&fixture.state).unwrap();
    drop(interrupted);
    let committed = imported(&fixture);
    let second = migrate(&fixture.state).unwrap();

    assert_eq!((first, second), (KEPT, DONE));
    assert_eq!((committed.as_str(), imported(&fixture).as_str()), (LINE, LINE));
}

#[test]
fn a_trace_written_to_during_its_import_is_taken_again_whole() {
    let fixture = traced(LINE);
    let mut asked = 0;
    let writing = probe::on(move |step| {
        if let Step::CheckingHandles(path) = step {
            asked += 1;
            if asked == 2 {
                OpenOptions::new().append(true).open(path)?.write_all(b"late\n")?;
            }
        }
        Ok(())
    });

    let first = migrate(&fixture.state).unwrap();
    drop(writing);
    let between = imported(&fixture);
    let second = migrate(&fixture.state).unwrap();

    assert_eq!((first, between.as_str()), (KEPT, ""));
    assert_eq!((second, imported(&fixture)), (DONE, format!("{LINE}late\n")));
}

#[test]
fn the_current_and_the_rotated_trace_go_into_the_same_archive() {
    let fixture = traced(LINE);
    fs::write(fixture.state.join("trace.jsonl.1"), "older\n").unwrap();

    let result = migrate(&fixture.state).unwrap();

    assert_eq!(result, Migration { migrated: 2, pending: 0, errors: 0 });
    let stored = imported(&fixture);
    assert!(stored.contains(LINE) && stored.contains("older\n") && stored.len() == LINE.len() + "older\n".len());
    assert!(!fixture.state.join("trace.jsonl.1").exists());
}

#[test]
fn an_import_waits_for_a_writer_of_the_database_and_loses_nothing() {
    let fixture = traced(LINE);
    writer(&fixture.state).unwrap().execute_batch(SCHEMA).unwrap();
    let other = fixture.database();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (state, (sender, receiver)) = (fixture.state.clone(), std::sync::mpsc::channel());
    let migrating = std::thread::spawn(move || sender.send(migrate(&state).unwrap()));

    let blocked = receiver.recv_timeout(CONTENTION).is_err();
    other.execute_batch("ROLLBACK").unwrap();

    migrating.join().unwrap().unwrap();
    assert!(blocked);
    assert_eq!((receiver.recv().unwrap(), imported(&fixture).as_str()), (DONE, LINE));
}

#[test]
fn a_migration_already_running_leaves_the_traces_to_it() {
    let fixture = traced(LINE);
    let running = lock_file(&fixture.state.join(LOCK)).unwrap();
    running.lock().unwrap();

    let result = migrate(&fixture.state).unwrap();

    assert_eq!(result, Migration::default());
    assert!(fixture.state.join("trace.jsonl").exists());
}

#[test]
fn a_database_that_is_not_the_archive_is_left_as_it_was_and_the_trace_kept() {
    let foreign = |path: &Path| Connection::open(path).unwrap().execute_batch("CREATE TABLE foreign_data (value TEXT)").unwrap();
    let corrupt = |path: &Path| fs::write(path, "synthetic corrupt database").unwrap();
    for fill in [&foreign as &dyn Fn(&Path), &corrupt] {
        let fixture = traced(LINE);
        let path = fixture.state.join(FILE);
        fill(&path);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let before = fs::read(&path).unwrap();

        let result = migrate(&fixture.state).unwrap();

        assert_eq!(result, KEPT);
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(fs::read_to_string(&pending(&fixture.state).unwrap()[0]).unwrap(), LINE);
        assert!(!fixture.state.join(format!("{FILE}-wal")).exists());
    }
}

#[test]
fn a_database_or_a_lock_behind_a_link_is_refused_and_the_trace_kept() {
    for name in [FILE, ".archive.lock"] {
        let fixture = traced(LINE);
        let target = fixture.root.join("foreign");
        fs::write(&target, "foreign content").unwrap();
        symlink(&target, fixture.state.join(name)).unwrap();

        assert_eq!(migrate(&fixture.state).unwrap(), KEPT, "{name}");
        assert_eq!(fs::read_to_string(&target).unwrap(), "foreign content");
    }
}
