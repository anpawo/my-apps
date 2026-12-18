//! A website: its day's messages (`website.rs`).

use super::website;
use vcx_config::Provider;

#[allow(non_upper_case_globals)]
pub(crate) const Own: website::Own = website::Own(Provider::Qwenchat);
