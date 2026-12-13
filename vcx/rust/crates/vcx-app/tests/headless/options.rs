//! The options of a run as each provider's command receives them.

use crate::scratch::*;
use serde_json::{Value, json};

fn both(name: &str) -> Scratch {
    Scratch::new(name, json!({"claude": [claude("Done")], "codex": [codex("DONE")]}))
}

fn hook(command: &str) -> String {
    json!({"hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": command}]}]}}).to_string()
}

#[test]
fn print_mode_tells_its_own_options_and_refuses_unknown_ones_before_it_runs() {
    let scratch = both("usage");

    let (help, unknown) = (scratch.run(&["-p", "--help"]), scratch.run(&["-p", "--unsupported-security-flag", "Task"]));

    assert!(help.status.success() && text(&help.stdout).starts_with("usage: vcx -p"), "{}", text(&help.stdout));
    assert_eq!(unknown.status.code(), Some(2));
    assert!(text(&unknown.stderr).contains("unrecognized arguments: --unsupported-security-flag"), "{}", text(&unknown.stderr));
    assert!(scratch.calls().is_empty());
}

#[test]
fn an_instruction_file_is_added_to_the_system_prompt() {
    let scratch = both("instructions");
    scratch.write("work/instructions", "Use the task API before acting.");

    scratch.told(&["--append-system-prompt-file", "instructions"]);

    assert!(after(&scratch.arguments(), "--append-system-prompt").unwrap().contains("Use the task API before acting."));
}

#[test]
fn a_restricted_claude_never_gets_bypass() {
    let scratch = both("restricted");

    let modes = [&["--restricted"][..], &[]].map(|words| {
        scratch.told(words);
        after(&scratch.arguments(), "--permission-mode").unwrap().to_owned()
    });

    assert_eq!(modes, ["auto", "bypassPermissions"]);
}

#[test]
fn claudes_turns_are_capped_only_when_asked() {
    let scratch = both("turns");

    let caps = [&[][..], &["--max-turns", "5"]].map(|words| {
        scratch.told(words);
        after(&scratch.arguments(), "--max-turns").map(str::to_owned)
    });

    assert_eq!(caps, [None, Some("5".to_owned())]);
}

#[test]
fn claude_keeps_its_own_tools_when_codex_would_get_others() {
    let scratch = both("browser");
    let allowed = "Bash(playwright-cli:*),Read,Write,Glob,Grep";
    let servers = json!({"mcpServers": {"review": {"command": "fixture-mcp"}}}).to_string();

    scratch.told(&["--provider", "claude", "--model", "sonnet", "--permission-mode", "default", "--tools", "Bash,Read,Write,Glob,Grep", "--allowedTools", allowed, "--strict-mcp-config", "--codex-mcp-config", &servers]);

    let arguments = scratch.arguments();
    assert_eq!((after(&arguments, "--allowedTools"), after(&arguments, "--permission-mode")), (Some(allowed), Some("default")));
    assert!(holds(&arguments, "--strict-mcp-config") && !holds(&arguments, "--mcp-config"));
}

#[test]
fn codex_gets_the_mcp_servers_of_the_task() {
    let scratch = both("servers");
    scratch.write("work/mcp.json", &json!({"mcpServers": {"fixture": {"type": "stdio", "command": "fixture-mcp", "args": ["serve"]}}}).to_string());

    scratch.told(&["--provider", "codex", "--mcp-config", "mcp.json", "--strict-mcp-config"]);

    assert!(holds(&scratch.arguments(), "mcp_servers={\"fixture\"={\"command\"=\"fixture-mcp\",\"args\"=[\"serve\"],\"enabled\"=true}}"), "{:?}", scratch.arguments());
}

#[test]
fn a_sealed_codex_loses_its_local_tools_and_keeps_the_web() {
    let scratch = both("sealed");
    scratch.write(".codex/config.toml", "[mcp_servers.lightpanda]\ncommand=\"lightpanda\"\n");

    scratch.told(&["--provider", "codex", "--tools", "WebSearch,WebFetch", "--strict-mcp-config"]);

    let (arguments, cwd) = (scratch.arguments(), scratch.calls()[0]["cwd"].clone());
    for option in ["--ignore-user-config", "features.shell_tool=false", "features.view_image=false", "features.plugins=false", "features.hooks=false", "web_search=\"live\"", "sandbox_mode=\"read-only\""] {
        assert!(holds(&arguments, option), "{option}: {arguments:?}");
    }
    assert!(!holds(&arguments, "--dangerously-bypass-approvals-and-sandbox"));
    // His configuration is not read at all: naming its server would leave it half described.
    assert!(!holds(&arguments, "mcp_servers.lightpanda.enabled=false"));
    assert_ne!(cwd, json!(scratch.home.join("work")));
}

#[test]
fn codex_gets_the_hook_of_the_task_behind_the_guard_of_its_tools() {
    let scratch = both("hook");

    scratch.told(&["--provider", "codex", "--tools", "Bash", "--settings", &hook("deny-command")]);

    let arguments = scratch.arguments();
    let hooks = arguments.iter().find(|word| word.starts_with("hooks.PreToolUse=")).unwrap();
    assert!(holds(&arguments, "features.hooks=true") && hooks.contains("deny-command") && hooks.contains("--check-tools Bash"), "{hooks}");
    assert_eq!(arguments.iter().filter(|word| *word == "--dangerously-bypass-hook-trust").count(), 1);
}

#[test]
fn the_guard_codex_is_given_refuses_every_tool_the_task_left_out() {
    let scratch = both("guard");
    scratch.told(&["--provider", "codex", "--tools", "Bash"]);
    let arguments = scratch.arguments();
    let hooks = arguments.iter().find_map(|word| word.strip_prefix("hooks.PreToolUse=")).unwrap();
    let guard: String = serde_json::from_str(hooks.split("\"command\"=").nth(2).or(hooks.split("\"command\"=").last()).unwrap().split_inclusive('"').take(2).collect::<String>().as_str()).unwrap();

    let status = |guard: &str, tool: &str| {
        let mut hook = std::process::Command::new("/bin/sh");
        let mut child = hook.args(["-c", guard]).stdin(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), json!({"tool_name": tool}).to_string().as_bytes()).unwrap();
        child.wait().unwrap().code()
    };

    assert_eq!(["Bash", "apply_patch", "Read"].map(|tool| status(&guard, tool)), [Some(0), Some(2), Some(2)]);
}

#[test]
fn the_default_mode_asked_for_never_becomes_his_bypass() {
    let scratch = both("default-mode");
    scratch.settings(json!({"mode": "bypass"}));

    scratch.told(&["--provider", "codex", "--permission-mode", "default"]);

    let arguments = scratch.arguments();
    assert!(holds(&arguments, "read-only") && !holds(&arguments, "--dangerously-bypass-approvals-and-sandbox"), "{arguments:?}");
}

#[test]
fn a_schema_is_answered_in_a_field_of_its_own_or_the_run_failed() {
    let schema = r#"{"type":"object"}"#;
    let good = Scratch::new("schema", json!({"claude": [claude("```json\n{\"found\": 2}\n```")]}));
    let bad = Scratch::new("no-schema", json!({"claude": [claude("Two were found")]}));

    let told = [&good, &bad].map(|scratch| scratch.told(&["--json-schema", schema]));

    assert_eq!((told[0].0, &told[0].1["structured_output"]), (0, &json!({"found": 2})));
    assert_eq!((told[1].0, &told[1].1["structured_output"]), (1, &Value::Null));
}
