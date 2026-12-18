use super::{Facts, website};

/// Zhipu's GLM through the Z.ai API, its free GLM-4.7-Flash: its website asks a captcha of every message from a
/// headless browser.
pub(super) const FACTS: Facts = website::facts("glm", "GLM", "ask-glm.sh");
