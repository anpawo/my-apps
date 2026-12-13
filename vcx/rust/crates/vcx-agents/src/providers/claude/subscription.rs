//! The sign-in check before a session: Claude runs on a subscription, never on an API key.

use super::failure;
use crate::rpc::AgentError;
use serde_json::Value;
use std::time::Duration;

pub(super) const STATUS: [&str; 4] = ["claude", "auth", "status", "--json"];
pub(super) const LIMIT: Duration = Duration::from_secs(10);

pub(super) async fn check(environment: Option<&[(String, String)]>) -> Result<(), AgentError> {
    let mut command = tokio::process::Command::new("/usr/bin/env");
    command.args(STATUS).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).kill_on_drop(true);
    if let Some(environment) = environment {
        command.env_clear().envs(environment.iter().map(|(key, value)| (key, value)));
    }
    let refused = || failure("Sign in with a Claude subscription in Settings. vcx does not use API-key billing.");
    let output = tokio::time::timeout(LIMIT, command.output()).await.map_err(|_| refused())?.map_err(|_| refused())?;
    let status: Value = serde_json::from_slice(&output.stdout).map_err(|_| refused())?;
    if holds(&status) { Ok(()) } else { Err(refused()) }
}

/// A sign-in reports `claude.ai`; an account added with a `claude setup-token` token reports `oauth_token`.
pub(super) fn holds(status: &Value) -> bool {
    status["loggedIn"] == true && matches!(status["authMethod"].as_str(), Some("claude.ai" | "oauth_token"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_token_account_counts_as_a_subscription_and_an_api_key_does_not() {
        let methods = ["claude.ai", "oauth_token", "api_key"];

        let accepted = methods.map(|method| holds(&json!({"loggedIn": true, "authMethod": method})));

        assert_eq!(accepted, [true, true, false]);
    }
}
