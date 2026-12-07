//! Who a subscription account is signed in as, read from what the provider's own login left in its folder.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;
use std::path::Path;
use vcx_config::Provider;

/// Where agy writes one log a run, under `home`: its login is in his keychain, and only these name who it is.
const AGY_LOGS: &str = ".gemini/antigravity-cli/log";
const AGY_SIGNED_IN: &str = "OAuth: authenticated successfully as ";
/// A run that has not signed in yet, or failed to, names nobody: the few runs before it are read too.
const AGY_LOGS_READ: usize = 5;

/// The email of the login in `profile`, or in the provider's default folder under `home` when there is none.
pub fn signed_in(provider: Provider, profile: Option<&Path>, home: &Path) -> Option<String> {
    let folder = home.join(provider.facts().home);
    match provider {
        Provider::Claude => {
            // Claude keeps the default login's file beside `~/.claude`, a profile's inside its folder.
            let profile = profile.filter(|profile| *profile != folder);
            let file = profile.map_or_else(|| home.join(".claude.json"), |profile| profile.join(".claude.json"));
            read(&file)?["oauthAccount"]["emailAddress"].as_str().map(str::to_owned)
        }
        Provider::Codex => {
            let auth = read(&profile.map_or(folder, Path::to_path_buf).join("auth.json"))?;
            let claims = auth["tokens"]["id_token"].as_str()?.split('.').nth(1)?;
            let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(claims.trim_end_matches('=')).ok()?).ok()?;
            claims["email"].as_str().map(str::to_owned)
        }
        Provider::Agy => {
            let mut logs: Vec<_> = std::fs::read_dir(home.join(AGY_LOGS)).ok()?.flatten().filter_map(|log| Some((log.metadata().ok()?.modified().ok()?, log.path()))).collect();
            logs.sort();
            logs.iter().rev().take(AGY_LOGS_READ).find_map(|(_, log)| {
                let text = String::from_utf8_lossy(&std::fs::read(log).ok()?).into_owned();
                let email = text.rsplit_once(AGY_SIGNED_IN)?.1.lines().next()?.trim();
                Some(email.to_owned()).filter(|email| !email.is_empty())
            })
        }
        Provider::Qwen => None,
    }
}

fn read(file: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("vcx-identity-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn codex_auth(email: &str) -> String {
        let claims = URL_SAFE_NO_PAD.encode(json!({"email": email}).to_string());
        json!({"tokens": {"id_token": format!("header.{claims}.signature")}}).to_string()
    }

    #[test]
    fn names_the_default_claude_login_from_the_file_beside_its_folder() {
        let home = scratch("claude-default");
        fs::write(home.join(".claude.json"), json!({"oauthAccount": {"emailAddress": "home@example.com"}}).to_string()).unwrap();

        let named = signed_in(Provider::Claude, None, &home);
        let as_profile = signed_in(Provider::Claude, Some(&home.join(".claude")), &home);

        assert_eq!((named.as_deref(), as_profile.as_deref()), (Some("home@example.com"), Some("home@example.com")));
    }

    #[test]
    fn names_a_claude_profile_from_the_file_inside_it() {
        let home = scratch("claude-profile");
        let profile = home.join("work");
        fs::create_dir_all(&profile).unwrap();
        fs::write(home.join(".claude.json"), json!({"oauthAccount": {"emailAddress": "home@example.com"}}).to_string()).unwrap();
        fs::write(profile.join(".claude.json"), json!({"oauthAccount": {"emailAddress": "work@example.com"}}).to_string()).unwrap();

        let named = signed_in(Provider::Claude, Some(&profile), &home);

        assert_eq!(named.as_deref(), Some("work@example.com"));
    }

    #[test]
    fn names_a_codex_login_from_its_token_claims() {
        let home = scratch("codex");
        let profile = home.join("second");
        fs::create_dir_all(home.join(".codex")).unwrap();
        fs::create_dir_all(&profile).unwrap();
        fs::write(home.join(".codex/auth.json"), codex_auth("home@example.com")).unwrap();
        fs::write(profile.join("auth.json"), codex_auth("second@example.com")).unwrap();

        let named = (signed_in(Provider::Codex, None, &home), signed_in(Provider::Codex, Some(&profile), &home));

        assert_eq!(named, (Some("home@example.com".to_owned()), Some("second@example.com".to_owned())));
    }

    #[test]
    fn names_the_agy_login_from_the_newest_run_that_signed_in() {
        let home = scratch("agy");
        let logs = home.join(AGY_LOGS);
        fs::create_dir_all(&logs).unwrap();
        let written = |name: &str, text: &str, age: u64| {
            fs::write(logs.join(name), text).unwrap();
            let at = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
            fs::File::options().write(true).open(logs.join(name)).unwrap().set_modified(at).unwrap();
        };
        written("cli-1.log", "I1 OAuth: authenticated successfully as old@example.com\n", 30);
        written("acp-server-2.log", "W2 not logged in\nI2 OAuth: authenticated successfully as new@example.com\nI2 more\n", 20);
        written("cli-3.log", "W3 You are not logged into Antigravity.\n", 10);

        let named = signed_in(Provider::Agy, None, &home);

        assert_eq!(named.as_deref(), Some("new@example.com"));
    }

    #[test]
    fn names_nobody_for_a_folder_no_login_finished_in() {
        let home = scratch("empty");

        let named = [signed_in(Provider::Claude, None, &home), signed_in(Provider::Codex, None, &home), signed_in(Provider::Agy, None, &home), signed_in(Provider::Qwen, None, &home)];

        assert_eq!(named, [None, None, None, None]);
    }
}
