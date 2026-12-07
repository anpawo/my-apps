//! The Settings sheet's answer (Swift `Views.settings`): his shared settings as vcx-config draws them, with what the
//! window's session runs on for the background block.

use serde_json::{Value, json};
use std::path::Path;
use vcx_config::Settings;

/// `account` is the worker's `meta.account`; none before the session connects.
pub fn message(settings: &Settings, account: Option<&Value>, home: &str, now: f64) -> Value {
    let field = |key: &str| account.and_then(|account| account[key].as_str());
    let (claude, codex) = settings.project_routing_accounts(field("id"), now);
    let route = claude.or(codex).map(|account| account.name);
    let mut page = settings.page(now);
    // An account on a token has no login of its own: the default folder's email would name another account.
    for account in page["accounts"].as_array_mut().into_iter().flatten().filter(|account| account["tokenEnding"].is_null()) {
        let signed_in = vcx_agents::identity::signed_in(account["provider"].as_str().unwrap_or_default(), account["home"].as_str().map(Path::new), Path::new(home));
        account["signedIn"] = json!(signed_in);
    }
    page["agy"] = json!({"signedIn": vcx_agents::identity::signed_in("agy", None, Path::new(home))});
    page["home"] = json!(home);
    page["account"] = json!(field("name"));
    page["accountId"] = json!(field("id"));
    page["routeAccount"] = json!(route);
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: f64 = 1_000.0;

    fn settings() -> Settings {
        Settings::parse(br#"{"accounts": [
            {"id": "work", "name": "Work Claude", "provider": "claude", "enabled": true},
            {"id": "home", "name": "Home Claude", "provider": "claude", "enabled": true},
            {"id": "codex", "name": "Codex", "provider": "codex", "enabled": true}
        ], "limits": {"home": 2000}}"#).unwrap()
    }

    #[test]
    fn names_the_session_account_and_the_one_routing_starts_with() {
        let account = json!({"id": "work", "name": "Work Claude", "provider": "claude"});

        let sent = message(&settings(), Some(&account), "/Users/demo", NOW);

        assert_eq!(sent["type"], "settings");
        assert_eq!((&sent["home"], &sent["account"], &sent["routeAccount"]), (&json!("/Users/demo"), &json!("Work Claude"), &json!("Work Claude")));
        assert_eq!(sent["accounts"][1]["availableAfter"], json!(2000.0));
    }

    #[test]
    fn names_who_each_account_is_signed_in_as() {
        let home = std::env::temp_dir().join(format!("vcx-sheet-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join(".claude.json"), json!({"oauthAccount": {"emailAddress": "home@example.com"}}).to_string()).unwrap();
        std::fs::create_dir_all(home.join(".gemini/antigravity-cli/log")).unwrap();
        std::fs::write(home.join(".gemini/antigravity-cli/log/cli-1.log"), "I1 OAuth: authenticated successfully as agy@example.com\n").unwrap();

        let sent = message(&settings(), None, &home.to_string_lossy(), NOW);

        assert_eq!((&sent["accounts"][0]["signedIn"], &sent["accounts"][2]["signedIn"], &sent["agy"]["signedIn"]), (&json!("home@example.com"), &Value::Null, &json!("agy@example.com")));
    }

    #[test]
    fn names_no_login_for_an_account_on_a_token() {
        let home = std::env::temp_dir().join(format!("vcx-sheet-token-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join(".claude.json"), json!({"oauthAccount": {"emailAddress": "home@example.com"}}).to_string()).unwrap();
        let mut settings = settings();
        assert!(settings.set_account_token_ending("home", "-123"));
        let account = json!({"id": "home", "name": "Home Claude", "provider": "claude"});

        let sent = message(&settings, Some(&account), &home.to_string_lossy(), NOW);

        assert_eq!((&sent["accounts"][1]["tokenEnding"], &sent["accounts"][1]["signedIn"], &sent["accountId"]), (&json!("-123"), &Value::Null, &json!("home")));
    }

    #[test]
    fn routes_through_the_first_available_claude_account_for_another_provider() {
        let account = json!({"id": "codex", "name": "Codex", "provider": "codex"});

        let sent = message(&settings(), Some(&account), "/Users/demo", NOW);

        assert_eq!((&sent["account"], &sent["routeAccount"]), (&json!("Codex"), &json!("Work Claude")));
    }

    #[test]
    fn names_codex_as_the_router_when_claude_is_unavailable() {
        let mut settings = settings();
        assert!(settings.set_account_enabled("work", false));
        let account = json!({"id": "work", "name": "Work Claude", "provider": "claude"});

        let sent = message(&settings, Some(&account), "/Users/demo", NOW);

        assert_eq!(sent["routeAccount"], "Codex");
    }
}
