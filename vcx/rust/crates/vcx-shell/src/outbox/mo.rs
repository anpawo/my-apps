//! A draft sent from S14's shared Middle Office box (`via=mo`), through s14's `mail_send.py`, which uses the Outlook
//! web session of mo@ in his Firefox. With `reply=<Message-ID>` the mail answers everybody on that one; the block then
//! shows all who get it, not only the fence's addresses. The checker waits for a mail of the same subject.

use super::mail::{recipients, shown, split_addresses};
use super::{Channel, Draft, Found, checker_wait};
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const MO_BOX: &str = "mo@s14capital.com";
/// Under the home folder.
const PYTHON: &str = "self/s14/.venv/bin/python";
const SENDER: &str = "self/s14/mo-mail/mail_send.py";
const ANSWERS: &str = "self/s14/tools/mo-watch/reply_since.py";
/// Mails the wait on an answer passes over: S14's own, and out-of-office ones.
const NOT_AN_ANSWER: &str = "s14capital.com 'skip=automatic reply'";
/// Watcher's label of the wait (the checker takes 30 characters at most).
const WATCH_LABEL: &str = "mo@ inbox: their answer";
const REPLY_PREFIXES: [&str; 5] = ["re:", "fw:", "fwd:", "tr:", "[external]"];

pub(super) struct Mo {
    pub home: PathBuf,
}

impl Mo {
    fn run(&self, action: &str, mail: &Value) -> Result<Value, String> {
        let mut child = Command::new(self.home.join(PYTHON)).arg(self.home.join(SENDER)).arg(action)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|error| format!("mo@: {error}"))?;
        child.stdin.take().ok_or("mo@'s sender took no input")?.write_all(mail.to_string().as_bytes()).map_err(|error| format!("mo@: {error}"))?;
        let output = child.wait_with_output().map_err(|error| format!("mo@: {error}"))?;
        if !output.status.success() {
            let said = String::from_utf8_lossy(&output.stderr);
            return Err(format!("mo@: {}", said.trim().lines().last().unwrap_or("its sender failed")));
        }
        serde_json::from_slice(&output.stdout).map_err(|error| format!("mo@: {error}"))
    }
}

impl Channel for Mo {
    fn find(&self, draft: &Draft) -> Result<Found, String> {
        if !draft.from.is_empty() && !draft.from.eq_ignore_ascii_case(MO_BOX) {
            return Err(format!("via=mo sends only from {MO_BOX}."));
        }
        let everybody = self.run("check", &letter(draft, "")?)?;
        let list = |key: &str| everybody[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>();
        Ok(Found { id: MO_BOX.into(), title: shown(&list("to"), &list("cc")), network: "mo".into() })
    }

    fn post(&self, draft: &Draft, _found: &Found, text: &str) -> Result<String, String> {
        Ok(self.run("send", &letter(draft, text)?)?.to_string())
    }

    fn watch(&self, home: &Path, draft: &Draft, found: &Found, place: &str) -> Result<(), String> {
        checker_wait(home, &["--cmd", &answer_check(home, place)?, "--how", WATCH_LABEL], &found.title, draft)
    }
}

fn letter(draft: &Draft, text: &str) -> Result<Value, String> {
    Ok(json!({"to": recipients(draft)?, "cc": split_addresses(&draft.cc)?, "subject": draft.subject, "body": text, "reply": draft.reply}))
}

/// The checker's command for `place`, what the sender printed: the mail's subject and when it left.
fn answer_check(home: &Path, place: &str) -> Result<String, String> {
    let sent: Value = serde_json::from_str(place).map_err(|error| format!("Not watched: {error}"))?;
    let (subject, since) = (sent["subject"].as_str().unwrap_or_default(), sent["since"].as_str().unwrap_or_default());
    let words = thread_subject(subject);
    if words.is_empty() || since.is_empty() {
        return Err("Not watched: the mail has no subject to find its answer by.".into());
    }
    let path = |under: &str| shell_word(&home.join(under).to_string_lossy());
    Ok(format!("{} {} {} {since} {NOT_AN_ANSWER}", path(PYTHON), path(ANSWERS), shell_word(words)))
}

/// The subject with no `RE:`, `FW:` or `[EXTERNAL]` before it, up to a quote, which mo@'s search would end at.
fn thread_subject(subject: &str) -> &str {
    let mut rest = subject.trim();
    while let Some(prefix) = REPLY_PREFIXES.iter().find(|prefix| rest.get(..prefix.len()).is_some_and(|start| start.eq_ignore_ascii_case(prefix))) {
        rest = rest[prefix.len()..].trim_start();
    }
    rest.split('"').find(|part| !part.trim().is_empty()).unwrap_or_default().trim()
}

fn shell_word(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watches_the_thread_under_its_own_subject_safe_for_a_shell() {
        let place = json!({"subject": "RE: [EXTERNAL]RE: Bas's file; rm x", "since": "2026-12-14T15:00:00Z"}).to_string();

        let check = answer_check(Path::new("/h"), &place).unwrap();

        assert!(check.contains(r" 'Bas'\''s file; rm x' 2026-12-14T15:00:00Z s14capital.com "), "{check}");
    }

    #[test]
    fn refuses_another_box_before_asking_outlook() {
        let draft = Draft { to: "a@b.c".into(), subject: "x".into(), from: "br@s14capital.com".into(), ..Draft::default() };

        let refusal = Mo { home: "/nowhere".into() }.find(&draft).err().unwrap_or_default();

        assert!(refusal.contains("only from mo@"), "{refusal}");
    }

    /// Reads who a reply to `VCX_MO_REPLY` (a Message-ID of mo@) goes to; sends nothing.
    /// `VCX_MO_REPLY='<id>' cargo test -p vcx-shell --lib reads_who_a_live_reply -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads mo@ through Firefox's session"]
    fn reads_who_a_live_reply_goes_to() {
        let Ok(reply) = std::env::var("VCX_MO_REPLY") else { return };
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap();

        let found = Mo { home }.find(&Draft { to: "br@s14capital.com".into(), reply, ..Draft::default() }).map(|found| found.title);

        println!("{found:?}");
        assert!(found.is_ok_and(|title| title.contains('@')));
    }
}
