//! The send path around a prompt: the checks before a new turn, Shift+Return's "send
//! now", and a queued prompt taken back.

use super::{Object, REQUEST_TIMEOUT, SessionBackend, text};
use crate::recall;
use crate::capabilities::Skill;
use crate::session::{Outgoing, SendNow};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;
use vcx_config::Account;

const STOP_TIMEOUT: Duration = Duration::from_secs(5);
/// Claude answers its queue controls at once; a longer wait means the prompt already went.
const QUEUE_TIMEOUT: Duration = Duration::from_secs(5);

// Leave the worker time to return the send receipt before the window raises its own timeout.
const RECEIPT_MARGIN: Duration = Duration::from_secs(5);

pub(super) fn reply_budget(elapsed: Duration) -> Duration {
    vcx_proto::client::REQUEST_TIMEOUT.saturating_sub(RECEIPT_MARGIN + elapsed)
}

#[test]
fn late_ack_leaves_time_for_the_worker_to_answer_after_prompt_preparation() {
    let preparation = Duration::from_secs(8);

    let deadline = preparation + reply_budget(preparation);

    assert!(deadline < vcx_proto::client::REQUEST_TIMEOUT);
}

pub(super) enum Prepared {
    /// The prompt must not go.
    Refused,
    Ready,
    /// The current account is limited: the prompt shows, then the conversation moves to this one.
    Switch(Account),
}

impl SessionBackend {
    pub(super) async fn send(self: Rc<Self>, text: &str, images: &[String], draft: Option<Vec<Value>>, generation: Option<i64>, retry: bool) -> Result<Object, String> {
        self.send_as(text, images, draft, generation, retry, None).await
    }

    /// `send`, for a skill also with its piece, its prompt showing the skill as it was typed.
    pub(super) async fn send_as(self: Rc<Self>, text: &str, images: &[String], draft: Option<Vec<Value>>, generation: Option<i64>, retry: bool, skill: Option<Skill>) -> Result<Object, String> {
        let started = std::time::Instant::now();
        let prepared = if retry { Prepared::Ready } else { self.prepare_turn().await };
        if matches!(prepared, Prepared::Refused) {
            self.schedule();
            return Ok(Object::new());
        }
        let routing = self.routing(text, images, retry);
        let linked = if retry { None } else { self.session.borrow().linked_replies_note() };
        let outgoing = self.session.borrow_mut().begin_send(text, images, draft, generation, retry);
        // The page holds the sent text over the composer until this row comes: it goes out at once, and is saved with the
        // next gathering, as the disk would keep the page waiting.
        self.hand_out();
        self.schedule();
        let Some(mut outgoing) = outgoing else { return Ok(Object::new()) };
        if let (Some(note), Some(input)) = (linked, outgoing.params["input"].as_array_mut()) {
            input.push(json!({"type": "text", "text": note}));
        }
        if let Prepared::Switch(next) = &prepared {
            if let Err(error) = self.switch_for_turn(next, &mut outgoing).await {
                self.session.borrow_mut().send_failed(&outgoing, &error);
                self.schedule();
                return Ok(Object::new());
            }
        }
        if let Some(skill) = skill {
            if let (Some(piece), Some(input)) = (skill.piece, outgoing.params["input"].as_array_mut()) {
                input.push(piece);
            }
            self.session.borrow_mut().show_typed(&outgoing.id, &skill.shown);
        }
        if let Some(routes) = routing {
            if let Err(error) = self.route(&mut outgoing, &routes, text, images).await {
                self.session.borrow_mut().send_failed(&outgoing, &error);
                self.schedule();
                return Ok(Object::new());
            }
        }
        let note = self.recall(text, retry).await;
        let recalled = note.as_deref().map(recall::lines).unwrap_or_default();
        if let (Some(note), Some(input)) = (note, outgoing.params["input"].as_array_mut()) {
            input.push(json!({"type": "text", "text": note}));
        }
        if self.recovery.borrow().is_none() {
            let consumed = generation.unwrap_or(self.session.borrow().draft_generation);
            self.consumed_generation.set(self.consumed_generation.get().max(consumed));
        }
        match self.request(outgoing.method, outgoing.params.clone(), reply_budget(started.elapsed())).await {
            Ok(result) => {
                if !recalled.is_empty() {
                    let cwd = PathBuf::from(&self.session.borrow().cwd);
                    let sections = recalled.iter().filter_map(|rule| Some((rule.clone(), recall::section(rule, &cwd, &self.config.errors_home)?))).collect();
                    self.session.borrow_mut().recalled(&outgoing.id, &recalled, sections);
                }
                self.session.borrow_mut().send_succeeded(&outgoing.id, &result);
                self.prompt_delivered();
                let stopping = self.session.borrow().stop_requested;
                if stopping {
                    Rc::clone(&self).stop("Stop command").await;
                }
            }
            Err(error) => self.session.borrow_mut().send_failed(&outgoing, &error),
        }
        self.schedule();
        Ok(Object::new())
    }

    /// The note with his ERRORS rules for this prompt, for an agent whose own hooks do not hand them over.
    async fn recall(&self, text: &str, retry: bool) -> Option<String> {
        let (provider, cwd) = {
            let session = self.session.borrow();
            (session.provider, PathBuf::from(&session.cwd))
        };
        if provider.facts().features.gateguard {
            return None;
        }
        // GateGuard counts a section as handed over even when the send then failed: a retry asks as a new session.
        let asking = if retry { uuid::Uuid::new_v4().to_string() } else { self.id.clone() };
        let handed = recall::recall(text, &asking, &cwd, &self.config.errors_home).await;
        (!handed.is_empty()).then(|| recall::note(&handed))
    }

    pub(super) async fn stop(self: Rc<Self>, source: &str) {
        let Some((thread, turn)) = self.session.borrow_mut().begin_stop(source) else {
            self.schedule();
            return;
        };
        self.schedule();
        if let Err(error) = self.request("turn/interrupt", json!({"threadId": thread, "turnId": turn}), STOP_TIMEOUT).await {
            self.session.borrow_mut().stop_failed(&thread, &turn, &error);
            self.schedule();
        }
    }

    /// Before a new turn: a mode changed in Settings is applied, and a limited account hands the conversation to the
    /// next available one, which the send switches to once its prompt shows.
    pub(super) async fn prepare_turn(self: &Rc<Self>) -> Prepared {
        let idle = {
            let session = self.session.borrow();
            session.ready && !session.busy && !session.changing
        };
        if !idle {
            return Prepared::Ready;
        }
        let settings = self.settings();
        let preferred = self.preferred_mode(&settings);
        if self.session.borrow().active_mode != preferred {
            self.switch_mode(&preferred).await;
            if !self.session.borrow().ready {
                return Prepared::Refused;
            }
        }
        let available = self.available(&settings);
        let current = self.session.borrow().account["id"].clone();
        // An account that comes back after its limit takes over only when he asks (/account, /provider), never a
        // conversation another account carries on.
        if available.iter().any(|account| json!(account.id) == current) {
            return Prepared::Ready;
        }
        let Some(next) = available.into_iter().next() else {
            self.session.borrow_mut().notice("All enabled accounts have reached their limits. Check Settings or wait for a reset.");
            return Prepared::Refused;
        };
        Prepared::Switch(next)
    }

    /// The account `prepare_turn` chose, switched to once the prompt shows in the chat.
    pub(super) async fn switch_for_turn(self: &Rc<Self>, next: &Account, outgoing: &mut Outgoing) -> Result<(), String> {
        self.activate(next, None, Some(&format!("switched to {}", next.name))).await?;
        self.refresh_catalog().await;
        self.session.borrow_mut().resume_send(outgoing);
        Ok(())
    }

    /// Claude takes the queued prompt in itself; another agent's turn is interrupted and
    /// a turn with no input answers the prompt it left unread.
    pub(super) async fn send_waiting_now(self: Rc<Self>) {
        let choice = self.session.borrow_mut().begin_send_now();
        match choice {
            Some(SendNow::Queued(id)) => {
                if let Err(error) = self.request("vcx/sendNow", json!({"id": id}), QUEUE_TIMEOUT).await {
                    self.session.borrow_mut().notice(&format!("Could not send now: {error}"));
                }
            }
            Some(SendNow::Interrupt) => Rc::clone(&self).stop("Shift+Return").await,
            None => {}
        }
    }

    /// The stopped turn's waiting prompt is answered by a turn of its own.
    pub(super) async fn continue_with(self: Rc<Self>, prompt: String) {
        let params = self.session.borrow_mut().continue_with(&prompt);
        self.start_continued(params).await;
    }

    /// The agent that ended on Done with tasks open is sent its check (`session::done_check`).
    pub(super) async fn check_done(self: Rc<Self>, prompt: String) {
        let params = self.session.borrow_mut().start_check(&prompt);
        self.start_continued(params).await;
    }

    async fn start_continued(self: Rc<Self>, params: Option<Value>) {
        let Some(params) = params else { return };
        self.schedule();
        match self.request("turn/start", params, REQUEST_TIMEOUT).await {
            Ok(result) => {
                let mut session = self.session.borrow_mut();
                if session.busy && session.turn_id.is_none() {
                    session.turn_id = result["turn"]["id"].as_str().map(str::to_owned);
                }
            }
            Err(error) => self.session.borrow_mut().continue_failed(&error),
        }
        self.schedule();
    }

    /// The agent is asked to drop the prompt from its queue; only then does it leave the chat.
    pub(super) async fn unsend(&self, params: &super::Object) -> bool {
        let id = text(params, "id").unwrap_or_default();
        let answer = self.request("vcx/unsend", json!({"id": id}), QUEUE_TIMEOUT).await;
        let cancelled = answer.is_ok_and(|result| result.get("cancelled") == Some(&Value::Bool(true)));
        if cancelled {
            self.session.borrow_mut().unsent(id);
        }
        cancelled
    }
}
