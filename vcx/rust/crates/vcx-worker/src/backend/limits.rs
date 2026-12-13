//! A usage or rate limit that stops a turn: the wait, or the next account that can take the prompt.

use super::{Object, SessionBackend};
use crate::fallback;
use std::rc::Rc;
use std::time::Duration;
use vcx_config::{Account, Provider};

impl SessionBackend {
    /// Every account the session could fall back to, in his order, with the time its usage limit ends.
    fn fallback_accounts(&self) -> Vec<(Account, Option<f64>)> {
        let settings = self.settings();
        let choice = self.provider_choice.borrow().clone().unwrap_or_else(|| settings.default_provider());
        settings.candidates(Provider::named(&choice)).into_iter().map(|account| (settings.limit(&account.id), account)).map(|(reset, account)| (account, reset)).collect()
    }

    /// The account rests until its limit resets and the prompt goes to the next one.
    pub(super) async fn limit_reached(self: Rc<Self>, info: Object) {
        if self.session.borrow().stop_requested || self.transferring.replace(true) {
            return;
        }
        let (account, label) = {
            let session = self.session.borrow();
            (session.account["id"].as_str().unwrap_or_default().to_owned(), session.provider_label.clone())
        };
        self.rest(&account, fallback::limit_reset(&info, fallback::now()));
        let input = {
            let mut session = self.session.borrow_mut();
            session.flush();
            session.busy = false;
            session.turn_id = None;
            session.pending_input.take()
        };
        let switched = match &input {
            Some(_) => self.activate_available().await,
            None => Err(Vec::new()),
        };
        match (switched, input) {
            (Ok(()), Some((text, images))) => {
                self.refresh_catalog().await;
                let _ = Rc::clone(&self).send(&text, &images, None, None, true).await;
            }
            (failures, _) => {
                let notice = fallback::nobody_took_over(&label, &self.fallback_accounts(), &failures.err().unwrap_or_default(), fallback::now());
                let mut session = self.session.borrow_mut();
                session.notice(&notice);
                session.status = "Usage limit reached".into();
            }
        }
        self.transferring.set(false);
        self.schedule();
    }

    /// A server rate limit passes on its own: the same account retries after a growing wait, three times at most.
    pub(super) async fn retry_rate_limit(self: Rc<Self>) {
        let (attempt, label) = {
            let session = self.session.borrow();
            (session.auto_resumes, session.provider_label.clone())
        };
        let retries = fallback::RATE_LIMIT_RETRIES.len();
        let Some(delay) = fallback::RATE_LIMIT_RETRIES.get(attempt).copied() else {
            self.session.borrow_mut().notice(&format!("{label} is still rate limited after {retries} retries. Send a message to try again."));
            self.schedule();
            return;
        };
        self.session.borrow_mut().notice(&format!("{label} is rate limited. Retry {} of {retries} in {delay} s.", attempt + 1));
        self.schedule();
        tokio::time::sleep(Duration::from_secs_f64(delay as f64 * self.config.retry_scale)).await;
        if self.closed.get() || !self.session.borrow().ready || self.session.borrow().busy {
            return;
        }
        self.session.borrow_mut().auto_resumes += 1;
        let _ = Rc::clone(&self).send(fallback::KEEP_GOING, &[], None, None, false).await;
    }
}
