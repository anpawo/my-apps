//! The made-up agents and helpers the tests start as processes of their own: `vcx-fixture <name> <arguments>`, or a
//! link to it that bears the name.

mod claude;
mod codex;
mod gates;
mod planned;
mod recording;
mod records;
mod refusing;
mod replay;
mod streaming;
mod wire;

use std::process::ExitCode;

/// Every fake, under the name a test asks for it by.
const FAKES: [(&str, fn(&[String]) -> ExitCode); 16] = [
    ("codex", codex::run),
    ("records", records::run),
    ("streaming", streaming::run),
    ("claude", claude::run),
    ("hooked-claude", claude::run_hooked),
    ("replay", replay::run),
    ("planned", planned::run),
    ("refusing-worker", refusing::run),
    ("once-present", gates::once_present),
    ("unless-present", gates::unless_present),
    ("after-failing-once", gates::after_failing_once),
    ("state-folder-worker", gates::state_folder_worker),
    ("open-windowless", gates::open_windowless),
    ("hold-lock", gates::hold_lock),
    ("record", recording::record),
    ("sanitize", recording::sanitize),
];

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().collect();
    if let Some(run) = words.first().and_then(|program| fake(program.rsplit('/').next()?)) {
        return run(&words[1..]);
    }
    let Some(run) = words.get(1).and_then(|name| fake(name)) else {
        eprintln!("usage: vcx-fixture {}", FAKES.map(|(name, _)| name).join("|"));
        return ExitCode::FAILURE;
    };
    run(&words[2..])
}

fn fake(name: &str) -> Option<fn(&[String]) -> ExitCode> {
    FAKES.iter().find(|(known, _)| *known == name).map(|(_, run)| *run)
}
