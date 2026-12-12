//! The ERRORS rules a prompt recalls for an agent that runs no hooks: GateGuard (`claude-hooks gateguard`) picks them by
//! the `when: prompt` triggers Marius wrote. It hands them to the other agents itself, so VCX adds nothing there.

use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
pub use vcx_agents::notes::MARKER;

const GATEGUARD: &str = ".local/bin/claude-hooks";
/// It answers in about 10 ms; a prompt never waits longer than this for its rules.
const GATEGUARD_TIMEOUT: Duration = Duration::from_secs(2);
const FILE_NAMES: [&str; 2] = ["ERRORS.md", "ERRORS.tools.md"];
const RULE_PREFIX: &str = "- ";
const HEADING_PREFIX: &str = "## ";

/// What GateGuard hands over for `prompt`, each section once per `session`; empty when nothing matches or it cannot run.
pub async fn recall(prompt: &str, session: &str, cwd: &Path, home: &Path) -> String {
    let event = json!({"hook_event_name": "UserPromptSubmit", "session_id": session, "cwd": cwd, "prompt": prompt}).to_string();
    let handed = tokio::time::timeout(GATEGUARD_TIMEOUT, gateguard(&home.join(GATEGUARD), &event)).await;
    handed.ok().flatten().unwrap_or_default().trim().to_owned()
}

async fn gateguard(program: &Path, event: &str) -> Option<String> {
    let mut child = tokio::process::Command::new(program)
        .arg("gateguard")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let mut input = child.stdin.take()?;
    input.write_all(event.as_bytes()).await.ok()?;
    drop(input);
    let output = child.wait_with_output().await.ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The heading a rule's line sits under says what it is for ("Shell and quoting").
pub fn section(rule: &str, cwd: &Path, home: &Path) -> Option<String> {
    let wanted = format!("{RULE_PREFIX}{rule}");
    for path in files(cwd, home) {
        let text = read(&path);
        let mut heading = "";
        for line in text.split('\n') {
            if let Some(name) = line.strip_prefix(HEADING_PREFIX) {
                heading = name;
            } else if line == wanted {
                return (!heading.is_empty()).then(|| heading.to_owned());
            }
        }
    }
    None
}

pub fn note(handed: &str) -> String {
    format!("{MARKER} past mistakes from Marius's ERRORS files that may apply to it.\n{handed}")
}

/// The Next block on screen when he sent his message, which a bare "yes" answers.
pub fn next_note(next: &str) -> String {
    let next = next.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{MARKER} this answers the Next shown: \"{next}\"")
}

/// Goes after his words, as every note: what reads a prompt stops at the first marker.
pub fn project_note(project: &str) -> String {
    format!("{MARKER} This chat's project folder is {project}: cd there before working on it.")
}

pub fn lines(text: &str) -> Vec<String> {
    let Some(at) = text.find(MARKER) else { return Vec::new() };
    text[at + MARKER.len()..].split('\n').filter_map(|line| line.strip_prefix(RULE_PREFIX)).map(str::to_owned).collect()
}

/// The global files, then each folder's from `cwd` up to `home`, home itself left out.
fn files(cwd: &Path, home: &Path) -> Vec<PathBuf> {
    let claude = home.join(".claude");
    let mut found: Vec<PathBuf> = FILE_NAMES.iter().map(|name| claude.join(name)).collect();
    let home = resolved(home);
    let mut directory = Some(resolved(cwd));
    while let Some(folder) = directory.take().filter(|folder| folder.starts_with(&home) && *folder != home) {
        found.extend(FILE_NAMES.iter().map(|name| folder.join(name)));
        directory = folder.parent().map(Path::to_path_buf);
    }
    found
}

fn resolved(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const COMMIT_RULE: &str = "01/11: Read back each commit before the push.";
    const LAUNCH_RULE: &str = "03/11: Launch agents are loaded within 30 s.";

    struct Home(PathBuf);

    impl Home {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("vcx-worker-recall-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            Home(root)
        }

        fn write(&self, relative: &str, text: &str) -> PathBuf {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }

        fn folder(&self, relative: &str) -> PathBuf {
            let path = self.0.join(relative);
            fs::create_dir_all(&path).unwrap();
            path
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn with_rules(name: &str) -> Home {
        let home = Home::new(name);
        home.write(".claude/ERRORS.md", "## Habits\n- 05/10: Water the green plants every single morning before work.\n");
        home.write(".claude/ERRORS.tools.md", &format!("## Git\n- {COMMIT_RULE}\n- 02/11: A screenshot waits for the window to load.\n"));
        home.write("self/app/ERRORS.md", &format!("## Launchd\n- {LAUNCH_RULE}\n"));
        home
    }

    #[test]
    fn names_the_section_of_a_rule_from_the_home_file() {
        let home = with_rules("home-section");
        let cwd = home.folder("self/app");

        let named = section(COMMIT_RULE, &cwd, &home.0);

        assert_eq!(named.as_deref(), Some("Git"));
    }

    #[test]
    fn names_the_section_of_a_rule_from_a_project_file_up_the_cwd_chain() {
        let home = with_rules("project-section");
        let cwd = home.folder("self/app/src/deep");

        let named = section(LAUNCH_RULE, &cwd, &home.0);

        assert_eq!(named.as_deref(), Some("Launchd"));
    }

    #[test]
    fn names_no_section_for_a_rule_under_no_heading() {
        let home = Home::new("no-heading");
        home.write(".claude/ERRORS.md", "# Errors\n- 24/11: A rule before any heading.\n## Later\n- 25/11: Another.\n");
        let cwd = home.folder("self");

        let named = section("24/11: A rule before any heading.", &cwd, &home.0);

        assert_eq!(named, None);
    }

    #[test]
    fn reads_back_the_lines_of_its_note() {
        let recalled = vec![COMMIT_RULE.to_owned(), "02/11: Wait for the window.".to_owned()];
        let handed = format!("Section \"Git\":\n- {}\n\nSection \"Windows\":\n- {}", recalled[0], recalled[1]);

        let text = format!("Fix it\n{}", note(&handed));

        assert_eq!(lines(&text), recalled);
    }
}
