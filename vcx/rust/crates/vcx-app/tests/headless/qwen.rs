//! Qwen, which VCX runs itself: its server's two APIs, its shell and what stops it.

use crate::scratch::*;
use serde_json::{Value, json};

const OPENAI: &str = "/v1/chat/completions";
const OLLAMA: &str = "/api/chat";
const VARIED: usize = 12;

fn said(text: &str) -> (u16, String) {
    (200, json!({"message": {"role": "assistant", "content": text}}).to_string())
}

fn runs(command: &str) -> (u16, String) {
    let call = json!({"function": {"name": "run_command", "arguments": {"command": command}}});
    (200, json!({"message": {"role": "assistant", "content": "", "tool_calls": [call]}}).to_string())
}

fn scratch(name: &str, answers: Vec<(u16, String)>) -> (Scratch, Server) {
    let (scratch, server) = (Scratch::new(name, json!({"claude": [claude("Claude's")]})), Server::start(answers));
    scratch.settings(server.settings(OLLAMA));
    (scratch, server)
}

fn qwen<'a>(words: &[&'a str]) -> Vec<&'a str> {
    ["--provider", "qwen"].into_iter().chain(words.iter().copied()).collect()
}

#[test]
fn a_command_and_its_output_go_back_to_a_llama_server_in_its_own_shape() {
    let call = json!({"id": "call-1", "type": "function", "function": {"name": "run_command", "arguments": "{\"command\": \"echo vcx\"}"}});
    let message = |message: Value| (200, json!({"choices": [{"message": message}]}).to_string());
    let (scratch, server) = scratch("llama", vec![message(json!({"role": "assistant", "content": null, "tool_calls": [call]})), message(json!({"role": "assistant", "content": "done"}))]);
    scratch.settings(server.settings(OPENAI));

    let (status, told) = scratch.told(&qwen(&["--tools", "Bash"]));

    let body = &server.asked()[1];
    let messages = body["messages"].as_array().unwrap();
    let [.., asked, output] = messages.as_slice() else { panic!("{messages:?}") };
    assert_eq!((status, &told["result"]), (0, &json!("done")));
    assert_eq!((&body["chat_template_kwargs"], &body["think"]), (&json!({"enable_thinking": false}), &Value::Null));
    assert_eq!(asked["tool_calls"][0]["function"]["name"], "run_command");
    assert_eq!(output, &json!({"role": "tool", "tool_call_id": "call-1", "content": "Exit: 0\nvcx\n"}));
}

#[test]
fn a_failure_after_a_command_keeps_it_and_is_never_replayed() {
    let failures = [(200, json!({"error": "Usage limit reached"}).to_string()), (500, String::new()), (200, "invalid JSON".to_owned())];

    for (index, failure) in failures.into_iter().enumerate() {
        for unsaved in [false, true] {
            let (scratch, _server) = scratch(&format!("late-{index}-{unsaved}"), vec![runs("echo SENT_ONCE"), failure.clone()]);
            let words = if unsaved { qwen(&["--no-session-persistence"]) } else { qwen(&[]) };
            let (status, told) = scratch.told(&words);

            let evidence = if unsaved { told["result"].to_string() } else { scratch.record(session(&told)).to_string() };
            assert_eq!(status, 1);
            assert!(evidence.contains("echo SENT_ONCE") && evidence.contains("Exit: 0"), "{index}: {evidence}");
            assert!(scratch.called().is_empty(), "{index}");
        }
    }
}

#[test]
fn a_hook_that_takes_too_long_stops_the_task_without_replaying_it() {
    let slow = json!({"hooks": {"PreToolUse": [{"hooks": [{"type": "command", "command": "sleep 5", "timeout": 1}]}]}}).to_string();
    let (scratch, _server) = scratch("slow-hook", vec![runs("echo hello")]);

    let (status, told) = scratch.told(&qwen(&["--settings", &slow]));

    assert_eq!((status, &told["result"]), (1, &json!("qwen timed out; the task was not replayed.")));
    assert!(scratch.called().is_empty());
}

#[test]
fn a_denied_command_and_one_his_hook_refuses_are_not_run() {
    let refusing = json!({"hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "echo blocked >&2; exit 2"}]}]}}).to_string();
    let (denied, _first) = scratch("denied", vec![runs("touch ran; git push"), said("Blocked")]);
    let (hooked, _second) = scratch("hooked", vec![runs("touch ran"), said("Blocked")]);

    let told = [denied.told(&qwen(&["--tools", "Bash", "--disallowedTools", "Bash(git push:*)"])), hooked.told(&qwen(&["--tools", "Bash", "--settings", &refusing]))];

    assert_eq!(told.map(|(_, told)| told["result"].clone()), ["Blocked", "Blocked"]);
    assert!(![denied, hooked].iter().any(|scratch| scratch.home.join("work/ran").exists()));
}

#[test]
fn a_sealed_task_and_one_refused_the_shell_offer_no_tool() {
    for (index, words) in [&["--tools", ""][..], &["--disallowedTools", "Bash"], &["--tools", "Bash", "--disallowedTools", "Bash"]].into_iter().enumerate() {
        let (scratch, server) = scratch(&format!("no-tool-{index}"), vec![said("Answer")]);
        let (_, told) = scratch.told(&qwen(words));

        assert_eq!((&server.asked()[0]["tools"], &told["result"]), (&Value::Null, &json!("Answer")));
    }
}

#[test]
fn a_task_that_needs_approval_or_mcp_servers_never_reaches_the_server() {
    let (approval, first) = scratch("approval", vec![said("Answer")]);
    let (servers, second) = scratch("mcp", vec![said("Answer")]);

    let (_, refused) = approval.told(&qwen(&["--permission-mode", "default"]));
    let (_, moved) = servers.told(&qwen(&["--mcp-config", r#"{"mcpServers":{}}"#]));

    assert!(refused["result"].as_str().unwrap().contains("requires command approval"), "{refused}");
    assert_eq!(moved["provider"], "claude");
    assert!(first.asked().is_empty() && second.asked().is_empty());
}

#[test]
fn the_same_command_and_output_three_times_is_a_loop_and_steps_have_no_cap() {
    let varied = (0..VARIED).map(|index| runs(&format!("echo {index}")));
    let (scratch, server) = scratch("loop", varied.chain([runs("echo error")]).collect());

    let (status, told) = scratch.told(&qwen(&["--tools", "Bash"]));

    assert_eq!(status, 1);
    assert!(told["result"].as_str().unwrap().contains("stopped as a loop"), "{told}");
    assert_eq!(server.asked().len(), VARIED + 3);
}

#[test]
fn a_failed_request_shows_the_servers_own_error() {
    let error = json!({"error": {"code": 500, "message": "Jinja Exception:\nUnexpected item type in content."}}).to_string();
    let (scratch, _server) = scratch("server-error", vec![(500, error)]);

    let (_, told) = scratch.told(&qwen(&["--tools", ""]));

    assert_eq!(told["result"], "Qwen request failed (22): Jinja Exception: Unexpected item type in content.");
}

#[test]
fn only_the_final_answer_is_told() {
    let answers = ["Answer", "<think>Reasoning</think>\nAnswer", "Reasoning</think>\nAnswer", "<think>Incomplete"];

    let told: Vec<_> = answers.iter().enumerate().map(|(index, answer)| scratch(&format!("answer-{index}"), vec![said(answer)]).0.told(&qwen(&["--tools", ""]))).collect();

    assert_eq!(told.iter().map(|(status, _)| *status).collect::<Vec<_>>(), [0, 0, 0, 1]);
    assert!(told[..3].iter().all(|(_, told)| told["result"] == "Answer"), "{told:?}");
}

#[test]
fn qwen_is_told_of_the_skills_it_can_read() {
    let (scratch, server) = scratch("skills", vec![said("Answer")]);
    let skill = scratch.write(".agents/skills/fixture/SKILL.md", "---\nname: fixture\ndescription: Use for fixture tasks\n---\nRead the fixture.\n");

    scratch.told(&qwen(&[]));

    let asked = server.asked();
    let system = asked[0]["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains(skill.to_str().unwrap()) && system.contains("Use for fixture tasks"), "{system}");
}

#[test]
fn qwen_runs_only_when_asked_and_hands_on_what_it_cannot_serve() {
    let (automatic, server) = scratch("automatic", vec![said("Qwen's")]);
    automatic.settings({
        let mut settings = server.settings(OLLAMA);
        settings["limits"] = json!({"claude-default": FAR, "codex-default": FAR});
        settings
    });
    let offline = Scratch::new("offline", json!({"claude": [claude("Claude's")]}));
    offline.settings(json!({"qwenURL": "http://127.0.0.1:9/v1/chat/completions", "qwenProxy": ""}));

    let (none, _) = automatic.told(&[]);
    let (_, asked) = automatic.told(&["--provider", "qwen"]);
    let (_, moved) = offline.told(&["--provider", "qwen"]);

    assert_eq!((none, &asked["result"], &moved["provider"]), (1, &json!("Qwen's"), &json!("claude")));
}

#[test]
fn the_readiness_flag_says_nothing_when_qwen_can_serve_and_why_when_it_cannot() {
    let (ready, _server) = scratch("ready", vec![said("Answer")]);
    let down = Scratch::new("down", json!({}));
    down.settings(json!({"qwenURL": "http://127.0.0.1:9/v1/chat/completions", "qwenProxy": ""}));

    let told = [&ready, &down].map(|scratch| scratch.run(&["--ensure-qwen"]));

    assert_eq!(told.map(|output| (output.status.code().unwrap(), text(&output.stdout))), [(0, String::new()), (1, "The local Qwen server is unavailable.\n".to_owned())]);
}
