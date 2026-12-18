use super::{ContextWindow, Environment, Facts, Features, Subagents};
use crate::Settings;

/// A website he chats with: its model id in VCX, its key in the deep skill's `ask-web.mjs`, and its name.
pub struct Site {
    pub id: &'static str,
    pub key: &'static str,
    pub label: &'static str,
}

/// The first is the default.
pub const SITES: [Site; 3] = [
    Site { id: "kimi", key: "kimi", label: "Kimi" },
    Site { id: "deepseek", key: "deepseek", label: "DeepSeek" },
    Site { id: "qwen-chat", key: "qwenchat", label: "Qwen Chat" },
];

/// Its block in the Accounts tab: the sites it opens.
fn page(_settings: &Settings) -> serde_json::Value {
    serde_json::json!({"models": SITES.map(|site| site.label)})
}

/// The open models he chats with on their own websites, in headless Firefox signed in with his Firefox's session.
pub(super) const FACTS: Facts = Facts {
    name: "webchat",
    label: "Web chat",
    // It keeps no folder of its own: each conversation's site URL sits under ~/.local/state/vcx-web.
    home: ".local/state/vcx-web",
    command: None,
    login: None,
    fallback: false,
    thread_prefixed: true,
    features: Features {
        steer: false,
        send_now: false,
        unsend: false,
        images: false,
        effort: false,
        resume: true,
        question_tool: false,
        turn_modes: false,
        model_switch: true,
        resume_pointer: false,
        gateguard: false,
    },
    skill_prefix: None,
    catalogs: &[],
    subagents: Subagents::None,
    context_window: ContextWindow::Unknown,
    configured_effort: None,
    fallback_effort: None,
    usage_rate_limited: false,
    rests_when_spent: false,
    quiet_warnings: &[],
    pruned_by_chats: false,
    transcript: None,
    processes: None,
    // Each site has its own (ask-kimi.sh, ask-deepseek.sh), listed with the deep skill's other websites.
    debate_script: None,
    probe_models: false,
    settings_command: None,
    environment: Environment { metered: &[], prefix: None, thread: None },
    servers: None,
    settings_page: Some(page),
    start_settings: None,
};
