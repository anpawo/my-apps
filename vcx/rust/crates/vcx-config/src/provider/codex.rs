use super::{Catalog, ContextWindow, Environment, Facts, Features, Login, SettingsCommand, Shortcut, Subagents, claude};
use serde_json::Value;
use std::path::Path;

const FULL_WINDOW_PERCENT: i64 = 100;

// shortcut: Codex 0.166.0's built-ins, copied by hand; refresh it with the Claude CLI reference.
const NAMES: &str = "model presets daybreak ide permissions keymap vim setup-default-sandbox experimental approve memories skills import hooks review rename new archive delete resume fork worktree app init compact config recap plan voice goal agents side btw copy export raw tui diff mention status daemon warnings cd pwd usage debug-config title statusline theme pets mcp apps plugins logout quit exit feedback ps stop clear subagents cwd pet clean";

const COMMANDS: Catalog = Catalog {
    namespace: "/codex:",
    names: NAMES,
    aliases: &[("pwd", "dir"), ("cwd", "dir"), ("clean", "stop")],
    source: "Codex",
    unavailable: "Codex terminal action",
    described: "the Codex terminal catalog",
};

/// The window Codex's model cache gives `model` (or `configured`), cut to the share
/// Codex lets a conversation use.
fn context_window(model: &str, folder: &Path, configured: Option<i64>) -> Option<i64> {
    let cache: Value = serde_json::from_slice(&std::fs::read(folder.join("models_cache.json")).ok()?).ok()?;
    let entry = cache["models"].as_array()?.iter().find(|entry| entry["slug"] == model)?;
    let window = configured.or_else(|| entry["context_window"].as_i64()).filter(|window| *window > 0)?;
    let percent = entry["effective_context_window_percent"].as_i64().unwrap_or(FULL_WINDOW_PERCENT);
    (percent > 0 && percent <= FULL_WINDOW_PERCENT).then(|| window * percent / FULL_WINDOW_PERCENT)
}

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
    context_window: ContextWindow::Configured(context_window),
    configured_effort: None,
    fallback_effort: None,
    usage_rate_limited: false,
    rests_when_spent: true,
    pruned_by_chats: false,
    transcript: None,
    processes: None,
    headless: true,
    ensure_flag: None,
    debate_script: Some("ask-codex.sh"),
    probe_models: true,
    shortcuts: &[Shortcut { command: "codex", detail: "Switch to Codex and its newest model", model: None }],
    settings_command: Some(SettingsCommand { command: "rc", detail: "Connect this Mac to ChatGPT Remote for Codex · on, pair, status, off" }),
    environment: Environment { metered: &["OPENAI_API_KEY", "CODEX_API_KEY"], prefix: None, thread: None },
    servers: None,
    settings_page: None,
    start_settings: None,
};

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_codex_window_is_the_cached_or_configured_one_cut_to_its_effective_share() {
        let home = std::env::temp_dir().join(format!("vcx-window-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let cache = json!({"models": [{"slug": "gpt", "context_window": 200_000, "effective_context_window_percent": 95}, {"slug": "odd", "context_window": 1000, "effective_context_window_percent": 0}]});
        std::fs::write(home.join("models_cache.json"), cache.to_string()).unwrap();

        let windows = [context_window("gpt", &home, None), context_window("gpt", &home, Some(100_000)), context_window("odd", &home, None), context_window("missing", &home, None)];

        assert_eq!(windows, [Some(190_000), Some(95_000), None, None]);
        let _ = std::fs::remove_dir_all(home);
    }
}
