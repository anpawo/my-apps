use super::{Catalog, ContextWindow, Environment, Facts, Features, Login, Shortcut, Subagents, Token};
use serde_json::Value;
use std::path::{Path, PathBuf};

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

/// The effort his Claude settings give `model`: its `modelSettings` entry over `effortLevel`, the folder closest to `cwd` last.
fn configured_effort(home: Option<&str>, cwd: &str, model: &str) -> Option<String> {
    let base = home.map_or_else(|| crate::homes::home_directory().join(FACTS.home), PathBuf::from);
    let folders: Vec<&Path> = Path::new(cwd).ancestors().collect();
    let files = std::iter::once(base.join("settings.json")).chain(folders.iter().rev().flat_map(|folder| [".claude/settings.json", ".claude/settings.local.json"].map(|name| folder.join(name))));
    let (mut effort, mut model_effort) = (None, None);
    for file in files {
        let Some(settings @ Value::Object(_)) = std::fs::read(file).ok().and_then(|data| serde_json::from_slice(&data).ok()) else { continue };
        effort = settings["effortLevel"].as_str().map(str::to_owned).or(effort);
        model_effort = settings["modelSettings"][model]["effortLevel"].as_str().map(str::to_owned).or(model_effort);
    }
    model_effort.or(effort)
}

/// Looked for in his default folder, among every project's transcripts.
fn has_transcript(home: &Path, id: &str) -> bool {
    std::fs::read_dir(home.join(FACTS.home).join("projects")).into_iter().flatten().flatten().any(|project| project.path().join(format!("{id}.jsonl")).is_file())
}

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
    configured_effort: Some(configured_effort),
    fallback_effort: None,
    usage_rate_limited: true,
    rests_when_spent: false,
    pruned_by_chats: true,
    transcript: Some(has_transcript),
    processes: Some(".claude/sessions"),
    headless: true,
    ensure_flag: None,
    debate_script: None,
    probe_models: false,
    shortcuts: &[
        Shortcut { command: "fable", detail: "Switch to Claude Fable", model: Some("fable") },
        Shortcut { command: "opus", detail: "Switch to Claude Opus", model: Some("opus") },
    ],
    settings_command: None,
    environment: Environment { metered: &["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"], prefix: Some("CLAUDE"), thread: Some("CLAUDE_CODE_SESSION_ID") },
    servers: None,
    settings_page: None,
    start_settings: None,
};
