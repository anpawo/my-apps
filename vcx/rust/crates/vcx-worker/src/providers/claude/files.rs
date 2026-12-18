//! What his Claude folders hold for every provider VCX maps them to: the
//! instruction files, the commands and the hooks.

use crate::capabilities::{markdown_files, normalize, project_folders, read_json};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use vcx_agents::capabilities::hook_summary;

/// How deep `@` imports are followed from an instruction file, as Claude Code does.
const IMPORT_DEPTH: usize = 5;
const INSTRUCTIONS: [&str; 3] = ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"];

/// The prompt that runs a command's file for a provider with no skill of its name.
pub(crate) fn command_prompt(name: &str, path: &str, argument: &str) -> String {
    format!("Run the Claude command /{name} from {path} using the available tools. Read the complete command file first. Substitute $ARGUMENTS with the following arguments, and $1, $2, etc. with their positional values. Preserve the command's restrictions and use normal approval checks for shell commands. If an instruction cannot be enforced, stop and explain it.\nArguments: {argument}")
}

/// The prompt that carries a skill or command file's text for a provider that cannot read it nor run tools.
pub(crate) fn inline_prompt(name: &str, path: &str, argument: &str) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    format!("Apply the skill /{name} below to this conversation. You cannot run commands or read files: do what the conversation already lets you do, and say in one line which of its steps need tools you lack.\nArguments: {argument}\n\n{}", without_frontmatter(&text))
}

fn without_frontmatter(text: &str) -> &str {
    text.strip_prefix("---\n").and_then(|rest| rest.split_once("\n---\n")).map_or(text, |(_, body)| body).trim()
}

/// Each `skills/<name>/SKILL.md` of his Claude folder and of the project folders, a project's over his own.
pub(crate) fn skills(claude: &Path, cwd: &Path) -> BTreeMap<String, String> {
    let roots = std::iter::once(claude.join("skills")).chain(project_folders(cwd).into_iter().map(|folder| folder.join(".claude/skills")));
    let mut skills = BTreeMap::new();
    for entry in roots.flat_map(|root| std::fs::read_dir(root).into_iter().flatten().flatten()) {
        let file = entry.path().join("SKILL.md");
        if let (Ok(name), true) = (entry.file_name().into_string(), file.is_file()) {
            skills.insert(name, file.to_string_lossy().into_owned());
        }
    }
    skills
}

/// `ClaudeCompatibility.commands`: `name` or `group:name` for each command file, a project's over his own.
pub(crate) fn commands(claude: &Path, cwd: &Path) -> BTreeMap<String, String> {
    let roots = std::iter::once(claude.join("commands")).chain(project_folders(cwd).into_iter().map(|folder| folder.join(".claude/commands")));
    let mut commands = BTreeMap::new();
    for root in roots {
        for file in markdown_files(&root).into_iter().filter(|file| file.symlink_metadata().is_ok_and(|meta| meta.is_file())) {
            let Some(relative) = file.strip_prefix(&root).ok().and_then(Path::to_str).and_then(|relative| relative.strip_suffix(".md")) else { continue };
            commands.insert(relative.replace('/', ":"), file.to_string_lossy().into_owned());
        }
    }
    commands
}

/// The `@path` imports of an instruction file, outside code fences and inline code.
fn imports(text: &str) -> Vec<String> {
    let mut fenced = false;
    let mut found = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let mut prose = String::new();
        let mut rest = line;
        while let Some((before, after)) = rest.split_once('`').and_then(|(before, after)| after.split_once('`').map(|(_, after)| (before, after))) {
            prose.push_str(before);
            rest = after;
        }
        prose.push_str(rest);
        let names = prose.split_whitespace().filter_map(|word| word.strip_prefix('@')).filter_map(|word| word.split(['`', '<', '>']).next()).filter(|name| !name.is_empty());
        found.extend(names.map(str::to_owned));
    }
    found
}

/// `ClaudeCompatibility.instructions().paths`: his and each project's CLAUDE files, their rules and what they import.
pub(crate) fn instructions(claude: &Path, cwd: &Path, home: &Path) -> Vec<PathBuf> {
    let folders = project_folders(cwd);
    let mut loader = Loader { home, seen: HashSet::new(), paths: Vec::new() };
    loader.load(&claude.join("CLAUDE.md"), 0);
    for file in folders.iter().flat_map(|folder| INSTRUCTIONS.map(|name| folder.join(name))) {
        loader.load(&file, 0);
    }
    for root in std::iter::once(claude.join("rules")).chain(folders.iter().map(|folder| folder.join(".claude/rules"))) {
        for file in markdown_files(&root) {
            loader.load(&file, 0);
        }
    }
    loader.paths
}

struct Loader<'a> {
    home: &'a Path,
    seen: HashSet<PathBuf>,
    paths: Vec<PathBuf>,
}

impl Loader<'_> {
    fn load(&mut self, file: &Path, depth: usize) {
        let resolved = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
        if depth > IMPORT_DEPTH || self.seen.contains(&resolved) {
            return;
        }
        let Ok(text) = std::fs::read_to_string(file) else { return };
        self.seen.insert(resolved);
        self.paths.push(file.to_path_buf());
        let folder = file.parent().unwrap_or(Path::new("/")).to_path_buf();
        for name in imports(&text) {
            let expanded = match name.strip_prefix('~') {
                Some(rest) if rest.is_empty() || rest.starts_with('/') => self.home.join(rest.trim_start_matches('/')),
                _ => PathBuf::from(&name),
            };
            self.load(&normalize(&folder.join(expanded)), depth + 1);
        }
    }
}

fn hook_summaries(config: &Value, plugin: Option<&str>) -> Vec<String> {
    let Some(events) = config["hooks"].as_object() else { return Vec::new() };
    let mut names: Vec<&String> = events.keys().collect();
    names.sort();
    names.into_iter().flat_map(|event| {
        events[event].as_array().into_iter().flatten().flat_map(move |group| {
            group["hooks"].as_array().into_iter().flatten().map(move |hook| hook_summary(hook, event, group["matcher"].as_str(), plugin))
        })
    }).collect()
}

/// His settings, each project folder's, vcx's own layered over them, then enabled plugins'.
pub(crate) fn hooks(claude: &Path, folders: &[PathBuf], flags: &[PathBuf]) -> Vec<String> {
    let mut paths: Vec<PathBuf> = Vec::new();
    let candidates = std::iter::once(claude.join("settings.json")).chain(folders.iter().flat_map(|folder| [".claude/settings.json", ".claude/settings.local.json"].map(|name| folder.join(name)))).chain(flags.iter().cloned());
    for path in candidates.map(|path| normalize(&path)) {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let settings: Vec<Value> = paths.iter().filter_map(|path| read_json(path)).collect();
    let mut enabled = BTreeMap::new();
    for value in &settings {
        enabled.extend(value["enabledPlugins"].as_object().into_iter().flatten().map(|(id, on)| (id.clone(), on.as_bool() == Some(true))));
    }
    let installed = read_json(&claude.join("plugins/installed_plugins.json")).unwrap_or_default();
    let projects: HashSet<PathBuf> = folders.iter().map(|folder| normalize(folder)).collect();
    let plugins = enabled.into_iter().filter(|(_, on)| *on).flat_map(|(id, _)| {
        let entries = installed["plugins"][&id].as_array().cloned().unwrap_or_default();
        let root = entries.iter().find(|entry| entry["projectPath"].as_str().is_none_or(|project| projects.contains(&normalize(Path::new(project)))))
            .and_then(|entry| entry["installPath"].as_str().map(PathBuf::from));
        root.map(|root| plugin_hooks(&root, id.split('@').next().unwrap_or(&id))).unwrap_or_default()
    });
    let mut hooks: Vec<String> = settings.iter().flat_map(|value| hook_summaries(value, None)).collect();
    hooks.extend(plugins);
    hooks
}

fn plugin_hooks(root: &Path, name: &str) -> Vec<String> {
    let declared = read_json(&root.join(".claude-plugin/plugin.json")).map(|manifest| manifest["hooks"].clone()).unwrap_or_default();
    let named: Vec<String> = match &declared {
        Value::String(file) => vec![file.clone()],
        Value::Array(files) => files.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        _ => Vec::new(),
    };
    let mut files: Vec<PathBuf> = Vec::new();
    for file in std::iter::once("hooks/hooks.json".to_owned()).chain(named).map(|file| normalize(&root.join(file))) {
        if !files.contains(&file) {
            files.push(file);
        }
    }
    let configs = files.iter().filter_map(|file| read_json(file)).chain(declared.is_object().then_some(declared.clone()));
    configs.flat_map(|config| hook_summaries(&config, Some(name))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capabilities::folders;
    use crate::capabilities::tests::{folder, write};
    use serde_json::json;

    #[test]
    fn follows_instruction_imports_and_rules_once_each_but_not_inside_code() {
        let root = folder("instructions");
        let (claude, project) = (root.join(".claude"), root.join("work/app"));
        write(&claude.join("CLAUDE.md"), "Rules @~/.claude/RULES.md and `@ignored.md`\n```\n@fenced.md\n```\n");
        write(&claude.join("RULES.md"), "@CLAUDE.md");
        write(&claude.join("ignored.md"), "");
        write(&claude.join("rules/style.md"), "");
        write(&project.join("CLAUDE.md"), "");

        let paths = instructions(&claude, &project, &root);

        assert_eq!(paths, [claude.join("CLAUDE.md"), claude.join("RULES.md"), project.join("CLAUDE.md"), claude.join("rules/style.md")]);
    }

    #[test]
    fn reads_hooks_from_settings_and_enabled_plugins_and_commands_by_their_folder() {
        let root = folder("hooks");
        let (claude, plugin) = (root.join(".claude"), root.join("plugin"));
        let hook = |command: &str| json!({"hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": command}]}]}});
        let mut settings = hook("python3 /hooks/gateguard.py");
        settings["enabledPlugins"] = json!({"tool@market": true, "off@market": false});
        write(&claude.join("settings.json"), &settings.to_string());
        write(&claude.join("plugins/installed_plugins.json"), &json!({"plugins": {"tool@market": [{"installPath": plugin}]}}).to_string());
        write(&plugin.join("hooks/hooks.json"), &hook("bash /p/check.sh").to_string());
        write(&claude.join("commands/frontend/review.md"), "");

        let hooks = super::hooks(&claude, &folders(&root), &[]);
        let commands = super::commands(&claude, &root);

        assert_eq!(hooks.len(), 2, "{hooks:?}");
        assert!(hooks[0].starts_with("gateguard.py · PreToolUse") && hooks[1].ends_with("Plugin: tool"), "{hooks:?}");
        assert_eq!(commands.keys().collect::<Vec<_>>(), ["frontend:review"]);
    }
}
