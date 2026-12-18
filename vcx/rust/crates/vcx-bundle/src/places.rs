//! Where the sources are, and where an install goes.

use std::path::{Path, PathBuf};
use vcx_config::Homes;
use vcx_config::homes::home_directory;

pub struct Edition {
    pub name: &'static str,
    pub shown: &'static str,
    pub identifier: &'static str,
    pub environment: &'static str,
    pub local_command: bool,
    pub cargo: &'static [&'static str],
}

const ENVIRONMENT: &str = "    <key>LSEnvironment</key><dict><key>MallocSpaceEfficient</key><string>1</string></dict>\n";

pub const STANDARD: Edition = Edition {
    name: "VCX Rust", shown: "Vibe Code X", identifier: "com.mr.vcx.rust", environment: ENVIRONMENT, local_command: false, cargo: &[],
};

pub const PREVIEW: Edition = Edition {
    name: "VCX Webstone", shown: "VCX Webstone", identifier: "com.mr.vcx.webstone",
    environment: ENVIRONMENT,
    local_command: true, cargo: &["--no-default-features", "--features", "vcx-app/webstone-preview"],
};
/// The package's folder as built; `cargo run` names the one it runs, which wins: a build another checkout left in the
/// shared target or sccache keeps that checkout's path, and installed its code (18/12).
const BUILT_MANIFEST: &str = env!("CARGO_MANIFEST_DIR");
const MANIFEST_VARIABLE: &str = "CARGO_MANIFEST_DIR";

pub struct Places {
    pub edition: Edition,
    /// The Rust workspace, `vcx/rust`.
    pub workspace: PathBuf,
    /// The bundle as built here.
    pub built: PathBuf,
    pub installed: PathBuf,
    pub page: PathBuf,
    pub command: PathBuf,
}

impl Places {
    pub fn from_env(edition: Edition) -> Self {
        let bundle = format!("{}.app", edition.name);
        let folder = |variable: &str, default: &str| std::env::var_os(variable).map_or_else(|| home_directory().join(default), PathBuf::from);
        let workspace = workspace(std::env::var_os(MANIFEST_VARIABLE));
        Places {
            built: workspace.join("../dist").join(&bundle),
            installed: folder("VCX_RUST_INSTALL_DIR", "Applications").join(&bundle),
            page: Homes::from_env().page(),
            command: folder("VCX_RUST_BIN_DIR", ".local/bin").join("vcx"),
            workspace,
            edition,
        }
    }

    pub fn template(&self) -> PathBuf {
        self.workspace.join("template")
    }
}

fn workspace(running: Option<std::ffi::OsString>) -> PathBuf {
    let manifest = running.map_or_else(|| PathBuf::from(BUILT_MANIFEST), PathBuf::from);
    manifest.join("../..").canonicalize().expect("the workspace of vcx-bundle")
}

/// An executable of `bundle`.
pub fn program(bundle: &Path, name: &str) -> PathBuf {
    bundle.join("Contents/MacOS").join(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_workspace_of_the_checkout_cargo_runs_over_the_one_it_was_built_in() {
        let checkout = std::env::temp_dir().join(format!("vcx-bundle-places-{}", std::process::id()));
        let manifest = checkout.join("crates/vcx-bundle");
        std::fs::create_dir_all(&manifest).unwrap();

        let found = workspace(Some(manifest.into_os_string()));

        assert_eq!(found, checkout.canonicalize().unwrap());
        std::fs::remove_dir_all(&checkout).unwrap();
    }
}
