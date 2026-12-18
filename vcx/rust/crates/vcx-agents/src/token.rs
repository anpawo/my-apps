//! An account that runs on a pasted subscription token (`Login::token`) instead of a sign-in: the token lives in his
//! keychain under the account's id and reaches the provider as `Token::variable`.

use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use vcx_config::provider::Token;

const SECURITY: &str = "/usr/bin/security";
const SERVICE: &str = "VCX account token";
const ENDING_SHOWN: usize = 4;
const KEYCHAIN_TIMEOUT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(10);

/// A subscription's own token only: an API key is metered and never taken.
pub fn valid(kind: &Token, token: &str) -> bool {
    token.starts_with(kind.prefix) && token.len() > kind.prefix.len() + ENDING_SHOWN && plain(token)
}

/// What tells two tokens apart in the Settings sheet.
pub fn ending(token: &str) -> String {
    token.chars().rev().take(ENDING_SHOWN).collect::<Vec<char>>().into_iter().rev().collect()
}

/// Kept under `account`, replacing the one it had. The token goes to `security` on its input, never as an argument
/// another process could read.
pub fn store(kind: &Token, account: &str, token: &str) -> Result<(), String> {
    if !valid(kind, token) || !plain(account) {
        return Err(kind.refused.into());
    }
    let failed = |error: std::io::Error| format!("Cannot save the token in the keychain: {error}.");
    let mut security = Command::new(SECURITY).arg("-i").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(failed)?;
    let line = format!("add-generic-password -U -a \"{account}\" -s \"{SERVICE}\" -w \"{token}\"\n");
    security.stdin.take().expect("stdin was piped").write_all(line.as_bytes()).map_err(failed)?;
    finished(security);
    // `security -i` exits 0 whatever its command did: only reading the token back says it is there.
    if read(kind, account).as_deref() == Some(token) { Ok(()) } else { Err("Cannot save the token in the keychain.".into()) }
}

/// The token `account` runs on, if it was added with one.
pub fn read(kind: &Token, account: &str) -> Option<String> {
    if !plain(account) {
        return None;
    }
    let security = Command::new(SECURITY).args(["find-generic-password", "-s", SERVICE, "-a", account, "-w"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let token = finished(security)?;
    Some(token.trim().to_owned()).filter(|token| valid(kind, token))
}

/// The API key of a hosted service (`Hosted::keychain`), saved under its name as both service and account.
pub fn hosted_key(keychain: &str) -> Option<String> {
    if !plain(keychain) {
        return None;
    }
    let security = Command::new(SECURITY).args(["find-generic-password", "-s", keychain, "-a", keychain, "-w"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    Some(finished(security)?.trim().to_owned()).filter(|key| !key.is_empty())
}

/// Takes `account`'s token out of his keychain when the account is deleted; one added by a sign-in has none there.
pub fn forget(account: &str) {
    if !plain(account) {
        return;
    }
    let security = Command::new(SECURITY).args(["delete-generic-password", "-s", SERVICE, "-a", account]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    if let Ok(security) = security {
        finished(security);
    }
}

/// Nothing a shell or `security`'s own command line would read as more than one word.
fn plain(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// What it printed once it ended well; a keychain that asks him something is given up on, never waited for.
fn finished(mut child: Child) -> Option<String> {
    let deadline = Instant::now() + KEYCHAIN_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut printed = String::new();
                if let Some(mut out) = child.stdout.take() {
                    out.read_to_string(&mut printed).ok()?;
                }
                return status.success().then_some(printed);
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(POLL),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIND: Token = Token { variable: "TOKEN", prefix: "sk-ant-oat", refused: "Not a token." };

    #[test]
    fn takes_a_subscription_token_and_no_api_key() {
        let tokens = ["sk-ant-oat01-abc_DEF-123", "sk-ant-api03-abc_DEF-123", "sk-ant-oat01-abc\" -a x", "sk-ant-oat", ""];

        let taken = tokens.map(|token| valid(&KIND, token));

        assert_eq!(taken, [true, false, false, false, false]);
    }

    #[test]
    fn shows_only_the_end_of_a_token() {
        let shown = ending("sk-ant-oat01-abc_DEF-123");

        assert_eq!(shown, "-123");
    }

    #[test]
    fn refuses_to_store_what_is_not_a_token_or_an_account_id() {
        let refused = [store(&KIND, "ACCOUNT-1", "sk-ant-api03-abc_DEF-123"), store(&KIND, "an account", "sk-ant-oat01-abc_DEF-123")];

        assert!(refused.iter().all(Result::is_err));
        assert_eq!(read(&KIND, "an account"), None);
    }
}
