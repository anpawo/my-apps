use super::{Catalog, ContextWindow, Environment, Facts, Features, Login, Subagents, claude};

// shortcut: Codex 0.166.0's built-ins, as Commands.swift lists them; refresh it with the Claude CLI reference.
const NAMES: &str = "model presets daybreak ide permissions keymap vim setup-default-sandbox experimental approve memories skills import hooks review rename new archive delete resume fork worktree app init compact config recap plan voice goal agents side btw copy export raw tui diff mention status daemon warnings cd pwd usage debug-config title statusline theme pets mcp apps plugins logout quit exit feedback ps stop clear subagents cwd pet clean";

const COMMANDS: Catalog = Catalog {
    namespace: "/codex:",
    names: NAMES,
    aliases: &[("pwd", "dir"), ("cwd", "dir"), ("clean", "stop")],
    source: "Codex",
    unavailable: "Codex terminal action",
    described: "the Codex terminal catalog",
};

pub(super) const FACTS: Facts = Facts {
    name: "codex",
    label: "Codex",
    home: ".codex",
    command: Some("codex"),
    login: Some(Login {
        variable: "CODEX_HOME",
        passes_default: true,
        sign_in: &["codex", "login", "--device-auth"],
        linked: &["config.toml", "AGENTS.md", "skills", "plugins"],
        token: None,
    }),
    fallback: true,
    thread_prefixed: false,
    features: Features {
        steer: true,
        compact: true,
        review: true,
        send_now: false,
        unsend: false,
        images: true,
        effort: true,
        resume: true,
        fork: true,
        rename: true,
        skills_list: true,
        question_tool: true,
        turn_modes: true,
        model_switch: true,
        slash_commands: false,
        resume_pointer: true,
        gateguard: true,
    },
    skill_prefix: Some("$"),
    // His Claude commands run translated for Codex, so their names are mapped too.
    catalogs: &[&COMMANDS, &claude::COMMANDS],
    subagents: Subagents::Items,
    context_window: ContextWindow::Configured,
    configured_effort: false,
    fallback_effort: None,
    usage_rate_limited: false,
    rests_when_spent: true,
    pruned_by_chats: false,
    environment: Environment { metered: &["OPENAI_API_KEY", "CODEX_API_KEY"], prefix: None },
    servers: None,
    settings_page: None,
    start_settings: None,
};
