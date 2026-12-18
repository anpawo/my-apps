//! Each provider's native history files, one module per provider (`providers/<name>.rs`). A provider of `each_provider!`
//! without its module, or with a piece of `History` missing, does not build.

use crate::error::Result;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use vcx_config::{Provider, each_provider};

/// The files of one conversation.
pub(crate) struct Found {
    /// What the provider resumes it from: one with none never wrote any history.
    pub transcripts: Vec<PathBuf>,
    /// What else it owns.
    pub others: Vec<PathBuf>,
}

/// No method has a default: each provider states every piece.
pub(crate) trait History {
    /// The files of the conversation `thread` in the provider's `home`; `None` when VCX's record is its whole history.
    /// `hint` is the transcript the record names.
    fn files(&self, home: &Path, thread: &str, hint: Option<&Path>) -> Result<Option<Found>>;
    /// Refuses an open file that belongs to another conversation, before it is captured.
    fn check_identity(&self, file: &mut File, thread: &str) -> Result<()>;
}

macro_rules! histories {
    ($($(#[$attribute:meta])* $variant:ident => $module:ident),+ $(,)?) => {
        $(mod $module;)+

        pub(crate) fn of(provider: Provider) -> &'static dyn History {
            match provider {
                $(Provider::$variant => &$module::Own),+
            }
        }
    };
}

each_provider!(histories);

/// What every website's provider shares.
mod website;

/// The entries of a folder; none when there is no such folder or it may not be read.
fn entries(folder: &Path) -> Result<Vec<PathBuf>> {
    if !crate::paths::is_dir(folder)? {
        return Ok(Vec::new());
    }
    match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => Ok(Vec::new()),
        listed => Ok(listed?.map(|entry| Ok(entry?.path())).collect::<io::Result<_>>()?),
    }
}

/// Everything under a folder that `kept` keeps; a link to a folder is listed, never entered.
fn under(folder: &Path, kept: &dyn Fn(&Path) -> Result<bool>) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut waiting = vec![folder.to_owned()];
    while let Some(folder) = waiting.pop() {
        for path in entries(&folder)? {
            if kept(&path)? {
                found.push(path.clone());
            }
            if fs::symlink_metadata(&path)?.is_dir() {
                waiting.push(path);
            }
        }
    }
    Ok(found)
}

fn files_under(folder: &Path) -> Result<Vec<PathBuf>> {
    under(folder, &crate::paths::is_file)
}
