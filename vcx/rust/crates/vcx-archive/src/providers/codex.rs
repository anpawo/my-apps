use super::{Found, History, under};
use crate::error::{Error, Result, refuse};
use crate::files::open_source;
use crate::paths::{is_file, rooted_path};
use crate::sources::{identifier, text};
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use vcx_config::Json;

const FOLDERS: [&str; 2] = ["sessions", "archived_sessions"];
const TRANSCRIPT: &str = "jsonl";
const MAX_HEADER_BYTES: u64 = 8 * 1024 * 1024;

pub(super) struct Own;

impl History for Own {
    /// The transcripts named after the thread, and the one the record names: a rollback keeps its old name under a new
    /// thread, so the first line of each tells whose it is.
    fn files(&self, home: &Path, thread: &str, hint: Option<&Path>) -> Result<Option<Found>> {
        let ending = format!("{thread}.{TRANSCRIPT}");
        let mut transcripts = Vec::new();
        for folder in FOLDERS {
            transcripts.extend(under(&home.join(folder), &|path| Ok(path.file_name().is_some_and(|name| name.to_string_lossy().ends_with(&ending))))?);
        }
        if let Some(hint) = hint {
            let current = rooted_path(hint, home)?;
            if current.extension().is_none_or(|extension| extension != TRANSCRIPT) {
                return refuse("Unsafe Codex history hint");
            }
            if is_file(&current)? {
                transcripts.push(current);
            }
        }
        transcripts.sort();
        transcripts.dedup();
        for transcript in &transcripts {
            self.check_identity(&mut open_source(transcript, "Unsafe native history source")?.0, thread)?;
        }
        Ok(Some(Found { transcripts, others: Vec::new() }))
    }

    fn check_identity(&self, file: &mut File, thread: &str) -> Result<()> {
        let mut header = Vec::new();
        BufReader::new(file.take(MAX_HEADER_BYTES + 1)).read_until(b'\n', &mut header)?;
        if header.len() as u64 > MAX_HEADER_BYTES {
            return refuse("Codex history identity header exceeds validation limit");
        }
        let metadata = Json::loads(&header).map_err(Error::new)?;
        let named = metadata.get("payload").map(|payload| identifier(text(payload, "id")?)).transpose()?;
        if metadata.get("type").and_then(Json::as_str) != Some("session_meta") || named.is_none_or(|id| id.to_string() != thread) {
            return refuse("Codex history identity does not match its source");
        }
        Ok(())
    }
}
