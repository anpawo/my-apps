//! A draft's Send (`draft.js`): the text goes to its person through Beeper Server's local API, then, when ticked, the
//! checker watches that chat for the answer. The ticks used for a person are kept, so the next draft to them starts
//! with the same ones.
//!
//! The page posts `draftState {}`, `draftResolve {id, to, via, chat}` and `draftSend {id, key, person, text, title, to,
//! via, chat, watch, close, session, cwd}`; it hears back `draftState {ticks, sent}`, `draftResolved {id, ok, error,
//! chat, title, network, kind, last}` and `draftSent {id, key, ok, error, at, chat, network, watched, watchError}`.
//! The chat is resolved when the block appears and shown on it; Send then posts to that exact chat id.

use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

const CURL: &str = "/usr/bin/curl";
/// Under the home folder: where the beeper CLI saved the server's address and token.
const BEEPER_TARGET: &str = ".beeper/targets/background.json";
const BEEPER_DEFAULT_BASE: &str = "http://127.0.0.1:23374";
const CURL_TIMEOUT_SECONDS: &str = "20";
/// Chats a recipient's name may match before one is picked.
const SEARCH_LIMIT: usize = 20;
/// Node is not on the app's PATH when it is opened from the Finder.
const NODE_CANDIDATES: [&str; 3] = ["/opt/homebrew/bin/node", "/usr/local/bin/node", "/usr/bin/node"];
/// Under the home folder.
const CHECKER: &str = ".claude/skills/checker/checker.mjs";
/// The checker's own limit on `--name`.
const CHECK_NAME_CHARS: usize = 30;
const STORE_FILE: &str = "drafts.json";
/// Sends remembered, the oldest dropped first.
const SENT_KEPT: usize = 300;
/// A `via=` word and what Beeper's network or account names hold for it.
const NETWORKS: [(&str, &[&str]); 10] = [
    ("teams", &["teams"]),
    ("whatsapp", &["whatsapp"]),
    ("matrix", &["matrix", "hungryserv"]),
    ("instagram", &["instagram"]),
    ("discord", &["discord"]),
    ("linkedin", &["linkedin"]),
    ("sms", &["gmessages", "google messages", "sms"]),
    ("telegram", &["telegram"]),
    ("signal", &["signal"]),
    ("slack", &["slack"]),
];

pub type Emit = Arc<dyn Fn(Value) + Send + Sync>;

static STORE: Mutex<()> = Mutex::new(());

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

fn resolve(message: &Value) -> Value {
    let text = |key: &str| message[key].as_str().unwrap_or_default().trim().to_owned();
    let id = message["id"].clone();
    let found = std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| "No home folder.".to_owned())
        .and_then(|home| Beeper::read(&home)).and_then(|beeper| beeper.chat(&text("chat"), &text("to"), &text("via")));
    match found {
        Ok(chat) => json!({"type": "draftResolved", "id": id, "ok": true, "chat": chat["id"], "title": chat["title"], "network": network_of(&chat),
            "kind": chat["type"], "last": chat["lastActivity"]}),
        Err(error) => json!({"type": "draftResolved", "id": id, "ok": false, "error": error}),
    }
}

fn send(message: &Value, state: &Path) -> Value {
    let text = |key: &str| message[key].as_str().unwrap_or_default().trim().to_owned();
    let (id, key) = (message["id"].clone(), message["key"].clone());
    let body = message["text"].as_str().unwrap_or_default().trim_end().to_owned();
    let failed = |error: String| json!({"type": "draftSent", "id": id, "key": key, "ok": false, "error": error});
    if body.trim().is_empty() {
        return failed("The draft is empty.".into());
    }
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return failed("No home folder.".into()) };
    let beeper = match Beeper::read(&home) {
        Ok(beeper) => beeper,
        Err(error) => return failed(error),
    };
    let chat = match beeper.chat(&text("chat"), &text("to"), &text("via")) {
        Ok(chat) => chat,
        Err(error) => return failed(error),
    };
    let chat_id = chat["id"].as_str().unwrap_or_default().to_owned();
    if let Err(error) = beeper.post(&format!("/v1/chats/{}/messages", encoded(&chat_id)), &json!({"text": body})) {
        return failed(format!("Not sent: {error}"));
    }
    let at = now_ms();
    let chat_title = chat["title"].as_str().unwrap_or(&text("to")).to_owned();
    let network = network_of(&chat).unwrap_or_default();
    let watch = message["watch"].as_bool().unwrap_or(false);
    let watch_error = if watch { arm_watch(&home, &chat_id, &chat_title, &text("title"), &text("session"), &text("cwd")).err() } else { None };
    let watched = watch && watch_error.is_none();
    remember(state, &text("person"), message, &key, json!({"at": at, "chat": chat_title, "network": network, "watched": watched}));
    json!({"type": "draftSent", "id": id, "key": key, "ok": true, "at": at, "chat": chat_title, "network": network, "watched": watched, "watchError": watch_error})
}

struct Beeper {
    base: String,
    token: String,
}

impl Beeper {
    fn read(home: &Path) -> Result<Self, String> {
        let target: Value = fs::read_to_string(home.join(BEEPER_TARGET)).ok().and_then(|text| serde_json::from_str(&text).ok())
            .ok_or("Beeper Server is not set up on this Mac (no ~/.beeper/targets/background.json).")?;
        let token = target["auth"]["accessToken"].as_str().ok_or("Beeper's saved target has no token.")?.to_owned();
        let base = target["baseURL"].as_str().unwrap_or(BEEPER_DEFAULT_BASE).trim_end_matches('/').to_owned();
        Ok(Self { base, token })
    }

    /// The chat the draft goes to: the one its fence names, else the only one of `via`'s app whose title or member
    /// matches `to`. Several, or none, send nothing.
    fn chat(&self, chat: &str, to: &str, via: &str) -> Result<Value, String> {
        if !chat.is_empty() {
            return self.get(&format!("/v1/chats/{}", encoded(chat)));
        }
        if to.is_empty() {
            return Err("The draft names no recipient: its fence needs to=\"<name>\".".into());
        }
        let found = self.get(&format!("/v1/chats/search?query={}&limit={SEARCH_LIMIT}", encoded(to)))?;
        let items = found["items"].as_array().or_else(|| found.as_array()).cloned().unwrap_or_default();
        pick(items, to, via)
    }

    fn get(&self, path: &str) -> Result<Value, String> {
        self.call("GET", path, None)
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        self.call("POST", path, Some(body))
    }

    /// The token and body go to curl on its standard input, never on its command line, where `ps` shows them.
    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let mut config = format!("url = \"{}{}\"\nrequest = \"{method}\"\nheader = \"Authorization: Bearer {}\"\n", quoted(&self.base), quoted(path), quoted(&self.token));
        if let Some(body) = body {
            config.push_str(&format!("header = \"Content-Type: application/json\"\ndata-binary = \"{}\"\n", quoted(&body.to_string())));
        }
        let mut child = Command::new(CURL).args(["-sS", "--fail-with-body", "--max-time", CURL_TIMEOUT_SECONDS, "-K", "-"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|error| format!("curl: {error}"))?;
        child.stdin.take().ok_or("curl took no input")?.write_all(config.as_bytes()).map_err(|error| format!("curl: {error}"))?;
        let output = child.wait_with_output().map_err(|error| format!("curl: {error}"))?;
        let out = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !output.status.success() {
            let said = if out.is_empty() { String::from_utf8_lossy(&output.stderr).trim().to_owned() } else { out };
            return Err(format!("Beeper Server: {said}"));
        }
        Ok(serde_json::from_str(&out).unwrap_or(Value::Null))
    }
}

/// The chat named exactly `to`, else the one-to-one chats `to` matches, on `via`'s app. When they all belong to one
/// person (the same title on two accounts, as Mat on S14's and Epitech's Teams), the most recently active one wins;
/// two different people, or none, send nothing.
fn pick(items: Vec<Value>, to: &str, via: &str) -> Result<Value, String> {
    let wanted = to.to_lowercase();
    let title = |chat: &Value| chat["title"].as_str().unwrap_or_default().to_owned();
    let on_app: Vec<Value> = items.into_iter()
        .filter(|chat| (via.is_empty() || network_of(chat).as_deref() == Some(&via.to_lowercase())) && chat["isReadOnly"] != json!(true))
        .collect();
    let named: Vec<&Value> = on_app.iter().filter(|chat| title(chat).to_lowercase() == wanted).collect();
    let single: Vec<&Value> = on_app.iter().filter(|chat| chat["type"].as_str() == Some("single")).collect();
    let candidates = if named.is_empty() { single } else { named };
    let mut people: Vec<String> = candidates.iter().map(|chat| title(chat)).collect();
    people.sort();
    people.dedup();
    let app = if via.is_empty() { String::new() } else { format!(" on {via}") };
    match people.len() {
        1 => Ok(candidates.into_iter().max_by_key(|chat| chat["lastActivity"].as_str().unwrap_or_default().to_owned()).cloned().unwrap_or_default()),
        0 if on_app.len() == 1 => Ok(on_app[0].clone()),
        0 if on_app.is_empty() => Err(format!("No chat with {to}{app} in Beeper.")),
        _ => {
            let titles: Vec<String> = if people.is_empty() { on_app.iter().map(title).collect() } else { people };
            Err(format!("{to}{app} fits {} chats ({}): the draft's fence needs the full name or chat=<Beeper chat id>.", titles.len(), titles.join(", ")))
        }
    }
}

/// Which `via=` word a Beeper chat is on, from its network and account names.
fn network_of(chat: &Value) -> Option<String> {
    let names = format!("{} {}", chat["network"].as_str().unwrap_or_default(), chat["accountID"].as_str().unwrap_or_default()).to_lowercase();
    NETWORKS.iter().find(|(_, marks)| marks.iter().any(|mark| names.contains(mark))).map(|(word, _)| (*word).to_owned())
}

/// Registers the checker's wait on the chat, in the session that wrote the draft, which it resumes on an answer.
fn arm_watch(home: &Path, chat: &str, who: &str, title: &str, session: &str, cwd: &str) -> Result<(), String> {
    let node = NODE_CANDIDATES.iter().find(|path| Path::new(path).is_file()).ok_or("node is not installed")?;
    let name: String = (if title.is_empty() { who } else { title }).chars().take(CHECK_NAME_CHARS).collect();
    let what = format!("{who}'s answer to the draft \"{title}\" Marius sent from VCX");
    let next = format!("Read {who}'s answer to \"{title}\" in that chat and carry on the task the draft was about.");
    let mut command = Command::new(node);
    command.arg(home.join(CHECKER)).args(["add", "--chat", chat, "--name", &name, "--who", who, "--what", &what, "--next", &next]);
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

/// A value inside a curl config's double quotes.
fn quoted(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
}

fn encoded(text: &str) -> String {
    text.bytes().map(|byte| match byte {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (byte as char).to_string(),
        other => format!("%{other:02X}"),
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(title: &str, kind: &str, account: &str) -> Value {
        json!({"id": format!("!{title}:{account}"), "title": title, "type": kind, "network": "bridgev2", "accountID": account})
    }

    #[test]
    fn picks_the_most_recent_chat_of_one_person_on_the_named_app() {
        let mut old = chat("Matthieu Therond", "single", "sh-teams_8:epitech");
        old["lastActivity"] = json!("2026-09-21T11:47:05Z");
        let mut recent = chat("Matthieu Therond", "single", "sh-teams_8:s14");
        recent["lastActivity"] = json!("2026-12-10T16:46:54Z");
        let items = vec![old, recent, chat("Matthieu Therond", "single", "sh-matrix_x"), chat("Matthieu Therond, Basile", "group", "sh-teams_8:s14")];

        let picked = pick(items, "Mat", "teams").unwrap();

        assert_eq!(picked["id"], "!Matthieu Therond:sh-teams_8:s14");
    }

    #[test]
    fn refuses_a_name_that_fits_two_people() {
        let items = vec![chat("Matthieu Therond", "single", "sh-teams_8"), chat("Mathis Rapaccioli", "single", "sh-teams_8")];

        let refused = pick(items, "Mat", "teams").unwrap_err();

        assert!(refused.contains("fits 2 chats (Mathis Rapaccioli, Matthieu Therond)"), "{refused}");
    }

    #[test]
    fn takes_a_group_by_its_exact_title() {
        let items = vec![chat("EIP", "group", "sh-whatsapp_1"), chat("Hippolyte Lefer", "single", "sh-whatsapp_1")];

        let picked = pick(items, "eip", "whatsapp").unwrap();

        assert_eq!(picked["title"], "EIP");
    }

    #[test]
    fn names_the_app_of_a_beeper_chat() {
        assert_eq!(network_of(&chat("A", "single", "sh-teams_8:orgid")).as_deref(), Some("teams"));
        assert_eq!(network_of(&chat("A", "single", "sh-matrix_@m:scient.io")).as_deref(), Some("matrix"));
    }

    /// Reads his live Beeper Server; sends nothing. `cargo test -p vcx-shell --lib outbox -- --ignored`.
    #[test]
    #[ignore = "reads the live Beeper Server"]
    fn finds_mats_current_teams_chat_on_the_live_server() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());

        let chat = Beeper::read(&home).and_then(|beeper| beeper.chat("", "Matthieu Therond", "teams")).unwrap();

        assert!(chat["accountID"].as_str().unwrap().contains("0ede6d96"), "{chat}");
    }

    #[test]
    fn keeps_quotes_and_line_breaks_inside_a_curl_config_value() {
        assert_eq!(quoted("a \"b\"\n\\c"), "a \\\"b\\\"\\n\\\\c");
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
