//! Removes the originals of a sealed conversation, once the archive proves it holds them: the history of a provider is
//! removed only when VCX started the thread, owns it now, and that version of the provider was certified. A cleanup cut
//! short is taken up again from the sealed manifest, never from the files left.

#[cfg(test)]
mod tests;

use crate::archive::{LOGS_ROOT, STATE_ROOT, homes};
use crate::error::{Error, Result, refuse};
use crate::files::{Digest, compress, digest, file_digest, modified_ns, read_file, remove};
use crate::handles::none_open;
use crate::paths::{exists, rooted_path};
use crate::records;
use crate::sources::{Identity, artifact_path, identities, identity, list, locator, native_files, required, sources, text};
use crate::verify::{ADAPTER_REVISION, verify};
use rusqlite::{Connection, params};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use vcx_config::Json;

/// A stored file: where it belongs on the disk, and what it must still hold to be removed.
struct Artifact {
    root: String,
    path: PathBuf,
    digest: Digest,
    owner: String,
}

impl Artifact {
    fn changed(&self) -> Result<bool> {
        Ok(exists(&self.path)? && file_digest(&self.path)? != self.digest)
    }

    fn remove(&self, refusal: &str) -> Result<()> {
        if self.changed()? { refuse(refusal) } else { remove(&self.path) }
    }
}

fn artifacts(connection: &Connection, key: Uuid, record: &Json) -> Result<Vec<Artifact>> {
    let roots = required(record, "archiveRoots")?;
    let mut query = connection.prepare("SELECT root,path,hash,source_key FROM artifacts WHERE conversation_id=?")?;
    let mut rows = query.query([key.as_bytes()])?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        let root: String = row.get(0)?;
        let path = artifact_path(roots, &root, &row.get::<_, String>(1)?)?;
        found.push(Artifact { root, path, digest: row.get(2)?, owner: row.get(3)? });
    }
    Ok(found)
}

pub(crate) fn finish(connection: &Connection, key: Uuid, request: &Json) -> Result<Json> {
    verify(connection, key)?;
    let mut record = records::load(connection, key)?.ok_or_else(|| Error::new("The conversation is gone"))?;
    let known = sources(&record, homes(request))?;
    if record.get("nativeSources").is_none() {
        record.set("nativeSources", Json::from(known));
    }
    let removable = removable(connection, key, request, &record)?;
    let record = reconcile_snapshot(connection, key, request, record)?;
    verify(connection, key)?;
    let snapshots: Vec<Artifact> = artifacts(connection, key, &record)?.into_iter().filter(|artifact| artifact.root == STATE_ROOT).collect();
    for snapshot in &snapshots {
        if snapshot.changed()? {
            return refuse("Conversation changed; the sealed generation and draft are kept");
        }
    }
    for artifact in &removable {
        artifact.remove("Native history changed during cleanup; sealed generation retained")?;
    }
    for snapshot in &snapshots {
        snapshot.remove("Conversation changed during cleanup; sealed generation retained")?;
    }
    records::set_status(connection, key, records::ARCHIVED)?;
    Ok(Json::from([("archived", Json::from(true)), ("client", required(&record, "provider")?.clone())]))
}

/// The native files that may go. Refuses the whole cleanup when one of the conversation's is open, changed since the
/// seal, or new.
fn removable(connection: &Connection, key: Uuid, request: &Json, record: &Json) -> Result<Vec<Artifact>> {
    let mut native = artifacts(connection, key, record)?;
    native.retain(|artifact| artifact.root != STATE_ROOT);
    let eligible = eligible(connection, request, record)?;
    let known: HashSet<&Path> = native.iter().map(|artifact| artifact.path.as_path()).collect();
    for source in list(record, "nativeSources")? {
        if native_files(source, true)?.iter().any(|path| !known.contains(path.as_path())) {
            return refuse("Native history gained files; sealed generation and newer files kept");
        }
    }
    let mut present = Vec::new();
    for artifact in &native {
        if exists(&artifact.path)? {
            present.push(artifact.path.as_path());
        }
    }
    none_open(&present)?;
    for artifact in &native {
        if artifact.changed()? {
            return refuse("Native history changed; the sealed generation and newer files are kept");
        }
    }
    let exited = request.get("childExited").and_then(Json::as_bool) == Some(true);
    native.retain(|artifact| eligible.contains(&artifact.owner) || (artifact.root == LOGS_ROOT && exited));
    Ok(native)
}

/// The sources whose files may be removed, by the key their artifacts carry.
fn eligible(connection: &Connection, request: &Json, record: &Json) -> Result<HashSet<String>> {
    let owned = identities(list(request, "ownedSources")?)?;
    let current = |provider: &str| request.get("clientVersions").and_then(|versions| versions.get(provider)).and_then(Json::as_str);
    let mut query = connection.prepare("SELECT provider,client_version FROM provider_verifications WHERE adapter_revision=?")?;
    let certified: Vec<(String, String)> = query.query_map([ADAPTER_REVISION], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let pruned = list(request, "pruneProviders")?;
    let mut eligible = HashSet::new();
    for source in list(record, "nativeSources")? {
        let (provider, identity) = (text(source, "provider")?, identity(source)?);
        let version = certified.iter().find(|(name, version)| name == provider && !version.is_empty() && current(provider) == Some(version)).map(|(_, version)| version.as_str());
        let managed = source.get("managed").and_then(Json::as_bool) == Some(true);
        let wanted = pruned.iter().any(|name| name.as_str() == Some(provider));
        if managed && wanted && owned.contains(&identity) && version.is_some() && source.get("clientVersion").and_then(Json::as_str) == version {
            eligible.insert(identity.key());
        }
    }
    Ok(eligible)
}

/// Takes in a draft written after the seal, whose native files are the sealed ones.
fn reconcile_snapshot(connection: &Connection, key: Uuid, request: &Json, record: Json) -> Result<Json> {
    let path = rooted_path(Path::new(text(request, "recordPath")?), Path::new(text(request, "state")?))?;
    let (relative, sealed): (String, Digest) = connection.query_row("SELECT path,hash FROM artifacts WHERE conversation_id=? AND root='state'", [key.as_bytes()], |row| Ok((row.get(0)?, row.get(1)?)))?;
    if !exists(&path)? || file_digest(&path)? == sealed {
        return Ok(record);
    }
    let roots = required(&record, "archiveRoots")?;
    if locator(&path, roots)? != (STATE_ROOT.to_owned(), relative) {
        return refuse("New draft location differs; committed generation and draft retained");
    }
    let (payload, mode) = read_file(&path)?;
    let mut latest = Json::loads(&payload).map_err(Error::new)?;
    let old = match record.get("nativeSources").filter(|sources| sources.truthy()) {
        Some(sources) => sources.clone(),
        None => Json::from(sources(&record, homes(request))?),
    };
    if !same(&identities(old.as_array().unwrap_or_default())?, &identities(&sources(&latest, homes(request))?)?) {
        return refuse("New draft changes native sources; committed generation and draft retained");
    }
    latest.set("archiveRoots", roots.clone());
    latest.set("nativeSources", old);
    let digest = digest(&payload);
    let transaction = connection.unchecked_transaction()?;
    transaction.execute("INSERT OR IGNORE INTO blobs VALUES (?,?)", params![digest, compress(&payload)?])?;
    transaction.execute("UPDATE artifacts SET hash=?,mode=?,mtime_ns=? WHERE conversation_id=? AND root='state'", params![digest, mode, modified_ns(&fs::metadata(&path)?), key.as_bytes()])?;
    records::replace(&transaction, key, &latest)?;
    records::project(&transaction, key, &latest)?;
    transaction.commit()?;
    Ok(latest)
}

fn same(left: &[Identity], right: &[Identity]) -> bool {
    left.iter().all(|identity| right.contains(identity)) && right.iter().all(|identity| left.contains(identity))
}
