//! A website: what every site does (`website.rs`).

use super::website;
use vcx_agents::Connection;
use vcx_config::Provider;

#[allow(non_upper_case_globals)]
pub(crate) const Own: website::Own = website::Own { provider: Provider::Deepseek, runner: vcx_agents::website::SITES, wrap: Connection::Deepseek };
