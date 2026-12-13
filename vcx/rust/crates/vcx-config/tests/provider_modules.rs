//! What belongs to one provider stays in its modules: the shared Rust, page and Python name none, and the Python lists
//! hold the providers `Provider::ALL` holds, as the Rust layers' do by construction.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use vcx_config::Provider;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../");
/// Each provider's own modules, and the crates that only run tests.
const OUTSIDE: [&str; 5] = ["/src/providers/", "/vcx-config/src/provider/", "/template/providers/", "/vcx-testkit/", "/vcx-conformance/"];
/// The Python folders that hold one module per provider.
const PYTHON_LAYERS: [&str; 2] = ["headless", "histories"];
const CODE: [&str; 6] = ["rs", "js", "css", "html", "py", "sh"];

/// Lines of shared code that may name a provider: the file, the text that excuses the line, and why it stays. An empty
/// text excuses the whole file.
const ALLOWED: [(&str, &str, &str); 24] = [
    ("rust/crates/vcx-config/src/provider.rs", "=> codex", "the one list of providers"),
    ("headless/__init__.py", "codex, qwen", "the same list for background runs, compared below"),
    ("histories/__init__.py", "codex, qwen", "the same list for the archive, compared below"),
    ("rust/template/index.html", "<script src=\"providers/", "the same list for the page, compared by vcx-shell's chrome tests"),
    ("rust/crates/vcx-agents/src/protocol.rs", "Codex ", "the protocol every adapter translates into is Codex's; these are its own error lines"),
    ("rust/crates/vcx-agents/src/protocol.rs", "codexErrorInfo", "a key of that protocol"),
    ("rust/crates/vcx-worker/src/session.rs", "\"codexSubagents\"", "a key of the page protocol"),
    ("rust/crates/vcx-shell/src/summary.rs", "\"codexSubagents\"", "a key of the page protocol"),
    ("rust/crates/vcx-worker/src/session.rs", "\"codex_subagents\"", "a key of the states running workers froze"),
    ("rust/crates/vcx-worker/src/session.rs", "\"claude-context-windows.json\"", "a file name on his disk"),
    ("rust/crates/vcx-worker/src/capabilities.rs", "providers::claude;", "a Claude command file run by another provider is sent with its own format's prompt"),
    ("rust/crates/vcx-worker/src/capabilities.rs", "claude::files::command_prompt", "that prompt"),
    ("rust/crates/vcx-worker/src/instructions.rs", "macro_rules! vcx_basics", "the instructions every agent is given"),
    ("rust/crates/vcx-worker/src/instructions.rs", "macro_rules! vcx_files", "the instructions every agent is given"),
    ("rust/crates/vcx-worker/src/project.rs", ".claude/settings.json", "his ~/.claude folder is the home of the settings and rules every agent shares"),
    ("rust/crates/vcx-worker/src/recall.rs", "claude", "GateGuard and the ERRORS files of that shared folder"),
    ("rust/crates/vcx-shell/src/outbox.rs", ".claude/skills/checker/checker.mjs", "his checker skill, in that shared folder"),
    ("rust/crates/vcx-cli/src/parse.rs", "--qwen-check", "a retired flag of the Swift app, refused by name"),
    ("rust/crates/vcx-cli/src/parse.rs", "--agy-check", "a retired flag of the Swift app, refused by name"),
    ("conversation_archive.py", "'CLAUDE_PID'", "set by the session around VCX, which his history import would take for its caller"),
    ("cleanup.py", "claude", "Claude Code's folder in /tmp, kept whichever agent the cleaner runs for"),
    ("install-native.py", "", "the launcher of the Swift app, not of this one"),
    ("rpc.py", "", "the old terminal interface is a client of Codex alone"),
    ("terminal.py", "", "the old terminal interface is a client of Codex alone"),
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

#[test]
fn background_runs_and_the_archive_hold_every_provider_as_its_facts_tell_it() {
    let headless = python("from headless import PROVIDERS\nprint(*(f'{p.name} {p.label} {p.ensure_flag}' for p in PROVIDERS), sep='\\n')");
    let histories = python("from histories import HISTORIES\nprint(*(h.name for h in HISTORIES), sep='\\n')");

    let runs = Provider::ALL.into_iter().filter(|provider| provider.facts().headless);
    let facts: Vec<String> = runs.map(|provider| format!("{} {} {}", provider.name(), provider.label(), provider.facts().ensure_flag.unwrap_or("None"))).collect();
    assert_eq!(headless, facts);
    assert_eq!(histories, Provider::ALL.map(|provider| provider.name().to_owned()));
}

#[test]
fn every_provider_has_its_module_in_each_python_layer() {
    let missing: Vec<String> = PYTHON_LAYERS.into_iter().flat_map(|layer| Provider::ALL.map(|provider| format!("{layer}/{provider}.py"))).filter(|path| !Path::new(ROOT).join(path).is_file()).collect();

    assert!(missing.is_empty(), "{missing:?}");
}

fn python(program: &str) -> Vec<String> {
    let program = format!("import sys\nsys.dont_write_bytecode = True\nsys.path.insert(0, {ROOT:?})\n{program}");
    let output = Command::new("/usr/bin/python3").args(["-I", "-c", &program]).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap().lines().map(str::to_owned).collect()
}

/// Every source VCX ships that no provider owns: the crates, the page, and the scripts at the root.
fn shared_files() -> Vec<PathBuf> {
    let root = Path::new(ROOT);
    let mut files = listed(root);
    files.retain(|file| file.is_file());
    for crate_folder in listed(&root.join("rust/crates")) {
        walk(&crate_folder.join("src"), &mut files);
    }
    walk(&root.join("rust/template"), &mut files);
    for layer in PYTHON_LAYERS {
        files.extend(listed(&root.join(layer)).into_iter().filter(|file| !owned(file)));
    }
    files.retain(|file| {
        let path = file.to_string_lossy();
        file.extension().is_some_and(|kind| CODE.iter().any(|code| kind == *code)) && !OUTSIDE.iter().any(|folder| path.contains(folder))
    });
    files
}

/// Whether a Python layer's file is one provider's: named after it, or after it and a part (`qwen_server.py`).
fn owned(file: &Path) -> bool {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    Provider::ALL.into_iter().any(|provider| stem.split('_').next() == Some(provider.name()))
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
    let hashes = file.extension().is_some_and(|kind| kind == "py" || kind == "sh");
    let (mark, opens, closes) = if hashes { ("#", "\"\"\"", "\"\"\"") } else { ("//", "/*", "*/") };
    let lines: Vec<&str> = text.lines().collect();
    let end = lines.windows(2).position(|pair| pair[0].trim() == "#[cfg(test)]" && pair[1].contains("mod ") && pair[1].trim().ends_with('{')).unwrap_or(lines.len());
    let (mut commented, mut quoted) = (false, false);
    let mut kept = Vec::new();
    for (index, line) in lines[..end].iter().enumerate() {
        let start = line.trim_start();
        // A Python text kept in a value: its closing quotes open no comment.
        let inside = quoted;
        if hashes && !commented && (quoted || !start.starts_with(opens)) && line.matches(opens).count() % 2 == 1 {
            quoted = !quoted;
        }
        if inside {
            kept.push((index + 1, (*line).to_owned()));
        } else if commented || start.starts_with(opens) || start.starts_with("<!--") {
            let rest = if commented { start } else { start.strip_prefix(opens).unwrap_or(start) };
            commented = !rest.contains(closes) && !rest.contains("-->");
        } else if !start.starts_with(mark) {
            kept.push((index + 1, line.split(&format!(" {mark} ")).next().unwrap_or_default().to_owned()));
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
