//! Who a Codex login is signed in as.

use crate::identity::read;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;
use std::path::Path;
use vcx_config::Provider;

/// Where the ChatGPT plan sits in the login's token claims.
const AUTH_CLAIMS: &str = "https://api.openai.com/auth";
/// A ChatGPT plan id whose name is more than the id capitalized (`plus` is Plus).
const PLANS: [(&str, &str); 1] = [("prolite", "Pro Lite")];

/// The email of the login in `profile`, or in the default folder under `home` when there is none.
pub(super) fn signed_in(profile: Option<&Path>, home: &Path) -> Option<String> {
    claims(profile, home)?["email"].as_str().map(str::to_owned)
}

/// The ChatGPT plan the login runs on (`Pro`, `Pro Lite`, `Plus`).
pub(super) fn plan(profile: Option<&Path>, home: &Path) -> Option<String> {
    let id = claims(profile, home)?[AUTH_CLAIMS]["chatgpt_plan_type"].as_str()?.to_lowercase();
    let named = PLANS.iter().find(|(known, _)| *known == id).map(|(_, name)| (*name).to_owned());
    named.or_else(|| {
        let mut letters = id.chars();
        letters.next().map(|first| first.to_uppercase().chain(letters).collect())
    })
}

fn claims(profile: Option<&Path>, home: &Path) -> Option<Value> {
    let folder = home.join(Provider::Codex.facts().home);
    let auth = read(&profile.map_or(folder, Path::to_path_buf).join("auth.json"))?;
    let claims = auth["tokens"]["id_token"].as_str()?.split('.').nth(1)?;
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(claims.trim_end_matches('=')).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::scratch;
    use serde_json::json;
    use std::fs;

    fn codex_auth(email: &str) -> String {
        let claims = URL_SAFE_NO_PAD.encode(json!({"email": email}).to_string());
        json!({"tokens": {"id_token": format!("header.{claims}.signature")}}).to_string()
    }

    #[test]
    fn names_a_codex_login_from_its_token_claims() {
        let home = scratch("codex");
        let profile = home.join("second");
        fs::create_dir_all(home.join(".codex")).unwrap();
        fs::create_dir_all(&profile).unwrap();
        fs::write(home.join(".codex/auth.json"), codex_auth("home@example.com")).unwrap();
        fs::write(profile.join("auth.json"), codex_auth("second@example.com")).unwrap();

        let named = (signed_in(None, &home), signed_in(Some(&profile), &home));

        assert_eq!(named, (Some("home@example.com".to_owned()), Some("second@example.com".to_owned())));
    }

    #[test]
    fn names_the_chatgpt_plan_from_the_token_claims() {
        let home = scratch("codex-plan");
        let profile = home.join("plus");
        fs::create_dir_all(home.join(".codex")).unwrap();
        fs::create_dir_all(&profile).unwrap();
        let auth = |plan: &str| {
            let claims = URL_SAFE_NO_PAD.encode(json!({"email": "a@example.com", AUTH_CLAIMS: {"chatgpt_plan_type": plan}}).to_string());
            json!({"tokens": {"id_token": format!("header.{claims}.signature")}}).to_string()
        };
        fs::write(home.join(".codex/auth.json"), auth("prolite")).unwrap();
        fs::write(profile.join("auth.json"), auth("plus")).unwrap();

        let named = (plan(None, &home), plan(Some(&profile), &home));

        assert_eq!(named, (Some("Pro Lite".to_owned()), Some("Plus".to_owned())));
    }
}
