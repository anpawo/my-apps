//! What a run tells Qwen before its first answer: his instructions and skills, which its server does not read by
//! itself, the conversation so far and the task.

use crate::Object;
use crate::background::{Failure, Run, content_text, folders, read_text, resolved, text};
use crate::providers::qwen::message;
use std::path::{Path, PathBuf};
use vcx_config::Json;
use vcx_config::homes::home_directory;

const SYSTEM: &str = "You are Qwen in Vibe Code X. Complete the user request accurately. Check project instructions before changing files.";
const INSTRUCTIONS: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];
const SKILLS: [&str; 2] = [".agents/skills", ".claude/skills"];

pub(super) fn messages(run: &Run, content: &[Json]) -> Result<Vec<Object>, Failure> {
    let mut system = run.task.system();
    if system.is_empty() {
        system = SYSTEM.to_owned();
    }
    if run.task.tools.is_none() {
        system.push_str(&instructions(&run.task.cwd)?);
    }
    let mut messages = vec![message("system", &system)];
    if !run.earlier.is_empty() {
        messages.push(message("user", &format!("Previous conversation:\n{}", run.earlier)));
    }
    let mut asked = message("user", &content_text(content));
    let images: Vec<&str> = content.iter().filter(|piece| text(piece, "type") == Some("image")).filter_map(|piece| text(piece.get("source")?, "data")).collect();
    if !images.is_empty() {
        asked.insert("images".into(), images.into());
    }
    messages.push(asked);
    Ok(messages)
}

fn once(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut kept: Vec<PathBuf> = Vec::new();
    for path in paths {
        if !kept.contains(&path) {
            kept.push(path);
        }
    }
    kept
}

/// The project's instruction files and the skills' descriptions.
fn instructions(cwd: &str) -> Result<String, Failure> {
    let home = home_directory();
    let above = folders(cwd).into_iter().rev().flat_map(|folder| INSTRUCTIONS.map(|name| folder.join(name)));
    let mut told = String::new();
    for path in once(std::iter::once(home.join(".claude/CLAUDE.md")).chain(above)).iter().filter(|path| path.is_file()) {
        told.push_str(&format!("\n\nInstructions from {}:\n{}", path.display(), read_text(path)?));
    }
    let roots = [home.as_path(), Path::new(cwd)].into_iter().flat_map(|folder| SKILLS.map(|skills| folder.join(skills)));
    for path in once(roots.flat_map(|root| skills(&root))) {
        if let Some(description) = front_matter(&read_text(&path)?) {
            told.push_str(&format!("\n\nAvailable skill: {}\n{description}", path.display()));
        }
    }
    Ok(told + "\nRead the matching SKILL.md with run_command before performing a task that needs a listed skill.")
}

fn skills(root: &Path) -> Vec<PathBuf> {
    let folders = std::fs::read_dir(root).into_iter().flatten().flatten();
    folders.map(|folder| folder.path().join("SKILL.md")).filter(|skill| skill.exists()).map(|skill| resolved(&skill)).collect()
}

/// What stands between the two `---` lines a skill starts with.
fn front_matter(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("---")?;
    let blank = &rest[..rest.len() - rest.trim_start().len()];
    blank.rmatch_indices('\n').find_map(|(at, _)| {
        let body = &rest[at + 1..];
        Some(&body[..body.find("\n---")?])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_skills_description_between_its_two_lines() {
        let texts = ["---\nname: a\nb: c\n---\nbody\n---", "--- \n\n name: a\n---", "---\n\n---\n", "name: a", "---\nname: a"];

        let read = texts.map(front_matter);

        assert_eq!(read, [Some("name: a\nb: c"), Some(" name: a"), Some(""), None, None]);
    }
}
