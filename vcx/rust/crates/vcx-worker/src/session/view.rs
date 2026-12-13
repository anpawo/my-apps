//! What a frontend reads of the session: its metadata, its rows and what changed between two reads.

use super::{Object, Row, Session, new_id};
use crate::fleet;
use serde_json::{Value, json};

impl Session {
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn item(&self, id: &str) -> Option<&Object> {
        self.items.get(id)
    }

    pub fn metadata(&self) -> Object {
        let permissions: Vec<Value> = self.permissions.iter().map(|p| json!({"id": p.id, "rpcID": p.rpc_id, "method": p.method, "params": p.params})).collect();
        let value = json!({
            "cwd": self.cwd, "conversationDirectory": self.conversation_directory, "stateDirectory": self.state_directory,
            "model": self.model, "status": self.status, "ready": self.ready && !self.opening_prompt, "busy": self.busy, "needsAttention": self.needs_attention,
            "openingPrompt": self.opening_prompt,
            "backgroundTasks": self.background_tasks, "backgroundList": self.background_list, "codexSubagents": self.item_subagents.len(),
            "changing": self.changing, "activeActions": self.active_actions, "context": self.context,
            "usage": self.usage, "usageLoading": self.usage_loading, "tokens": self.tokens, "repository": self.repository, "branch": self.branch,
            "repositoryStatus": self.repository_status, "repositoryChanges": self.repository_changes, "pullRequest": self.pull_request, "pullRequestURL": self.pull_request_url, "hooks": self.capabilities.hooks,
            "skills": self.capabilities.skills, "builtinCommands": self.capabilities.builtin_commands, "mcp": self.capabilities.mcp,
            "instructions": self.capabilities.instructions, "activeMode": self.active_mode, "providerLabel": self.provider_label, "models": self.models, "modelServers": self.model_servers, "modelServices": self.model_services,
            "modelEfforts": self.model_efforts, "modelDefaultEfforts": self.model_default_efforts, "modelAliases": self.model_aliases, "defaultModel": self.default_model,
            "latestModels": crate::backend::commands::latest_models(&self.models, &self.model_aliases), "providerModels": self.provider_models(), "planning": self.planning,
            "skillPaths": self.capabilities.skill_paths, "legacyCommandPaths": self.capabilities.legacy_command_paths, "recordID": self.record_id, "fleetContext": fleet::context(&self.fleet_context_file),
            "progressFile": fleet::progress_path(&self.fleet_context_file), "taskFile": fleet::task_path(&self.fleet_context_file), "recalledRules": self.recalled_rules, "recalledRuleSections": self.recalled_sections, "recent": self.recent, "permissions": permissions,
            "providerCommands": self.capabilities.provider_commands, "account": self.account, "nativeSources": self.native_sources, "archiveClientVersions": self.archive_client_versions,
            "nativeHistoryPath": self.native_history_path, "archiveService": self.archive_service, "threadID": self.thread_id, "turnID": self.turn_id,
            "effort": self.effort, "defaultEffort": self.default_effort, "usagePercent": self.usage_percent, "contextUsed": self.context_used,
            "contextLimit": self.context_limit, "repositoryDirectory": self.repository_directory, "conversationName": self.conversation_name,
        });
        let Value::Object(object) = value else { unreachable!("a JSON object literal") };
        object
    }

    pub fn snapshot(&mut self) -> Object {
        self.flush();
        let mut value = self.metadata();
        let rows: Vec<Value> = self.rows.iter().map(|row| json!({"id": row.id, "kind": row.kind, "items": row.items.iter().filter_map(|id| self.items.get(id)).collect::<Vec<_>>()})).collect();
        value.insert("rows".into(), Value::Array(rows));
        value.insert("draft".into(), Value::Array(self.draft.clone()));
        value.insert("draftGeneration".into(), json!(self.draft_generation));
        value
    }

    /// What changed since the last patch, or `None` when nothing did. The first call sends the metadata whole.
    pub fn take_patch(&mut self) -> Option<Object> {
        self.flush();
        let mut patch = Object::new();
        let meta = self.metadata();
        if self.last_meta.as_ref() != Some(&meta) {
            patch.insert("meta".into(), Value::Object(meta.clone()));
            self.last_meta = Some(meta);
        }
        if std::mem::take(&mut self.order_dirty) {
            patch.insert("rowOrder".into(), json!(self.rows.iter().map(|row| &row.id).collect::<Vec<_>>()));
        }
        let dirty_rows = std::mem::take(&mut self.dirty_rows);
        let updates: Vec<Value> = self.rows.iter().filter(|row| dirty_rows.contains(&row.id)).map(|row| json!({"id": row.id, "kind": row.kind, "itemIDs": row.items})).collect();
        if !updates.is_empty() {
            patch.insert("rowUpdates".into(), Value::Array(updates));
        }
        let changed: Vec<Value> = std::mem::take(&mut self.dirty_items).iter().filter_map(|id| self.items.get(id)).map(|item| Value::Object(item.clone())).collect();
        if !changed.is_empty() {
            patch.insert("items".into(), Value::Array(changed));
        }
        if self.published_draft != Some((self.draft_revision, self.draft_generation)) {
            patch.insert("draft".into(), Value::Array(self.draft.clone()));
            patch.insert("draftGeneration".into(), json!(self.draft_generation));
            self.published_draft = Some((self.draft_revision, self.draft_generation));
        }
        (!patch.is_empty()).then_some(patch)
    }

    /// Marks the current state as sent, as an attach snapshot does.
    pub fn mark_published(&mut self) {
        self.flush();
        self.last_meta = Some(self.metadata());
        self.order_dirty = false;
        self.dirty_rows.clear();
        self.dirty_items.clear();
        self.published_draft = Some((self.draft_revision, self.draft_generation));
    }

    pub fn set_draft(&mut self, draft: Vec<Value>, generation: i64) {
        self.draft = draft;
        self.draft_generation = generation;
        self.draft_revision += 1;
    }

    pub(super) fn insert_row(&mut self, index: usize, kind: &str, items: Vec<String>) -> String {
        let id = new_id();
        self.dirty_rows.insert(id.clone());
        self.dirty_items.extend(items.iter().cloned());
        self.rows.insert(index, Row { id: id.clone(), kind: kind.to_owned(), items });
        self.order_dirty = true;
        id
    }

    pub(super) fn remove_row(&mut self, id: &str) {
        let Some(index) = self.rows.iter().position(|row| row.id == id) else { return };
        let row = self.rows.remove(index);
        for item in row.items {
            self.items.remove(&item);
        }
        if self.group.as_deref() == Some(id) {
            self.group = None;
        }
        self.order_dirty = true;
    }

    pub(super) fn set_item(&mut self, id: &str, data: Object) {
        self.items.insert(id.to_owned(), data);
        self.dirty_items.insert(id.to_owned());
    }
}
