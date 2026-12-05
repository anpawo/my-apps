use std::path::{Path, PathBuf};

pub fn streams() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/streams").canonicalize().unwrap()
}
