//! What `/resume` searches in the archive: each conversation's summary and the start of what he wrote in it, kept in
//! `<state>/resume-search.sqlite` and brought up to date from the archive on each read, so a window loads them all at
//! once and filters them as he types. Reading the prompts from the archive itself takes seconds.

#[cfg(test)]
mod tests;

use crate::error::Result;
use crate::files::PRIVATE_FILE;
use crate::listing::conversations;
use crate::paths::{exists, resolve, validate_ancestors};
use crate::records;
use rusqlite::{Connection, params};
use std::collections::{HashMap, HashSet};
use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Duration;
use uuid::Uuid;
use vcx_config::Json;

const FILE: &str = "resume-search.sqlite";
const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS entries (id BLOB PRIMARY KEY, updated_at INTEGER NOT NULL, summary TEXT NOT NULL, text TEXT NOT NULL);";
const BUSY: Duration = Duration::from_secs(10);
/// The start of each prompt kept: a pasted log or file adds nothing he would search for.
const PROMPT_CHARS: usize = 400;
/// The most kept of one conversation's prompts.
const TEXT_CHARS: usize = 4000;

/// Every archived conversation, newest first: `{id, summary, updated_at, text}`.
pub(crate) fn index(state: &Path) -> Result<Json> {
    let Some(archive) = conversations(state)? else { return Ok(Json::from([("records", Json::from(Vec::new()))])) };
    let mut search = open(state)?;
    refresh(&archive, &mut search)?;
    let mut statement = search.prepare("SELECT id,summary,updated_at,text FROM entries ORDER BY updated_at DESC")?;
    let mut rows = statement.query([])?;
    let mut records = Vec::new();
    while let Some(row) = rows.next()? {
        let summary = Json::loads(row.get_ref(1)?.as_str()?.as_bytes()).unwrap_or_else(|_| Json::from([("hasRows", Json::from(false))]));
        let id = Json::from(Uuid::from_bytes(row.get(0)?).to_string().to_uppercase());
        records.push(Json::from([("id", id), ("summary", summary), ("updated_at", Json::from(row.get::<_, i64>(2)?)), ("text", Json::from(row.get::<_, String>(3)?))]));
    }
    Ok(Json::from([("records", Json::from(records))]))
}

fn open(state: &Path) -> Result<Connection> {
    let path = validate_ancestors(&resolve(state)?.join(FILE))?;
    if !exists(&path)? {
        OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(PRIVATE_FILE).custom_flags(libc::O_NOFOLLOW).open(&path)?;
    }
    let connection = Connection::open(&path)?;
    connection.busy_timeout(BUSY)?;
    connection.execute_batch(&format!("PRAGMA journal_mode=WAL; {SCHEMA}"))?;
    Ok(connection)
}

/// Adds or rewrites the conversations changed since the last read, and drops the ones gone from the archive.
fn refresh(archive: &Connection, search: &mut Connection) -> Result<()> {
    let known: HashMap<[u8; 16], i64> = search.prepare("SELECT id,updated_at FROM entries")?.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let current: Vec<([u8; 16], i64)> = archive.prepare("SELECT id,updated_at FROM conversations")?.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let changed: Vec<_> = current.iter().filter(|(id, updated)| known.get(id) != Some(updated)).collect();
    let kept: HashSet<&[u8; 16]> = current.iter().map(|(id, _)| id).collect();
    let gone: Vec<_> = known.keys().filter(|id| !kept.contains(id)).collect();
    if changed.is_empty() && gone.is_empty() {
        return Ok(());
    }
    let transaction = search.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    for (id, updated) in changed {
        let summary: String = archive.query_row("SELECT recent_summary FROM conversations WHERE id=?", [id], |row| row.get(0))?;
        transaction.execute("INSERT OR REPLACE INTO entries VALUES (?,?,?,?)", params![id, updated, summary, prompts(archive, id)?])?;
    }
    for id in gone {
        transaction.execute("DELETE FROM entries WHERE id=?", [id])?;
    }
    transaction.commit()?;
    Ok(())
}

/// The start of each of his prompts, one per line, in the order he wrote them: from the record's rows, as a window
/// shows them (its `messages` lack the prompts of some).
fn prompts(archive: &Connection, id: &[u8; 16]) -> Result<String> {
    let record = records::load(archive, Uuid::from_bytes(*id))?.unwrap_or(Json::Null);
    let rows = record.get("rows").and_then(Json::as_array).unwrap_or_default();
    let items = rows.iter().filter(|row| row.get("kind").and_then(Json::as_str) == Some("user")).flat_map(|row| row.get("items").and_then(Json::as_array).unwrap_or_default());
    let texts = items.flat_map(|item| match item.get("content").and_then(Json::as_array) {
        Some(content) => content.iter().filter_map(|part| part.get("text")).collect::<Vec<_>>(),
        None => item.get("text").into_iter().collect(),
    });
    Ok(prompt_text(texts.filter_map(Json::as_str)))
}

/// What a search keeps of his prompts: the start of each, its spaces collapsed, one per line, `TEXT_CHARS` at most.
pub fn prompt_text<'a>(prompts: impl Iterator<Item = &'a str>) -> String {
    let mut text = String::new();
    let mut kept = 0;
    for prompt in prompts {
        let line: String = prompt.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(PROMPT_CHARS).collect();
        if line.is_empty() {
            continue;
        }
        kept += line.chars().count() + 1;
        text.push_str(&line);
        text.push('\n');
        if kept >= TEXT_CHARS {
            break;
        }
    }
    text.chars().take(TEXT_CHARS).collect()
}
