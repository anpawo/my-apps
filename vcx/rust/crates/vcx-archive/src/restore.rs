//! Puts a conversation's files back where they were, the record last, and never over a newer one.

#[cfg(test)]
mod tests;

use crate::archive::{LOGS, LOGS_ROOT, STATE_ROOT, homes};
use crate::error::{Error, Result, refuse};
use crate::files::{file_digest, payload_digest, publish};
use crate::listing::find;
use crate::paths::{self, exists};
use crate::records;
use crate::sources::{artifact_path, required, text};
use crate::verify::verify;
use rusqlite::{Connection, Row};
use std::path::{Path, PathBuf};
use uuid::Uuid;
use vcx_config::Json;

pub(crate) fn restore(connection: &Connection, request: &Json) -> Result<Json> {
    let key = find(connection, text(request, "id")?)?;
    let Some(key) = key.filter(|key| records::status(connection, *key).is_ok_and(|status| status.is_some())) else {
        return Ok(Json::from([("restored", Json::from(false))]));
    };
    verify(connection, key)?;
    let record = records::load(connection, key)?.ok_or_else(|| Error::new("The conversation is gone"))?;
    let roots = destinations(request, required(&record, "archiveRoots")?)?;
    let preserved = request.get("preserveDraft").is_some_and(Json::truthy);
    // The whole bundle is checked before any of it is put back.
    each(connection, key, &roots, |root, path, _, payload| {
        let newer = exists(&path)? && file_digest(&path)? != payload_digest(payload)?;
        if newer && !(root == STATE_ROOT && preserved) { refuse("Newer native history exists; refusing to overwrite it") } else { Ok(()) }
    })?;
    each(connection, key, &roots, |_, path, mode, payload| if exists(&path)? { Ok(()) } else { publish(&path, mode, payload) })?;
    records::set_status(connection, key, records::MATERIALIZED)?;
    Ok(Json::from([("restored", Json::from(true))]))
}

/// Where each root is now: the record's own place, or the request's homes when it moves the conversation there.
fn destinations(request: &Json, stored: &Json) -> Result<Json> {
    let mut roots = stored.clone();
    if request.get("relocateHomes").is_some_and(Json::truthy) {
        for (provider, home) in homes(request).entries() {
            roots.set(provider, home.clone());
        }
    }
    let state = text(request, "state")?;
    roots.set(STATE_ROOT, Json::from(state));
    if roots.get(LOGS_ROOT).is_some() {
        roots.set(LOGS_ROOT, Json::from(paths::text(&paths::resolve(Path::new(state))?.join(LOGS))?));
    }
    Ok(roots)
}

/// Runs `visit` on each stored file with its root, destination, mode and compressed bytes, the record's last.
fn each(connection: &Connection, key: Uuid, roots: &Json, mut visit: impl FnMut(&str, PathBuf, u32, &[u8]) -> Result<()>) -> Result<()> {
    let mut query = connection.prepare("SELECT root,path,mode,bytes FROM artifacts JOIN blobs ON artifacts.hash=blobs.hash WHERE conversation_id=? ORDER BY root='state'")?;
    let mut rows = query.query([key.as_bytes()])?;
    while let Some(row) = rows.next()? {
        let text = |row: &Row<'_>, column| row.get::<_, String>(column);
        let root = text(row, 0)?;
        visit(&root, artifact_path(roots, &root, &text(row, 1)?)?, row.get(2)?, row.get_ref(3)?.as_blob()?)?;
    }
    Ok(())
}
