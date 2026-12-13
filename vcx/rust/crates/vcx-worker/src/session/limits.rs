//! The account's rate limits as the footer shows them.

use super::{Effect, Object, Session};
use crate::usage;
use serde_json::Value;
use std::path::Path;

impl Session {
    /// A Codex window used up rests its account.
    pub fn rate_limits(&mut self, limits: &Object) -> Option<Effect> {
        let now = crate::fallback::now();
        // A turn reports only the windows the server sends (Claude's weekly one alone, often): the others keep their read.
        self.last_rate = vcx_config::usage::merge(&self.last_rate, limits, now);
        self.last_rate_at = now;
        vcx_config::usage::record(Path::new(&self.state_directory), self.account["id"].as_str().unwrap_or_default(), &Value::Object(limits.clone()), now);
        self.redraw_usage(now);
        usage::exhausted_reset(limits, now).filter(|_| self.provider.facts().rests_when_spent).map(Effect::Rest)
    }

    /// Whether the usage endpoint is read now. Claude's answers HTTP 429 when polled, so
    /// an unasked refresh only redraws its countdown; the others' is read at most once a minute unless asked.
    pub fn begin_usage_refresh(&mut self, force: bool, now: f64) -> bool {
        if !force {
            self.adopt_shared_usage(now);
        }
        if self.provider.facts().usage_rate_limited && !force {
            if !self.last_rate.is_empty() {
                self.redraw_usage(now);
            }
            return false;
        }
        if !self.ready || self.changing || !(force || now - self.last_usage_refresh >= usage::REFRESH_INTERVAL) {
            return false;
        }
        self.last_usage_refresh = now;
        self.usage_loading = true;
        true
    }

    /// Another session's (or the quota popover's) read of the same account, when newer than this session's own.
    fn adopt_shared_usage(&mut self, now: f64) {
        let shared = vcx_config::usage::read(Path::new(&self.state_directory), self.account["id"].as_str().unwrap_or_default());
        if let Some((Value::Object(rate), at)) = shared.filter(|(_, at)| *at > self.last_rate_at) {
            (self.last_rate, self.last_rate_at) = (rate, at);
            self.redraw_usage(now);
        }
    }

    /// The usage line again from the last report, its countdown moved to `now`.
    pub fn redraw_usage(&mut self, now: f64) {
        self.usage_loading = false;
        self.usage_percent = usage::percent(&self.last_rate);
        self.usage = usage::line(&self.last_rate, now);
    }
}
