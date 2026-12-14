//! A draft's Send (`draft.js`): the text leaves through the channel its `via=` names, then, when ticked, the checker
//! watches there for the answer. Each channel is one module filling in `Channel` (`beeper` for the chat apps); a draft
//! no channel serves (a mail, a ticket) is only copied. The ticks used for a person are kept, so the next draft to them
//! starts with the same ones.
//!
//! The page posts `draftState {}`, `draftResolve {id, to, via, chat}` and `draftSend {id, key, originalKey, person, text, title, to,
//! via, chat, watch, close, session, cwd}`; it hears back `draftState {ticks, sent}`, `draftResolved {id, ok, sendable,
//! error, chat, title, network}` and `draftSent {id, key, ok, error, at, chat, network, watched, watchError}`. The
//! chat is resolved when the block appears; Send then posts to that exact chat id.

mod beeper;
mod mail;
mod mo;

use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
use vcx_config::Provider;

const CURL: &str = "/usr/bin/curl";
const CURL_TIMEOUT_SECONDS: &str = "20";
/// Node is not on the app's PATH when it is opened from the Finder.
const NODE_CANDIDATES: [&str; 3] = ["/opt/homebrew/bin/node", "/usr/local/bin/node", "/usr/bin/node"];
/// Under the home folder.
const CHECKER: &str = ".claude/skills/checker/checker.mjs";
/// The checker's own limit on `--name`.
const CHECK_NAME_CHARS: usize = 30;
const STORE_FILE: &str = "drafts.json";
/// Sends remembered, the oldest dropped first.
const SENT_KEPT: usize = 300;

pub type Emit = Arc<dyn Fn(Value) + Send + Sync>;

static STORE: Mutex<()> = Mutex::new(());

/// One way a draft leaves. A new one is a module filling in all of it, added to `channel`.
trait Channel {
    /// The one chat or mailbox the draft goes to, or why none or several fit.
    fn find(&self, draft: &Draft) -> Result<Found, String>;
    /// Sends `text`; gives back where the answer will come (a chat, a mail thread) for `watch`.
    fn post(&self, draft: &Draft, found: &Found, text: &str) -> Result<String, String>;
    /// Has the checker wait for the answer at `place`.
    fn watch(&self, home: &Path, draft: &Draft, found: &Found, place: &str) -> Result<(), String>;
}

struct Found {
    /// The chat id, or the mailbox it is sent from.
    id: String,
    /// Who gets it, as shown on the block.
    title: String,
    /// The `via=` word of the app it is on.
    network: String,
}

/// A draft's fence fields, and on a send the session that wrote it.
#[derive(Default)]
struct Draft {
    to: String,
    cc: String,
    via: String,
    chat: String,
    from: String,
    subject: String,
    reply: String,
    title: String,
    session: String,
    cwd: String,
}

impl Draft {
    fn of(message: &Value) -> Self {
        let field = |key: &str| message[key].as_str().unwrap_or_default().trim().to_owned();
        Self { to: field("to"), cc: field("cc"), via: field("via").to_lowercase(), chat: field("chat"), from: field("from"), subject: field("subject"), reply: field("reply"),
            title: field("title"), session: field("session"), cwd: field("cwd") }
    }
}

/// The channel `via` names; `None` when nothing in VCX sends through it, and the sheet is only copied.
fn channel(via: &str, home: &Path) -> Result<Option<Box<dyn Channel>>, String> {
    if beeper::serves(via) {
        return beeper::Beeper::read(home, via).map(|beeper| Some(Box::new(beeper) as Box<dyn Channel>));
    }
    Ok(mail::channel(via, home))
}

/// Serves `draftState`, `draftResolve` and `draftSend` off the main thread; `state` is the app's state folder.
pub fn handle(message: Value, state: PathBuf, emit: Emit) {
    thread::spawn(move || {
        let reply = match message["type"].as_str() {
            Some("draftState") => Some(read_state(&state)),
            Some("draftResolve") => Some(resolve(&message)),
            Some("draftSend") => Some(send(&message, &state)),
            _ => None,
        };
        if let Some(reply) = reply {
            emit(reply);
        }
    });
}

fn read_state(state: &Path) -> Value {
    let _held = STORE.lock();
    let store = load(state);
    json!({"type": "draftState", "ticks": store["ticks"], "sent": store["sent"]})
}

fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| "No home folder.".to_owned())
}

fn resolve(message: &Value) -> Value {
    let id = message["id"].clone();
    let draft = Draft::of(message);
    let refused = |error: String, sendable: bool| json!({"type": "draftResolved", "id": id, "ok": false, "sendable": sendable, "error": error});
    match home().and_then(|home| channel(&draft.via, &home)) {
        Ok(None) => refused(format!("VCX sends nothing through {}: copy it.", draft.via), false),
        Ok(Some(channel)) => match channel.find(&draft) {
            Ok(found) => json!({"type": "draftResolved", "id": id, "ok": true, "sendable": true, "chat": found.id, "title": found.title, "network": found.network}),
            Err(error) => refused(error, true),
        },
        Err(error) => refused(error, true),
    }
}

fn send(message: &Value, state: &Path) -> Value {
    let (id, key) = (message["id"].clone(), message["key"].clone());
    let body = message["text"].as_str().unwrap_or_default().trim_end().to_owned();
    let failed = |error: String| json!({"type": "draftSent", "id": id, "key": key, "ok": false, "error": error});
    if body.trim().is_empty() {
        return failed("The draft is empty.".into());
    }
    let draft = Draft::of(message);
    // A draft the agent marked send=now goes once: a page drawn again (a reload, a resumed session) never sends it twice.
    let auto = message["auto"].as_bool().unwrap_or(false);
    if auto && !claim(state, &key) {
        return failed("Already sent once without a click: click Send to send it again.".into());
    }
    let home = match home() {
        Ok(home) => home,
        Err(error) => return failed(error),
    };
    let channel = match channel(&draft.via, &home) {
        Ok(Some(channel)) => channel,
        Ok(None) => return failed(format!("VCX sends nothing through {}.", draft.via)),
        Err(error) => return failed(error),
    };
    let found = match channel.find(&draft) {
        Ok(found) => found,
        Err(error) => return failed(error),
    };
    let place = match channel.post(&draft, &found, &body) {
        Ok(place) => place,
        Err(error) => return failed(format!("Not sent: {error}")),
    };
    let at = now_ms();
    let watch = message["watch"].as_bool().unwrap_or(false);
    let watch_error = if watch { channel.watch(&home, &draft, &found, &place).err() } else { None };
    let watched = watch && watch_error.is_none();
    // The fence's own watch= and close= do not become his ticks for that person.
    let person = if auto { "" } else { message["person"].as_str().unwrap_or_default() };
    remember(state, person, message, &key, json!({"at": at, "chat": found.title, "network": found.network, "watched": watched, "watchError": watch_error}));
    json!({"type": "draftSent", "id": id, "key": key, "ok": true, "at": at, "chat": found.title, "network": found.network, "watched": watched, "watchError": watch_error})
}

/// One HTTP call. The token and body go to curl on its standard input, never on its command line, where `ps` shows
/// them. `body` is its content type and text.
fn curl(method: &str, url: &str, headers: &[String], body: Option<(&str, &str)>) -> Result<Value, String> {
    let mut config = format!("url = \"{}\"\nrequest = \"{method}\"\n", quoted(url));
    for header in headers {
        config.push_str(&format!("header = \"{}\"\n", quoted(header)));
    }
    if let Some((kind, text)) = body {
        config.push_str(&format!("header = \"Content-Type: {kind}\"\ndata-binary = \"{}\"\n", quoted(text)));
    }
    let mut child = Command::new(CURL).args(["-sS", "--fail-with-body", "--max-time", CURL_TIMEOUT_SECONDS, "-K", "-"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|error| format!("curl: {error}"))?;
    child.stdin.take().ok_or("curl took no input")?.write_all(config.as_bytes()).map_err(|error| format!("curl: {error}"))?;
    let output = child.wait_with_output().map_err(|error| format!("curl: {error}"))?;
    let out = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !output.status.success() {
        return Err(if out.is_empty() { String::from_utf8_lossy(&output.stderr).trim().to_owned() } else { out });
    }
    Ok(serde_json::from_str(&out).unwrap_or(Value::Null))
}

pub(crate) fn node() -> Result<&'static str, String> {
    NODE_CANDIDATES.iter().copied().find(|path| Path::new(path).is_file()).ok_or_else(|| "node is not installed".to_owned())
}

/// A URL's path or form value, percent-encoded.
fn encoded(text: &str) -> String {
    text.bytes().map(|byte| match byte {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (byte as char).to_string(),
        other => format!("%{other:02X}"),
    }).collect()
}

/// A value inside a curl config's double quotes.
fn quoted(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
}

/// Registers the checker's wait (`place`: its `--chat`, `--mail-query`… arguments), in the session that wrote the
/// draft, which it resumes on an answer.
fn checker_wait(home: &Path, place: &[&str], who: &str, draft: &Draft) -> Result<(), String> {
    let (title, session, cwd) = (draft.title.as_str(), Provider::session_id(&draft.session), draft.cwd.as_str());
    let node = node()?;
    let name: String = (if title.is_empty() { who } else { title }).chars().take(CHECK_NAME_CHARS).collect();
    let what = format!("{who}'s answer to the draft \"{title}\" Marius sent from VCX");
    let next = format!("Read {who}'s answer to \"{title}\" and carry on the task the draft was about.");
    let mut command = Command::new(node);
    command.arg(home.join(CHECKER)).arg("add").args(place).args(["--name", &name, "--who", who, "--what", &what, "--next", &next]);
    if !session.is_empty() {
        command.args(["--session", session]);
    }
    if !cwd.is_empty() && Path::new(cwd).is_dir() {
        command.args(["--dir", cwd]).current_dir(cwd);
    }
    let output = command.stdin(Stdio::null()).output().map_err(|error| format!("checker: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let said = [&output.stderr, &output.stdout].iter().map(|bytes| String::from_utf8_lossy(bytes).trim().to_owned()).find(|text| !text.is_empty());
    Err(format!("Not watched: {}", said.unwrap_or_else(|| "the checker failed".into())))
}

fn remember(state: &Path, person: &str, message: &Value, key: &Value, sent: Value) {
    let _held = STORE.lock();
    let mut store = load(state);
    if !person.is_empty() {
        store["ticks"][person] = json!({"watch": message["watch"].as_bool().unwrap_or(false), "close": message["close"].as_bool().unwrap_or(false)});
    }
    if let Some(key) = key.as_str().filter(|key| !key.is_empty()) {
        store["sent"][key] = sent;
        if let Some(original) = message["originalKey"].as_str() {
            store["sent"][key]["originalKey"] = json!(original);
        }
        prune(&mut store["sent"]);
    }
    save(state, &store);
}

/// Marks `key` as sent without a click; false when it already was.
fn claim(state: &Path, key: &Value) -> bool {
    let _held = STORE.lock();
    let mut store = load(state);
    let Some(key) = key.as_str().filter(|key| !key.is_empty()) else { return false };
    if store["auto"].get(key).is_some() {
        return false;
    }
    store["auto"][key] = json!({"at": now_ms()});
    prune(&mut store["auto"]);
    save(state, &store);
    true
}

/// Keeps the newest `SENT_KEPT` entries of a `{key: {at}}` map.
fn prune(entries: &mut Value) {
    let Some(all) = entries.as_object_mut().filter(|all| all.len() > SENT_KEPT) else { return };
    let mut ages: Vec<(String, i64)> = all.iter().map(|(key, entry)| (key.clone(), entry["at"].as_i64().unwrap_or_default())).collect();
    ages.sort_by_key(|(_, at)| *at);
    for (old, _) in ages.iter().take(all.len() - SENT_KEPT) {
        all.remove(old);
    }
}

fn save(state: &Path, store: &Value) {
    let _ = fs::create_dir_all(state);
    let _ = fs::write(state.join(STORE_FILE), store.to_string());
}

fn load(state: &Path) -> Value {
    let mut store: Value = fs::read_to_string(state.join(STORE_FILE)).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_else(|| json!({}));
    for part in ["ticks", "sent", "auto"] {
        if !store[part].is_object() {
            store[part] = json!({});
        }
    }
    store
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_a_draft_to_be_copied_when_no_channel_sends_through_its_app() {
        let message = json!({"id": "jira:ops", "to": "ops", "via": "jira"});

        let answer = resolve(&message);

        assert_eq!((answer["ok"].clone(), answer["sendable"].clone()), (json!(false), json!(false)), "{answer}");
    }

    #[test]
    fn keeps_quotes_and_line_breaks_inside_a_curl_config_value() {
        assert_eq!(quoted("a \"b\"\n\\c"), "a \\\"b\\\"\\n\\\\c");
    }

    #[test]
    fn remembers_the_ticks_of_the_last_send_to_a_person() {
        let folder = std::env::temp_dir().join(format!("vcx-outbox-{}", now_ms()));
        let message = json!({"watch": true, "close": false, "originalKey": "before"});

        remember(&folder, "teams:mat", &message, &json!("k1"), json!({"at": 1}));
        let state = read_state(&folder);

        assert_eq!(state["ticks"]["teams:mat"], json!({"watch": true, "close": false}));
        assert_eq!(state["sent"]["k1"]["at"], 1);
        assert_eq!(state["sent"]["k1"]["originalKey"], "before");
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn sends_a_draft_without_a_click_only_once() {
        let folder = std::env::temp_dir().join(format!("vcx-outbox-auto-{}", now_ms()));
        let message = json!({"type": "draftSend", "id": "k", "key": "k", "auto": true, "text": "salut", "via": "jira", "to": "ops"});

        let first = send(&message, &folder);
        let again = send(&message, &folder);

        assert!(first["error"].as_str().is_some_and(|error| error.contains("sends nothing through jira")), "{first}");
        assert!(again["error"].as_str().is_some_and(|error| error.starts_with("Already sent once")), "{again}");
        let _ = fs::remove_dir_all(folder);
    }
}
