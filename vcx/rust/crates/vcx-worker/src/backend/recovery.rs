//! An agent that stopped on its own, lost its conversation or its network: started again on what it was doing.

use super::{Object, SessionBackend, text};
use crate::fallback;
use std::rc::Rc;

/// An agent that stops twice within this many seconds is left to the user.
const CRASH_WINDOW: f64 = 300.0;

impl SessionBackend {
    /// An agent that stopped on its own is restarted once on its conversation; a second
    /// stop within five minutes is left to the user.
    pub(super) async fn restart_after_crash(self: Rc<Self>, params: Object) {
        let label = self.session.borrow().provider_label.clone();
        let stopped = format!("{label} stopped ({}).", text(&params, "reason").unwrap_or_default());
        let line = text(&params, "line").map(|line| format!(" Last error: {line}")).unwrap_or_default();
        let log = text(&params, "log");
        let now = fallback::now();
        if self.last_crash.get().is_some_and(|last| now - last < CRASH_WINDOW) {
            self.notice_linked(&format!("{stopped} It stopped twice in 5 minutes, so VCX did not restart it. Use /reconnect to try again.{line}"), log);
            return;
        }
        if !self.config.connectivity.online().await {
            self.config.connectivity.lost("a dropped connection", true);
            self.notice_linked(&format!("{stopped} The network is down, so VCX restarts it once the network is back.{line}"), log);
            return;
        }
        self.last_crash.set(Some(now));
        let thread = self.session.borrow().thread_id.clone();
        match self.activate(&self.current_account(), thread, None).await {
            Ok(()) => {
                self.session.borrow_mut().needs_attention = false;
                self.refresh_catalog().await;
                self.notice_linked(&format!("{stopped} Restarted it, context kept.{line}"), log);
            }
            Err(error) => self.notice_linked(&format!("{stopped} Restarting it failed: {error}{line}"), log),
        }
    }

    /// The agent exits when it cannot find the conversation it was asked to resume; a new one receives the recent messages
    /// and the prompt it was given.
    pub(super) async fn resume_failed(self: Rc<Self>) {
        let (input, label) = {
            let session = self.session.borrow();
            (session.pending_input.clone().filter(|_| session.busy), session.provider_label.clone())
        };
        if let Err(error) = self.activate(&self.current_account(), None, None).await {
            self.notice_linked(&format!("{label} could not resume this conversation: {error}"), None);
            return;
        }
        self.refresh_catalog().await;
        let passed = if self.session.borrow().injected_context.is_empty() { "" } else { " Recent messages are passed to it as context." };
        self.notice_linked(&format!("{label} could not resume this conversation, so a new one started.{passed}"), None);
        if let Some((text, images)) = input {
            let _ = Rc::clone(&self).send(&text, &images, None, None, true).await;
        }
    }

    /// The running account on its conversation, unless another is chosen, disabled or resting.
    pub(crate) async fn reconnect(self: &Rc<Self>, reason: &str) -> Result<(), String> {
        if let Some(id) = self.pending_restore() {
            self.restore(&id, None, Some(reason)).await?;
            self.refresh_catalog().await;
            return Ok(());
        }
        let settings = self.settings();
        let available = self.available(&settings);
        let Some(fallback) = available.first().cloned() else {
            if let Some(agent) = self.agent.borrow_mut().take() {
                agent.close();
            }
            let mut session = self.session.borrow_mut();
            session.ready = false;
            session.status = "No available account".into();
            return Err("No enabled account is available for the selected provider. Use /account or /provider.".into());
        };
        let current = self.current_account();
        let thread = self.session.borrow().thread_id.clone();
        let auto = self.provider_choice.borrow().as_deref() == Some("auto");
        let mut target = self.pending_activation.borrow().clone().unwrap_or((current.clone(), thread.clone()));
        if !auto && fallback.id != target.0.id {
            target = (fallback.clone(), if fallback.id == current.id { thread } else { None });
        }
        let chosen = self.account_choice.borrow().clone();
        if settings.account(&target.0.id).is_some_and(|latest| !latest.enabled && chosen.as_ref() != Some(&latest.id)) {
            target = (fallback.clone(), None);
        }
        if !available.iter().any(|account| account.id == target.0.id) {
            target = (fallback, None);
        }
        self.activate(&target.0, target.1, Some(reason)).await?;
        self.refresh_catalog().await;
        Ok(())
    }

    /// Every session hears that the internet answers again; one that was fine does nothing.
    pub(crate) fn network_back(self: &Rc<Self>, cause: &str, reconnecting: bool) {
        if self.closed.get() {
            return;
        }
        let (backend, cause) = (Rc::clone(self), cause.to_owned());
        self.detach(async move { backend.came_back(&cause, reconnecting).await });
    }

    async fn came_back(self: Rc<Self>, cause: &str, reconnecting: bool) {
        let (lost, changing) = {
            let session = self.session.borrow();
            (session.lost_connection, session.changing)
        };
        if lost && reconnecting && !changing {
            if let Err(error) = self.reconnect(&format!("network back after {cause}")).await {
                self.notice_linked(&error, None);
            }
        }
        let (busy, attempt) = {
            let session = self.session.borrow();
            (session.busy, session.retry_attempt)
        };
        if let Some(attempt) = attempt.filter(|attempt| reconnecting && busy && *attempt < fallback::now()) {
            let backend = Rc::clone(&self);
            self.detach(async move { backend.stop_stuck_retry(attempt).await });
        }
        if !std::mem::take(&mut self.session.borrow_mut().resume_when_back) {
            return;
        }
        if !self.session.borrow().ready || self.session.borrow().busy {
            return;
        }
        self.session.borrow_mut().auto_resumes += 1;
        let _ = Rc::clone(&self).send(fallback::KEEP_GOING_DROPPED, &[], None, None, false).await;
    }

    /// An API retry sent while the network was down waits on a dead socket until its own timeout; if the API is still
    /// silent after a grace once the network is back, the step restarts on the live network.
    async fn stop_stuck_retry(self: Rc<Self>, attempt: f64) {
        tokio::time::sleep(self.config.connectivity.grace()).await;
        let label = {
            let session = self.session.borrow();
            if !session.busy || session.retry_attempt != Some(attempt) || session.stop_requested {
                return;
            }
            session.provider_label.clone()
        };
        {
            let mut session = self.session.borrow_mut();
            session.retry_stopped = true;
            session.notice(&format!("The network is back but {label} was still waiting on a request sent while it was down, so VCX restarts the step."));
        }
        self.schedule();
        self.stop("the network coming back").await;
    }
}
