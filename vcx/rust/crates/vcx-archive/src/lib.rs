//! The archive of closed conversations, `<state>/conversations.sqlite`: each record, the byte-exact files its agents
//! resume from, and the traces of its sessions. A provider's own files are removed only once the archive holds and
//! verifies them, so an operation cut short at any step leaves every byte in one place or the other.
//!
//! A worker never runs an operation in its own process: it starts itself again for each one (`conversations` and
//! `traces` answer a request read on standard input). It replaces its image in place on an update, which would end a
//! thread half way through a move; a child carries on, with its own file locks.

mod archive;
mod cleanup;
mod database;
mod error;
mod files;
mod handles;
mod listing;
mod paths;
mod probe;
mod providers;
mod records;
mod restore;
mod search;
mod sources;
#[cfg(test)]
mod tests;
mod traces;
mod verify;

pub use search::prompt_text;

use error::{Error, Result, refuse};
use std::path::Path;
use vcx_config::Json;

/// What an operation that failed answers. Native paths, messages and SQLite's errors can hold private data.
const FAILED: &str = "Conversation archive failed; committed data is retained and uncaptured files are kept.";

/// Answers one JSON request: its `action`, its `state` folder and what the action needs. `Err` holds the answer of one
/// that failed.
pub fn conversations(request: &[u8]) -> std::result::Result<String, String> {
    let failed = || Json::from([("ok", Json::from(false)), ("error", Json::from(FAILED))]).dumps();
    let answer = Json::loads(request).map_err(Error::new).and_then(|request| dispatch(&request)).map_err(|_| failed())?;
    let mut whole = Json::from([("ok", Json::from(true))]);
    for (key, value) in answer.entries() {
        whole.set(key, value.clone());
    }
    Ok(whole.dumps())
}

/// Moves the traces of the request's `state` folder into its database.
pub fn traces(request: &[u8]) -> String {
    let migrated = Json::loads(request).map_err(Error::new).and_then(|request| traces::migrate(Path::new(sources::text(&request, "state")?)));
    let count = |count: usize| Json::from(i64::try_from(count).unwrap_or(i64::MAX));
    match migrated {
        Ok(done) => Json::from([("ok", Json::from(done.errors == 0)), ("migrated", count(done.migrated)), ("pending", count(done.pending)), ("errors", count(done.errors))]).dumps(),
        Err(_) => Json::from([("ok", Json::from(false))]).dumps(),
    }
}

fn dispatch(request: &Json) -> Result<Json> {
    let action = sources::text(request, "action")?;
    if action == "sourceFiles" {
        return listing::source_files(sources::list(request, "sources")?);
    }
    let state = Path::new(sources::text(request, "state")?);
    match action {
        "list" => listing::list(state, request.get("query").and_then(Json::as_str).unwrap_or_default()),
        "search" => search::index(state),
        "read" => listing::read(state, sources::text(request, "id")?),
        "resolve" => listing::resolve(state, sources::text(request, "id")?),
        "certifyProvider" => verify::certify(&*database::archive(state)?, request),
        "archive" => archive::archive(&*database::archive(state)?, request),
        "backup" => database::back_up(&*database::archive(state)?, Path::new(sources::text(request, "destination")?)),
        "restore" => restore::restore(&*database::archive(state)?, request),
        _ => refuse("Unknown archive action"),
    }
}
