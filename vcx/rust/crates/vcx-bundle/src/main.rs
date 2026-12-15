//! `cargo bundle` builds VCX as `dist/VCX Rust.app`, shown as "Vibe Code X". Nothing here launches it.
//!
//! `cargo bundle --webstone` builds a separate preview under dist without installing or signalling VCX.
//!
//! `cargo bundle --install [page] [worker] [app]` upgrades the named parts of `~/Applications/VCX Rust.app`, all three
//! when none is named, each without rebuilding or restarting the others:
//! - `page`: the template folder, copied outside the signed bundle (`Homes::page`), which the running app's windows
//!   reload live.
//! - `worker`: `vcx-worker`; only the running workers get SIGUSR1 and exec it, keeping their sessions.
//! - `app`: `vcx-rust`, its page (`Resources/template`, read at run time), its `Info.plist` and the `vcx` command, a link
//!   to it in `~/.local/bin`; only a changed `vcx-rust` signals the running app, which hands its windows to the new build
//!   once none is in sight. The other files are read at each use or at the next launch, so they restart nothing.
//!
//! A part whose installed copy is already the same is neither replaced nor signalled. `VCX_RUST_INSTALL_DIR`,
//! `VCX_RUST_CONFIG_HOME` and `VCX_RUST_BIN_DIR` move the install, the page folder and the command (scratch installs).

mod build;
mod command;
mod files;
mod install;
mod page;
mod places;
mod sign;
mod signal;

use places::Places;
use std::process::ExitCode;

const USAGE: &str = "usage: cargo bundle [--webstone | --install [page] [worker] [app]]";
const USAGE_CODE: u8 = 2;

/// What stopped the install, in a sentence.
type Outcome<T = ()> = Result<T, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Parts {
    page: bool,
    worker: bool,
    app: bool,
}

impl Parts {
    const ALL: Parts = Parts { page: true, worker: true, app: true };

    fn programs(self) -> bool {
        self.worker || self.app
    }
}

/// Whether to install, and which parts; `None` for words this does not take.
fn asked(words: &[String]) -> Option<(bool, Parts)> {
    let mut parts = Parts { page: false, worker: false, app: false };
    let mut install = false;
    for word in words {
        match word.as_str() {
            "--install" => install = true,
            "page" => parts.page = true,
            "worker" => parts.worker = true,
            "app" => parts.app = true,
            _ => return None,
        }
    }
    let named = parts.page || parts.programs();
    (install || !named).then_some((install, if named { parts } else { Parts::ALL }))
}

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let (edition, install, parts) = if words == ["--webstone"] {
        (places::PREVIEW, false, Parts::ALL)
    } else if let Some((install, parts)) = asked(&words) {
        (places::STANDARD, install, parts)
    } else {
        eprintln!("{USAGE}");
        return ExitCode::from(USAGE_CODE);
    };
    match run(install, parts, &Places::from_env(edition)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}

fn run(install: bool, parts: Parts, places: &Places) -> Outcome {
    if install && parts.worker != parts.app && !places.installed.is_dir() {
        return Err(format!("{} is not installed yet: run --install with both worker and app first", places.installed.display()));
    }
    if parts.programs() {
        build::bundle(install, parts, places)?;
    }
    if !install {
        return Ok(());
    }
    let first_page = parts.page && page::install(places)?;
    let changed = if parts.programs() { install::bundle(parts, places)? } else { install::Changed::default() };
    if parts.app {
        command::install(places)?;
    }
    // The app reads the page folder only at launch: the first page installed restarts it once.
    signal::update(&places.installed, changed.worker, changed.app || first_page)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn takes_every_part_when_none_is_named() {
        assert_eq!(asked(&words("")), Some((false, Parts::ALL)));
        assert_eq!(asked(&words("--install")), Some((true, Parts::ALL)));
        assert_eq!(asked(&words("--install app page")), Some((true, Parts { page: true, worker: false, app: true })));
    }

    #[test]
    fn refuses_an_unknown_word_and_a_part_without_install() {
        assert_eq!(asked(&words("--install pages")), None);
        assert_eq!(asked(&words("--webstone --install")), None);
        assert_eq!(asked(&words("worker")), None);
    }
}
