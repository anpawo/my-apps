//! Whether a stored conversation holds everything its record names, read back and hashed, and whether a provider's
//! version was proven to resume from what the archive restores.

#[cfg(test)]
mod tests;

use crate::error::{Result, refuse};
use crate::files::payload_digest;
use crate::probe::{Step, reach};
use crate::records::{self, now_ms};
use crate::sources::{artifact_path, provider, required};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, params};
use uuid::Uuid;
use vcx_config::Json;

pub(crate) const ADAPTER_REVISION: i64 = 1;
const MAX_CLIENT_VERSION_CHARS: usize = 256;
const DIGEST_BYTES: usize = 32;
const ACCESS_BITS: std::ops::RangeInclusive<i64> = 0..=0o777;

pub(crate) fn verify(connection: &Connection, key: Uuid) -> Result<()> {
    reach(Step::Verifying)?;
    let record = records::load(connection, key)?;
    let Some(roots) = record.as_ref().and_then(|record| record.get("archiveRoots")).filter(|roots| matches!(roots, Json::Object(_))) else {
        return refuse("Archive manifest is invalid");
    };
    let mut query = connection.prepare("SELECT artifacts.root,artifacts.path,artifacts.mode,artifacts.hash,blobs.bytes FROM artifacts LEFT JOIN blobs ON artifacts.hash=blobs.hash WHERE conversation_id=?")?;
    let mut rows = query.query([key.as_bytes()])?;
    let mut snapshots = 0;
    while let Some(row) = rows.next()? {
        let root: String = row.get(0)?;
        artifact_path(roots, &root, &row.get::<_, String>(1)?)?;
        let (ValueRef::Blob(digest), ValueRef::Blob(payload)) = (row.get_ref(3)?, row.get_ref(4)?) else {
            return refuse("Archive manifest references missing or invalid content");
        };
        if digest.len() != DIGEST_BYTES {
            return refuse("Archive manifest references missing or invalid content");
        }
        let allowed = matches!(row.get_ref(2)?, ValueRef::Integer(mode) if ACCESS_BITS.contains(&mode));
        if !allowed || payload_digest(payload)? != digest {
            return refuse("Archive verification failed; source files kept");
        }
        snapshots += usize::from(root == crate::archive::STATE_ROOT);
    }
    if snapshots == 1 { Ok(()) } else { refuse("Archive does not contain one conversation snapshot") }
}

/// Records the version of a provider that was seen resuming a restored conversation: only its files are ever removed.
pub(crate) fn certify(connection: &Connection, request: &Json) -> Result<Json> {
    let provider = provider(request)?;
    if required(request, "adapterRevision")?.as_f64() != Some(ADAPTER_REVISION as f64) {
        return refuse("Unsupported provider adapter certification");
    }
    let version = request.get("clientVersion").and_then(Json::as_str).unwrap_or_default();
    if version.trim().is_empty() || version.chars().count() > MAX_CLIENT_VERSION_CHARS {
        return refuse("Native client version is required for certification");
    }
    connection.execute("INSERT OR REPLACE INTO provider_verifications (provider,adapter_revision,verified_at,client_version) VALUES (?,?,?,?)", params![provider.name(), ADAPTER_REVISION, now_ms(), version])?;
    Ok(Json::from([("certified", Json::from(true)), ("adapterRevision", Json::from(ADAPTER_REVISION))]))
}
