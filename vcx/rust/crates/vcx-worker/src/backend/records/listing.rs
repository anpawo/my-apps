//! The `/resume` list and the saved record a name resolves to.

use super::{NATIVE_PREFIX, REFRESH_FAILED, Target, search};
use crate::backend::{REQUEST_TIMEOUT, SessionBackend, text};
use crate::records::{self, NativeSource};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const UNTITLED: &str = "Untitled conversation";

/// A record `/resume` may list: a snapshot on disk, or an archived one with its summary.
struct Candidate {
    id: String,
    date: SystemTime,
    path: Option<PathBuf>,
    summary: Option<Value>,
    /// The start of his prompts and answers, as the archive's index keeps them.
    text: Option<String>,
}

impl SessionBackend {
    fn is_open(&self, id: &str) -> bool {
        self.holds_record(id) || records::is_open(&self.state_path(), id)
    }

    /// Saved records not open in a window, then the agent's threads not saved. Loads what the search filters.
    pub(in crate::backend) async fn refresh_recent(&self) {
        self.records.borrow_mut().search.clear();
        let cwd = self.session.borrow().cwd.clone();
        let page = match self.request("thread/list", json!({"cwd": cwd, "limit": records::RECENT_LIMIT, "sortKey": "updated_at"}), REQUEST_TIMEOUT).await {
            Ok(page) => page,
            Err(error) => return self.session.borrow_mut().notice(&format!("{REFRESH_FAILED}{error}")),
        };
        let external: Vec<Value> = page["data"].as_array().into_iter().flatten().filter_map(|thread| {
            let title = thread["name"].as_str().or(thread["preview"].as_str()).unwrap_or(UNTITLED);
            Some(json!({"id": thread["id"].as_str()?, "title": title, "backendID": null}))
        }).collect();
        if let Err(error) = self.load_findable().await {
            return self.session.borrow_mut().notice(&format!("{REFRESH_FAILED}{error}"));
        }
        self.list_saved("", external);
    }

    /// The saved records whose title or prompts hold the words of `query`, among all of them; the newest ones again
    /// once it is empty. Filtered in memory, so the list follows each key he types.
    pub(in crate::backend) async fn search_saved(self: &Rc<Self>, query: &str) {
        if query.is_empty() {
            return self.refresh_recent().await;
        }
        query.clone_into(&mut self.records.borrow_mut().search);
        let loaded = self.records.borrow().findable.is_some();
        if !loaded && let Err(error) = self.load_findable().await {
            return self.session.borrow_mut().notice(&format!("{REFRESH_FAILED}{error}"));
        }
        self.list_saved(query, Vec::new());
        self.schedule();
    }

    fn list_saved(&self, query: &str, external: Vec<Value>) {
        // The composer asked for something else meanwhile.
        if self.closed.get() || self.records.borrow().search != query {
            return;
        }
        let local = match &self.records.borrow().findable {
            Some(findable) if self.native_history() => search::find(findable, query, |id| self.is_open(id.trim_start_matches(NATIVE_PREFIX))),
            _ => Vec::new(),
        };
        let saved: HashSet<&str> = local.iter().filter_map(|recent| recent["backendID"].as_str()).collect();
        let recent = local.iter().cloned().chain(external.iter().filter(|thread| !thread["id"].as_str().is_some_and(|id| saved.contains(id))).cloned()).collect();
        self.session.borrow_mut().recent = recent;
    }

    /// Every saved record with rows, newest first: snapshots on disk and the archive's index.
    async fn load_findable(&self) -> Result<(), String> {
        if !self.native_history() {
            return Ok(());
        }
        let state = self.state_path();
        let archived = self.archive(&state).search_index().await?;
        if self.records.borrow().summaries.is_empty() {
            self.records.borrow_mut().summaries = records::read_summaries(&state);
        }
        let candidates = self.candidates(archived);
        let snapshots: HashSet<PathBuf> = candidates.iter().filter_map(|candidate| candidate.path.clone()).collect();
        let (mut seen, mut findable, mut fresh) = (HashSet::new(), Vec::new(), false);
        for candidate in candidates {
            if seen.contains(&candidate.id) {
                continue;
            }
            if let Some(path) = &candidate.path {
                fresh |= !self.records.borrow().summaries.get(path).is_some_and(|(read, _)| *read == candidate.date);
            }
            let summary = candidate.summary.or_else(|| Some(self.snapshot_summary(candidate.path.as_deref()?, candidate.date))).unwrap_or_default();
            if summary["hasRows"] != true {
                continue;
            }
            let answer = summary["title"].as_str().unwrap_or(records::NEW_CONVERSATION);
            let label = summary["fleetContext"].as_str().unwrap_or_default().trim();
            let title = if label.is_empty() { answer.to_owned() } else { format!("{label}: {answer}") };
            let searched = candidate.text.as_deref().or(summary["text"].as_str()).unwrap_or_default();
            findable.push(search::Findable::new(format!("{NATIVE_PREFIX}{}", candidate.id), title, summary["threadId"].clone(), searched));
            seen.insert(candidate.id);
        }
        let mut held = self.records.borrow_mut();
        held.findable = Some(findable);
        if fresh {
            held.summaries.retain(|path, _| snapshots.contains(path));
            records::write_summaries(&state, &held.summaries);
        }
        Ok(())
    }

    fn candidates(&self, archived: Vec<Value>) -> Vec<Candidate> {
        let mut candidates: Vec<Candidate> = records::snapshot_files(&self.state_path()).into_iter().map(|(id, date, path)| Candidate { id, date, path: Some(path), summary: None, text: None }).collect();
        for entry in archived {
            let Some(id) = entry["id"].as_str() else { continue };
            let millis = entry["updated_at"].as_f64().unwrap_or(0.0).max(0.0);
            let text = entry["text"].as_str().map(str::to_owned);
            candidates.push(Candidate { id: id.to_owned(), date: UNIX_EPOCH + Duration::from_secs_f64(millis / 1000.0), path: None, summary: entry.get("summary").cloned(), text });
        }
        candidates.sort_by(|left, right| right.date.cmp(&left.date));
        candidates
    }

    /// The summary a snapshot was saved with, or one made from its rows, with the start of his prompts.
    fn snapshot_summary(&self, path: &Path, date: SystemTime) -> Value {
        if let Some((_, summary)) = self.records.borrow().summaries.get(path).filter(|(read, _)| *read == date) {
            return summary.clone();
        }
        let record = records::read_object(path).unwrap_or_default();
        let saved = record.get("recentSummary").cloned().unwrap_or(Value::Null);
        let rows = record.get("rows").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        let title = saved["title"].as_str().map(str::to_owned).or_else(|| records::last_answer(rows)).or_else(|| text(&record, "title").map(str::to_owned));
        let summary = json!({
            "title": title, "hasRows": saved["hasRows"].as_bool().unwrap_or(!rows.is_empty()),
            "fleetContext": saved["fleetContext"].as_str().or_else(|| text(&record, "fleetContext")), "threadId": saved["threadId"].as_str().or_else(|| text(&record, "threadId")),
            "text": records::search_text(rows),
        });
        self.records.borrow_mut().summaries.insert(path.to_owned(), (date, summary.clone()));
        summary
    }

    /// `native:<id>`, `last`, an archived alias, a snapshot's id, or a native thread a
    /// single snapshot owns. A worker without native history keeps none.
    pub(in crate::backend) async fn saved_record(&self, value: &str) -> Result<Option<Target>, String> {
        if !self.native_history() {
            return Ok(None);
        }
        self.records.borrow_mut().thread_owners = 0;
        let raw = value.strip_prefix(NATIVE_PREFIX).unwrap_or(value);
        let state = self.state_path();
        let archive = self.archive(&state);
        let named = |id: &str| records::is_uuid(id).then(|| (id.to_uppercase(), None));
        if raw == "last" {
            let directory = self.session.borrow().conversation_directory.clone();
            let pointer = records::read_object(&records::native_pointer(&state, &directory));
            if let Some(id) = pointer.as_ref().and_then(|pointer| text(pointer, "recordId")) {
                return Ok(archive.resolve(id).await?.or_else(|| named(id)));
            }
        }
        if let Some(target) = archive.resolve(raw).await? {
            return Ok(Some(target));
        }
        if value.starts_with(NATIVE_PREFIX) {
            return Ok(named(raw));
        }
        if let Some(target) = named(raw).filter(|(id, _)| records::newest_record_file(&state, id).is_some()) {
            return Ok(Some(target));
        }
        Ok(self.snapshot_owning(raw))
    }

    /// The snapshot whose sources hold the native thread `raw` (`<provider>:<thread>` or a bare thread): the newest
    /// when several do, as each checker follow-up of a thread saves its own; how many is kept for the restore's notice.
    fn snapshot_owning(&self, raw: &str) -> Option<Target> {
        let parts: Vec<&str> = raw.split(':').collect();
        let native = parts.last().map(|part| part.to_lowercase());
        let provider = (parts.len() > 1).then(|| parts[0]);
        let mut matches: Vec<(SystemTime, String, NativeSource)> = Vec::new();
        for (id, date, path) in records::snapshot_files(&self.state_path()) {
            let Some(record) = records::read_object(&path) else { continue };
            for source in self.record_sources(&record) {
                let owned = Some(source.thread_id.to_lowercase()) == native && provider.is_none_or(|provider| provider == source.provider.name());
                if owned && !matches.iter().any(|(_, known, kept)| *known == id && kept.key() == source.key()) {
                    matches.push((date, id.clone(), source));
                }
            }
        }
        self.records.borrow_mut().thread_owners = matches.iter().map(|(_, id, _)| id).collect::<HashSet<_>>().len();
        let (_, id, source) = matches.into_iter().max_by_key(|(date, ..)| *date)?;
        Some((id, Some(source)))
    }
}
