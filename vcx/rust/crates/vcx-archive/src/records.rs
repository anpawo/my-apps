//! A conversation's rows: its whole record, compressed, the messages read out of it, and the names it is found by.

use crate::error::{Error, Result};
use crate::files::{compress, inflated};
use crate::probe::{Step, reach};
use crate::sources::{identity, list, text};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeSet;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;
use vcx_config::Json;

const SUMMARY: [&str; 5] = ["title", "preview", "fleetContext", "hasRows", "threadId"];
const ORIGIN: [&str; 3] = ["client", "provider", "model"];
const MILLISECONDS: f64 = 1000.0;
pub(crate) const SEALED: &str = "sealed";
pub(crate) const ARCHIVED: &str = "archived";
pub(crate) const MATERIALIZED: &str = "materialized";

pub(crate) fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| i64::try_from(now.as_millis()).unwrap_or(i64::MAX))
}

pub(crate) fn load(connection: &Connection, key: Uuid) -> Result<Option<Json>> {
    let record: Option<Vec<u8>> = connection.query_row("SELECT record FROM conversations WHERE id=?", [key.as_bytes()], |row| row.get(0)).optional()?;
    record.map(|record| Json::loads(&inflated(&record)?).map_err(Error::new)).transpose()
}

pub(crate) fn status(connection: &Connection, key: Uuid) -> Result<Option<String>> {
    Ok(connection.query_row("SELECT status FROM conversations WHERE id=?", [key.as_bytes()], |row| row.get(0)).optional()?)
}

pub(crate) fn set_status(connection: &Connection, key: Uuid, status: &str) -> Result<()> {
    connection.execute("UPDATE conversations SET status=? WHERE id=?", params![status, key.as_bytes()])?;
    Ok(())
}

/// Stores a record as a new sealed generation, its files not yet captured.
pub(crate) fn seal(connection: &Connection, key: Uuid, record: &Json) -> Result<()> {
    connection.execute(
        "INSERT INTO conversations (id,record,updated_at,native_thread,status,recent_summary) VALUES (?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET record=excluded.record,updated_at=excluded.updated_at,native_thread=excluded.native_thread,status=excluded.status,recent_summary=excluded.recent_summary",
        params![key.as_bytes(), compress(record.dumps().as_bytes())?, now_ms(), text(record, "threadId")?, SEALED, summary(record).dumps()],
    )?;
    Ok(())
}

pub(crate) fn replace(connection: &Connection, key: Uuid, record: &Json) -> Result<()> {
    connection.execute(
        "UPDATE conversations SET record=?,updated_at=?,recent_summary=? WHERE id=?",
        params![compress(record.dumps().as_bytes())?, now_ms(), summary(record).dumps(), key.as_bytes()],
    )?;
    Ok(())
}

/// What the list of recent conversations shows, kept apart so it inflates no record.
fn summary(record: &Json) -> Json {
    let supplied = record.get("recentSummary").filter(|summary| matches!(summary, Json::Object(_)));
    let mut summary = Json::Object(Vec::new());
    if let Some(supplied) = supplied {
        for key in SUMMARY {
            if let Some(value) = supplied.get(key) {
                summary.set(key, value.clone());
            }
        }
        return summary;
    }
    let or_empty = |key: &str| record.get(key).cloned().unwrap_or_else(|| Json::from(""));
    Json::from([("title", or_empty("title")), ("fleetContext", or_empty("fleetContext")), ("hasRows", Json::from(record.get("rows").is_some_and(Json::truthy))), ("threadId", or_empty("threadId"))])
}

/// Replaces the conversation's messages with those of `record`.
pub(crate) fn project(connection: &Connection, key: Uuid, record: &Json) -> Result<()> {
    reach(Step::Projecting)?;
    connection.execute("DELETE FROM messages WHERE conversation_id=?", [key.as_bytes()])?;
    let now = now_ms();
    let mut insert = connection.prepare("INSERT INTO messages VALUES (?,?,?,?,?,?,?,?,?,?,?,?)")?;
    let mut sequence = 0_i64;
    for row in list(record, "rows")? {
        let role = match row.get("kind").and_then(Json::as_str) {
            Some("user") => "user",
            Some("assistant") => "assistant",
            Some("activity") => "tool",
            _ => "system",
        };
        for item in list(row, "items")? {
            sequence += 1;
            let native = item.get("id").map_or_else(|| sequence.to_string(), plain);
            let content = match item.get("text").filter(|text| text.truthy()) {
                Some(text) => plain(text),
                None => item.get("content").unwrap_or(item).dumps_unicode().map_err(Error::new)?,
            };
            let [client, provider, model] = ORIGIN.map(|field| item.get("archiveOrigin").and_then(|origin| origin.get(field)).and_then(Json::as_str).unwrap_or_default());
            let id = Uuid::new_v5(&key, format!("{sequence}:{native}").as_bytes());
            let metadata = item.dumps_unicode().map_err(Error::new)?;
            insert.execute(params![id.as_bytes(), client, provider, model, key.as_bytes(), native, sequence, role, created(item, now), now, content, metadata])?;
        }
    }
    Ok(())
}

/// A value as Python's `str` writes it.
fn plain(value: &Json) -> String {
    match value {
        Json::String(text) => text.as_str().to_owned(),
        Json::Null => "None".to_owned(),
        Json::Bool(true) => "True".to_owned(),
        Json::Bool(false) => "False".to_owned(),
        other => other.dumps(),
    }
}

/// When an item was sent, its fraction of a millisecond dropped.
fn created(item: &Json, now: i64) -> i64 {
    let now_in_seconds = now as f64 / MILLISECONDS;
    let stamp = item.get("sentAt").or_else(|| item.get("stepStartedAt")).map_or(Some(now_in_seconds), Json::as_f64);
    stamp.filter(|stamp| stamp.is_finite()).map_or(now, |stamp| (stamp * MILLISECONDS) as i64)
}

/// Every name the conversation is found by: its own id, and each native thread with and without its provider.
pub(crate) fn save_aliases(connection: &Connection, key: Uuid, record: &Json) -> Result<()> {
    let mut aliases = BTreeSet::from([key.to_string()]);
    for source in list(record, "nativeSources")? {
        let identity = identity(source)?;
        aliases.insert(format!("{}:{}", identity.provider.name(), identity.thread));
        aliases.insert(identity.thread);
    }
    for alias in aliases {
        connection.execute("INSERT OR IGNORE INTO aliases VALUES (?,?)", params![alias, key.as_bytes()])?;
    }
    Ok(())
}
