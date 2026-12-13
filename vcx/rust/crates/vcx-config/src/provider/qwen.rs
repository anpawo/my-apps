mod settings;

use super::{ContextWindow, Environment, Facts, Features, SettingsCommand, Subagents};
pub use settings::{HOSTS, MODEL, PC_MODELS, PC_SERVICES, PROXY, Qwen, URL};

/// Run through `background.py`.
pub const ENSURE_FLAG: &str = "--ensure-qwen";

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
    configured_effort: None,
    fallback_effort: Some("off"),
    usage_rate_limited: false,
    rests_when_spent: false,
    pruned_by_chats: false,
    transcript: None,
    processes: None,
    headless: true,
    ensure_flag: Some(ENSURE_FLAG),
    debate_script: Some("ask-qwen.sh"),
    probe_models: false,
    shortcuts: &[],
    settings_command: Some(SettingsCommand { command: "qwen", detail: "Configure url, proxy, or model" }),
    environment: Environment { metered: &[], prefix: None, thread: None },
    servers: Some(settings::SERVERS),
    settings_page: Some(settings::page),
    start_settings: Some(settings::start),
};
