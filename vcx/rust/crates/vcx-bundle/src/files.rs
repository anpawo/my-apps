//! Folders compared and copied, and the system's tools.

use crate::Outcome;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn said(what: &str, path: &Path, error: &std::io::Error) -> String {
    format!("cannot {what} {}: {error}", path.display())
}

pub fn run(command: &mut Command) -> Outcome {
    let name = command.get_program().to_string_lossy().into_owned();
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("{name}: {status}")),
        Err(error) => Err(format!("cannot run {name}: {error}")),
    }
}

/// Copies a file or a folder over `to`, its modes and attributes kept, every file within a few milliseconds.
pub fn copy(from: &Path, to: &Path) -> Outcome {
    run(Command::new("/usr/bin/ditto").arg(from).arg(to))
}

pub fn make_folder(folder: &Path) -> Outcome {
    fs::create_dir_all(folder).map_err(|error| said("make", folder, &error))
}

pub fn remove_folder(folder: &Path) -> Outcome {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(said("remove", folder, &error)),
        _ => Ok(()),
    }
}

/// Every file under `folder`, as its path from there.
pub fn listed(folder: &Path) -> Outcome<Vec<PathBuf>> {
    fn gather(root: &Path, folder: &Path, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            match entry.file_type()?.is_dir() {
                true => gather(root, &entry.path(), found)?,
                false => found.push(entry.path().strip_prefix(root).expect("a file of the folder").to_owned()),
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    gather(folder, folder, &mut found).map_err(|error| said("read", folder, &error))?;
    found.sort();
    Ok(found)
}

/// Whether both hold the same bytes; a missing file equals nothing.
pub fn same(first: &Path, second: &Path) -> bool {
    matches!((fs::read(first), fs::read(second)), (Ok(first), Ok(second)) if first == second)
}

/// Puts a copy of `from` at `to` by a rename, never written over: a running process keeps the image it started from.
pub fn replace(from: &Path, to: &Path) -> Outcome {
    if let Some(folder) = to.parent() {
        make_folder(folder)?;
    }
    let mut new = to.as_os_str().to_owned();
    new.push(".new");
    let new = PathBuf::from(new);
    copy(from, &new)?;
    fs::rename(&new, to).map_err(|error| said("replace", to, &error))
}

/// Removes the folders under `folder` left with nothing in them.
pub fn remove_empty_folders(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            remove_empty_folders(&entry.path());
            // Refused while it still holds something.
            let _ = fs::remove_dir(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replaced_file_is_a_new_one_so_the_old_image_stays_whole() {
        let folder = std::env::temp_dir().join(format!("vcx-bundle-{}", std::process::id()));
        fs::create_dir_all(folder.join("empty/deeper")).unwrap();
        let (new, installed, running) = (folder.join("new"), folder.join("installed"), folder.join("running"));
        fs::write(&new, "new build").unwrap();
        fs::write(&installed, "old build").unwrap();
        fs::hard_link(&installed, &running).unwrap();

        replace(&new, &installed).unwrap();
        remove_empty_folders(&folder);

        let files = listed(&folder).unwrap();
        let (now, kept) = (fs::read_to_string(&installed).unwrap(), fs::read_to_string(&running).unwrap());
        let emptied = !folder.join("empty").exists();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!((now.as_str(), kept.as_str()), ("new build", "old build"));
        assert_eq!(files, ["installed", "new", "running"].map(PathBuf::from));
        assert!(emptied);
    }
}
