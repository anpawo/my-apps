//! `vcx-fixture sanitize codex|claude <raw.jsonl> <project folder> <fixture.jsonl>`: ids become fixed fake ids (the same
//! id keeps the same fake), paths under the home folder or the recording folder become /Users/user and
//! /tmp/vcx-fixture/project, and what names the account's own tools, skills, plugins, hooks and MCP servers is cut to
//! neutral entries. Lines no adapter reads (moderation metadata, stderr) are dropped.

use super::recorded;
use regex_lite::{Captures, Regex};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::process::ExitCode;

const FIXTURE_PROJECT: &str = "/tmp/vcx-fixture/project";
const FIXTURE_HOME: &str = "/Users/user";
const EMAIL: &str = r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}";
const UUID: &str = "[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}";
/// The ids of Claude's messages, tools and requests: msg_…, toolu_…, req_…
const PREFIXED: &str = r"\b(msg|toolu|req|call|exec)_[A-Za-z0-9]{8,}";

pub fn run(arguments: &[String]) -> ExitCode {
    let ([name, raw, project, fixture], Some(provider)) = (arguments, arguments.first().and_then(|name| recorded(name))) else {
        eprintln!("usage: vcx-fixture sanitize codex|claude <raw.jsonl> <project folder> <fixture.jsonl>");
        return ExitCode::FAILURE;
    };
    debug_assert_eq!(name, provider.name);
    let mut scrubber = Scrubber::new(project);
    let mut kept = String::new();
    for line in std::fs::read_to_string(raw).unwrap().lines() {
        let mut record: Value = serde_json::from_str(line).unwrap();
        if record["dir"] == "stderr" {
            continue;
        }
        if let Some(message) = (provider.neutral)(record["message"].take()) {
            kept += &format!("{}\n", json!({"t": record["t"], "dir": record["dir"], "message": scrubber.clean(message)}));
        }
    }
    std::fs::write(fixture, kept).unwrap();
    ExitCode::SUCCESS
}

struct Scrubber {
    /// Each path that says where the recording ran or whose it is, with what stands for it.
    paths: Vec<(String, &'static str)>,
    email: Regex,
    uuid: Regex,
    prefixed: Regex,
    ids: HashMap<String, String>,
}

impl Scrubber {
    fn new(project: &str) -> Self {
        let real = std::fs::canonicalize(project).map_or_else(|_| project.to_owned(), |path| path.to_string_lossy().into_owned());
        let home = std::env::var("HOME").expect("a home folder");
        let pattern = |pattern| Regex::new(pattern).unwrap();
        let paths = vec![(real, FIXTURE_PROJECT), (project.to_owned(), FIXTURE_PROJECT), (home, FIXTURE_HOME)];
        Scrubber { paths, email: pattern(EMAIL), uuid: pattern(UUID), prefixed: pattern(PREFIXED), ids: HashMap::new() }
    }

    fn clean(&mut self, value: Value) -> Value {
        match value {
            Value::Object(entries) => entries.into_iter().map(|(key, value)| (self.scrub(&key), self.clean(value))).collect(),
            Value::Array(entries) => entries.into_iter().map(|entry| self.clean(entry)).collect(),
            Value::String(text) => self.scrub(&text).into(),
            other => other,
        }
    }

    fn scrub(&mut self, text: &str) -> String {
        let text = self.paths.iter().fold(text.to_owned(), |text, (real, fake)| text.replace(real, fake));
        let text = self.email.replace_all(&text, "user@example.com");
        let ids = &mut self.ids;
        let text = self.uuid.replace_all(&text, |found: &Captures| {
            let next = ids.len() + 1;
            ids.entry(found[0].to_lowercase()).or_insert_with(|| format!("00000000-0000-4000-8000-{next:012}")).clone()
        });
        let text = self.prefixed.replace_all(&text, |found: &Captures| {
            let next = ids.len() + 1;
            ids.entry(found[0].to_owned()).or_insert_with(|| format!("{}_fixture{next:04}", &found[1])).clone()
        });
        text.into_owned()
    }
}
