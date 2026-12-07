//! Who a subscription account is signed in as, read from what the provider's own login left in its folder.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;
use std::path::Path;

/// The email of the login in `profile`, or in the provider's default folder under `home` when there is none.
pub fn signed_in(provider: &str, profile: Option<&Path>, home: &Path) -> Option<String> {
    match provider {
        "claude" => {
            // Claude keeps the default login's file beside `~/.claude`, a profile's inside its folder.
            let profile = profile.filter(|profile| *profile != home.join(".claude"));
            let file = profile.map_or_else(|| home.join(".claude.json"), |profile| profile.join(".claude.json"));
            read(&file)?["oauthAccount"]["emailAddress"].as_str().map(str::to_owned)
        }
        "codex" => {
            let auth = read(&profile.map_or_else(|| home.join(".codex"), Path::to_path_buf).join("auth.json"))?;
            let claims = auth["tokens"]["id_token"].as_str()?.split('.').nth(1)?;
            let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(claims.trim_end_matches('=')).ok()?).ok()?;
            claims["email"].as_str().map(str::to_owned)
        }
        _ => None,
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

        let named = signed_in("claude", None, &home);
        let as_profile = signed_in("claude", Some(&home.join(".claude")), &home);

        assert_eq!((named.as_deref(), as_profile.as_deref()), (Some("home@example.com"), Some("home@example.com")));
    }

    #[test]
    fn names_a_claude_profile_from_the_file_inside_it() {
        let home = scratch("claude-profile");
        let profile = home.join("work");
        fs::create_dir_all(&profile).unwrap();
        fs::write(home.join(".claude.json"), json!({"oauthAccount": {"emailAddress": "home@example.com"}}).to_string()).unwrap();
        fs::write(profile.join(".claude.json"), json!({"oauthAccount": {"emailAddress": "work@example.com"}}).to_string()).unwrap();

        let named = signed_in("claude", Some(&profile), &home);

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

        let named = (signed_in("codex", None, &home), signed_in("codex", Some(&profile), &home));

        assert_eq!(named, (Some("home@example.com".to_owned()), Some("second@example.com".to_owned())));
    }

    #[test]
    fn names_nobody_for_a_folder_no_login_finished_in() {
        let home = scratch("empty");

        let named = [signed_in("claude", None, &home), signed_in("codex", None, &home), signed_in("qwen", None, &home)];

        assert_eq!(named, [None, None, None]);
    }
}
