//! The files the archive reads, compresses, restores and removes: each is opened without following a link, must be his
//! own, and must not have changed while it was read.

use crate::error::{Error, Result, refuse};
use crate::paths::make_folder;
use crate::probe::{Step, reach};
use flate2::write::ZlibEncoder;
use flate2::{Compression, Decompress, FlushDecompress, Status};
use sha2::{Digest as _, Sha256};
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

const CHUNK_BYTES: usize = 1024 * 1024;
pub(crate) const PRIVATE_FILE: u32 = 0o600;
/// The permission bits of a mode, without the kind of the file.
pub(crate) const MODE_BITS: u32 = 0o7777;
const NANOSECONDS: i64 = 1_000_000_000;
const UNSAFE_SOURCE: &str = "Unsafe archive source";
const CHANGED_IN_CAPTURE: &str = "Native history changed during capture; source files kept";
const CHANGED_IN_CHECK: &str = "Native history changed during verification; source files kept";

pub(crate) type Digest = [u8; 32];

pub(crate) struct Capture {
    pub digest: Digest,
    /// Compressed.
    pub payload: Vec<u8>,
    pub mode: u32,
    pub mtime_ns: i64,
}

pub(crate) fn owned_by_him(metadata: &Metadata) -> bool {
    // SAFETY: getuid has no preconditions.
    metadata.uid() == unsafe { libc::getuid() }
}

pub(crate) fn modified_ns(metadata: &Metadata) -> i64 {
    metadata.mtime() * NANOSECONDS + metadata.mtime_nsec()
}

pub(crate) fn digest(data: &[u8]) -> Digest {
    Sha256::digest(data).into()
}

pub(crate) fn hex(digest: &Digest) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A regular file of his, with what it was when opened.
pub(crate) fn open_source(path: &Path, refusal: &str) -> Result<(File, Metadata)> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || !owned_by_him(&metadata) {
        return refuse(refusal);
    }
    Ok((file, metadata))
}

fn read_whole(file: &mut File, before: &Metadata, changed: &str, mut each: impl FnMut(&[u8]) -> io::Result<()>) -> Result<()> {
    let mut chunk = vec![0; CHUNK_BYTES];
    loop {
        let count = match file.read(&mut chunk) {
            Ok(0) => break,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            read => read?,
        };
        each(&chunk[..count])?;
    }
    let after = file.metadata()?;
    let seen = |metadata: &Metadata| (metadata.ino(), metadata.size(), modified_ns(metadata));
    if seen(before) == seen(&after) { Ok(()) } else { refuse(changed) }
}

/// A file's bytes and mode.
pub(crate) fn read_file(path: &Path) -> Result<(Vec<u8>, u32)> {
    let (mut file, before) = open_source(path, UNSAFE_SOURCE)?;
    let mut data = Vec::new();
    read_whole(&mut file, &before, CHANGED_IN_CAPTURE, |chunk| data.write_all(chunk))?;
    Ok((data, before.mode() & MODE_BITS))
}

/// Compresses a file, once `check` has passed on the descriptor the bytes are then read from.
pub(crate) fn capture_file(path: &Path, check: impl FnOnce(&mut File) -> Result<()>) -> Result<Capture> {
    let (mut file, before) = open_source(path, UNSAFE_SOURCE)?;
    check(&mut file)?;
    file.rewind()?;
    let (mut hash, mut encoder) = (Sha256::new(), ZlibEncoder::new(Vec::new(), Compression::default()));
    read_whole(&mut file, &before, CHANGED_IN_CAPTURE, |chunk| {
        hash.update(chunk);
        encoder.write_all(chunk)
    })?;
    let capture = Capture { digest: hash.finalize().into(), payload: encoder.finish()?, mode: before.mode() & MODE_BITS, mtime_ns: modified_ns(&before) };
    reach(Step::Captured(path))?;
    Ok(capture)
}

pub(crate) fn file_digest(path: &Path) -> Result<Digest> {
    let (mut file, before) = open_source(path, UNSAFE_SOURCE)?;
    let mut hash = Sha256::new();
    read_whole(&mut file, &before, CHANGED_IN_CHECK, |chunk| {
        hash.update(chunk);
        Ok(())
    })?;
    Ok(hash.finalize().into())
}

pub(crate) fn compress(data: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data)?;
    Ok(encoder.finish()?)
}

/// Hands over a compressed blob's bytes a chunk at a time; one cut short, or followed by anything, is refused.
fn inflate(payload: &[u8], mut each: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
    reach(Step::Inflating)?;
    let (mut decoder, mut chunk, mut at) = (Decompress::new(true), vec![0; CHUNK_BYTES], 0);
    loop {
        let (read, written) = (decoder.total_in(), decoder.total_out());
        let status = decoder.decompress(&payload[at..], &mut chunk, FlushDecompress::None)?;
        let (consumed, produced) = (usize::try_from(decoder.total_in() - read)?, usize::try_from(decoder.total_out() - written)?);
        at += consumed;
        each(&chunk[..produced])?;
        let stuck = consumed == 0 && produced == 0;
        match status {
            Status::StreamEnd if at == payload.len() => return Ok(()),
            Status::Ok if !stuck => {}
            _ => return refuse("Invalid compressed archive artifact"),
        }
    }
}

pub(crate) fn inflated(payload: &[u8]) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    inflate(payload, |chunk| {
        data.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok(data)
}

/// The digest of what a compressed blob holds.
pub(crate) fn payload_digest(payload: &[u8]) -> Result<Digest> {
    let mut hash = Sha256::new();
    inflate(payload, |chunk| {
        hash.update(chunk);
        Ok(())
    })?;
    Ok(hash.finalize().into())
}

/// A new private file of a name nothing has, in `folder`.
pub(crate) fn temporary(folder: &Path, prefix: &str) -> Result<(File, PathBuf)> {
    let path = folder.join(format!("{prefix}{}", uuid::Uuid::new_v4().simple()));
    let file = OpenOptions::new().read(true).write(true).create_new(true).mode(PRIVATE_FILE).custom_flags(libc::O_NOFOLLOW).open(&path)?;
    Ok((file, path))
}

/// Writes a compressed blob's bytes at `path` in one step, never over a file already there.
pub(crate) fn publish(path: &Path, mode: u32, payload: &[u8]) -> Result<()> {
    reach(Step::Publishing(path))?;
    let folder = path.parent().ok_or_else(|| Error::new("The path has no folder"))?;
    make_folder(folder)?;
    let (mut file, temporary) = temporary(folder, ".archive-")?;
    let published = (|| {
        file.set_permissions(fs::Permissions::from_mode(mode))?;
        inflate(payload, |chunk| Ok(file.write_all(chunk)?))?;
        sync(&file, &temporary)?;
        fs::hard_link(&temporary, path)?;
        sync_directory(folder)
    })();
    fs::remove_file(&temporary)?;
    published
}

/// `fsync`, where `File::sync_all` would also flush the drive's own cache, for each of hundreds of files.
pub(crate) fn sync(file: &File, path: &Path) -> Result<()> {
    reach(Step::Syncing(path))?;
    // SAFETY: the descriptor belongs to `file`, open for the length of the call.
    if unsafe { libc::fsync(file.as_raw_fd()) } == 0 { Ok(()) } else { Err(io::Error::last_os_error().into()) }
}

pub(crate) fn sync_directory(path: &Path) -> Result<()> {
    let folder = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY).open(path)?;
    sync(&folder, path)
}

/// Removes a file that may be gone already, and has its folder keep it so.
pub(crate) fn remove(path: &Path) -> Result<()> {
    reach(Step::Removing(path))?;
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    sync_directory(path.parent().ok_or_else(|| Error::new("The path has no folder"))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe;
    use crate::tests::Fixture;

    #[test]
    fn a_publish_cut_short_by_a_full_disk_leaves_nothing_behind() {
        let fixture = Fixture::new();
        let target = fixture.root.join("destination");
        let payload = compress(b"fixture content").unwrap();
        let full = probe::on(|step| if matches!(step, Step::Syncing(_)) { refuse("fixture disk full") } else { Ok(()) });

        let published = publish(&target, PRIVATE_FILE, &payload);
        drop(full);

        assert_eq!(published.unwrap_err().to_string(), "fixture disk full");
        assert!(!target.exists());
        assert_eq!(fixture.named(&fixture.root, ".archive-"), 0);
    }

    #[test]
    fn a_published_file_never_replaces_one_already_there() {
        let fixture = Fixture::new();
        let target = fixture.root.join("destination");
        fs::write(&target, "kept").unwrap();

        let published = publish(&target, PRIVATE_FILE, &compress(b"other").unwrap());

        assert!(published.is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "kept");
        assert_eq!(fixture.named(&fixture.root, ".archive-"), 0);
    }

    #[test]
    fn a_blob_cut_short_or_followed_by_bytes_is_refused() {
        let data = vec![7; CHUNK_BYTES * 2 + 1];
        let payload = compress(&data).unwrap();

        let whole = inflated(&payload).unwrap();
        let refused = [inflated(&payload[..payload.len() - 1]), inflated(&[&payload[..], b"x"].concat()), inflated(b""), inflated(b"not zlib")];

        assert_eq!((whole, payload_digest(&payload).unwrap()), (data.clone(), digest(&data)));
        assert!(refused.iter().all(Result::is_err));
    }

    #[test]
    fn a_file_behind_a_link_is_not_read() {
        let fixture = Fixture::new();
        let (target, link) = (fixture.root.join("target"), fixture.root.join("link"));
        fs::write(&target, "data").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();

        assert!(read_file(&link).is_err() && file_digest(&link).is_err() && capture_file(&link, |_| Ok(())).is_err());
    }
}
