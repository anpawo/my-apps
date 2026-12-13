use super::{Outgoing, RESTORED_DRAFT_LEAP, Session};
use serde_json::json;
use vcx_agents::AgentError;

const UNCONFIRMED: &str = "Delivery unconfirmed";
// The page advances once on send. A second increment already belongs to new typing.
const AFTER_SEND: i64 = 2;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub(super) enum Delivery {
    Sending,
    Unconfirmed { notice: String, revision: u64, prefix: usize },
}

impl Session {
    pub fn send_failed(&mut self, outgoing: &Outgoing, message: &str) {
        let timeout = message == AgentError::timeout(outgoing.method).message;
        if self.deliveries.remove(&outgoing.id).is_none() {
            // The agent can echo the prompt before its RPC reply times out.
            return;
        }
        if !timeout {
            if let Some(row) = self.rows.iter().find(|row| row.items.first() == Some(&outgoing.id)).map(|row| row.id.clone()) {
                self.remove_row(&row);
            }
            self.seen.remove(&outgoing.id);
        }
        if !outgoing.was_busy && self.turn_id.is_none() {
            self.busy = false;
        }
        self.needs_attention = !self.busy;
        if timeout {
            let prefix = self.restore_prompt(outgoing, AFTER_SEND);
            self.notice("Delivery unconfirmed. The agent may still receive this prompt.");
            let notice = self.rows.last().unwrap().id.clone();
            self.deliveries.insert(outgoing.id.clone(), Delivery::Unconfirmed { notice, revision: self.draft_revision, prefix });
        } else {
            self.restore_prompt(outgoing, RESTORED_DRAFT_LEAP);
            self.notice(&format!("Prompt was not sent: {message}"));
        }
        self.status = if self.busy { "Working…" } else if timeout { UNCONFIRMED } else { "Send failed" }.into();
    }

    fn restore_prompt(&mut self, outgoing: &Outgoing, advance: i64) -> usize {
        let mut restored = outgoing.saved_draft.clone();
        if !restored.is_empty() && !self.draft.is_empty() {
            restored.push(json!({"type": "text", "text": "\n"}));
        }
        let prefix = restored.len();
        restored.extend(self.draft.iter().cloned());
        self.set_draft(restored, self.draft_generation + advance);
        prefix
    }

    pub(super) fn confirm_delivery(&mut self, id: &str) {
        let Some(delivery) = self.deliveries.remove(id) else { return };
        self.injected_context.clear();
        self.project_note = None;
        let Delivery::Unconfirmed { notice, revision, prefix } = delivery else { return };
        self.remove_row(&notice);
        if prefix > 0 && self.draft_revision == revision {
            // A single increment lets even one unsaved keystroke on the page win.
            self.set_draft(self.draft[prefix..].to_vec(), self.draft_generation + 1);
        }
        if self.status == UNCONFIRMED {
            self.status = if self.busy { "Working…" } else { "Ready" }.into();
            self.needs_attention = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Outgoing, Session};
    use serde_json::json;
    use vcx_agents::{Inbound, protocol};

    const TIMEOUT: &str = "The agent did not answer turn/start in time.";

    fn sending() -> (Session, Outgoing) {
        let mut session = Session::new("/tmp", "/tmp/state");
        session.opened(json!({"thread": {"id": "T"}}).as_object().unwrap(), &[], false);
        session.set_draft(vec![json!({"type": "text", "text": "hi"})], 1);
        let outgoing = session.begin_send("hi", &[], None, None, false).unwrap();
        (session, outgoing)
    }

    fn echo(session: &mut Session, client: &str) {
        let item = json!({"type": "userMessage", "id": format!("echo-{client}"), "clientId": client, "content": [{"type":"text","text":"hi"}]});
        for method in ["item/started", "item/completed"] {
            let message = json!({"method": method, "params": {"threadId": "T", "item": item}});
            let Inbound::Event(event) = protocol::parse(message.as_object().unwrap().clone()) else { panic!() };
            session.event(&event);
        }
    }

    #[test]
    fn late_ack_timeout_after_the_echo_does_not_restore_the_prompt() {
        let (mut session, outgoing) = sending();
        echo(&mut session, &outgoing.id);

        session.send_failed(&outgoing, TIMEOUT);

        assert!(session.draft.is_empty());
        assert_eq!(session.rows.len(), 1);
        assert_eq!(session.rows[0].kind, "user");
    }

    #[test]
    fn late_ack_keeps_the_draft_that_was_there_before_the_timeout() {
        let (mut session, outgoing) = sending();
        let draft = vec![json!({"type": "text", "text": "next"})];
        session.set_draft(draft.clone(), session.draft_generation + 2);
        session.send_failed(&outgoing, TIMEOUT);

        echo(&mut session, &outgoing.id);

        assert_eq!(session.draft, draft);
    }

    #[test]
    fn late_ack_clears_the_warning_and_restored_draft_once() {
        let (mut session, outgoing) = sending();
        session.send_failed(&outgoing, TIMEOUT);
        let restored = session.draft_generation;
        session.mark_published();

        echo(&mut session, &outgoing.id);

        assert_eq!(session.rows.len(), 1);
        assert_eq!(session.rows[0].kind, "user");
        let patch = session.take_patch().unwrap();
        assert_eq!(patch["draft"], json!([]));
        assert!(patch["draftGeneration"].as_i64().unwrap() > restored);
    }

    #[test]
    fn late_ack_preserves_new_edits_and_unrelated_notices() {
        let (mut session, outgoing) = sending();
        session.send_failed(&outgoing, TIMEOUT);
        session.notice("other");
        let edited = vec![json!({"type":"text","text":"edited"}), json!({"type":"image","path":"/tmp/a.png"})];
        session.set_draft(edited.clone(), session.draft_generation + 1);

        echo(&mut session, &outgoing.id);

        assert_eq!(session.draft, edited);
        assert_eq!(session.rows.iter().filter(|row| row.kind == "notice").count(), 1);
        assert!(session.items.values().any(|item| item.get("text") == Some(&json!("other"))));
    }

    #[test]
    fn late_ack_ignores_identical_text_with_a_different_id() {
        let (mut session, outgoing) = sending();
        session.send_failed(&outgoing, TIMEOUT);

        echo(&mut session, "unrelated");

        assert_eq!(session.draft, outgoing.saved_draft);
        assert!(session.rows.iter().any(|row| row.kind == "notice"));
    }
}
