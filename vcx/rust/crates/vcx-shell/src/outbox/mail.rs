//! A draft sent as a mail: `via=gmail` from his Gmail boxes over the Gmail API (the keychain's tokens, as my-mail's
//! `mailbox.mjs`), `via=outlook` from his Epitech box through Epitech's `send.mjs`. The fence gives `to=` (addresses,
//! comma separated), `subject=`, and may give `cc=`, `from=` (which box) and `reply=` (a Gmail thread id, or the Message-ID
//! an Outlook mail answers). The checker then waits for a mail from the recipients.

use super::{Channel, Draft, Found, checker_wait, curl, encoded, mo, node, now_ms};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const SECURITY: &str = "/usr/bin/security";
/// The keychain item my-mail keeps his Gmail apps' refresh tokens in.
const GMAIL_KEYCHAIN: [&str; 6] = ["find-generic-password", "-s", "com.mr.gmail", "-a", "tokens", "-w"];
/// A keychain read can wait behind an Allow dialog: past this, it is given up.
const KEYCHAIN_WAIT: Duration = Duration::from_secs(5);
const KEYCHAIN_POLL: Duration = Duration::from_millis(50);
const GOOGLE_TOKEN: &str = "https://oauth2.googleapis.com/token";
const GMAIL_API: &str = "https://gmail.googleapis.com/gmail/v1/users/me";
/// Under the home folder: Epitech's SMTP sender, its token minted from his Firefox session.
const OUTLOOK_SENDER: &str = "self/epitech/scanner/send.mjs";
const OUTLOOK_BOX: &str = "me@example.com";
/// The checker's name for the Epitech box.
const OUTLOOK_CHECKER_BOX: &str = "epitech";
/// Base64 lines in a mail body stay under the 78 characters RFC 5322 allows.
const BASE64_LINE: usize = 76;
const ADDRESSES_WANTED: &str = "A mail's fence needs to=\"<address>\" (several: comma separated), cc= the same way.";

pub(super) fn channel(via: &str, home: &Path) -> Option<Box<dyn Channel>> {
    match via {
        "gmail" | "mail" => Some(Box::new(Gmail)),
        "outlook" => Some(Box::new(Outlook { home: home.to_owned() })),
        "mo" => Some(Box::new(mo::Mo { home: home.to_owned() })),
        _ => None,
    }
}

struct Gmail;

impl Channel for Gmail {
    fn find(&self, draft: &Draft) -> Result<Found, String> {
        let title = shown(&recipients(draft)?, &split_addresses(&draft.cc)?);
        let (_, address) = gmail_box(&draft.from)?;
        Ok(Found { id: address, title, network: "gmail".into() })
    }

    fn post(&self, draft: &Draft, found: &Found, text: &str) -> Result<String, String> {
        let (token, _) = gmail_box(&found.id)?;
        let auth = [format!("Authorization: Bearer {token}")];
        let mut subject = draft.subject.clone();
        let mut threading = Vec::new();
        if !draft.reply.is_empty() {
            let path = format!("{GMAIL_API}/threads/{}?format=metadata&metadataHeaders=Message-ID&metadataHeaders=Subject", encoded(&draft.reply));
            let thread = curl("GET", &path, &auth, None).map_err(|error| format!("Gmail: no thread {}: {error}", draft.reply))?;
            let last = thread["messages"].as_array().and_then(|messages| messages.last()).cloned().unwrap_or_default();
            let id = header(&last, "Message-ID");
            if !id.is_empty() {
                threading.push(format!("In-Reply-To: {id}"));
                threading.push(format!("References: {id}"));
            }
            if subject.is_empty() {
                let theirs = header(&last, "Subject");
                subject = if theirs.to_lowercase().starts_with("re:") { theirs } else { format!("Re: {theirs}") };
            }
        }
        let raw = URL_SAFE_NO_PAD.encode(message(&recipients(draft)?, &split_addresses(&draft.cc)?, &subject, &threading, text));
        let mut body = json!({"raw": raw});
        if !draft.reply.is_empty() {
            body["threadId"] = json!(draft.reply);
        }
        let sent = curl("POST", &format!("{GMAIL_API}/messages/send"), &auth, Some(("application/json", &body.to_string()))).map_err(|error| format!("Gmail: {error}"))?;
        Ok(sent["threadId"].as_str().unwrap_or_default().to_owned())
    }

    fn watch(&self, home: &Path, draft: &Draft, found: &Found, _place: &str) -> Result<(), String> {
        let query = from_query(&recipients(draft)?);
        checker_wait(home, &["--mail-query", &query], &found.title, draft)
    }
}

struct Outlook {
    home: PathBuf,
}

impl Channel for Outlook {
    fn find(&self, draft: &Draft) -> Result<Found, String> {
        let title = shown(&recipients(draft)?, &split_addresses(&draft.cc)?);
        if !draft.from.is_empty() && !draft.from.eq_ignore_ascii_case(OUTLOOK_BOX) {
            return Err(format!("Outlook sends only from {OUTLOOK_BOX}."));
        }
        if !self.home.join(OUTLOOK_SENDER).is_file() {
            return Err(format!("No Outlook sender at ~/{OUTLOOK_SENDER}."));
        }
        Ok(Found { id: OUTLOOK_BOX.into(), title, network: "outlook".into() })
    }

    fn post(&self, draft: &Draft, _found: &Found, text: &str) -> Result<String, String> {
        if draft.subject.is_empty() {
            return Err("An Outlook mail's fence needs subject=\"…\", a reply's too.".into());
        }
        let mut letter = json!({"to": recipients(draft)?, "cc": split_addresses(&draft.cc)?, "subject": one_line(&draft.subject), "body": text});
        if !draft.reply.is_empty() {
            letter["inReplyTo"] = json!(one_line(&draft.reply));
        }
        let file = std::env::temp_dir().join(format!("vcx-mail-{}.json", now_ms()));
        fs::write(&file, letter.to_string()).map_err(|error| format!("Outlook: {error}"))?;
        let output = Command::new(node()?).arg(self.home.join(OUTLOOK_SENDER)).arg(&file).stdin(Stdio::null()).output();
        let _ = fs::remove_file(&file);
        let output = output.map_err(|error| format!("Outlook: {error}"))?;
        if !output.status.success() {
            return Err(format!("Outlook: {}", String::from_utf8_lossy(&output.stderr).trim()));
        }
        Ok(String::new())
    }

    fn watch(&self, home: &Path, draft: &Draft, found: &Found, _place: &str) -> Result<(), String> {
        let query = format!("{OUTLOOK_CHECKER_BOX}:{}", from_query(&recipients(draft)?));
        checker_wait(home, &["--outlook-query", &query], &found.title, draft)
    }
}

/// The fence's addresses; a mail with none, or new with no subject, sends nothing.
pub(super) fn recipients(draft: &Draft) -> Result<Vec<String>, String> {
    let to = split_addresses(&draft.to)?;
    if to.is_empty() {
        return Err(ADDRESSES_WANTED.into());
    }
    if draft.subject.is_empty() && draft.reply.is_empty() {
        return Err("A new mail's fence needs subject=\"…\".".into());
    }
    Ok(to)
}

pub(super) fn split_addresses(list: &str) -> Result<Vec<String>, String> {
    let all: Vec<String> = list.split([',', ';']).map(|part| one_line(part.trim())).filter(|part| !part.is_empty()).collect();
    if all.iter().any(|part| !part.contains('@')) { Err(ADDRESSES_WANTED.into()) } else { Ok(all) }
}

/// Who gets it, as the block shows: `a@b.c, cc d@e.f`.
pub(super) fn shown(to: &[String], cc: &[String]) -> String {
    if cc.is_empty() { to.join(", ") } else { format!("{}, cc {}", to.join(", "), cc.join(", ")) }
}

/// The bare address of `Name <address>`.
fn address(recipient: &str) -> &str {
    recipient.rsplit_once('<').map_or(recipient, |(_, rest)| rest.trim_end_matches('>')).trim()
}

fn from_query(to: &[String]) -> String {
    to.iter().map(|recipient| format!("from:{}", address(recipient))).collect::<Vec<_>>().join(" OR ")
}

/// A header value never carries a line break, which would start a header of its own.
fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

/// The mail as RFC 5322 text. No `From:`: Gmail writes his own name and address, as when he sends it himself.
fn message(to: &[String], cc: &[String], subject: &str, threading: &[String], text: &str) -> String {
    let subject = one_line(subject);
    let subject = if subject.is_ascii() { subject } else { format!("=?UTF-8?B?{}?=", STANDARD.encode(subject)) };
    let body = STANDARD.encode(text.replace("\r\n", "\n").replace('\n', "\r\n"));
    let lines: Vec<&str> = body.as_bytes().chunks(BASE64_LINE).map(|chunk| std::str::from_utf8(chunk).unwrap_or_default()).collect();
    let mut head = vec![format!("To: {}", to.join(", ")), format!("Subject: {subject}")];
    if !cc.is_empty() {
        head.push(format!("Cc: {}", cc.join(", ")));
    }
    head.extend(threading.iter().map(|line| one_line(line)));
    head.extend(["MIME-Version: 1.0".into(), "Content-Type: text/plain; charset=UTF-8".into(), "Content-Transfer-Encoding: base64".into()]);
    format!("{}\r\n\r\n{}\r\n", head.join("\r\n"), lines.join("\r\n"))
}

fn header(message: &Value, name: &str) -> String {
    message["payload"]["headers"].as_array().into_iter().flatten()
        .find(|header| header["name"].as_str().is_some_and(|key| key.eq_ignore_ascii_case(name)))
        .and_then(|header| header["value"].as_str()).unwrap_or_default().to_owned()
}

/// An access token and the address of the Gmail box `from` names, the first one when it names none.
fn gmail_box(from: &str) -> Result<(String, String), String> {
    let tokens = keychain()?;
    let list = tokens.as_array().cloned().unwrap_or_else(|| vec![tokens.clone()]);
    let first = list.first().cloned().unwrap_or_default();
    for entry in &list {
        let field = |key: &str| entry[key].as_str().or_else(|| first[key].as_str()).unwrap_or_default().to_owned();
        let form = [("client_id", field("client_id")), ("client_secret", field("client_secret")), ("refresh_token", field("refresh_token")), ("grant_type", "refresh_token".into())]
            .iter().map(|(key, value)| format!("{key}={}", encoded(value))).collect::<Vec<_>>().join("&");
        let Ok(granted) = curl("POST", GOOGLE_TOKEN, &[], Some(("application/x-www-form-urlencoded", &form))) else { continue };
        let Some(token) = granted["access_token"].as_str().map(str::to_owned) else { continue };
        let profile = curl("GET", &format!("{GMAIL_API}/profile"), &[format!("Authorization: Bearer {token}")], None).map_err(|error| format!("Gmail: {error}"))?;
        let address = profile["emailAddress"].as_str().unwrap_or_default().to_owned();
        if from.is_empty() || address.eq_ignore_ascii_case(from) {
            return Ok((token, address));
        }
    }
    Err(if from.is_empty() { "No Gmail box answers with the keychain's tokens.".into() } else { format!("No Gmail box {from} in the keychain.") })
}

fn keychain() -> Result<Value, String> {
    let mut child = Command::new(SECURITY).args(GMAIL_KEYCHAIN).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
        .map_err(|error| format!("keychain: {error}"))?;
    let until = Instant::now() + KEYCHAIN_WAIT;
    while child.try_wait().map_err(|error| format!("keychain: {error}"))?.is_none() {
        if Instant::now() > until {
            let _ = child.kill();
            return Err("The keychain did not answer: an Allow dialog may be open.".into());
        }
        thread::sleep(KEYCHAIN_POLL);
    }
    let mut out = String::new();
    child.stdout.take().ok_or("keychain gave nothing")?.read_to_string(&mut out).map_err(|error| format!("keychain: {error}"))?;
    serde_json::from_str(out.trim()).map_err(|_| "The keychain's Gmail tokens are not JSON.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(to: &str, subject: &str) -> Draft {
        Draft { to: to.into(), via: "gmail".into(), subject: subject.into(), ..Draft::default() }
    }

    #[test]
    fn refuses_a_new_mail_with_no_subject_or_no_address() {
        assert!(recipients(&draft("hr@example.com", "")).unwrap_err().contains("subject"));
        assert!(recipients(&draft("Sam", "RIB")).unwrap_err().contains("address"));
    }

    #[test]
    fn watches_a_mail_from_each_recipient() {
        let to = recipients(&draft("RH <hr@example.com>, sam@example.com", "RIB")).unwrap();

        assert_eq!(from_query(&to), "from:hr@example.com OR from:sam@example.com");
    }

    #[test]
    fn copies_and_shows_the_people_in_cc() {
        let (to, cc) = (split_addresses("hr@example.com").unwrap(), split_addresses("sam@example.com").unwrap());

        let text = message(&to, &cc, "RIB", &[], "x");

        assert!(text.contains("\r\nCc: sam@example.com\r\n"), "{text}");
        assert_eq!(shown(&to, &cc), "hr@example.com, cc sam@example.com");
    }

    #[test]
    fn writes_a_mail_whose_header_no_line_break_can_split() {
        let text = message(&["hr@example.com".into()], &[], "RIB\r\nBcc: x@y.z", &[], "bonjour");

        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        assert!(head.contains("Subject: RIB  Bcc: x@y.z") && !head.contains("\r\nBcc:") && !head.contains("From:"), "{head}");
        assert_eq!(STANDARD.decode(body.trim()).unwrap(), b"bonjour");
    }

    #[test]
    fn encodes_an_accented_subject() {
        let text = message(&["hr@example.com".into()], &[], "Relevé", &[], "x");

        assert!(text.contains("Subject: =?UTF-8?B?UmVsZXbDqQ==?="), "{text}");
    }

    /// Reads his live Gmail token and profile; sends nothing. `cargo test -p vcx-shell --lib mail -- --ignored`.
    #[test]
    #[ignore = "reads the keychain and Gmail"]
    fn finds_his_first_gmail_box_from_the_keychain() {
        let found = Gmail.find(&draft("hr@example.com", "RIB")).unwrap();

        assert!(found.id.ends_with("@gmail.com"), "{}", found.id);
    }

    /// Sends a real mail from his first Gmail box to `VCX_SEND_TEST_TO`; nothing without it.
    /// `VCX_SEND_TEST_TO=<address> cargo test -p vcx-shell --lib sends_a_real_mail -- --ignored`.
    #[test]
    #[ignore = "sends a real mail"]
    fn sends_a_real_mail_to_the_test_address() {
        let Ok(to) = std::env::var("VCX_SEND_TEST_TO") else { return };
        let draft = draft(&to, "VCX draft send test");
        let found = Gmail.find(&draft).unwrap();

        let thread = Gmail.post(&draft, &found, "Sent by VCX's draft Send, as a test.\nSecond line, é à ç.").unwrap();

        assert!(!thread.is_empty(), "Gmail gave no thread id");
        println!("thread {thread} from {}", found.id);
    }
}
