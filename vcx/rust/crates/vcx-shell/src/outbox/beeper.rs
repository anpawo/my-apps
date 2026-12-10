//! A draft sent to a chat app (Teams, WhatsApp, Matrix…) through Beeper Server's local API, its answer watched by the
//! checker on that chat.

use super::{Channel, Draft, Found, checker_wait, curl, encoded};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

/// Under the home folder: where the beeper CLI saved the server's address and token.
const BEEPER_TARGET: &str = ".beeper/targets/background.json";
const BEEPER_DEFAULT_BASE: &str = "http://127.0.0.1:23374";
/// Chats a recipient's name may match before one is picked.
const SEARCH_LIMIT: usize = 20;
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

/// True when `via` names an app Beeper bridges; no `via` at all searches every app.
pub(super) fn serves(via: &str) -> bool {
    via.is_empty() || NETWORKS.iter().any(|(word, _)| word.eq_ignore_ascii_case(via))
}

pub(super) struct Beeper {
    base: String,
    token: String,
    /// The `via=` word, empty for any app.
    via: String,
}

impl Beeper {
    pub(super) fn read(home: &Path, via: &str) -> Result<Self, String> {
        let target: Value = fs::read_to_string(home.join(BEEPER_TARGET)).ok().and_then(|text| serde_json::from_str(&text).ok())
            .ok_or("Beeper Server is not set up on this Mac (no ~/.beeper/targets/background.json).")?;
        let token = target["auth"]["accessToken"].as_str().ok_or("Beeper's saved target has no token.")?.to_owned();
        let base = target["baseURL"].as_str().unwrap_or(BEEPER_DEFAULT_BASE).trim_end_matches('/').to_owned();
        Ok(Self { base, token, via: via.to_lowercase() })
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

    fn send(&self, path: &str, body: &Value) -> Result<Value, String> {
        self.call("POST", path, Some(body))
    }

    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let body = body.map(Value::to_string);
        curl(method, &format!("{}{path}", self.base), &[format!("Authorization: Bearer {}", self.token)], body.as_deref().map(|body| ("application/json", body)))
            .map_err(|error| format!("Beeper Server: {error}"))
    }
}

impl Channel for Beeper {
    fn find(&self, draft: &Draft) -> Result<Found, String> {
        let chat = self.chat(&draft.chat, &draft.to, &self.via)?;
        let id = chat["id"].as_str().unwrap_or_default().to_owned();
        let title = chat["title"].as_str().filter(|title| !title.is_empty()).unwrap_or(&draft.to).to_owned();
        Ok(Found { id, title, network: network_of(&chat).unwrap_or_default() })
    }

    fn post(&self, _draft: &Draft, found: &Found, text: &str) -> Result<String, String> {
        self.send(&format!("/v1/chats/{}/messages", encoded(&found.id)), &json!({"text": text}))?;
        Ok(found.id.clone())
    }

    fn watch(&self, home: &Path, draft: &Draft, found: &Found, place: &str) -> Result<(), String> {
        checker_wait(home, &["--chat", place], &found.title, draft)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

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

        let chat = Beeper::read(&home, "teams").and_then(|beeper| beeper.chat("", "Matthieu Therond", "teams")).unwrap();

        assert!(chat["accountID"].as_str().unwrap().contains("0ede6d96"), "{chat}");
    }
}
