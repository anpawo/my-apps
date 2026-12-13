//! Which account runs a task, and when another may take it over.

use crate::scratch::*;
use serde_json::{Value, json};

const LIMIT: &str = "Usage limit reached";
const STOPPED: &str = "Automatic replay was stopped";

fn plan(claude: Value, codex: Value) -> Value {
    json!({"claude": [claude], "codex": [codex]})
}

#[test]
fn a_spent_account_hands_the_whole_task_on_and_its_limit_is_kept() {
    let scratch = Scratch::new("spent", plan(claude_failed(LIMIT), codex("DONE")));

    let (status, told) = scratch.told(&[]);

    let record = scratch.record(session(&told));
    let calls = scratch.calls();
    assert_eq!((status, &told["provider"], &told["result"]), (0, &json!("codex"), &json!("DONE")));
    assert_eq!(scratch.called(), ["claude", "codex"]);
    assert!(calls[1]["input"].as_str().unwrap().contains("claude-thread") && calls[1]["input"].as_str().unwrap().contains("Task"), "{calls:?}");
    assert!(!holds(&scratch.arguments(), "resume"));
    assert!(scratch.limits()["claude-default"].is_number());
    assert!(session(&told).starts_with("native:"));
    assert_eq!((&record["threadId"], &record["accountId"]), (&json!("codex-thread"), &json!("codex-default")));
}

#[test]
fn a_failure_that_is_no_limit_is_never_replayed_elsewhere() {
    let scratch = Scratch::new("failure", plan(claude_failed("Network disconnected"), codex("DONE")));

    let (status, told) = scratch.told(&["--no-session-persistence"]);

    assert_eq!((status, &told["is_error"]), (1, &json!(true)));
    assert_eq!(scratch.called(), ["claude"]);
}

#[test]
fn a_limit_after_a_tool_ran_keeps_what_ran_and_is_never_replayed() {
    let spent = json!({"type": "result", "result": LIMIT, "session_id": "partial", "is_error": true});
    let [call, output] = claude_tool();
    let claude = json!({"out": [call, output, spent], "exit": 1});

    for (provider, plan) in [("claude", plan(claude, codex("DONE"))), ("codex", plan(claude_failed(LIMIT), codex_failed(&codex_tool(), LIMIT)))] {
        let scratch = Scratch::new(&format!("after-tool-{provider}"), plan);
        let (status, told) = scratch.told(&["--provider", provider]);

        assert_eq!(scratch.called(), [provider]);
        assert_eq!((status, &told["usage_limited_after_tools"]), (1, &json!(true)));
        assert!(told["result"].as_str().unwrap().contains(STOPPED), "{told}");
        assert!(scratch.record(session(&told)).to_string().contains("SENT_ONCE"));
    }
}

#[test]
fn a_signed_out_codex_hands_the_task_on() {
    let scratch = Scratch::new("signed-out", plan(claude("Done"), codex_failed(&[], "Not logged in")));

    let (_, told) = scratch.told(&["--provider", "codex", "--no-session-persistence"]);

    assert_eq!(told["provider"], "claude");
    assert_eq!(scratch.called(), ["codex", "claude"]);
}

#[test]
fn a_claude_that_cannot_start_never_moves_its_task() {
    let signed_out = Scratch::new("claude-signed-out", plan(claude_failed("Not logged in. Please run /login"), codex("DONE")));
    let missing = Scratch::new("claude-missing", plan(Value::Null, codex("DONE")));
    missing.uninstall("claude");

    let told = [&signed_out, &missing].map(|scratch| scratch.told(&["--no-session-persistence"]).1);

    assert_eq!(told.map(|told| told["result"].clone()), ["claude: authentication unavailable", "claude: command not installed"]);
    assert_eq!((signed_out.called(), missing.called()), (vec!["claude".to_owned()], Vec::new()));
}

#[test]
fn a_limit_after_a_started_file_change_says_its_outcome_is_unknown() {
    let change = json!({"type": "item.started", "item": {"id": "patch", "type": "file_change", "changes": [{"path": "fixture.txt"}]}});
    let scratch = Scratch::new("file-change", plan(claude("Done"), codex_failed(&[change], LIMIT)));

    let (_, told) = scratch.told(&["--provider", "codex", "--no-session-persistence"]);

    let said = told["result"].as_str().unwrap();
    assert_eq!(scratch.called(), ["codex"]);
    assert!(said.contains("Outcome unknown") && said.contains(STOPPED), "{said}");
}

#[test]
fn a_claude_that_ends_without_a_result_keeps_the_action_it_started() {
    let [call, _] = claude_tool();
    let scratch = Scratch::new("no-result", plan(json!({"out": [call], "err": LIMIT, "exit": 1}), codex("DONE")));

    let (_, told) = scratch.told(&["--no-session-persistence"]);

    assert_eq!(scratch.called(), ["claude"]);
    assert!(told["result"].as_str().unwrap().contains("Outcome unknown"), "{told}");
}

#[test]
fn codex_warnings_neither_stop_a_run_nor_hide_a_limit() {
    let reconnects = json!({"type": "error", "message": "Reconnecting... 1/5"});
    let warns = json!({"type": "item.completed", "item": {"id": "warning", "type": "error", "message": "Hooks are enabled"}});
    let answers = Scratch::new("reconnects", plan(claude("Done"), codex_after(&[reconnects], "DONE")));
    let spent = Scratch::new("warns", plan(claude("Done"), codex_failed(&[warns], LIMIT)));
    let only_error = Scratch::new("only-error", plan(claude("Done"), json!({"out": [{"type": "error", "message": LIMIT}], "exit": 1})));

    let told = [&answers, &spent, &only_error].map(|scratch| scratch.told(&["--provider", "codex"]).1);

    assert_eq!(told.map(|told| (told["provider"].clone(), told["result"].clone())), [("codex", "DONE"), ("claude", "Done"), ("claude", "Done")].map(|(provider, said)| (json!(provider), json!(said))));
}

#[test]
fn an_event_of_the_wrong_shape_keeps_what_ran_and_is_never_replayed() {
    let codex_shapes = [json!("{invalid JSON"), json!({"type": "item.completed", "item": null})];
    let claude_shapes = [
        json!({"type": "stream_event", "event": {"content_block": null}}),
        json!({"type": "stream_event", "event": {"content_block": []}}),
        json!({"type": "assistant", "message": {"content": {}}}),
        json!({"type": "assistant", "message": {"content": "invalid"}}),
        json!({"type": "assistant", "message": {"content": null}}),
        json!({"type": "assistant", "message": {"content": [null]}}),
        json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "Bash"}]}}),
        json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "broken", "name": null}]}}),
    ];
    let broken = |tool: [Value; 2], shape: Value| json!({"out": [tool[0], tool[1], shape], "exit": 1});
    let codex = codex_shapes.map(|shape| ("codex", broken(codex_tool(), shape)));
    let claude = claude_shapes.map(|shape| ("claude", broken(claude_tool(), shape)));

    for (index, (provider, answer)) in codex.into_iter().chain(claude).enumerate() {
        let scratch = Scratch::new(&format!("shape-{index}"), json!({provider: [answer]}));
        let (status, told) = scratch.told(&["--provider", provider]);

        assert_eq!((status, scratch.called()), (1, vec![provider.to_owned()]), "{index}: {told}");
        assert!(scratch.record(session(&told)).to_string().contains("SENT_ONCE"), "{index}");
    }
}

#[test]
fn a_rejected_claude_rests_until_its_own_reset_and_codex_takes_the_tools_meant_for_it() {
    let rejected = json!({"out": [{"type": "rate_limit_event", "rate_limit_info": {"status": "rejected", "resetsAt": FAR}}], "exit": 1});
    let scratch = Scratch::new("rejected", plan(rejected, codex("Review done")));
    let servers = json!({"mcpServers": {"review": {"command": "fixture-mcp"}}}).to_string();

    let (_, told) = scratch.told(&["--tools", "Bash,Read,Write,Glob,Grep", "--strict-mcp-config", "--codex-mcp-config", &servers, "--no-session-persistence"]);

    let arguments = scratch.arguments();
    assert_eq!(told["provider"], "codex");
    assert_eq!(scratch.limits()["claude-default"].as_f64(), Some(FAR as f64));
    for option in ["features.shell_tool=false", "sandbox_mode=\"read-only\"", "web_search=\"disabled\""] {
        assert!(holds(&arguments, option), "{option}: {arguments:?}");
    }
    assert!(arguments.iter().any(|word| word.starts_with("mcp_servers={\"review\"=")));
    assert!(!holds(&arguments, "--dangerously-bypass-hook-trust"));
}

#[test]
fn a_subscription_run_never_sends_its_prompt_to_an_account_billed_by_use() {
    let mut plan = plan(claude("Done"), codex("DONE"));
    plan["claude sign-in"] = json!([{"out": [{"loggedIn": true, "authMethod": "console"}]}]);
    plan["codex sign-in"] = json!([{"err": "Logged in using ChatGPT\n"}]);
    let scratch = Scratch::new("subscription", plan);

    let (_, told) = scratch.told(&["--subscription-only", "--no-session-persistence"]);

    assert_eq!(told["provider"], "codex");
    assert_eq!(scratch.called(), ["claude sign-in", "codex sign-in", "codex"]);
}

#[test]
fn a_spent_account_leaves_his_other_accounts_in_his_order() {
    let scratch = Scratch::new("order", json!({"claude": [claude_failed(LIMIT)], "codex": [codex("DONE")]}));
    scratch.settings(json!({"fallbackOrder": ["codex-default", "claude-other"], "accounts": [{"id": "claude-default", "provider": "claude"}, {"id": "claude-other", "provider": "claude", "home": "/tmp/other"}, {"id": "codex-default", "provider": "codex"}]}));
    scratch.usage(json!({"claude-default": {"rate": {"secondary": {"usedPercent": 100, "resetsAt": FAR}}}}));

    let (_, told) = scratch.told(&["--provider", "claude"]);

    let calls = scratch.calls();
    assert_eq!((scratch.called(), &told["provider"]), (vec!["claude".to_owned(), "codex".to_owned()], &json!("codex")));
    assert_eq!(calls[0]["environment"]["CLAUDE_CONFIG_DIR"], "/tmp/other");
}

#[test]
fn a_disabled_account_and_a_limited_one_are_left_out() {
    let accounts = |enabled: bool| json!([{"id": "claude-default", "provider": "claude", "enabled": enabled}, {"id": "codex-default", "provider": "codex"}]);
    let disabled = Scratch::new("disabled", plan(claude("Done"), codex("DONE")));
    disabled.settings(json!({"accounts": accounts(false)}));
    let limited = Scratch::new("limited", plan(claude("Done"), codex("DONE")));
    limited.settings(json!({"accounts": accounts(true), "limits": {"claude-default": FAR}}));
    let none = Scratch::new("none-left", plan(claude("Done"), codex("DONE")));
    none.settings(json!({"limits": {"claude-default": FAR, "codex-default": FAR}}));

    let told = [&disabled, &limited, &none].map(|scratch| scratch.told(&[]).1);

    assert_eq!(told.map(|told| told["result"].clone()), ["DONE", "DONE", "No enabled provider is available."]);
}

#[test]
fn an_account_never_inherits_the_profile_of_the_session_around_vcx() {
    let scratch = Scratch::new("profile", plan(claude("Done"), codex("DONE")));
    let around = |scratch: &Scratch| scratch.command(&["-p", "--provider", "codex", "Task"]).env("CODEX_HOME", "/tmp/other").env("CODEX_THREAD_ID", "other").env("OPENAI_API_KEY", "billed").env("KEPT", "yes").output().unwrap();

    around(&scratch);
    scratch.settings(json!({"accounts": [{"id": "codex-work", "provider": "codex", "home": "/tmp/selected"}]}));
    around(&scratch);

    let calls = scratch.calls();
    let [default, selected] = [&calls[0]["environment"], &calls[1]["environment"]];
    assert_eq!([&default["CODEX_HOME"], &default["CODEX_THREAD_ID"], &default["OPENAI_API_KEY"]], [&Value::Null; 3]);
    assert_eq!((&default["KEPT"], &selected["CODEX_HOME"]), (&json!("yes"), &json!("/tmp/selected")));
}
