//! The model the session runs on: its effort, its context window, and the lists its provider gives.

use super::{Object, Session, grouped, text};
use crate::providers;
use serde_json::{Value, json};
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use vcx_config::provider::ContextWindow;

/// Some agents report a model's window only when a turn ends; remembering it shows the percentage from a new session's first message.
pub(super) const CONTEXT_WINDOWS_FILE: &str = "claude-context-windows.json";
/// Each provider's last model list, shared by every session, so the model picker shows another provider's models before
/// switching to it.
const PROVIDER_MODELS_FILE: &str = "provider-models.json";
const PRIVATE_FOLDER: u32 = 0o700;

impl Session {
    /// What an agent adapter reports beside the transcript: its model, context, tokens, catalog and background work.
    pub(super) fn agent_status(&mut self, method: &str, params: &Object) {
        match method {
            "vcx/model" => self.model_resolved(params),
            "vcx/context" => self.context_reported(params),
            "vcx/tokens" => {
                if let (Some(input), Some(output)) = (params.get("input").and_then(Value::as_i64), params.get("output").and_then(Value::as_i64)) {
                    self.tokens = format!("{} in · {} out", grouped(input), grouped(output));
                }
            }
            "vcx/catalog" => {
                self.catalog_models(params);
                self.agent_catalog(&Value::Object(params.clone()));
            }
            "vcx/backgroundTasks" => {
                self.background_tasks = params.get("count").and_then(Value::as_i64).unwrap_or_default();
                self.background_list = params.get("tasks").and_then(Value::as_array).cloned().unwrap_or_default();
            }
            "vcx/userQueue" => self.user_queue(params),
            _ => {}
        }
    }

    fn model_resolved(&mut self, params: &Object) {
        if let Some(model) = text(params, "model") {
            self.model = model.to_owned();
        }
        let remembered = matches!(self.provider.facts().context_window, ContextWindow::Remembered);
        if let Some(known) = self.remembered_window(&self.model).filter(|_| remembered) {
            self.context_limit = Some(known);
        }
        self.default_effort = match text(params, "reasoningEffort") {
            Some(effort) => Some(effort.to_owned()),
            None => self.configured_effort(),
        };
    }

    fn context_reported(&mut self, params: &Object) {
        if let Some(used) = params.get("used").and_then(Value::as_i64) {
            self.context_used = Some(used);
        }
        let served = text(params, "model");
        match params.get("limit").and_then(Value::as_i64).filter(|limit| *limit > 0) {
            Some(limit) => {
                self.context_limit = Some(limit);
                if let Some(served) = served {
                    self.remember_window(served, limit);
                }
            }
            None => {
                if let Some(known) = served.and_then(|served| self.remembered_window(served)) {
                    self.context_limit = Some(known);
                }
            }
        }
    }

    pub(crate) fn provider_models(&self) -> Object {
        let file = Path::new(&self.state_directory).join(PROVIDER_MODELS_FILE);
        std::fs::read(file).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default()
    }

    fn remember_models(&self) {
        if self.models.is_empty() {
            return;
        }
        let entry = json!({
            "models": self.models, "modelServers": self.model_servers, "modelServices": self.model_services, "latestModels": crate::backend::commands::latest_models(&self.models, &self.model_aliases),
            "modelAliases": self.model_aliases, "modelEfforts": self.model_efforts, "modelDefaultEfforts": self.model_default_efforts, "defaultModel": self.default_model,
        });
        let mut all = self.provider_models();
        if all.get(self.provider.name()) == Some(&entry) {
            return;
        }
        all.insert(self.provider.name().to_owned(), entry);
        let _ = std::fs::DirBuilder::new().recursive(true).mode(PRIVATE_FOLDER).create(&self.state_directory);
        if let Ok(data) = serde_json::to_vec(&all) {
            let _ = vcx_config::homes::write_private(&Path::new(&self.state_directory).join(PROVIDER_MODELS_FILE), &data);
        }
    }

    fn context_windows(&self) -> Object {
        let file = Path::new(&self.state_directory).join(CONTEXT_WINDOWS_FILE);
        std::fs::read(file).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default()
    }

    pub fn remembered_window(&self, model: &str) -> Option<i64> {
        self.context_windows().get(model).and_then(Value::as_i64)
    }

    fn remember_window(&self, model: &str, limit: i64) {
        let mut windows = self.context_windows();
        if windows.get(model).and_then(Value::as_i64) == Some(limit) {
            return;
        }
        windows.insert(model.to_owned(), json!(limit));
        let _ = std::fs::DirBuilder::new().recursive(true).mode(PRIVATE_FOLDER).create(&self.state_directory);
        if let Ok(data) = serde_json::to_vec(&windows) {
            let _ = vcx_config::homes::write_private(&Path::new(&self.state_directory).join(CONTEXT_WINDOWS_FILE), &data);
        }
    }

    /// The models of that catalog: the menu's list, the model each alias resolves to and the efforts each one takes.
    fn catalog_models(&mut self, catalog: &Object) {
        let Some(entries) = catalog.get("models").and_then(Value::as_array) else { return };
        let entries: Vec<&Object> = entries.iter().filter_map(Value::as_object).collect();
        self.models = entries.iter().filter_map(|entry| text(entry, "value").map(str::to_owned)).collect();
        self.model_aliases.clear();
        self.model_efforts.clear();
        for entry in entries {
            let Some(id) = text(entry, "value") else { continue };
            if let Some(resolved) = text(entry, "resolvedModel") {
                self.model_aliases.entry(id).or_insert_with(|| json!(resolved));
            }
            let efforts = if entry.get("supportsEffort") == Some(&Value::Bool(false)) { None } else { entry.get("supportedEffortLevels").filter(|levels| levels.is_array()) };
            self.model_efforts.entry(id).or_insert_with(|| efforts.cloned().unwrap_or_else(|| json!([])));
        }
        self.default_model = text(catalog, "defaultModel").map(str::to_owned);
        self.remember_models();
    }

    /// The catalog the agent sends of itself: its commands, skills and MCP servers, and the permission mode it runs in.
    fn agent_catalog(&mut self, catalog: &Value) {
        if let Some(mode) = providers::of(self.provider).catalog(&mut self.capabilities, catalog) {
            self.active_mode = mode;
        }
    }

    pub fn apply_catalog(&mut self, catalog: &Object) {
        let entries: Vec<&Object> = catalog.get("data").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object).collect();
        self.models = entries.iter().filter_map(|entry| text(entry, "id").map(str::to_owned)).collect();
        self.model_servers = entries.iter().filter_map(|entry| Some((text(entry, "id")?.to_owned(), entry.get("server")?.clone()))).collect();
        self.model_services = catalog.get("services").and_then(Value::as_array).cloned().unwrap_or_default();
        self.model_efforts = entries
            .iter()
            .filter_map(|entry| {
                let efforts: Vec<Value> = entry.get("supportedReasoningEfforts").and_then(Value::as_array).into_iter().flatten().filter_map(|effort| effort.get("reasoningEffort").cloned()).collect();
                Some((text(entry, "id")?.to_owned(), Value::Array(efforts)))
            })
            .collect();
        self.model_default_efforts = entries.iter().filter_map(|entry| Some((text(entry, "id")?.to_owned(), entry.get("defaultReasoningEffort")?.clone()))).collect();
        self.default_model = entries.iter().find(|entry| entry.get("isDefault") == Some(&Value::Bool(true))).and_then(|entry| text(entry, "id")).map(str::to_owned);
        if self.default_effort.is_none() {
            self.default_effort = self.model_default_efforts.get(&self.model).and_then(Value::as_str).map(str::to_owned);
        }
        self.remember_models();
    }

    /// The model in use as its provider's list names it: Claude runs `claude-opus-5-5` and lists it as `opus`.
    pub fn listed_model(&self) -> &str {
        let runs = |id: &&String| self.model_aliases.get(*id).and_then(Value::as_str) == Some(&self.model);
        if self.models.contains(&self.model) { &self.model } else { self.models.iter().find(runs).unwrap_or(&self.model) }
    }

    /// The effort the next turn runs at.
    pub fn effective_effort(&self) -> Option<String> {
        let default = || self.model_default_efforts.get(&self.model).and_then(Value::as_str).map(str::to_owned);
        self.effort.clone().or_else(|| self.default_effort.clone()).or_else(default).or_else(|| self.provider.facts().fallback_effort.map(str::to_owned))
    }

    /// The thread reopened on `model`; an already loaded Codex thread returns its old model, and turn/start applies the
    /// selection.
    pub fn model_changed(&mut self, result: &Object, model: &str, effort: Option<String>) {
        self.model = if self.provider.facts().features.model_switch { model } else { text(result, "model").unwrap_or(model) }.to_owned();
        self.default_effort = text(result, "reasoningEffort").map(str::to_owned).or_else(|| match self.provider.facts().configured_effort {
            Some(_) => self.configured_effort(),
            None => self.model_default_efforts.get(&self.model).and_then(Value::as_str).map(str::to_owned),
        });
        self.effort = effort;
    }

    pub(super) fn configured_effort(&self) -> Option<String> {
        self.provider.facts().configured_effort?(self.account.get("home").and_then(Value::as_str), &self.conversation_directory, &self.model)
    }
}
