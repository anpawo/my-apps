//! Paths read without trusting them: a link anywhere above a file of the archive is refused, and a path is compared
//! with a root only once both are resolved.

use crate::error::{Result, refuse};
use std::ffi::OsString;
use std::fs::{self, DirBuilder, Metadata};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Component, Path, PathBuf};

const MAX_LINKS: usize = 255;
const PRIVATE_FOLDER: u32 = 0o700;

/// The path from the root, `.` and `..` folded away without reading the disk.
pub(crate) fn absolute(path: &Path) -> Result<PathBuf> {
    let mut out = if path.is_absolute() { PathBuf::new() } else { std::env::current_dir()? };
    for component in path.components() {
        match component {
            Component::ParentDir => drop(out.pop()),
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    Ok(out)
}

/// The path with its links followed, as far as it exists. `fs::canonicalize` would refuse a missing path and change
/// the case of the names.
pub(crate) fn resolve(path: &Path) -> Result<PathBuf> {
    let parts = |path: &Path| path.components().rev().map(|part| part.as_os_str().to_owned()).collect::<Vec<OsString>>();
    let mut out = if path.is_absolute() { PathBuf::from("/") } else { std::env::current_dir()? };
    let mut rest = parts(path);
    let mut links = 0;
    while let Some(part) = rest.pop() {
        match Path::new(&part).components().next() {
            Some(Component::RootDir) => out = PathBuf::from("/"),
            Some(Component::ParentDir) => drop(out.pop()),
            Some(Component::Normal(name)) => match fs::read_link(out.join(name)) {
                Ok(target) => {
                    links += 1;
                    if links > MAX_LINKS {
                        return refuse("Symlink loop");
                    }
                    rest.extend(parts(&target));
                }
                Err(_) => out.push(name),
            },
            _ => {}
        }
    }
    Ok(out)
}

/// What is at a path, or nothing. Any other failure is told: a folder that cannot be read is not an empty one.
fn found(read: io::Result<Metadata>) -> Result<Option<Metadata>> {
    match read {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ENOTDIR | libc::EBADF | libc::ELOOP)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn exists(path: &Path) -> Result<bool> {
    Ok(found(fs::metadata(path))?.is_some())
}

pub(crate) fn is_file(path: &Path) -> Result<bool> {
    Ok(found(fs::metadata(path))?.is_some_and(|metadata| metadata.is_file()))
}

pub(crate) fn is_dir(path: &Path) -> Result<bool> {
    Ok(found(fs::metadata(path))?.is_some_and(|metadata| metadata.is_dir()))
}

pub(crate) fn is_symlink(path: &Path) -> Result<bool> {
    Ok(found(fs::symlink_metadata(path))?.is_some_and(|metadata| metadata.is_symlink()))
}

/// The absolute path, refused when it or a folder above it is a link.
pub(crate) fn validate_ancestors(path: &Path) -> Result<PathBuf> {
    let path = absolute(path)?;
    for ancestor in path.ancestors() {
        if is_symlink(ancestor)? {
            return refuse("Symlink archive path is unsafe");
        }
    }
    Ok(path)
}

/// `path` under the resolved `root`, whose own links are trusted and no other.
pub(crate) fn rooted_path(path: &Path, root: &Path) -> Result<PathBuf> {
    let base = validate_ancestors(&resolve(root)?)?;
    let candidate = absolute(path)?;
    for ancestor in candidate.ancestors() {
        if resolve(ancestor)? == base {
            return validate_ancestors(&base.join(candidate.strip_prefix(ancestor)?));
        }
    }
    refuse("Artifact is outside its native history root")
}

/// Makes a folder only he can read; the ones missing above it are ordinary ones.
pub(crate) fn make_folder(path: &Path) -> Result<()> {
    if is_dir(path)? {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    match DirBuilder::new().mode(PRIVATE_FOLDER).create(path) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && is_dir(path)? => Ok(()),
        made => Ok(made?),
    }
}

/// The path as the archive stores it.
pub(crate) fn text(path: &Path) -> Result<String> {
    match path.to_str() {
        Some(text) => Ok(text.to_owned()),
        None => refuse("The path is not Unicode text"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Fixture;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn a_path_resolves_through_its_links_and_past_what_is_missing() {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.root.join("real/inner")).unwrap();
        symlink("real/inner", fixture.root.join("link")).unwrap();

        let resolved = resolve(&fixture.root.join("link/../missing/./file")).unwrap();

        assert_eq!(resolved, fixture.root.join("real/missing/file"));
    }

    #[test]
    fn a_link_that_leads_to_itself_is_refused() {
        let fixture = Fixture::new();
        symlink("loop", fixture.root.join("loop")).unwrap();

        assert_eq!(resolve(&fixture.root.join("loop")).unwrap_err().to_string(), "Symlink loop");
    }

    #[test]
    fn a_path_outside_its_root_is_refused_however_it_is_written() {
        let fixture = Fixture::new();
        let root = fixture.root.join("home");

        let inside = rooted_path(&root.join("a/../b"), &root).unwrap();
        let outside = rooted_path(&root.join("../elsewhere"), &root).unwrap_err();

        assert_eq!(inside, root.join("b"));
        assert_eq!(outside.to_string(), "Artifact is outside its native history root");
    }

    #[test]
    fn a_made_folder_is_private_and_the_ones_above_it_ordinary() {
        let fixture = Fixture::new();
        let folder = fixture.root.join("a/b");
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;

        make_folder(&folder).unwrap();

        fs::create_dir(fixture.root.join("ordinary")).unwrap();
        assert_eq!((mode(&folder), mode(&fixture.root.join("a"))), (PRIVATE_FOLDER, mode(&fixture.root.join("ordinary"))));
    }
}
