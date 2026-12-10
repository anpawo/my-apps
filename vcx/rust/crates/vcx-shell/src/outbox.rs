//! A draft's Send (`draft.js`): the text leaves through the channel its `via=` names, then, when ticked, the checker
//! watches there for the answer. Each channel is one module filling in `Channel` (`beeper` for the chat apps); a draft
//! no channel serves (a mail, a ticket) is only copied. The ticks used for a person are kept, so the next draft to them
//! starts with the same ones.
//!
//! The page posts `draftState {}`, `draftResolve {id, to, via, chat}` and `draftSend {id, key, person, text, title, to,
//! via, chat, watch, close, session, cwd}`; it hears back `draftState {ticks, sent}`, `draftResolved {id, ok, sendable,
//! error, chat, title, network}` and `draftSent {id, key, ok, error, at, chat, network, watched, watchError}`. The
//! chat is resolved when the block appears; Send then posts to that exact chat id.

mod beeper;

use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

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

/// One way a draft leaves. A new one (mail, say) is a module filling in all of it, added to `channel`.
trait Channel {
    /// The one chat or address `to` (or the exact `chat` id) names, or why none or several fit.
    fn find(&self, to: &str, chat: &str) -> Result<Found, String>;
    fn post(&self, found: &Found, text: &str) -> Result<(), String>;
    /// Has the checker wait for the answer there.
    fn watch(&self, home: &Path, found: &Found, title: &str, session: &str, cwd: &str) -> Result<(), String>;
}

struct Found {
    id: String,
    title: String,
    /// The `via=` word of the app it is on.
    network: String,
}

/// The channel `via` names; `None` when nothing in VCX sends through it, and the sheet is only copied.
fn channel(via: &str, home: &Path) -> Result<Option<Box<dyn Channel>>, String> {
    if beeper::serves(via) {
        return beeper::Beeper::read(home, via).map(|beeper| Some(Box::new(beeper) as Box<dyn Channel>));
    }
    Ok(None)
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

fn field(message: &Value, key: &str) -> String {
    message[key].as_str().unwrap_or_default().trim().to_owned()
}

fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| "No home folder.".to_owned())
}

fn resolve(message: &Value) -> Value {
    let id = message["id"].clone();
    let via = field(message, "via");
    let found = home().and_then(|home| channel(&via, &home));
    match found {
        Ok(None) => json!({"type": "draftResolved", "id": id, "ok": false, "sendable": false, "error": format!("VCX sends nothing through {via}: copy it.")}),
        Ok(Some(channel)) => match channel.find(&field(message, "to"), &field(message, "chat")) {
            Ok(found) => json!({"type": "draftResolved", "id": id, "ok": true, "sendable": true, "chat": found.id, "title": found.title, "network": found.network}),
            Err(error) => json!({"type": "draftResolved", "id": id, "ok": false, "sendable": true, "error": error}),
        },
        Err(error) => json!({"type": "draftResolved", "id": id, "ok": false, "sendable": true, "error": error}),
    }
}

fn send(message: &Value, state: &Path) -> Value {
    let (id, key) = (message["id"].clone(), message["key"].clone());
    let body = message["text"].as_str().unwrap_or_default().trim_end().to_owned();
    let failed = |error: String| json!({"type": "draftSent", "id": id, "key": key, "ok": false, "error": error});
    if body.trim().is_empty() {
        return failed("The draft is empty.".into());
    }
    let via = field(message, "via");
    let home = match home() {
        Ok(home) => home,
        Err(error) => return failed(error),
    };
    let channel = match channel(&via, &home) {
        Ok(Some(channel)) => channel,
        Ok(None) => return failed(format!("VCX sends nothing through {via}.")),
        Err(error) => return failed(error),
    };
    let found = match channel.find(&field(message, "to"), &field(message, "chat")) {
        Ok(found) => found,
        Err(error) => return failed(error),
    };
    if let Err(error) = channel.post(&found, &body) {
        return failed(format!("Not sent: {error}"));
    }
    let at = now_ms();
    let watch = message["watch"].as_bool().unwrap_or(false);
    let watch_error = if watch { channel.watch(&home, &found, &field(message, "title"), &field(message, "session"), &field(message, "cwd")).err() } else { None };
    let watched = watch && watch_error.is_none();
    remember(state, &field(message, "person"), message, &key, json!({"at": at, "chat": found.title, "network": found.network, "watched": watched}));
    json!({"type": "draftSent", "id": id, "key": key, "ok": true, "at": at, "chat": found.title, "network": found.network, "watched": watched, "watchError": watch_error})
}

/// Registers the checker's wait (`place`: its `--chat`, `--mail`… arguments), in the session that wrote the draft,
/// which it resumes on an answer.
fn checker_wait(home: &Path, place: &[&str], who: &str, title: &str, session: &str, cwd: &str) -> Result<(), String> {
    let node = NODE_CANDIDATES.iter().find(|path| Path::new(path).is_file()).ok_or("node is not installed")?;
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
        if let Some(all) = store["sent"].as_object_mut()
            && all.len() > SENT_KEPT
        {
            let mut ages: Vec<(String, i64)> = all.iter().map(|(key, sent)| (key.clone(), sent["at"].as_i64().unwrap_or_default())).collect();
            ages.sort_by_key(|(_, at)| *at);
            for (old, _) in ages.iter().take(all.len() - SENT_KEPT) {
                all.remove(old);
            }
        }
    }
    let _ = fs::create_dir_all(state);
    let _ = fs::write(state.join(STORE_FILE), store.to_string());
}

fn load(state: &Path) -> Value {
    let mut store: Value = fs::read_to_string(state.join(STORE_FILE)).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_else(|| json!({}));
    for part in ["ticks", "sent"] {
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
    fn leaves_a_mail_draft_to_be_copied_since_no_channel_sends_it() {
        let message = json!({"id": "mail:hr@example.com", "to": "hr@example.com", "via": "mail"});

        let answer = resolve(&message);

        assert_eq!((answer["ok"].clone(), answer["sendable"].clone()), (json!(false), json!(false)), "{answer}");
    }

    #[test]
    fn remembers_the_ticks_of_the_last_send_to_a_person() {
        let folder = std::env::temp_dir().join(format!("vcx-outbox-{}", now_ms()));
        let message = json!({"watch": true, "close": false});

        remember(&folder, "teams:mat", &message, &json!("k1"), json!({"at": 1}));
        let state = read_state(&folder);

        assert_eq!(state["ticks"]["teams:mat"], json!({"watch": true, "close": false}));
        assert_eq!(state["sent"]["k1"]["at"], 1);
        let _ = fs::remove_dir_all(folder);
    }
}
