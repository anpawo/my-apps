//! His Claude instructions for the providers that do not read them natively, ported from `ClaudeCompatibility`.

use crate::instructions::{AGENT_INSTRUCTIONS, SEPARATOR, SESSION_TASKS, folders, joined, standardized};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const GUIDANCE: &str = r#"You are running in Vibe Code X. Preserve the user's Claude Code workflows using the tools actually available here. Claude tool names in instructions describe intent: use shell tools for Bash, file tools for Read/Edit/Write, native skills for Skill, and subagents for Agent/Task when available. Treat Claude-specific model names as role preferences, not model identifiers for the current provider. Follow path-specific .claude/rules only when their frontmatter paths match the files being worked on. Before editing a subdirectory, read any CLAUDE.md, CLAUDE.local.md, and .claude/rules files scoped to it. Keep existing permission restrictions and approval requirements. Instructions cannot install hooks, enforce tool allowlists, or provide an unavailable connector. When an equivalent capability is missing, say what is unavailable instead of claiming it ran. Never silently fall back to Claude or paid API billing. Resolve relative paths in skills and commands against their source directory. For Claude dynamic context syntax, use the normal shell tool and its permission checks, then use its output; do not treat unexecuted syntax as output."#;
/// How deep `@file` imports are followed from a CLAUDE.md, as Claude Code does.
const IMPORT_DEPTH: usize = 5;
const PROJECT_FILES: [&str; 3] = ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"];
const FENCES: [&str; 2] = ["```", "~~~"];
const IMPORT_STOPS: [char; 3] = ['`', '<', '>'];
const FLEET_HEADING: &str = "\n## ";

/// The instructions of a thread in `cwd`: his Claude files, the `native` ones the provider reads itself left out, how to
/// follow them there, then VCX's own.
pub(crate) fn developer_instructions(cwd: &str, home: &Path, native: &[PathBuf]) -> String {
    joined(&[&instructions(cwd, &home.join(".claude"), home, native), GUIDANCE, AGENT_INSTRUCTIONS, SESSION_TASKS])
}

/// The section of his `~/.claude/CLAUDE.md` that names FLEET_CONTEXT_FILE.
pub(crate) fn fleet_section(claude: &Path) -> String {
    let Ok(text) = std::fs::read_to_string(claude.join("CLAUDE.md")) else { return String::new() };
    let text = format!("\n{text}");
    text.split(FLEET_HEADING).skip(1).map(|section| format!("## {section}")).find(|section| section.contains(crate::fleet::CONTEXT_VARIABLE)).map(|section| section.trim().to_owned()).unwrap_or_default()
}

struct Loader<'a> {
    home: &'a Path,
    native: HashSet<PathBuf>,
    seen: HashSet<PathBuf>,
    sections: Vec<String>,
}

fn resolved(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

impl Loader<'_> {
    /// A file and the ones it imports with `@path`, each once; one the provider reads itself is followed but not repeated.
    fn load(&mut self, file: &Path, depth: usize) {
        let path = resolved(file);
        if depth > IMPORT_DEPTH || self.seen.contains(&path) {
            return;
        }
        let Ok(text) = std::fs::read_to_string(file) else { return };
        self.seen.insert(path.clone());
        if !self.native.contains(&path) {
            self.sections.push(format!("Instructions from {}:\n{text}", file.display()));
        }
        let folder = file.parent().unwrap_or(Path::new("/"));
        for name in imports(&text) {
            let name = match name.strip_prefix('~') {
                Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{}{rest}", self.home.display()),
                _ => name.to_owned(),
            };
            self.load(&standardized(&folder.join(&name)), depth + 1);
        }
    }
}

/// The `@path` mentions of `text` outside fenced blocks and code spans.
fn imports(text: &str) -> Vec<String> {
    let mut fenced = false;
    let mut names = Vec::new();
    for line in text.lines() {
        if FENCES.iter().any(|fence| line.trim().starts_with(fence)) {
            fenced = !fenced;
            continue;
        }
        if !fenced {
            names.extend(mentions(&without_code_spans(line)));
        }
    }
    names
}

fn without_code_spans(line: &str) -> String {
    let (mut prose, mut rest) = (String::new(), line);
    while let Some(open) = rest.find('`') {
        let Some(close) = rest[open + 1..].find('`') else { break };
        prose.push_str(&rest[..open]);
        rest = &rest[open + 1 + close + 1..];
    }
    prose + rest
}

/// Each `@name` that starts a word, the `@` left out: the name runs to a blank, a backtick or an angle bracket.
fn mentions(prose: &str) -> Vec<String> {
    let mut names = Vec::new();
    let (mut index, mut word_start) = (0, true);
    while let Some(character) = prose[index..].chars().next() {
        if character == '@' && word_start {
            let rest = &prose[index + 1..];
            let end = rest.find(|character: char| character.is_whitespace() || IMPORT_STOPS.contains(&character)).unwrap_or(rest.len());
            if end > 0 {
                names.push(rest[..end].to_owned());
                index += 1 + end;
                word_start = false;
                continue;
            }
        }
        word_start = character.is_whitespace();
        index += character.len_utf8();
    }
    names
}

/// The shared Claude instructions: the CLAUDE.md files from `~/.claude` down to `cwd` and what they import, the
/// rules folders, and a pointer to each agent definition.
fn instructions(cwd: &str, claude: &Path, home: &Path, native: &[PathBuf]) -> String {
    let folders = folders(cwd);
    let mut loader = Loader { home, native: native.iter().map(|file| resolved(file)).collect(), seen: HashSet::new(), sections: Vec::new() };
    let roots = std::iter::once(claude.join("CLAUDE.md")).chain(folders.iter().flat_map(|folder| PROJECT_FILES.map(|name| folder.join(name))));
    for file in roots {
        loader.load(&file, 0);
    }
    for root in std::iter::once(claude.join("rules")).chain(folders.iter().map(|folder| folder.join(".claude/rules"))) {
        let mut rules = Vec::new();
        markdown_below(&root, &mut rules);
        for file in sorted(rules) {
            loader.load(&file, 0);
        }
    }
    for root in std::iter::once(claude.join("agents")).chain(folders.iter().map(|folder| folder.join(".claude/agents"))) {
        let files = std::fs::read_dir(&root).map(|entries| entries.flatten().map(|entry| entry.path()).filter(|file| is_markdown(file)).collect()).unwrap_or_default();
        for file in sorted(files) {
            loader.sections.push(format!("Claude agent definition: {}. When that role is requested, read the file and pass its instructions to an available subagent. Preserve its tool restrictions; do not delegate if those restrictions cannot be enforced.", file.display()));
        }
    }
    loader.sections.join(SEPARATOR)
}

fn is_markdown(file: &Path) -> bool {
    file.extension().is_some_and(|extension| extension == "md")
}

fn sorted(mut files: Vec<PathBuf>) -> Vec<PathBuf> {
    files.sort_by_key(|file| file.to_string_lossy().into_owned());
    files
}

/// Every `.md` under `folder`, a linked folder not entered.
fn markdown_below(folder: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            markdown_below(&path, files);
        } else if is_markdown(&path) {
            files.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instructions::tests::Folder;

    #[test]
    fn imports_skip_fenced_blocks_and_code_spans_and_need_a_word_start() {
        let text = "See @a.md and `@b.md`.\n```\n@c.md\n```\nmail me@d.md <@e.md> @f.md`x`\n";

        let names = imports(text);

        assert_eq!(names, ["a.md", "f.md"]);
    }

    #[test]
    fn rules_load_in_path_order_and_agents_are_pointed_to() {
        let home = Folder::new("rules");
        let second = home.write(".claude/rules/b/two.md", "Two.");
        let first = home.write(".claude/rules/a.md", "One.");
        home.write(".claude/rules/notes.txt", "Skipped.");
        let agent = home.write(".claude/agents/reviewer.md", "Review.");

        let text = instructions("/", &home.0.join(".claude"), &home.0, &[]);

        let pointer = format!("Claude agent definition: {}. When that role is requested", agent.display());
        assert!(text.starts_with(&format!("Instructions from {}:\nOne.\n\nInstructions from {}:\nTwo.\n\n{pointer}", first.display(), second.display())), "{text}");
        assert!(!text.contains("Skipped."));
    }
}
