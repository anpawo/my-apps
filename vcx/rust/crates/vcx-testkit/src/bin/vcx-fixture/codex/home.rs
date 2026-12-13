//! The skills and hooks of the agent's Codex home: `CODEX_HOME`, else `.codex` in the test worker's `VCX_RUNTIME_HOME`,
//! never his own.

use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

fn home() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    set("CODEX_HOME").or_else(|| Some(set("VCX_RUNTIME_HOME")?.join(".codex")))
}

pub fn skills(parameters: &Value) -> Value {
    let mut folders: Vec<PathBuf> = home().and_then(|home| fs::read_dir(home.join("skills")).ok()).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
    folders.sort();
    let skills: Vec<Value> = folders.iter().filter_map(|folder| skill(folder)).collect();
    let folders = parameters["cwds"].as_array().into_iter().flatten();
    json!({"data": folders.map(|cwd| json!({"cwd": cwd, "skills": skills, "errors": []})).collect::<Vec<_>>()})
}

fn skill(folder: &Path) -> Option<Value> {
    let path = folder.join("SKILL.md");
    let text = fs::read_to_string(&path).ok()?;
    let parts: Vec<&str> = text.split("---").collect();
    let header = if parts.len() > 2 { parts[1] } else { "" };
    let field = |name: &str| header.lines().filter_map(|line| line.split_once(':')).find(|(key, _)| *key == name).map(|(_, value)| value.trim().to_owned());
    let name = field("name").unwrap_or_else(|| folder.file_name().unwrap().to_string_lossy().into_owned());
    Some(json!({"name": name, "description": field("description").unwrap_or_default(), "path": path, "enabled": true}))
}

pub fn hooks() -> Value {
    let file: Value = home().and_then(|home| fs::read(home.join("hooks.json")).ok()).map(|bytes| serde_json::from_slice(&bytes).unwrap()).unwrap_or_default();
    let mut hooks = Vec::new();
    for (event, groups) in file["hooks"].as_object().into_iter().flatten() {
        for group in groups.as_array().into_iter().flatten() {
            for hook in group["hooks"].as_array().into_iter().flatten() {
                let mut hook = hook.clone();
                hook["eventName"] = json!(event);
                hook["matcher"] = group["matcher"].clone();
                hooks.push(hook);
            }
        }
    }
    json!({"data": [{"hooks": hooks}]})
}
