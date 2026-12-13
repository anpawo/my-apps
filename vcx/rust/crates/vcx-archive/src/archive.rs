//! Seals a closed conversation: its record, its native files and its log go into the archive in one transaction, and
//! only then does `cleanup` verify them and remove the originals.

#[cfg(test)]
mod tests;

use crate::cleanup;
use crate::database::FILE;
use crate::error::{Error, Result, refuse};
use crate::files::{capture_file, file_digest, read_file};
use crate::handles::none_open;
use crate::paths::{self, exists, resolve, rooted_path};
use crate::probe::{Step, reach};
use crate::providers;
use crate::records;
use crate::sources::{Identity, identifier, identity, locator, native_files, sources, text};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use uuid::Uuid;
use vcx_config::Json;

pub(crate) const STATE_ROOT: &str = "state";
pub(crate) const LOGS_ROOT: &str = "vcxLogs";
pub(crate) const LOGS: &str = "logs";

/// The provider homes a request names; a request may name none.
pub(crate) fn homes(request: &Json) -> &Json {
    request.get("homes").unwrap_or(&Json::Null)
}

pub(crate) fn archive(connection: &Connection, request: &Json) -> Result<Json> {
    let state = Path::new(text(request, "state")?);
    let record_path = Path::new(text(request, "recordPath")?);
    let answer = seal_and_clean(connection, request, state, record_path)?;
    let (database, record) = (state.join(FILE), record_path.file_stem().unwrap_or_default().to_string_lossy());
    reach(Step::Notifying(&database, &record))?;
    vcx_config::history::notify(&database, Some(&record));
    Ok(answer)
}

fn seal_and_clean(connection: &Connection, request: &Json, state: &Path, record_path: &Path) -> Result<Json> {
    let record_path = rooted_path(record_path, state)?;
    let key = identifier(&record_path.file_stem().unwrap_or_default().to_string_lossy())?;
    // A generation already sealed holds files that may be gone since: it is cleaned up, never captured again.
    if !records::status(connection, key)?.is_some_and(|status| [records::SEALED, records::ARCHIVED].contains(&status.as_str())) {
        let bundle = Bundle::collect(connection, key, request, record_path)?;
        none_open(&bundle.native())?;
        let transaction = connection.unchecked_transaction()?;
        bundle.seal(&transaction, key)?;
        transaction.commit()?;
    }
    cleanup::finish(connection, key, request)
}

/// What one conversation consists of.
struct Bundle {
    record: Json,
    /// The record's own file first.
    files: Vec<PathBuf>,
    /// The source each native file belongs to, by its resolved path.
    owners: HashMap<PathBuf, Identity>,
}

impl Bundle {
    fn collect(connection: &Connection, key: Uuid, request: &Json, record_path: PathBuf) -> Result<Self> {
        let (data, _) = read_file(&record_path)?;
        let mut record = Json::loads(&data).map_err(Error::new)?;
        let sources = sources(&record, homes(request))?;
        record.set("nativeSources", Json::from(sources.clone()));
        let state = text(request, "state")?;
        let mut roots = Json::from([(STATE_ROOT, Json::from(state))]);
        let (mut files, mut owners) = (vec![record_path], HashMap::new());
        for source in &sources {
            let identity = identity(source)?;
            roots.set(&identity.root_name(homes(request)), Json::from(identity.home.as_str()));
            // A thread whose agent never wrote history (the window moved to another provider first) has nothing to
            // lose; one an earlier generation captured must still be there.
            let captured = connection.query_row("SELECT 1 FROM artifacts WHERE conversation_id=? AND source_key=? LIMIT 1", params![key.as_bytes(), identity.key()], |_| Ok(())).optional()?.is_some();
            for path in native_files(source, !captured)? {
                owners.insert(resolve(&path)?, identity.clone());
                files.push(path);
            }
        }
        reach(Step::Discovered)?;
        let logs = resolve(Path::new(state))?.join(LOGS);
        let log = logs.join(format!("{}.log", key.to_string().to_uppercase()));
        if exists(&log)? {
            roots.set(LOGS_ROOT, Json::from(paths::text(&logs)?));
            files.push(rooted_path(&log, &logs)?);
        }
        record.set("archiveRoots", roots);
        Ok(Self { record, files, owners })
    }

    fn native(&self) -> Vec<&Path> {
        self.files[1..].iter().map(PathBuf::as_path).collect()
    }

    /// Writes the whole generation; the caller commits it only when nothing changed under it meanwhile.
    fn seal(&self, connection: &Connection, key: Uuid) -> Result<()> {
        records::seal(connection, key, &self.record)?;
        connection.execute("DELETE FROM artifacts WHERE conversation_id=?", [key.as_bytes()])?;
        for path in self.files.iter().collect::<BTreeSet<_>>() {
            self.capture(connection, key, path)?;
        }
        for path in &self.files {
            let (root, relative) = self.locate(path)?;
            let expected: Vec<u8> = connection.query_row("SELECT hash FROM artifacts WHERE conversation_id=? AND root=? AND path=?", params![key.as_bytes(), root, relative], |row| row.get(0))?;
            if file_digest(path)?[..] != expected {
                return refuse("Native history changed during capture; source files kept");
            }
        }
        none_open(&self.native())?;
        records::project(connection, key, &self.record)?;
        records::save_aliases(connection, key, &self.record)?;
        connection.execute("DELETE FROM blobs WHERE NOT EXISTS (SELECT 1 FROM artifacts WHERE artifacts.hash=blobs.hash)", [])?;
        Ok(())
    }

    fn capture(&self, connection: &Connection, key: Uuid, path: &Path) -> Result<()> {
        let owner = self.owners.get(&resolve(path)?);
        let capture = capture_file(path, |file| owner.map_or(Ok(()), |owner| providers::of(owner.provider).check_identity(file, &owner.thread)))?;
        connection.execute("INSERT OR IGNORE INTO blobs VALUES (?,?)", params![capture.digest, capture.payload])?;
        let (root, relative) = self.locate(path)?;
        connection.execute(
            "INSERT INTO artifacts (conversation_id,root,path,hash,mode,mtime_ns,source_key) VALUES (?,?,?,?,?,?,?)",
            params![key.as_bytes(), root, relative, capture.digest, capture.mode, capture.mtime_ns, owner.map(Identity::key).unwrap_or_default()],
        )?;
        Ok(())
    }

    fn locate(&self, path: &Path) -> Result<(String, String)> {
        locator(path, self.record.get("archiveRoots").unwrap_or(&Json::Null))
    }
}
