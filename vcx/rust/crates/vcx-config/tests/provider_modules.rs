//! What belongs to one provider stays in its modules: the shared Rust and the page name none.
//! Each layer holds the providers `Provider::ALL` holds by construction.

use std::fs;
use std::path::{Path, PathBuf};
use vcx_config::Provider;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../");
/// Each provider's own modules, the crates that only run tests, and a module's tests kept in a file of their own.
const OUTSIDE: [&str; 6] = ["/src/providers/", "/vcx-config/src/provider/", "/template/providers/", "/vcx-testkit/", "/vcx-conformance/", "/tests.rs"];
const CODE: [&str; 4] = ["rs", "js", "css", "html"];

/// Lines of shared code that may name a provider: the file, the text that excuses the line, and why it stays. An empty
/// text excuses the whole file.
const ALLOWED: [(&str, &str, &str); 17] = [
    ("rust/crates/vcx-config/src/provider.rs", "=> codex", "the one list of providers"),
    ("rust/template/index.html", "<script src=\"providers/", "the same list for the page, compared by vcx-shell's chrome tests"),
    ("rust/crates/vcx-agents/src/protocol.rs", "codexErrorInfo", "a key of the protocol every adapter translates into, which is Codex's"),
    ("rust/crates/vcx-worker/src/session/view.rs", "\"codexSubagents\"", "a key of the page protocol"),
    ("rust/crates/vcx-shell/src/summary.rs", "\"codexSubagents\"", "a key of the page protocol"),
    ("rust/crates/vcx-worker/src/session.rs", "\"codex_subagents\"", "a key of the states running workers froze"),
    ("rust/crates/vcx-worker/src/session/models.rs", "\"claude-context-windows.json\"", "a file name on his disk"),
    ("rust/crates/vcx-worker/src/capabilities.rs", "providers::claude;", "a Claude command file run by another provider is sent with its own format's prompt"),
    ("rust/crates/vcx-worker/src/capabilities.rs", "claude::files::command_prompt", "that prompt"),
    ("rust/crates/vcx-worker/src/capabilities.rs", "claude::files::inline_prompt", "the same prompt for a provider that cannot read the file"),
    ("rust/crates/vcx-worker/src/instructions.rs", "macro_rules! vcx_basics", "the instructions every agent is given"),
    ("rust/crates/vcx-worker/src/instructions.rs", "macro_rules! vcx_files", "the instructions every agent is given"),
    ("rust/crates/vcx-worker/src/project.rs", ".claude/settings.json", "his ~/.claude folder is the home of the settings and rules every agent shares"),
    ("rust/crates/vcx-worker/src/recall.rs", "claude", "GateGuard and the ERRORS files of that shared folder"),
    ("rust/crates/vcx-shell/src/outbox.rs", ".claude/skills/checker/checker.mjs", "his checker skill, in that shared folder"),
    ("rust/crates/vcx-config/src/history.rs", "\"CLAUDE_PID\"", "set by the session around VCX, which his history import would take for its caller"),
    ("rust/crates/vcx-worker/src/cleanup/sweeps.rs", "KEPT", "Claude Code's folder in /tmp, kept whichever agent the cleaner runs for"),
];

#[test]
fn shared_code_names_no_provider() {
    let names: Vec<String> = Provider::ALL.into_iter().flat_map(|provider| [provider.name().to_lowercase(), provider.label().to_lowercase()]).collect();
    let mut used = [false; ALLOWED.len()];
    let mut found = Vec::new();

    for file in shared_files() {
        let path = file.strip_prefix(ROOT).unwrap().to_string_lossy().into_owned();
        for (number, line) in code(&file).into_iter().filter(|(_, line)| names.iter().any(|name| holds(line, name))) {
            match ALLOWED.iter().position(|(allowed, text, _)| path == *allowed && line.contains(text)) {
                Some(at) => used[at] = true,
                None => found.push(format!("{path}:{number}: {}", line.trim())),
            }
        }
    }

    let stale: Vec<_> = ALLOWED.iter().zip(used).filter(|(_, used)| !used).map(|(allowed, _)| allowed).collect();
    assert!(found.is_empty(), "Move these into the provider's own module, or add them to ALLOWED with the reason:\n{}", found.join("\n"));
    assert!(stale.is_empty(), "ALLOWED excuses lines that are gone: {stale:#?}");
}

/// Every source VCX ships that no provider owns: the crates and the page.
fn shared_files() -> Vec<PathBuf> {
    let root = Path::new(ROOT);
    let mut files = Vec::new();
    for crate_folder in listed(&root.join("rust/crates")) {
        walk(&crate_folder.join("src"), &mut files);
    }
    walk(&root.join("rust/template"), &mut files);
    files.retain(|file| {
        let path = file.to_string_lossy();
        file.extension().is_some_and(|kind| CODE.iter().any(|code| kind == *code)) && !OUTSIDE.iter().any(|folder| path.contains(folder))
    });
    files
}

fn listed(folder: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<PathBuf> = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()).collect();
    entries.sort();
    entries
}

fn walk(folder: &Path, files: &mut Vec<PathBuf>) {
    for path in listed(folder) {
        if path.is_dir() { walk(&path, files) } else { files.push(path) }
    }
}

/// The numbered lines of a file with their comments cut, up to its test module.
fn code(file: &Path) -> Vec<(usize, String)> {
    let Ok(text) = fs::read_to_string(file) else { return Vec::new() };
    let lines: Vec<&str> = text.lines().collect();
    let end = lines.windows(2).position(|pair| pair[0].trim() == "#[cfg(test)]" && pair[1].contains("mod ") && pair[1].trim().ends_with('{')).unwrap_or(lines.len());
    let mut commented = false;
    let mut kept = Vec::new();
    for (index, line) in lines[..end].iter().enumerate() {
        let start = line.trim_start();
        if commented || start.starts_with("/*") || start.starts_with("<!--") {
            commented = !start.contains("*/") && !start.contains("-->");
        } else if !start.starts_with("//") {
            kept.push((index + 1, line.split(" // ").next().unwrap_or_default().to_owned()));
        }
    }
    kept
}

/// Whether a line holds a provider's name as a word or a part of one (`codexURL`, `as_qwen`), never inside another
/// word.
fn holds(line: &str, name: &str) -> bool {
    let lower = line.to_lowercase();
    lower.match_indices(name).any(|(at, _)| {
        let before = line.get(..at).and_then(|text| text.chars().next_back());
        let after = line.get(at + name.len()..).and_then(|text| text.chars().next());
        let starts_word = line.get(at..).is_some_and(|text| text.starts_with(char::is_uppercase)) || !before.is_some_and(char::is_alphabetic);
        starts_word && !after.is_some_and(char::is_lowercase)
    })
}

#[test]
fn a_name_counts_as_a_word_or_a_part_of_one_and_comments_do_not() {
    let lines = ["Provider::Agy", "agyURL", "askCodex", "strategy", "imagyne", "Codexes"];

    let held = lines.map(|line| holds(line, "agy") || holds(line, "codex"));

    assert_eq!(held, [true, true, true, false, false, false]);
}
