use super::{Catalog, ContextWindow, Environment, Facts, Features, Login, Subagents, Token};

// shortcut: the Claude CLI reference, as Commands.swift lists it; refresh it with Codex's catalog.
const NAMES: &str = "add-dir advisor agents artifact-capabilities artifact-diagramming artifacts auto-mode-setup autocompact autofix-pr background batch branch btw bug cd chrome claude-api claude-in-chrome clear code-review color compact config context copy cost dataviz debug deep-research design design-login design-sync desktop diff doctor effort exit export fast feedback fewer-permission-prompts focus fork goal heapdump help hooks ide import init insights install-github-app install-slack-app keybindings list-agents login logout loop mcp memory mobile model output-style passes permissions plan plugin plugin-authoring powerup pr-comments privacy-settings radio rate-limit-options recap release-notes reload-plugins reload-skills remote-control remote-env rename restart resume review rewind run run-skill-generator sandbox schedule scroll-speed security-review setup-bedrock setup-vertex simplify skill-doctor skills slides stats status statusline stickers stop subtask tasks team-onboarding teleport terminal-setup theme tui ultraplan ultrareview update-config upgrade usage usage-credits verify vim voice web-setup workflow-authoring workflows";

pub(super) const COMMANDS: Catalog = Catalog {
    namespace: "/claude:",
    names: NAMES,
    aliases: &[("permissions", "perms"), ("config", "settings"), ("cd", "dir"), ("context", "tokens"), ("cost", "tokens"), ("memory", "instructions"), ("restart", "reconnect"), ("reload-skills", "skills"), ("reload-plugins", "reconnect")],
    source: "Claude",
    unavailable: "Claude CLI reference",
    described: "the Claude CLI reference",
};

pub const TOKEN_VARIABLE: &str = "CLAUDE_CODE_OAUTH_TOKEN";

pub(super) const FACTS: Facts = Facts {
    name: "claude",
    label: "Claude",
    home: ".claude",
    command: Some("claude"),
    login: Some(Login {
        variable: "CLAUDE_CONFIG_DIR",
        passes_default: false,
        sign_in: &["claude", "auth", "login", "--claudeai"],
        linked: &["settings.json", "CLAUDE.md", "skills", "agents", "commands", "plugins"],
        token: Some(Token {
            variable: TOKEN_VARIABLE,
            prefix: "sk-ant-oat",
            refused: "This is not a Claude subscription token: run claude setup-token and paste what it prints.",
        }),
    }),
    fallback: true,
    thread_prefixed: true,
    features: Features {
        steer: true,
        compact: false,
        review: false,
        send_now: true,
        unsend: true,
        images: true,
        effort: true,
        resume: true,
        fork: false,
        rename: false,
        skills_list: false,
        question_tool: false,
        turn_modes: false,
        model_switch: false,
        slash_commands: true,
        resume_pointer: false,
        gateguard: true,
    },
    skill_prefix: Some("/"),
    catalogs: &[&COMMANDS],
    subagents: Subagents::Background,
    context_window: ContextWindow::Remembered,
    configured_effort: true,
    fallback_effort: None,
    usage_rate_limited: true,
    rests_when_spent: false,
    pruned_by_chats: true,
    environment: Environment { metered: &["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"], prefix: Some("CLAUDE") },
    servers: None,
    settings_page: None,
    start_settings: None,
};
