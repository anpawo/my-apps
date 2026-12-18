//! The command palette's and the sidebar's lists:
//! skills, commands, hooks, MCP servers and instruction files, and what a typed skill sends to the agent.

use crate::backend::commands::is_app_command;
use crate::providers::claude;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use vcx_config::Provider;

/// A palette entry.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Command {
    pub name: String,
    pub detail: String,
    pub source: String,
    pub insert: String,
    #[serde(rename = "isCurrent")]
    pub is_current: bool,
    /// The values the palette offers after the name, from an `argument-hint` written `[a|b|c]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Capabilities {
    pub hooks: Vec<String>,
    pub skills: Vec<String>,
    pub builtin_commands: Vec<String>,
    pub mcp: Vec<String>,
    pub instructions: Vec<String>,
    pub skill_paths: BTreeMap<String, String>,
    /// His Claude commands the provider has no skill for, sent as a prompt that runs their file.
    pub legacy_command_paths: BTreeMap<String, String>,
    /// His Claude skills and commands for a provider that cannot read files: their text goes inside the message.
    pub inline_skill_paths: BTreeMap<String, String>,
    pub provider_commands: Vec<Command>,
}

/// What a typed skill sends: the text, the skill piece, and the text the chat shows.
#[derive(Debug, PartialEq)]
pub struct Skill {
    pub text: String,
    pub piece: Option<Value>,
    pub shown: String,
}

fn skill_insert(provider: Provider, name: &str) -> String {
    if is_app_command(name) { format!("/{provider}:skill:{name} ") } else { format!("/{name} ") }
}

pub(crate) fn command(name: &str, detail: &str, source: &str, provider: Provider, hint: &str) -> Command {
    Command { name: format!("/{name}"), detail: detail.to_owned(), source: source.to_owned(), insert: skill_insert(provider, name), is_current: false, options: hint_options(hint) }
}

/// `[pr|msg|mail]` offers its words; free text (`<file>`, `[name]`, `[a|b] [path]`) offers none.
fn hint_options(hint: &str) -> Vec<String> {
    let Some(inner) = hint.trim().strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) else { return Vec::new() };
    let options: Vec<String> = inner.split('|').map(|option| option.trim().to_owned()).collect();
    let word = |option: &String| !option.is_empty() && !option.contains(|letter: char| letter.is_whitespace() || "[]<>".contains(letter));
    if options.len() > 1 && options.iter().all(word) { options } else { Vec::new() }
}

/// The `argument-hint` of a skill or command file's frontmatter.
pub(crate) fn file_hint(path: &Path) -> String {
    file_field(path, "argument-hint")
}

/// The value of `key` in a skill or command file's frontmatter.
pub(crate) fn file_field(path: &Path, key: &str) -> String {
    let Ok(text) = std::fs::read_to_string(path) else { return String::new() };
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return String::new();
    }
    let value = lines.take_while(|line| line.trim() != "---").find_map(|line| line.strip_prefix(key)?.strip_prefix(':'));
    value.map(|value| value.trim().trim_matches(['"', '\'']).to_owned()).unwrap_or_default()
}

/// `/claude:skill:sm` and `/codex:sm` name the skill `/sm` names.
fn without_namespace(text: &str) -> String {
    let rest = Provider::ALL.into_iter().filter(|provider| provider.facts().skill_prefix.is_some()).find_map(|provider| text.strip_prefix('/')?.strip_prefix(provider.name())?.strip_prefix(':'));
    rest.map_or_else(|| text.to_owned(), |rest| format!("/{}", rest.strip_prefix("skill:").unwrap_or(rest)))
}

pub(crate) fn unavailable(error: &str) -> Vec<String> {
    vec![format!("Catalog unavailable: {error}")]
}

impl Capabilities {
    /// How a skill is sent: a Codex skill goes as `$name` with its skill piece, a Claude command
    /// Codex lacks as a prompt that runs its file, anything else as `/name`; the chat shows it without its namespace.
    pub fn skill(&self, provider: Provider, source: &str) -> Option<Skill> {
        let (original, argument) = source.split_once(' ').map_or((source, ""), |(original, argument)| (original, argument.trim()));
        if original.starts_with("/vcx:") {
            return None;
        }
        let verb = without_namespace(original);
        let owned = original.strip_prefix('/').is_some_and(|name| is_app_command(name));
        let found = self.provider_commands.iter().find(|command| command.name == verb && (verb != original || !owned))?;
        let name = &found.name[1..];
        let shown = without_namespace(source);
        if let Some(path) = self.inline_skill_paths.get(name) {
            return Some(Skill { text: claude::files::inline_prompt(name, path, argument), piece: None, shown });
        }
        if let Some(path) = self.legacy_command_paths.get(name) {
            let text = claude::files::command_prompt(name, path, argument);
            return Some(Skill { text, piece: None, shown });
        }
        let prefix = provider.facts().skill_prefix.unwrap_or("/");
        let text = if argument.is_empty() { format!("{prefix}{name}") } else { format!("{prefix}{name} {argument}") };
        let piece = self.skill_paths.get(name).map(|path| json!({"type": "skill", "name": name, "path": path}));
        Some(Skill { text, piece, shown })
    }
}

/// Codex keeps a skill prompt as the `$name` it was sent as; the chat shows the `/name` that was typed.
pub fn typed_skill(item: &mut serde_json::Map<String, Value>) {
    let Some(Value::Array(content)) = item.get_mut("content") else { return };
    let Some(name) = content.iter().find(|piece| piece["type"] == "skill").and_then(|piece| piece["name"].as_str()).map(|name| format!("${name}")) else { return };
    let typed = content.iter_mut().filter_map(|piece| piece.get_mut("text")).find(|text| text.as_str().is_some_and(|text| text == name || text.starts_with(&format!("{name} "))));
    if let Some(text) = typed {
        *text = json!(format!("/{}", &text.as_str().unwrap_or_default()[1..]));
    }
}

/// `paths` with his home as `~`.
pub(crate) fn tilde(paths: Vec<PathBuf>, home: &Path) -> Vec<String> {
    paths.iter().map(|path| path.to_string_lossy().replace(&*home.to_string_lossy(), "~")).collect()
}

/// `path` with its `.` and `..` resolved, as `standardizedFileURL` does.
pub(crate) fn normalize(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normal.pop();
            }
            other => normal.push(other),
        }
    }
    normal
}

/// From `/` down to `cwd`.
pub(crate) fn folders(cwd: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = normalize(cwd).ancestors().map(Path::to_path_buf).collect();
    folders.reverse();
    folders
}

/// The project folders instructions and commands are read from: those of `folders` but `/`.
pub(crate) fn project_folders(cwd: &Path) -> Vec<PathBuf> {
    folders(cwd).into_iter().filter(|folder| folder.parent().is_some()).collect()
}

/// Every file under `root` whose name ends in `.md`, sorted, symbolic links to folders not followed.
pub(crate) fn markdown_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                pending.push(path.clone());
            }
            if path.extension().is_some_and(|extension| extension == "md") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

pub(crate) fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("vcx-capabilities-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    pub(crate) fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn codex_skill(name: &str, path: Option<&str>) -> Capabilities {
        let mut capabilities = Capabilities { provider_commands: vec![command(name, "Fixture", "Codex skill", Provider::Codex, "")], ..Capabilities::default() };
        capabilities.skill_paths.extend(path.map(|path| (name.to_owned(), path.to_owned())));
        capabilities
    }

    #[test]
    fn sends_a_codex_skill_as_its_dollar_name_with_the_skill_piece_and_shows_the_slash() {
        let capabilities = codex_skill("sm", Some("/fixture/SKILL.md"));

        let skill = capabilities.skill(Provider::Codex, "/codex:skill:sm be brief").unwrap();

        assert_eq!(skill, Skill { text: "$sm be brief".into(), piece: Some(json!({"type": "skill", "name": "sm", "path": "/fixture/SKILL.md"})), shown: "/sm be brief".into() });
    }

    #[test]
    fn runs_a_claude_command_codex_lacks_from_its_file_with_the_arguments() {
        let mut capabilities = codex_skill("release", None);
        capabilities.legacy_command_paths.insert("release".into(), "/home/.claude/commands/release.md".into());

        let skill = capabilities.skill(Provider::Codex, "/claude:skill:release staging").unwrap();

        assert!(skill.text.starts_with("Run the Claude command /release from /home/.claude/commands/release.md ") && skill.text.ends_with("Arguments: staging"), "{}", skill.text);
        assert_eq!((skill.piece, skill.shown.as_str()), (None, "/release staging"));
    }

    #[test]
    fn leaves_a_bare_vcx_command_to_vcx_unless_a_namespace_names_the_skill() {
        let capabilities = codex_skill("repo", None);

        assert_eq!(capabilities.skill(Provider::Codex, "/repo"), None);
        assert_eq!(capabilities.skill(Provider::Codex, "/codex:repo").map(|skill| skill.text), Some("$repo".into()));
        assert_eq!(capabilities.provider_commands[0].insert, "/codex:skill:repo ");
    }

    #[test]
    fn shows_a_codex_skill_prompt_from_history_as_typed() {
        let mut item = json!({"type": "userMessage", "content": [{"type": "text", "text": "$sm be brief"}, {"type": "skill", "name": "sm", "path": "/p"}]});

        typed_skill(item.as_object_mut().unwrap());

        assert_eq!(item["content"][0]["text"], "/sm be brief");
    }

}
