//! Reads the archive, without its lock: the recent conversations, one record, and which conversation a name means.

#[cfg(test)]
mod tests;

use crate::database::{Database, columns, reader};
use crate::error::{Error, Result, refuse};
use crate::paths;
use crate::records;
use crate::sources::{identifier, identity, list as items, native_files, unprefixed};
use rusqlite::{Connection, OptionalExtension};
use std::collections::BTreeSet;
use std::path::Path;
use unicase::UniCase;
use uuid::Uuid;
use vcx_config::Json;

const MAX_RECENT: usize = 40;
const NEWEST: &str = "last";

/// The archive, unless it holds no conversation yet: a trace may have been its first content.
pub(crate) fn conversations(state: &Path) -> Result<Option<Database>> {
    let Some(database) = reader(state)? else { return Ok(None) };
    let known = database.query_row("SELECT 1 FROM sqlite_master WHERE type='table' AND name='conversations'", [], |_| Ok(())).optional()?;
    Ok(known.map(|()| database))
}

/// The newest conversations whose title as `/resume` lists it holds `query`.
pub(crate) fn list(state: &Path, query: &str) -> Result<Json> {
    let mut records = Vec::new();
    if let Some(database) = conversations(state)? {
        let summary = if columns(&database, "conversations")?.iter().any(|column| column == "recent_summary") { "recent_summary" } else { "'{}'" };
        let mut statement = database.prepare(&format!("SELECT id,{summary},updated_at FROM conversations ORDER BY updated_at DESC"))?;
        let mut rows = statement.query([])?;
        let query = folded(query);
        while let Some(row) = rows.next()?.filter(|_| records.len() < MAX_RECENT) {
            let summary = Json::loads(row.get_ref(1)?.as_str()?.as_bytes()).map_err(Error::new)?;
            if shows(&summary, &query) {
                records.push(Json::from([("id", name(row.get(0)?)), ("summary", summary), ("updated_at", Json::from(row.get::<_, i64>(2)?))]));
            }
        }
    }
    Ok(Json::from([("records", Json::from(records))]))
}

fn folded(text: &str) -> String {
    UniCase::new(text).to_folded_case()
}

fn shows(summary: &Json, query: &str) -> bool {
    let text = |key: &str| summary.get(key).and_then(Json::as_str).unwrap_or_default();
    query.is_empty() || (summary.get("hasRows").and_then(Json::as_bool) == Some(true) && folded(&format!("{}: {}", text("fleetContext").trim(), text("title"))).contains(query))
}

/// A conversation's id as VCX names its record.
fn name(key: [u8; 16]) -> Json {
    Json::from(Uuid::from_bytes(key).to_string().to_uppercase())
}

pub(crate) fn read(state: &Path, id: &str) -> Result<Json> {
    let record = match conversations(state)? {
        Some(database) => find(&database, id)?.map(|key| records::load(&database, key)).transpose()?.flatten(),
        None => None,
    };
    Ok(Json::from([("record", record.unwrap_or(Json::Null))]))
}

/// The conversation `id` names, with the source of that name.
pub(crate) fn resolve(state: &Path, id: &str) -> Result<Json> {
    let database = conversations(state)?;
    let found = database.as_ref().map(|database| Ok::<_, Error>(find(database, id)?.map(|key| (database, key)))).transpose()?.flatten();
    let Some((database, key)) = found else { return Ok(Json::from([("id", Json::Null)])) };
    let record = records::load(database, key)?.ok_or_else(|| Error::new("The conversation is gone"))?;
    let status = records::status(database, key)?.ok_or_else(|| Error::new("The conversation is gone"))?;
    let source = named_source(id, key, &record)?.unwrap_or(Json::Null);
    Ok(Json::from([("id", name(key.into_bytes())), ("record", record), ("status", Json::from(status)), ("source", source)]))
}

/// The conversation `id` means: its own id, `last`, or one of its threads, with its provider or without. A name two
/// conversations share means neither.
pub(crate) fn find(connection: &Connection, id: &str) -> Result<Option<Uuid>> {
    if id == NEWEST {
        let newest: Option<[u8; 16]> = connection.query_row("SELECT id FROM conversations ORDER BY updated_at DESC LIMIT 1", [], |row| row.get(0)).optional()?;
        return Ok(newest.map(Uuid::from_bytes));
    }
    let Ok(thread) = identifier(unprefixed(id)) else { return Ok(None) };
    let alias = match id.split_once(':') {
        Some((provider, _)) => format!("{}:{thread}", provider.to_lowercase()),
        None if records::status(connection, thread)?.is_some() => return Ok(Some(thread)),
        None => thread.to_string(),
    };
    let mut query = connection.prepare("SELECT conversation_id FROM aliases WHERE alias=?")?;
    let matches: Vec<[u8; 16]> = query.query_map([alias], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(if let [only] = matches[..] { Some(Uuid::from_bytes(only)) } else { None })
}

/// The source `id` names, when it names one of the record's threads rather than the conversation.
fn named_source(id: &str, key: Uuid, record: &Json) -> Result<Option<Json>> {
    let provider = id.split_once(':').map(|(provider, _)| provider.to_lowercase());
    if id == NEWEST || (provider.is_none() && identifier(id)? == key) {
        return Ok(None);
    }
    let thread = identifier(unprefixed(id))?.to_string();
    let mut matches = Vec::new();
    for source in items(record, "nativeSources")? {
        let identity = identity(source)?;
        if identity.thread == thread && provider.as_deref().is_none_or(|provider| provider == identity.provider.name()) {
            matches.push(source);
        }
    }
    match matches[..] {
        [only] => Ok(Some(only.clone())),
        _ => refuse("Native source alias is ambiguous"),
    }
}

/// Every file the sources own on the disk, which a window in use must hold the lock of.
pub(crate) fn source_files(sources: &[Json]) -> Result<Json> {
    let mut found = BTreeSet::new();
    for source in sources {
        for path in native_files(source, false)? {
            found.insert(paths::text(&path)?);
        }
    }
    Ok(Json::from([("paths", Json::from(found.into_iter().map(Json::from).collect::<Vec<_>>()))]))
}
