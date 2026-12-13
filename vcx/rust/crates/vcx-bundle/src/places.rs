//! Where the sources are, and where an install goes.

use std::path::{Path, PathBuf};
use vcx_config::Homes;
use vcx_config::homes::home_directory;

const BUNDLE: &str = "VCX Rust.app";
const WORKSPACE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

pub struct Places {
    /// The Rust workspace, `vcx/rust`.
    pub workspace: PathBuf,
    /// The bundle as built here.
    pub built: PathBuf,
    pub installed: PathBuf,
    pub page: PathBuf,
    pub command: PathBuf,
}

impl Places {
    pub fn from_env() -> Self {
        let folder = |variable: &str, default: &str| std::env::var_os(variable).map_or_else(|| home_directory().join(default), PathBuf::from);
        let workspace = Path::new(WORKSPACE).canonicalize().expect("the workspace this was built from");
        Places {
            built: workspace.join("../dist").join(BUNDLE),
            installed: folder("VCX_RUST_INSTALL_DIR", "Applications").join(BUNDLE),
            page: Homes::from_env().page(),
            command: folder("VCX_RUST_BIN_DIR", ".local/bin").join("vcx"),
            workspace,
        }
    }

    pub fn template(&self) -> PathBuf {
        self.workspace.join("template")
    }
}

/// An executable of `bundle`.
pub fn program(bundle: &Path, name: &str) -> PathBuf {
    bundle.join("Contents/MacOS").join(name)
}
