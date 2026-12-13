//! One conversation of background runs: its turns on the first account that can take them, and the file it is kept in.

use crate::accounts::{self, Candidate};
use crate::options::Options;
use crate::output::{self, Told};
use crate::background_providers;
use regex_lite::{Regex, RegexBuilder};
use sha2::{Digest, Sha256};
use std::fs::{DirBuilder, File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use vcx_agents::background::guard::WEB_TOOLS;
use vcx_agents::background::{Failure, Run, Task, Turn, command, content_text, events, fresh_id, preferences, read_json, resolved, text, truthy, worded};
use vcx_config::homes::PRIVATE_FOLDER;
use vcx_config::{Json, Provider, WorkerHomes, history, write_private};

/// What another provider is told of the turns before it.
const ROWS_TOLD: usize = 60;
const CHARACTERS_TOLD: usize = 48000;
const TITLE_CHARACTERS: usize = 100;
/// How many hex digits of the working folder's hash name the folder its conversations are kept in.
const FOLDER_KEY: usize = 24;
const UUID_DIGITS: usize = 32;
/// Before the id VCX gives a conversation, where a bare id is a provider's own.
const SAVED: &str = "native:";

static QUOTA: LazyLock<Regex> = LazyLock::new(|| pattern(r"usage.?limit|rate.?limit|weekly limit|hit your limit|out of credits|credit balance.*(?:low|exhaust)|insufficient.?quota"));
static SIGNED_OUT: LazyLock<Regex> = LazyLock::new(|| pattern(r"not logged in|authentication (?:failed|required)|unauthorized|invalid (?:api key|authentication)|refresh token.*(?:expired|invalid)|please (?:run.*login|log in|login)"));

fn pattern(text: &str) -> Regex {
    RegexBuilder::new(text).case_insensitive(true).build().expect("the pattern is fixed")
}

pub struct Runner {
    options: Options,
    homes: WorkerHomes,
    settings: Json,
    /// The id VCX gives the conversation.
    id: String,
    record: Json,
    /// Its id at the provider it is on.
    session: Option<String>,
    account: Option<String>,
    /// Held to the end: two runs never write one conversation.
    _lock: Option<File>,
}

/// How an account took a turn.
enum Attempt {
    Ended(Turn),
    /// Another account may take it.
    Passed(String),
    /// No other account may.
    Stopped(String),
}

impl Runner {
    pub fn open(options: Options, homes: WorkerHomes) -> Result<Self, Failure> {
        let cwd = resolved(Path::new(&options.task.cwd)).to_string_lossy().into_owned();
        let settings = preferences(&homes.settings);
        let record = Json::from([("cwd", cwd.as_str().into()), ("rows", Json::Array(Vec::new()))]);
        let mut runner = Self { session: options.resume.clone(), options, homes, settings, id: new_id(), record, account: None, _lock: None };
        if let Some(id) = runner.saved_id(&cwd)? {
            runner.reopen(id, &cwd)?;
        }
        let prefixed = |provider: &Provider| provider.facts().thread_prefixed && provider.facts().features.resume;
        let own = runner.session.as_deref().and_then(|session| background_providers().map(|(provider, _)| provider).filter(prefixed).find_map(|provider| session.strip_prefix(&provider.native_thread(""))));
        if let Some(own) = own.map(str::to_owned) {
            runner.session = Some(own);
        }
        if !runner.options.task.no_session_persistence {
            runner._lock = Some(lock(&runner.homes.state.join("locks").join(format!("{}.lock", runner.id)))?);
        }
        Ok(runner)
    }

    /// The conversation of VCX's own `--resume` names: `native:<id>`, or the bare id of one saved for this folder.
    fn saved_id(&self, cwd: &str) -> Result<Option<String>, Failure> {
        let Some(resume) = self.options.resume.as_deref() else { return Ok(None) };
        if let Some(id) = resume.strip_prefix(SAVED) {
            return uuid(id).map(Some).ok_or_else(|| Failure::Failed("badly formed hexadecimal UUID string".into()));
        }
        Ok(uuid(resume).filter(|id| self.snapshot(cwd, id).is_file()))
    }

    fn reopen(&mut self, id: String, cwd: &str) -> Result<(), Failure> {
        let record = read_json(&self.snapshot(cwd, &id));
        let thread = text(&record, "threadId").filter(|thread| !thread.is_empty() && text(&record, "cwd") == Some(cwd));
        let Some((thread, account)) = thread.zip(text(&record, "accountId")) else {
            return Err(Failure::Failed("The saved VCX conversation was not found in this working folder.".into()));
        };
        (self.session, self.account) = (Some(thread.to_owned()), Some(account.to_owned()));
        self.record = record;
        if !self.options.task.fork_session {
            self.id = id;
        }
        Ok(())
    }

    fn snapshot(&self, cwd: &str, id: &str) -> PathBuf {
        let hash: String = Sha256::digest(cwd).iter().map(|byte| format!("{byte:02x}")).collect();
        self.homes.state.join("native").join(&hash[..FOLDER_KEY]).join(format!("{id}.json"))
    }

    fn rows(&self) -> &[Json] {
        self.record.get("rows").and_then(Json::as_array).unwrap_or_default()
    }

    /// The last turns as text, for a provider that did not see them.
    fn earlier(&self) -> String {
        let rows = self.rows();
        let mut lines = Vec::new();
        for row in &rows[rows.len().saturating_sub(ROWS_TOLD)..] {
            let kind = text(row, "kind").unwrap_or_default();
            for item in row.get("items").and_then(Json::as_array).unwrap_or_default() {
                let said = match kind {
                    "user" => content_text(item.get("content").and_then(Json::as_array).unwrap_or_default()),
                    _ => text(item, "text").or_else(|| text(item, "aggregatedOutput")).unwrap_or_default().to_owned(),
                };
                lines.push(format!("{kind}: {said}"));
            }
        }
        let told = lines.join("\n");
        let cut = told.char_indices().rev().nth(CHARACTERS_TOLD - 1).map_or(0, |(at, _)| at);
        told[cut..].to_owned()
    }

    pub fn turn(&mut self, content: &[Json]) -> Result<Told, Failure> {
        let mut passed = Vec::new();
        for candidate in accounts::candidates(&self.settings, &self.homes.state, &self.options, self.account.as_deref()) {
            let attempt = match self.refusal(&candidate) {
                Some(reason) => Attempt::Passed(reason),
                None => self.attempt(&candidate, content),
            };
            match attempt {
                Attempt::Ended(turn) => return self.keep(&candidate, content, turn),
                Attempt::Passed(reason) => passed.push(format!("{}: {reason}", candidate.provider)),
                Attempt::Stopped(reason) => {
                    passed.push(format!("{}: {reason}", candidate.provider));
                    break;
                }
            }
        }
        let said = if passed.is_empty() { "No enabled provider is available.".to_owned() } else { passed.join("; ") };
        Ok(Told { result: Json::from([("type", "result".into()), ("is_error", true.into()), ("result", said.into())]), events: Vec::new(), streamed: false })
    }

    /// Why this provider cannot keep the task's tools.
    fn refusal(&self, candidate: &Candidate) -> Option<String> {
        let task = &self.options.task;
        let (background, web) = (candidate.background, |name: &str| WEB_TOOLS.contains(&name));
        let keeps_tools = background.restricted_tools || background.replacement_servers.is_some() && task.replacement_servers.is_some();
        // Restricted file tools have no equivalent in the other command-line engines.
        if task.restricted && !keeps_tools && Task::names(&task.tools).any(|name| !web(name)) {
            let keeper = background_providers().find(|(_, background)| background.restricted_tools).map_or("", |(provider, _)| provider.label());
            return Some(format!("this task needs {keeper} restricted file tools"));
        }
        (!background.web_tools && Task::names(&task.tools).any(web)).then(|| "this task requires web verification".into())
    }

    /// Whether `candidate` holds the conversation, so it goes on in its own session.
    fn holds_session(&self, candidate: &Candidate) -> bool {
        let keeps = |provider: &Provider| provider.facts().features.resume;
        let owner = self.options.asked.iter().copied().find(keeps).or_else(|| background_providers().map(|(provider, _)| provider).next());
        !self.options.task.no_session_persistence && self.account.as_ref().map_or(Some(candidate.provider) == owner, |account| *account == candidate.id)
    }

    fn attempt(&mut self, candidate: &Candidate, content: &[Json]) -> Attempt {
        let (same, earlier) = (self.holds_session(candidate), self.earlier());
        let resume = self.session.clone().filter(|session| same && !session.is_empty());
        let mut asked = content.to_vec();
        if let Some(context) = self.handed_over(&earlier).filter(|_| !same) {
            let note = format!("Continue the work below. Check existing work first and do not repeat completed actions.\n{context}");
            asked.insert(0, Json::from([("type", "text".into()), ("text", note.into())]));
        }
        let mut activity = Vec::new();
        let ended = command::in_turn(|| self.run(candidate, &asked, resume.as_deref(), earlier, &mut activity));
        let name = candidate.provider;
        let pass = |reason: &str| if candidate.background.kept_until_limit { Attempt::Stopped(reason.into()) } else { Attempt::Passed(reason.into()) };
        let said = match ended {
            Ok(turn) => return self.judge(candidate, turn, pass),
            Err(Failure::Unavailable(reason) | Failure::Busy(reason)) => return Attempt::Passed(reason),
            Err(Failure::Missing(_)) => return pass("command not installed"),
            Err(Failure::TimedOut) => format!("{name} timed out; the task was not replayed."),
            Err(Failure::Cancelled(_)) => format!("{name} was cancelled; the task was not replayed."),
            Err(Failure::Failed(reason)) => format!("{name}: {reason}"),
        };
        let mut turn = Turn::failed(said, activity);
        if !candidate.provider.facts().features.resume {
            turn.result.set("session_id", candidate.provider.native_thread(&self.id).into());
        }
        Attempt::Ended(turn)
    }

    fn handed_over(&self, earlier: &str) -> Option<String> {
        if !earlier.is_empty() {
            return Some(earlier.to_owned());
        }
        let session = self.session.as_deref().filter(|session| !session.is_empty())?;
        Some(format!("The previous agent session is {session}. Read its transcript if needed."))
    }

    fn run(&mut self, candidate: &Candidate, asked: &[Json], resume: Option<&str>, earlier: String, activity: &mut Vec<Json>) -> Result<Turn, Failure> {
        let environment = accounts::environment(candidate, &self.homes.environment());
        if self.options.subscription_only {
            accounts::require_subscription(candidate, &environment)?;
        }
        let mut run = Run {
            task: &self.options.task,
            settings: &self.settings,
            account: &candidate.account,
            environment,
            record: &self.id,
            cwd: text(&self.record, "cwd").unwrap_or_default(),
            earlier,
            session: None,
            activity: Vec::new(),
            tell: &mut output::event,
        };
        let ended = (candidate.background.run)(&mut run, asked, resume);
        let session = run.session;
        *activity = run.activity;
        self.session = session.or(self.session.take());
        ended
    }

    /// Passes the task on when the account is signed out or spent, unless its tools already acted.
    fn judge(&mut self, candidate: &Candidate, mut turn: Turn, pass: impl Fn(&str) -> Attempt) -> Attempt {
        if !truthy(turn.result.get("is_error")) {
            return Attempt::Ended(turn);
        }
        let said = text(&turn.result, "result").unwrap_or_default().to_owned();
        if turn.rows.is_empty() && SIGNED_OUT.is_match(&said) {
            return pass("authentication unavailable");
        }
        if turn.limit.is_none() && !QUOTA.is_match(&said) {
            return Attempt::Ended(turn);
        }
        accounts::rest(&self.homes.settings, &candidate.id, turn.limit.as_ref().and_then(|limit| limit.get("resetsAt")?.as_f64()));
        self.settings = preferences(&self.homes.settings);
        if turn.rows.is_empty() {
            if let Some(session) = text(&turn.result, "session_id").filter(|session| !session.is_empty()) {
                (self.session, self.account) = (Some(session.to_owned()), Some(candidate.id.clone()));
            }
            eprintln!("{}: usage limit reached, trying the next eligible account.", candidate.provider);
            return Attempt::Passed("usage limit reached".into());
        }
        turn.result.set("usage_limited_after_tools", true.into());
        turn.result.set("result", format!("Usage limit reached after task tools ran. Automatic replay was stopped; check the activity before continuing.\n{said}").into());
        Attempt::Ended(turn)
    }

    /// Adds the turn to the conversation and tells it.
    fn keep(&mut self, candidate: &Candidate, content: &[Json], turn: Turn) -> Result<Told, Failure> {
        let Turn { mut result, events, streamed, rows, .. } = turn;
        let (provider, persists) = (candidate.provider, !self.options.task.no_session_persistence);
        let failed = truthy(result.get("is_error"));
        if failed && !rows.is_empty() && !persists {
            let said = text(&result, "result").unwrap_or_default();
            result.set("result", format!("{said}\nActivity:\n{}", Json::Array(rows.clone()).dumps()).into());
        }
        self.account = Some(candidate.id.clone());
        if let Some(session) = result.get("session_id") {
            self.session = session.as_str().map(str::to_owned);
        }
        let thread = self.session.clone().filter(|session| !session.is_empty()).unwrap_or_else(|| self.id.clone());
        let thread = if provider.facts().features.resume { provider.native_thread(&thread) } else { thread };
        self.record.set("accountId", candidate.id.as_str().into());
        self.record.set("threadId", thread.into());
        let events = events.unwrap_or_else(|| events::told(&rows));
        self.note(provider, content, rows, text(&result, "result").unwrap_or_default());
        if persists {
            self.save(provider)?;
            let shown = if self.options.bare_session_id { self.id.clone() } else { format!("{SAVED}{}", self.id) };
            result.set("session_id", shown.into());
        }
        result.set("provider", provider.name().into());
        if result.get("type").is_none() {
            result.set("type", "result".into());
        }
        if !failed {
            self.structure(&mut result);
        }
        Ok(Told { result, events, streamed })
    }

    fn note(&mut self, provider: Provider, content: &[Json], activity: Vec<Json>, said: &str) {
        let row = |kind: &str, item: Json| Json::from([("kind", kind.into()), ("items", Json::Array(vec![item]))]);
        let asked = Json::from([("id", fresh_id().into()), ("type", "userMessage".into()), ("content", Json::Array(content.to_vec())), ("sentAt", Json::number(accounts::now()).unwrap_or_default())]);
        let answer = Json::from([("id", fresh_id().into()), ("type", "agentMessage".into()), ("text", said.into()), ("provider", provider.label().into())]);
        let mut rows = self.rows().to_vec();
        rows.push(row("user", asked));
        rows.extend(activity);
        rows.push(row("assistant", answer));
        self.record.set("rows", Json::Array(rows));
        if !truthy(self.record.get("title")) {
            let title: String = content_text(content).chars().take(TITLE_CHARACTERS).collect();
            self.record.set("title", title.into());
        }
        if self.record.get("draft").is_none() {
            self.record.set("draft", Json::Array(Vec::new()));
        }
    }

    fn save(&mut self, provider: Provider) -> Result<(), Failure> {
        self.record.set("provider", provider.name().into());
        self.record.set("background", true.into());
        let snapshot = self.snapshot(text(&self.record, "cwd").unwrap_or_default(), &self.id);
        make_folder(&snapshot)?;
        write_private(&snapshot, self.record.dumps().as_bytes())?;
        history::notify(&snapshot, None);
        Ok(())
    }

    /// `--json-schema` promises its caller a value: the one the provider reports, else the answer read as JSON.
    fn structure(&self, result: &mut Json) {
        if Task::given(&self.options.task.json_schema).is_none() || result.get("structured_output").is_some() {
            return;
        }
        let answer = text(result, "result").unwrap_or_default().trim();
        let answer = answer.strip_prefix("```json").unwrap_or(answer);
        let answer = answer.strip_prefix("```").unwrap_or(answer);
        match Json::loads_text(answer.strip_suffix("```").unwrap_or(answer)) {
            Ok(value) => result.set("structured_output", value),
            Err(_) => {
                result.set("is_error", true.into());
                result.set("result", "The provider did not return valid structured JSON.".into());
            }
        }
    }
}

fn new_id() -> String {
    fresh_id().to_uppercase()
}

/// An id in any of the spellings Python's `uuid.UUID` takes, as VCX writes it.
fn uuid(text: &str) -> Option<String> {
    let digits = text.replace("urn:", "").replace("uuid:", "");
    let digits = digits.trim_matches(['{', '}']).replace('-', "");
    let read = (digits.len() == UUID_DIGITS).then(|| uuid::Uuid::try_parse(&digits).ok())?;
    read.map(|id| id.to_string().to_uppercase())
}

fn make_folder(file: &Path) -> Result<(), Failure> {
    let folder = file.parent().unwrap_or(file);
    DirBuilder::new().recursive(true).mode(PRIVATE_FOLDER).create(folder).map_err(|error| Failure::file(&error, folder))
}

fn lock(path: &Path) -> Result<File, Failure> {
    make_folder(path)?;
    let file = OpenOptions::new().append(true).create(true).open(path).map_err(|error| Failure::file(&error, path))?;
    // SAFETY: the descriptor is open for the whole call.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(Failure::Failed(worded(&std::io::Error::last_os_error())));
    }
    Ok(file)
}
