//! The models Claude's catalog lists, and the one a new session runs on.

use crate::Object;
use serde_json::{Value, json};
use std::path::PathBuf;

/// The `model` of the first settings file that names one, in Claude's own order: the `--settings` file, then the profile's.
pub(super) fn configured_model(files: &[PathBuf]) -> Option<String> {
    files.iter().find_map(|file| serde_json::from_slice::<Value>(&std::fs::read(file).ok()?).ok()?.get("model")?.as_str().map(str::to_owned))
}

/// What a session without `--model` runs: the configured model, since the catalog's "default" is the account's and
/// ignores the settings (it read Opus 5.5 while every session started on Fable).
pub(super) fn start_model(models: &[Value], configured: Option<&str>) -> Option<String> {
    let named = |name: &str| models.iter().find(|model| model["value"] == name || model["resolvedModel"] == name);
    configured.and_then(named).or_else(|| named("default")).and_then(|model| model["resolvedModel"].as_str()).map(str::to_owned)
}

/// Claude's catalog models in the shape of Codex's `model/list`, with the efforts each one takes.
pub(super) fn model_list(catalog: &Object) -> Vec<Value> {
    catalog.get("models").and_then(Value::as_array).into_iter().flatten().filter_map(|model| {
        let id = model["value"].as_str()?;
        let mut entry = json!({"id": id, "model": id, "displayName": model["displayName"].as_str().unwrap_or(id)});
        if model["supportsEffort"] == true {
            let efforts: Vec<Value> = model["supportedEffortLevels"].as_array().into_iter().flatten().map(|level| json!({"reasoningEffort": level})).collect();
            entry["supportedReasoningEfforts"] = efforts.into();
        }
        Some(entry)
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_session_shows_the_configured_model_not_the_account_default() {
        let models = [json!({"value": "default", "resolvedModel": "claude-opus-5-5"}), json!({"value": "fable", "resolvedModel": "claude-fable-5-2"})];

        let shown = [Some("fable"), Some("claude-fable-5-2"), Some("unknown"), None].map(|configured| start_model(&models, configured));

        assert_eq!(shown.map(Option::unwrap), ["claude-fable-5-2", "claude-fable-5-2", "claude-opus-5-5", "claude-opus-5-5"]);
    }
}
