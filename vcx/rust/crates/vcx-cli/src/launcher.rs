//! What he types: `~/.local/bin/vcx` is a link to the app's binary, which under that name runs a command itself and
//! asks `open` for a window. The app then never runs as the caller's child; when it already runs, the process `open`
//! started hands it the request over the control socket and leaves.

use crate::Open;
use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const NAME: &str = "vcx";
const OPEN: &str = "/usr/bin/open";
/// Another program in place of `open`, for checks.
const OPEN_VARIABLE: &str = "VCX_RUST_OPEN";

/// Whether the process was started as `program`, the link's name.
pub fn is_called(program: &str) -> bool {
    Path::new(program).file_name().is_some_and(|name| name == NAME)
}

/// Becomes `open` on the app this binary belongs to; returns only what stopped it.
pub fn open_window(open: Option<Open>, cwd: &Path) -> String {
    let bundle = match std::env::current_exe().and_then(|image| image.canonicalize()) {
        Ok(image) => image.ancestors().find(|folder| folder.extension().is_some_and(|extension| extension == "app")).map(PathBuf::from),
        Err(_) => None,
    };
    let Some(bundle) = bundle else { return "this build is not in an app: install it first.".into() };
    let open = open.unwrap_or_else(|| Open { cwd: cwd.to_string_lossy().into_owned(), ..Open::default() });
    let program = std::env::var_os(OPEN_VARIABLE).unwrap_or_else(|| OPEN.into());
    format!("cannot run open: {}", Command::new(program).args(words(&open, &bundle)).exec())
}

/// `open` starts the app in `/`: the folder goes whole. `-n` starts a process even when the app runs, for it to ask.
fn words(open: &Open, bundle: &Path) -> Vec<OsString> {
    let mut words: Vec<OsString> = vec!["-n".into()];
    if !open.focus {
        words.push("-g".into());
    }
    words.extend(["-a".into(), bundle.into(), "--args".into(), "--cwd".into(), open.cwd.clone().into()]);
    if let Some(id) = &open.resume {
        words.extend(["--resume".into(), id.into()]);
    }
    if open.focus {
        words.push("--focus".into());
    }
    if !open.prompt.is_empty() {
        words.extend(["--".into(), open.prompt.clone().into()]);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(open: Open) -> Vec<String> {
        words(&open, Path::new("/Applications/VCX Rust.app")).into_iter().map(|word| word.into_string().unwrap()).collect()
    }

    #[test]
    fn asks_for_the_app_in_the_background_with_the_prompt_after_its_folder() {
        let open = Open { cwd: "/work".into(), prompt: "-p is a flag".into(), ..Open::default() };

        assert_eq!(asked(open), ["-n", "-g", "-a", "/Applications/VCX Rust.app", "--args", "--cwd", "/work", "--", "-p is a flag"]);
    }

    #[test]
    fn asks_for_the_app_in_front_when_focus_is_given() {
        let open = Open { cwd: "/work".into(), focus: true, resume: Some("last".into()), ..Open::default() };

        assert_eq!(asked(open), ["-n", "-a", "/Applications/VCX Rust.app", "--args", "--cwd", "/work", "--resume", "last", "--focus"]);
    }

    #[test]
    fn answers_to_vcx_alone() {
        assert!(is_called("vcx") && is_called("/Users/user/.local/bin/vcx"));
        assert!(!is_called("/Applications/VCX Rust.app/Contents/MacOS/vcx-rust"));
    }
}
