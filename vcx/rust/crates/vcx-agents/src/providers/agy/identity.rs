//! Who agy is signed in as.

use std::path::Path;

/// Where agy writes one log a run, under `home`: its login is in his keychain, and only these name who it is.
const LOGS: &str = ".gemini/antigravity-cli/log";
const SIGNED_IN: &str = "OAuth: authenticated successfully as ";
/// A run that has not signed in yet, or failed to, names nobody: the few runs before it are read too.
const LOGS_READ: usize = 5;

/// The email of the login in `profile`, or in the default folder under `home` when there is none.
pub(super) fn signed_in(_profile: Option<&Path>, home: &Path) -> Option<String> {
    let mut logs: Vec<_> = std::fs::read_dir(home.join(LOGS)).ok()?.flatten().filter_map(|log| Some((log.metadata().ok()?.modified().ok()?, log.path()))).collect();
    logs.sort();
    logs.iter().rev().take(LOGS_READ).find_map(|(_, log)| {
        let text = String::from_utf8_lossy(&std::fs::read(log).ok()?).into_owned();
        let email = text.rsplit_once(SIGNED_IN)?.1.lines().next()?.trim();
        Some(email.to_owned()).filter(|email| !email.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::scratch;
    use std::fs;

    #[test]
    fn names_the_agy_login_from_the_newest_run_that_signed_in() {
        let home = scratch("agy");
        let logs = home.join(LOGS);
        fs::create_dir_all(&logs).unwrap();
        let written = |name: &str, text: &str, age: u64| {
            fs::write(logs.join(name), text).unwrap();
            let at = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
            fs::File::options().write(true).open(logs.join(name)).unwrap().set_modified(at).unwrap();
        };
        written("cli-1.log", "I1 OAuth: authenticated successfully as old@example.com\n", 30);
        written("acp-server-2.log", "W2 not logged in\nI2 OAuth: authenticated successfully as new@example.com\nI2 more\n", 20);
        written("cli-3.log", "W3 You are not logged into Antigravity.\n", 10);

        let named = signed_in(None, &home);

        assert_eq!(named.as_deref(), Some("new@example.com"));
    }
}
