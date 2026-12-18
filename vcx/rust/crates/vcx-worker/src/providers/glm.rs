//! GLM through the Z.ai API: what every site does (`website.rs`), with the deep skill's `ask-glm.mjs` for runner.

use super::website;
use vcx_agents::Connection;
use vcx_config::Provider;

#[allow(non_upper_case_globals)]
pub(crate) const Own: website::Own = website::Own { provider: Provider::Glm, runner: "ask-glm.mjs", wrap: Connection::Glm };
