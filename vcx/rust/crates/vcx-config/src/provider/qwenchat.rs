use super::{Facts, website};

/// Alibaba's Qwen Chat at chat.qwen.ai, apart from the Qwen model he runs on his PC.
pub(super) const FACTS: Facts = website::facts("qwenchat", "Qwen Chat", "ask-qwenchat.sh");
