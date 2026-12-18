//! Who a Claude login is signed in as.

use crate::identity::read;
use std::path::Path;
use vcx_config::Provider;

/// The email of the login in `profile`, or in the default folder under `home` when there is none.
pub(super) fn signed_in(profile: Option<&Path>, home: &Path) -> Option<String> {
    account(profile, home)?["emailAddress"].as_str().map(str::to_owned)
}

/// The plan Claude names the login's subscription by (`Ultra`, `Max`, `Pro`).
pub(super) fn plan(profile: Option<&Path>, home: &Path) -> Option<String> {
    account(profile, home)?["planDisplayName"].as_str().filter(|plan| !plan.is_empty()).map(str::to_owned)
}

fn account(profile: Option<&Path>, home: &Path) -> Option<serde_json::Value> {
    let folder = home.join(Provider::Claude.facts().home);
    // Claude keeps the default login's file beside `~/.claude`, a profile's inside its folder.
    let profile = profile.filter(|profile| *profile != folder);
    let file = profile.map_or_else(|| home.join(".claude.json"), |profile| profile.join(".claude.json"));
    Some(read(&file)?["oauthAccount"].take())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::scratch;
    use serde_json::json;
    use std::fs;

    #[test]
    fn names_the_default_claude_login_from_the_file_beside_its_folder() {
        let home = scratch("claude-default");
        fs::write(home.join(".claude.json"), json!({"oauthAccount": {"emailAddress": "home@example.com"}}).to_string()).unwrap();

        let named = signed_in(None, &home);
        let as_profile = signed_in(Some(&home.join(".claude")), &home);

        assert_eq!((named.as_deref(), as_profile.as_deref()), (Some("home@example.com"), Some("home@example.com")));
    }

    #[test]
    fn reads_the_plan_claude_names_the_login_by() {
        let home = scratch("claude-plan");
        fs::write(home.join(".claude.json"), json!({"oauthAccount": {"emailAddress": "home@example.com", "planDisplayName": "Ultra"}}).to_string()).unwrap();

        let named = plan(None, &home);

        assert_eq!(named.as_deref(), Some("Ultra"));
    }

    #[test]
    fn names_a_claude_profile_from_the_file_inside_it() {
        let home = scratch("claude-profile");
        let profile = home.join("work");
        fs::create_dir_all(&profile).unwrap();
        fs::write(home.join(".claude.json"), json!({"oauthAccount": {"emailAddress": "home@example.com"}}).to_string()).unwrap();
        fs::write(profile.join(".claude.json"), json!({"oauthAccount": {"emailAddress": "work@example.com"}}).to_string()).unwrap();

        let named = signed_in(Some(&profile), &home);

        assert_eq!(named.as_deref(), Some("work@example.com"));
    }
}
