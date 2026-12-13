//! What the archive's tests share: a state folder, a conversation with its provider's files, and requests as the
//! worker sends them.

use crate::database::FILE;
use crate::error::{Result, refuse};
use crate::probe::{self, Step};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use vcx_config::{Json, Provider};

pub(crate) const VERSION: &str = "fixture-version";
pub(crate) const SUBAGENT: &str = "{\"tool\":\"fixture\"}\n";

pub(crate) struct Fixture {
    pub root: PathBuf,
    pub state: PathBuf,
    /// The conversation's id, as its record is named.
    pub key: String,
    pub native: String,
    pub snapshot: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub(crate) fn codex_history(thread: &str, text: &str) -> String {
    format!("{}\n{}\n", json!({"type": "session_meta", "payload": {"id": thread}}), json!({"type": "fixture", "text": text}))
}

pub(crate) fn subagent(main: &Path) -> PathBuf {
    main.with_extension("").join("subagents/agent-fixture.jsonl")
}

/// Fails the first `step` the predicate picks.
pub(crate) fn fail_once(picked: impl Fn(Step<'_>) -> bool + 'static) -> impl Drop {
    let mut failed = false;
    probe::on(move |step| {
        if !failed && picked(step) {
            failed = true;
            return refuse("fixture interruption");
        }
        Ok(())
    })
}

impl Fixture {
    pub fn new() -> Self {
        let root = fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("vcx-archive-{}", Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        let state = root.join("state");
        let key = Uuid::new_v4().to_string().to_uppercase();
        let snapshot = state.join("native/project").join(format!("{key}.json"));
        Self { root, state, key, native: Uuid::new_v4().to_string(), snapshot }
    }

    pub fn home(&self, provider: &str) -> String {
        self.root.join(provider).to_str().unwrap().to_owned()
    }

    pub fn homes(&self) -> Value {
        Provider::ALL.iter().map(|provider| (provider.name().to_owned(), json!(self.home(provider.name())))).collect::<serde_json::Map<_, _>>().into()
    }

    pub fn source(&self, provider: &str, thread: &str) -> Value {
        json!({"provider": provider, "home": self.home(provider), "threadId": thread, "managed": true, "clientVersion": VERSION})
    }

    /// Writes a conversation of `provider` and what it resumes from; returns its transcript.
    pub fn conversation(&self, provider: &str) -> PathBuf {
        let thread = if provider == "codex" { self.native.clone() } else { format!("{provider}:{}", self.native) };
        fs::create_dir_all(self.snapshot.parent().unwrap()).unwrap();
        self.write(&json!({
            "provider": provider, "threadId": thread, "model": "fixture", "cwd": self.root, "nativeSources": [self.source(provider, &thread)],
            "rows": [{"kind": "user", "items": [{"id": "source-id", "text": "same"}]}, {"kind": "assistant", "items": [{"id": "reply-id", "text": "same"}]}],
        }));
        let home = self.root.join(provider);
        let main = match provider {
            "claude" => home.join("projects/project").join(format!("{}.jsonl", self.native)),
            "codex" => home.join("sessions/2026/11/25").join(format!("rollout-fixture-{}.jsonl", self.native)),
            _ => home.join("conversations").join(format!("{}.db", self.native)),
        };
        fs::create_dir_all(main.parent().unwrap()).unwrap();
        match provider {
            "claude" => {
                fs::write(&main, "{\"fixture\":\"resume-state\"}\n").unwrap();
                fs::create_dir_all(subagent(&main).parent().unwrap()).unwrap();
                fs::write(subagent(&main), SUBAGENT).unwrap();
            }
            "codex" => fs::write(&main, codex_history(&self.native, "fixture")).unwrap(),
            _ => Connection::open(&main).unwrap().execute_batch("CREATE TABLE steps(value TEXT); INSERT INTO steps VALUES ('fixture');").unwrap(),
        }
        main
    }

    pub fn record(&self) -> Value {
        serde_json::from_slice(&fs::read(&self.snapshot).unwrap()).unwrap()
    }

    pub fn write(&self, record: &Value) {
        fs::write(&self.snapshot, record.to_string()).unwrap();
    }

    /// Asks as the worker does, `values` over what it always says.
    pub fn call(&self, action: &str, values: Value) -> Result<Value> {
        let owned: Vec<Value> = Provider::ALL.iter().map(|provider| self.source(provider.name(), &self.native)).collect();
        let versions: serde_json::Map<_, _> = Provider::ALL.iter().map(|provider| (provider.name().to_owned(), json!(VERSION))).collect();
        let mut request = json!({
            "action": action, "state": self.state, "id": self.key, "recordPath": self.snapshot, "homes": self.homes(),
            "ownedSources": owned, "pruneProviders": Provider::ALL.map(Provider::name), "clientVersions": versions,
        });
        for (key, value) in values.as_object().unwrap() {
            request[key] = value.clone();
        }
        crate::dispatch(&Json::from_value(&request)).map(|answer| answer.to_value())
    }

    pub fn certify(&self, provider: &str, version: &str) {
        self.call("certifyProvider", json!({"provider": provider, "adapterRevision": crate::verify::ADAPTER_REVISION, "clientVersion": version})).unwrap();
    }

    /// Archives where every provider was seen resuming what the archive restores, so its files are removed.
    pub fn archive(&self, values: Value) -> Result<Value> {
        for provider in Provider::ALL {
            self.certify(provider.name(), VERSION);
        }
        self.call("archive", values)
    }

    pub fn restore(&self) -> Result<Value> {
        self.call("restore", json!({}))
    }

    /// Seals the conversation, and stops before any original is removed.
    pub fn seal(&self) {
        let interrupted = fail_once(|step| step == Step::Verifying);
        assert!(self.archive(json!({})).is_err());
        drop(interrupted);
    }

    pub fn listed(&self, query: &str) -> Vec<Value> {
        self.call("list", json!({"query": query})).unwrap()["records"].as_array().unwrap().clone()
    }

    pub fn database(&self) -> Connection {
        Connection::open(self.state.join(FILE)).unwrap()
    }

    /// How many entries of `folder` start with `prefix`.
    pub fn named(&self, folder: &Path, prefix: &str) -> usize {
        fs::read_dir(folder).unwrap().filter(|entry| entry.as_ref().unwrap().file_name().to_string_lossy().starts_with(prefix)).count()
    }
}

#[test]
fn an_answer_says_it_worked_and_a_failure_only_that_nothing_was_lost() {
    let fixture = Fixture::new();

    let listed = crate::conversations(json!({"action": "list", "state": fixture.state}).to_string().as_bytes());
    let unknown = crate::conversations(json!({"action": "erase", "state": fixture.state}).to_string().as_bytes());
    let unread = crate::conversations(b"{");

    let failure = r#"{"ok": false, "error": "Conversation archive failed; committed data is retained and uncaptured files are kept."}"#;
    assert_eq!(listed.unwrap(), r#"{"ok": true, "records": []}"#);
    assert_eq!((unknown.unwrap_err().as_str(), unread.unwrap_err().as_str()), (failure, failure));
}
