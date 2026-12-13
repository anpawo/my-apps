use super::{Found, History, files_under};
use crate::error::Result;
use crate::paths::is_file;
use std::fs::File;
use std::path::Path;

const SIDECARS: [&str; 3] = ["-wal", "-shm", "-journal"];

pub(super) struct Own;

impl History for Own {
    fn files(&self, home: &Path, thread: &str, _: Option<&Path>) -> Result<Option<Found>> {
        let folder = home.join("conversations");
        let database = folder.join(format!("{thread}.db"));
        let mut others = files_under(&home.join("brain").join(thread))?;
        if !is_file(&database)? {
            return Ok(Some(Found { transcripts: Vec::new(), others }));
        }
        for suffix in SIDECARS {
            let sidecar = folder.join(format!("{thread}.db{suffix}"));
            if is_file(&sidecar)? {
                others.push(sidecar);
            }
        }
        Ok(Some(Found { transcripts: vec![database], others }))
    }

    fn check_identity(&self, _: &mut File, _: &str) -> Result<()> {
        Ok(())
    }
}
