//! Code signatures, through `codesign`.

use crate::Outcome;
use crate::files::{run, same};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const CODESIGN: &str = "/usr/bin/codesign";
const CERTIFICATE: &str = "Shot Self-Signed";
const AD_HOC: &str = "-";
/// A keychain prompt nobody answers would hold the install for good.
const PATIENCE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);
/// What names the code and its signer: never the signing time a certificate's signature carries.
const SIGNED_AS: [&str; 3] = ["CDHash=", "Authority=", "Identifier="];

/// Whom to sign as: an ad-hoc signature changes with every build, and Screen Recording and Accessibility grants are
/// pinned to it, so a fixed certificate when the keychain holds it.
pub fn identity() -> &'static str {
    let listed = Command::new("/usr/bin/security").args(["find-identity", "-v", "-p", "codesigning"]).output();
    match listed.is_ok_and(|output| String::from_utf8_lossy(&output.stdout).contains(CERTIFICATE)) {
        true => CERTIFICATE,
        false => AD_HOC,
    }
}

pub fn sign(identity: &str, path: &Path) -> Outcome {
    let mut child = Command::new(CODESIGN).args(["--force", "--sign", identity]).arg(path).spawn().map_err(|error| format!("cannot run codesign: {error}"))?;
    let deadline = Instant::now() + PATIENCE;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(format!("codesign {}: {status}", path.display())),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(POLL),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("codesign {} never ended: the keychain may be asking to use the certificate", path.display()));
            }
            Err(error) => return Err(format!("codesign {}: {error}", path.display())),
        }
    }
}

/// The same code signed by the same signer.
pub fn same_signature(first: &Path, second: &Path) -> bool {
    let first = signed_as(first);
    !first.is_empty() && first == signed_as(second)
}

fn signed_as(path: &Path) -> Vec<String> {
    // codesign describes a signature on its standard error.
    let Ok(output) = Command::new(CODESIGN).arg("-dvvv").arg(path).output() else { return Vec::new() };
    String::from_utf8_lossy(&output.stderr).lines().filter(|line| SIGNED_AS.iter().any(|key| line.starts_with(key))).map(str::to_owned).collect()
}

/// Whether two signed programs hold the same code, whatever their signatures: sealing the bundle over a new worker signs
/// `vcx-rust` again without changing it.
pub fn same_code(first: &Path, second: &Path) -> bool {
    let bare = |path: &Path, name: &str| -> Outcome<PathBuf> {
        let copy = std::env::temp_dir().join(format!("vcx-bundle-{}-{name}", std::process::id()));
        std::fs::copy(path, &copy).map_err(|error| error.to_string())?;
        run(Command::new(CODESIGN).arg("--remove-signature").arg(&copy)).map(|()| copy)
    };
    let copies = [bare(first, "first"), bare(second, "second")];
    let alike = matches!(&copies, [Ok(first), Ok(second)] if same(first, second));
    for copy in copies.into_iter().flatten() {
        let _ = std::fs::remove_file(copy);
    }
    alike
}
