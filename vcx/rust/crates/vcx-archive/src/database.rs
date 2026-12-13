//! `conversations.sqlite`: opened only when it is his own private file and VCX's own database, written under
//! `.archive.lock`, which every writer of it takes whichever VCX it runs. SQLite is the system's: the one the rows were
//! written with, whose blobs may pass the gigabyte the bundled build stops at, and which keeps the `-wal` file his
//! history import looks for.

#[cfg(test)]
mod tests;

use crate::error::{Error, Result, refuse};
use crate::files::{self, MODE_BITS, PRIVATE_FILE, owned_by_him};
use crate::paths::{exists, is_symlink, make_folder, resolve, validate_ancestors};
use crate::probe::{Step, reach};
use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, OpenFlags};
use std::fs::{self, File, Metadata, OpenOptions};
use std::ops::Deref;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;
use vcx_config::Json;

pub(crate) const FILE: &str = "conversations.sqlite";
const LOCK: &str = ".archive.lock";
const SIDECARS: [&str; 3] = ["-wal", "-shm", "-journal"];
const BUSY: Duration = Duration::from_secs(30);
const BACKUP_RETRY: Duration = Duration::from_millis(250);
/// "VCXA".
const APPLICATION_ID: i64 = 0x5643_5841;
const SCHEMA_VERSION: i64 = 1;
const WHOLE: &str = "ok";
const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS conversations (
 id BLOB PRIMARY KEY CHECK(length(id)=16), record BLOB NOT NULL,
 updated_at INTEGER NOT NULL, native_thread TEXT NOT NULL, status TEXT NOT NULL, recent_summary TEXT NOT NULL DEFAULT '{}');
CREATE TABLE IF NOT EXISTS messages (
 id BLOB PRIMARY KEY CHECK(length(id)=16), client TEXT NOT NULL,
 provider TEXT NOT NULL, model TEXT NOT NULL,
 conversation_id BLOB NOT NULL REFERENCES conversations(id), message_id TEXT NOT NULL,
 sequence INTEGER NOT NULL, role TEXT NOT NULL, created_at INTEGER NOT NULL,
 updated_at INTEGER NOT NULL, content TEXT NOT NULL,
 metadata TEXT NOT NULL CHECK(json_valid(metadata)), UNIQUE(conversation_id,sequence));
CREATE TABLE IF NOT EXISTS blobs (
 hash BLOB PRIMARY KEY, bytes BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS artifacts (
 conversation_id BLOB NOT NULL REFERENCES conversations(id), root TEXT NOT NULL, path TEXT NOT NULL,
 hash BLOB NOT NULL REFERENCES blobs(hash), mode INTEGER NOT NULL, mtime_ns INTEGER NOT NULL DEFAULT 0, source_key TEXT NOT NULL DEFAULT '',
 PRIMARY KEY(conversation_id,root,path));
CREATE INDEX IF NOT EXISTS artifacts_hash ON artifacts(hash);
CREATE INDEX IF NOT EXISTS conversations_recent ON conversations(updated_at DESC);
CREATE TABLE IF NOT EXISTS provider_verifications (provider TEXT PRIMARY KEY, adapter_revision INTEGER NOT NULL, verified_at INTEGER NOT NULL, client_version TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS aliases (alias TEXT NOT NULL, conversation_id BLOB NOT NULL REFERENCES conversations(id),
 PRIMARY KEY(alias,conversation_id));
";
/// The columns an archive of the first versions lacks.
const ADDED: [(&str, &str, &str); 4] = [
    ("artifacts", "mtime_ns", "INTEGER NOT NULL DEFAULT 0"),
    ("artifacts", "source_key", "TEXT NOT NULL DEFAULT ''"),
    ("provider_verifications", "client_version", "TEXT NOT NULL DEFAULT ''"),
    ("conversations", "recent_summary", "TEXT NOT NULL DEFAULT '{}'"),
];

/// An open archive; a writer's lock is let go after its connection is closed.
pub(crate) struct Database {
    connection: Connection,
    _lock: Option<File>,
}

impl Deref for Database {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        &self.connection
    }
}

/// Refuses a database or lock that is not a plain private file of his. `links` are the names it may have.
fn validate(metadata: &Metadata, links: &[u64]) -> Result<()> {
    if !metadata.is_file() || !owned_by_him(metadata) || !links.contains(&metadata.nlink()) {
        return refuse("Unsafe archive database or lock");
    }
    if metadata.mode() & MODE_BITS != PRIVATE_FILE {
        return refuse("Archive database or lock permissions are unsafe");
    }
    Ok(())
}

fn validated(path: &Path) -> Result<Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    validate(&metadata, &[1])?;
    Ok(metadata)
}

/// A lock file of the archive, made when missing, not yet locked.
pub(crate) fn lock_file(path: &Path) -> Result<File> {
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(PRIVATE_FILE).custom_flags(libc::O_NOFOLLOW).open(path)?;
    validate(&file.metadata()?, &[1])?;
    Ok(file)
}

/// The archive of `state` to read, without a lock; none when there is none yet.
pub(crate) fn reader(state: &Path) -> Result<Option<Database>> {
    let root = validate_ancestors(&resolve(state)?)?;
    if !exists(&root.join(FILE))? {
        return Ok(None);
    }
    Ok(Some(Database { connection: open(&root, false)?, _lock: None }))
}

/// The database of `state` to write, its tables left as they are: the traces share it.
pub(crate) fn writer(state: &Path) -> Result<Database> {
    let root = validate_ancestors(&resolve(state)?)?;
    make_folder(&root)?;
    let lock = lock_file(&root.join(LOCK))?;
    reach(Step::Locking)?;
    lock.lock()?;
    Ok(Database { connection: open(&root, true)?, _lock: Some(lock) })
}

/// The archive of `state` to write, with every table and column it needs.
pub(crate) fn archive(state: &Path) -> Result<Database> {
    let database = writer(state)?;
    database.execute_batch(SCHEMA)?;
    for (table, column, definition) in ADDED {
        if !columns(&database, table)?.iter().any(|known| known == column) {
            database.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"))?;
        }
    }
    Ok(database)
}

pub(crate) fn columns(connection: &Connection, table: &str) -> Result<Vec<String>> {
    let mut statement = connection.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = statement.query_map([], |row| row.get("name"))?;
    Ok(names.collect::<rusqlite::Result<_>>()?)
}

fn open(root: &Path, writable: bool) -> Result<Connection> {
    let path = validate_ancestors(&root.join(FILE))?;
    let created = writable && !exists(&path)?;
    if created {
        OpenOptions::new().read(true).write(true).create_new(true).mode(PRIVATE_FILE).custom_flags(libc::O_NOFOLLOW).open(&path)?;
    }
    let before = validated(&path)?;
    for suffix in SIDECARS {
        let sidecar = validate_ancestors(&beside(&path, suffix))?;
        if exists(&sidecar)? {
            validated(&sidecar)?;
        }
    }
    let access = if writable { OpenFlags::SQLITE_OPEN_READ_WRITE } else { OpenFlags::SQLITE_OPEN_READ_ONLY };
    let connection = Connection::open_with_flags(&path, access)?;
    connection.busy_timeout(BUSY)?;
    let after = validated(&path)?;
    if (before.dev(), before.ino()) != (after.dev(), after.ino()) {
        return refuse("Archive database changed during open");
    }
    identify(&connection, created)?;
    if writable {
        connection.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;")?;
    } else {
        connection.execute_batch("PRAGMA query_only=ON;")?;
    }
    Ok(connection)
}

/// Marks a new database as the archive, and refuses any other that is not.
fn identify(connection: &Connection, created: bool) -> Result<()> {
    let read = |name: &str| connection.query_row(&format!("PRAGMA {name}"), [], |row| row.get::<_, i64>(0));
    let identity = (read("application_id")?, read("user_version")?);
    if created {
        connection.execute_batch(&format!("PRAGMA application_id={APPLICATION_ID}; PRAGMA user_version={SCHEMA_VERSION};"))?;
    } else if identity != (APPLICATION_ID, SCHEMA_VERSION) {
        return refuse("Archive database identity is not recognized");
    }
    Ok(())
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Copies the archive to `target`, which appears whole and verified or not at all.
pub(crate) fn back_up(connection: &Connection, target: &Path) -> Result<Json> {
    let no_name = || Error::new("The backup needs a file name");
    let folder = resolve(target.parent().ok_or_else(no_name)?)?;
    let target = validate_ancestors(&folder.join(target.file_name().ok_or_else(no_name)?))?;
    let (file, temporary) = files::temporary(&folder, ".archive-backup-")?;
    let copied = (|| {
        copy(connection, &temporary)?;
        files::sync(&file, &temporary)?;
        fs::hard_link(&temporary, &target)?;
        files::sync_directory(&folder)
    })();
    for suffix in SIDECARS.into_iter().chain([""]) {
        let path = beside(&temporary, suffix);
        if exists(&path)? || is_symlink(&path)? {
            validate_ancestors(&path)?;
            // The copy itself has its second name once it is the target.
            validate(&fs::symlink_metadata(&path)?, if suffix.is_empty() { &[1, 2] } else { &[1] })?;
            fs::remove_file(&path)?;
        }
    }
    copied?;
    Ok(Json::from([("backed_up", Json::from(true))]))
}

fn copy(connection: &Connection, path: &Path) -> Result<()> {
    let mut copy = Connection::open(path)?;
    let backup = Backup::new(connection, &mut copy)?;
    while backup.step(-1)? != StepResult::Done {
        std::thread::sleep(BACKUP_RETRY);
    }
    drop(backup);
    copy.execute_batch("PRAGMA journal_mode=DELETE;")?;
    let state: String = copy.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if state == WHOLE { Ok(()) } else { refuse("Backup verification failed") }
}
