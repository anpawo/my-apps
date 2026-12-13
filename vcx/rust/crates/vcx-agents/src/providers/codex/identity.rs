//! Who a Codex login is signed in as.

use crate::identity::read;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;
use std::path::Path;
use vcx_config::Provider;

/// The email of the login in `profile`, or in the default folder under `home` when there is none.
pub(super) fn signed_in(profile: Option<&Path>, home: &Path) -> Option<String> {
    let folder = home.join(Provider::Codex.facts().home);
    let auth = read(&profile.map_or(folder, Path::to_path_buf).join("auth.json"))?;
    let claims = auth["tokens"]["id_token"].as_str()?.split('.').nth(1)?;
    let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(claims.trim_end_matches('=')).ok()?).ok()?;
    claims["email"].as_str().map(str::to_owned)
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
}
