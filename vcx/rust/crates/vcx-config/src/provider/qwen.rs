use super::{ContextWindow, Facts, Features, Subagents};
use crate::Settings;

/// Its endpoint, proxy, model and the servers he left enabled.
fn start_settings(settings: &Settings) -> Vec<String> {
    let qwen = settings.qwen();
    [qwen.url, qwen.proxy, qwen.model].into_iter().chain(settings.enabled_qwen_servers()).collect()
}

pub(super) const FACTS: Facts = Facts {
    name: "qwen",
    label: "Qwen",
    home: ".gemini/antigravity-cli",
    command: None,
    login: None,
    fallback: false,
    thread_prefixed: true,
    features: Features {
        steer: false,
        compact: false,
        review: false,
        send_now: false,
        unsend: false,
        images: true,
        effort: false,
        resume: false,
        fork: false,
        rename: false,
        skills_list: false,
        question_tool: false,
        turn_modes: false,
        model_switch: false,
        slash_commands: false,
        resume_pointer: false,
        gateguard: false,
    },
    skill_prefix: None,
    catalogs: &[],
    subagents: Subagents::None,
    context_window: ContextWindow::Unknown,
    configured_effort: false,
    fallback_effort: Some("off"),
    usage_rate_limited: false,
    rests_when_spent: false,
    pruned_by_chats: false,
    start_settings: Some(start_settings),
};
