//! What the open models chatted with on their own websites share: each site is a provider of its own, whose name is
//! its key in the deep skill's `ask-web.mjs`, and each message one round of it in headless Firefox signed in with his
//! Firefox's session.

use super::{ContextWindow, Environment, Facts, Features, Subagents};
use crate::Settings;

/// Its block in the Accounts tab, which the page draws only once the core names it.
fn page(_settings: &Settings) -> serde_json::Value {
    serde_json::json!({})
}

pub(super) const fn facts(name: &'static str, label: &'static str, debate_script: &'static str) -> Facts {
    Facts {
        name,
        label,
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
            model_switch: false,
            resume_pointer: false,
            gateguard: false,
            holds: false,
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
        debate_script: Some(debate_script),
        probe_models: false,
        settings_command: None,
        environment: Environment { metered: &[], prefix: None, thread: None },
        servers: None,
        settings_page: Some(page),
        start_settings: None,
    }
}
