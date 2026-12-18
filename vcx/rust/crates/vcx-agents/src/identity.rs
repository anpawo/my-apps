//! Who a subscription account is signed in as, read from what the provider's own login left in its folder.

use crate::connection::SignedIn;
use serde_json::Value;
use std::path::Path;
use vcx_config::Provider;

/// How `provider`'s login is read; none for one that keeps no login.
pub fn reader(provider: Provider) -> Option<SignedIn> {
    crate::providers::signed_in(provider)
}

/// The email of the login in `profile`, or in the provider's default folder under `home` when there is none.
pub fn signed_in(provider: Provider, profile: Option<&Path>, home: &Path) -> Option<String> {
    reader(provider)?(profile, home)
}

/// The plan of the login in `profile`, or in the provider's default folder under `home` when there is none.
pub fn plan(provider: Provider, profile: Option<&Path>, home: &Path) -> Option<String> {
    crate::providers::plan(provider)?(profile, home)
}

pub(crate) fn read(file: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

#[cfg(test)]
pub(crate) fn scratch(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("vcx-identity-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_nobody_for_a_folder_no_login_finished_in() {
        let home = scratch("empty");

        let named = Provider::ALL.map(|provider| signed_in(provider, None, &home));

        assert_eq!(named, Provider::ALL.map(|_| None));
    }
}
