use super::{Found, History, entries, files_under};
use crate::error::Result;
use crate::paths::{exists, is_dir};
use std::fs::File;
use std::path::Path;

pub(super) struct Own;

impl History for Own {
    fn files(&self, home: &Path, thread: &str, _: Option<&Path>) -> Result<Option<Found>> {
        let mut transcripts = Vec::new();
        for project in entries(&home.join("projects"))? {
            let transcript = project.join(format!("{thread}.jsonl"));
            if is_dir(&project)? && exists(&transcript)? {
                transcripts.push(transcript);
            }
        }
        // Its subagents' transcripts and its tools' results, beside the transcript in a folder of its name.
        let mut others = files_under(&home.join("file-history").join(thread))?;
        for transcript in &transcripts {
            others.extend(files_under(&transcript.with_extension(""))?);
        }
        Ok(Some(Found { transcripts, others }))
    }

    fn check_identity(&self, _: &mut File, _: &str) -> Result<()> {
        Ok(())
    }
}
