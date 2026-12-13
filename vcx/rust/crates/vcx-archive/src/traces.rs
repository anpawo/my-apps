//! Moves a state folder's trace files into its archive. A trace is set aside under a name nothing writes to, imported
//! line by line, and removed only once its stored bytes hash to what was read and nothing has it open.

#[cfg(test)]
mod tests;

use crate::database::{lock_file, writer};
use crate::error::{Error, Result, refuse};
use crate::files::{hex, modified_ns};
use crate::handles::trace_is_open;
use crate::paths::{is_dir, resolve, validate_ancestors};
use crate::probe::{Step, reach};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use sha2::{Digest as _, Sha256};
use std::fs::{self, File, TryLockError};
use std::io::{BufRead, BufReader, ErrorKind};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use vcx_config::Json;

const LOCK: &str = ".trace-migration.lock";
const TRACES: [&str; 2] = ["trace.jsonl.1", "trace.jsonl"];
const PENDING: (&str, &str) = (".trace-migration-", ".jsonl");
/// The archive's lock is let go between two batches: a conversation may be waiting to close.
const BATCH_BYTES: usize = 1024 * 1024;
const NANOSECONDS: i64 = 1_000_000_000;
const FIELDS: [&str; 4] = ["time", "record", "thread", "type"];
const UNREADABLE: &str = "legacy";
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS events (
    id INTEGER PRIMARY KEY, time TEXT, session TEXT, thread TEXT, type TEXT,
    payload BLOB NOT NULL, legacy_file TEXT, legacy_offset INTEGER,
    UNIQUE(legacy_file, legacy_offset));
CREATE TABLE IF NOT EXISTS trace_imports (
    name TEXT PRIMARY KEY, sha256 TEXT NOT NULL, byte_count INTEGER NOT NULL,
    line_count INTEGER NOT NULL, imported_at INTEGER NOT NULL);
";

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Migration {
    pub migrated: usize,
    pub pending: usize,
    pub errors: usize,
}

/// What a whole trace holds: its hash, its bytes and its lines.
#[derive(Debug, Clone, PartialEq)]
struct Content {
    sha256: String,
    bytes: i64,
    lines: i64,
}

#[derive(Debug, PartialEq)]
struct Fingerprint {
    device: u64,
    inode: u64,
    size: u64,
    modified_ns: i64,
    changed_ns: i64,
}

impl Fingerprint {
    fn of(path: &Path) -> Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_file() {
            return refuse("Trace source is not a regular file");
        }
        let changed_ns = metadata.ctime() * NANOSECONDS + metadata.ctime_nsec();
        Ok(Self { device: metadata.dev(), inode: metadata.ino(), size: metadata.size(), modified_ns: modified_ns(&metadata), changed_ns })
    }
}

pub(crate) fn migrate(state: &Path) -> Result<Migration> {
    let state = validate_ancestors(&resolve(state)?)?;
    let mut result = Migration::default();
    if !is_dir(&state)? {
        return Ok(result);
    }
    let lock = lock_file(&state.join(LOCK))?;
    match lock.try_lock() {
        Err(TryLockError::WouldBlock) => return Ok(result),
        locked => locked?,
    }
    quarantine(&state)?;
    for path in pending(&state)? {
        match migrate_file(&state, &path) {
            Ok(true) => result.migrated += 1,
            Ok(false) => {}
            Err(_) => result.errors += 1,
        }
    }
    result.pending = pending(&state)?.len();
    Ok(result)
}

/// Sets the traces aside: a session that starts a new one never writes into the file being imported.
fn quarantine(state: &Path) -> Result<()> {
    for name in TRACES {
        let path = state.join(name);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            metadata => drop(metadata?),
        }
        Fingerprint::of(&path)?;
        fs::rename(&path, state.join(format!("{}{}{}", PENDING.0, uuid::Uuid::new_v4().simple(), PENDING.1)))?;
    }
    Ok(())
}

fn pending(state: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(state)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_string_lossy().strip_prefix(PENDING.0).is_some_and(|rest| rest.ends_with(PENDING.1)) {
            found.push(entry.path());
        }
    }
    found.sort();
    Ok(found)
}

fn is_open(path: &Path) -> Result<bool> {
    reach(Step::CheckingHandles(path))?;
    trace_is_open(path)
}

/// Whether the trace is in the archive and gone from the disk; one a process still has open waits for the next run.
fn migrate_file(state: &Path, path: &Path) -> Result<bool> {
    if is_open(path)? {
        return Ok(false);
    }
    let sealed = Fingerprint::of(path)?;
    let name = path.file_name().and_then(|name| name.to_str()).ok_or_else(|| Error::new("The trace name is not Unicode text"))?;
    let content = import(state, path, name, &sealed)?;
    if is_open(path)? || Fingerprint::of(path)? != sealed {
        return refuse("Sealed trace source is still in use");
    }
    seal(state, name, &content)?;
    reach(Step::Committed)?;
    if Fingerprint::of(path)? != sealed || is_open(path)? {
        return Ok(false);
    }
    fs::remove_file(path)?;
    Ok(true)
}

/// Stores every line at its offset, over nothing an earlier run left unfinished.
fn import(state: &Path, path: &Path, name: &str, sealed: &Fingerprint) -> Result<Content> {
    let database = writer(state)?;
    database.execute_batch(SCHEMA)?;
    database.execute("DELETE FROM events WHERE legacy_file=?1 AND NOT EXISTS (SELECT 1 FROM trace_imports WHERE name=?1)", [name])?;
    drop(database);
    let (mut source, mut hash) = (BufReader::new(File::open(path)?), Sha256::new());
    let (mut bytes, mut lines, mut batch, mut batch_bytes) = (0, 0, Vec::new(), 0);
    loop {
        let mut line = Vec::new();
        let read = source.read_until(b'\n', &mut line)?;
        if read > 0 {
            hash.update(&line);
            batch.push((bytes, line));
            bytes += i64::try_from(read)?;
            lines += 1;
            batch_bytes += read;
        }
        if batch_bytes >= BATCH_BYTES || (read == 0 && !batch.is_empty()) {
            insert(state, name, &batch)?;
            batch.clear();
            batch_bytes = 0;
        }
        if read == 0 {
            break;
        }
    }
    if Fingerprint::of(path)? != *sealed {
        return refuse("Sealed trace source changed");
    }
    Ok(Content { sha256: hex(&hash.finalize().into()), bytes, lines })
}

fn insert(state: &Path, name: &str, batch: &[(i64, Vec<u8>)]) -> Result<()> {
    let database = writer(state)?;
    database.execute_batch(SCHEMA)?;
    let transaction = Transaction::new_unchecked(&database, TransactionBehavior::Immediate)?;
    let mut insert = transaction.prepare("INSERT OR IGNORE INTO events(time,session,thread,type,payload,legacy_file,legacy_offset) VALUES(?,?,?,?,?,?,?)")?;
    for (offset, payload) in batch {
        let [time, session, thread, kind] = fields(payload);
        insert.execute(params![time, session, thread, kind, payload, name, offset])?;
    }
    drop(insert);
    Ok(transaction.commit()?)
}

/// The columns of an event, none of them kept from a line that is no JSON object.
fn fields(payload: &[u8]) -> [Option<String>; 4] {
    match Json::loads(payload) {
        Ok(entry @ Json::Object(_)) => FIELDS.map(|key| entry.get(key).and_then(Json::as_str).map(str::to_owned)),
        _ => [None, None, None, Some(UNREADABLE.to_owned())],
    }
}

/// Marks the trace as imported, once its stored lines are exactly the file's.
fn seal(state: &Path, name: &str, content: &Content) -> Result<()> {
    let database = writer(state)?;
    database.execute_batch(SCHEMA)?;
    let transaction = Transaction::new_unchecked(&database, TransactionBehavior::Immediate)?;
    let prior = transaction
        .query_row("SELECT sha256,byte_count,line_count FROM trace_imports WHERE name=?", [name], |row| Ok(Content { sha256: row.get(0)?, bytes: row.get(1)?, lines: row.get(2)? }))
        .optional()?;
    if prior.is_some_and(|prior| prior != *content) {
        return refuse("Sealed trace source changed after commit");
    }
    if stored(&transaction, name)? != *content {
        return refuse("Archived trace bytes do not match the sealed source");
    }
    let now = i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos())?;
    transaction.execute("INSERT OR IGNORE INTO trace_imports VALUES(?,?,?,?,?)", params![name, content.sha256, content.bytes, content.lines, now])?;
    Ok(transaction.commit()?)
}

fn stored(connection: &Connection, name: &str) -> Result<Content> {
    let mut query = connection.prepare("SELECT legacy_offset,payload FROM events WHERE legacy_file=? ORDER BY legacy_offset")?;
    let mut rows = query.query([name])?;
    let (mut hash, mut bytes, mut lines) = (Sha256::new(), 0, 0);
    while let Some(row) = rows.next()? {
        let payload = row.get_ref(1)?.as_blob()?;
        if row.get::<_, i64>(0)? != bytes {
            return refuse("Archived trace offsets are not contiguous");
        }
        hash.update(payload);
        bytes += i64::try_from(payload.len())?;
        lines += 1;
    }
    Ok(Content { sha256: hex(&hash.finalize().into()), bytes, lines })
}
