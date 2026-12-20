use super::models::CONTEXT_WINDOWS_FILE;
use super::*;
use std::path::Path;
use vcx_agents::{Event, protocol};

fn event(value: Value) -> Event {
    match protocol::parse(value.as_object().unwrap().clone()) {
        vcx_agents::Inbound::Event(event) => event,
        other => panic!("not an event: {other:?}"),
    }
}

fn opened() -> Session {
    let mut session = Session::new("/tmp", "/tmp/state");
    session.opened(json!({"thread": {"id": "T"}, "model": "gpt"}).as_object().unwrap(), &[], false);
    session.take_patch();
    session
}

fn kinds(session: &Session) -> Vec<&str> {
    session.rows().iter().map(|row| row.kind.as_str()).collect()
}

#[test]
fn stamps_the_answer_that_ends_a_turn_with_the_seconds_since_its_prompt_was_sent() {
    let mut session = opened();
    session.begin_send("hi", &[], None, None, false).unwrap();
    let prompt = session.rows()[0].items[0].clone();
    let sent_at = crate::fallback::now() - 42.0;
    session.items.get_mut(&prompt).unwrap().insert("sentAt".into(), json!(sent_at));

    for value in [
        json!({"method": "turn/started", "params": {"threadId": "T", "turn": {"id": "U"}}}),
        json!({"method": "item/agentMessage/delta", "params": {"threadId": "T", "itemId": "a", "delta": "Done"}}),
        json!({"method": "turn/completed", "params": {"threadId": "T", "turn": {"id": "U", "status": "completed"}}}),
    ] {
        session.event(&event(value));
    }

    assert_eq!(session.item("a").unwrap()["turnSeconds"], 42.0);
}

#[test]
fn groups_tools_under_one_activity_row_between_the_prompt_and_the_answer() {
    let mut session = opened();
    session.begin_send("hi", &[], None, None, false).unwrap();

    for value in [
        json!({"method": "turn/started", "params": {"threadId": "T", "turn": {"id": "U"}}}),
        json!({"method": "item/started", "params": {"threadId": "T", "item": {"id": "c1", "type": "commandExecution", "command": "ls"}}}),
        json!({"method": "item/completed", "params": {"threadId": "T", "item": {"id": "c1", "type": "commandExecution", "command": "ls", "status": "completed"}}}),
        json!({"method": "item/started", "params": {"threadId": "T", "item": {"id": "c2", "type": "commandExecution", "command": "pwd"}}}),
        json!({"method": "item/agentMessage/delta", "params": {"threadId": "T", "itemId": "a", "delta": "Do"}}),
        json!({"method": "item/agentMessage/delta", "params": {"threadId": "T", "itemId": "a", "delta": "ne"}}),
        json!({"method": "turn/completed", "params": {"threadId": "T", "turn": {"id": "U", "status": "completed"}}}),
    ] {
        session.event(&event(value));
    }

    assert_eq!(kinds(&session), ["user", "activity", "assistant"]);
    assert_eq!(session.rows()[1].items, ["c1", "c2"]);
    assert_eq!(session.item("a").unwrap()["text"], "Done");
    assert_eq!(session.item("a").unwrap()["endedTurn"], true);
    assert_eq!((session.busy, session.status.as_str()), (false, "Ready"));
}

#[test]
fn shows_a_round_with_another_model_whole_when_its_command_hid_the_output() {
    let mut session = opened();
    session.fleet_context_file = crate::fleet::create();
    let round = "<<debate claude>>\nmine\n<<debate codex gpt-6.3-astra>>\ntheirs\n";
    session.begin_send("ask codex", &[], None, None, false).unwrap();
    let command = json!({"id": "c1", "type": "commandExecution", "command": "ask-codex.sh $PWD 2 > /dev/null; cat codex-2.md"});
    session.event(&event(json!({"method": "item/started", "params": {"threadId": "T", "item": command}})));
    std::fs::write(std::path::Path::new(&session.fleet_context_file).with_file_name("10-a.round"), round).unwrap();

    session.event(&event(json!({"method": "item/completed", "params": {"threadId": "T", "item": {"id": "c1", "type": "commandExecution", "command": command["command"], "aggregatedOutput": "theirs", "status": "completed"}}})));
    session.event(&event(json!({"method": "item/completed", "params": {"threadId": "T", "item": {"id": "c2", "type": "commandExecution", "command": "ls", "status": "completed"}}})));
    crate::fleet::remove(&session.fleet_context_file);

    assert_eq!(kinds(&session), ["user", "debate", "debate", "activity"]);
    let shown = session.item(&session.rows()[2].items[0]).unwrap();
    assert_eq!((&shown["type"], &shown["text"]), (&json!("debateRound"), &json!(round)));
}

#[test]
fn ignores_events_of_another_thread() {
    let mut session = opened();

    session.event(&event(json!({"method": "item/completed", "params": {"threadId": "other", "item": {"id": "x", "type": "agentMessage", "text": "no"}}})));

    assert!(session.rows().is_empty());
}

#[test]
fn shows_the_echoed_prompt_once() {
    let mut session = opened();
    let outgoing = session.begin_send("once", &[], None, None, false).unwrap();

    session.event(&event(json!({"method": "item/completed", "params": {"threadId": "T", "item": {"id": "u", "type": "userMessage", "clientId": outgoing.id, "content": []}}})));

    assert_eq!(kinds(&session), ["user"]);
}

#[test]
fn keeps_paste_positions_for_the_transcript_and_sends_the_expanded_prompt() {
    let mut session = opened();
    let draft = vec![
        json!({"type": "text", "text": " é "}),
        json!({"type": "localImage", "path": "/tmp/image.png"}),
        json!({"type": "paste", "text": "pasted\nlines  ", "number": 2}),
    ];
    let text = "Edited code\n\né [Image #1]pasted\nlines";

    let outgoing = session.begin_send(text, &["/tmp/image.png".into()], Some(draft), None, false).unwrap();
    let message = session.item(&outgoing.id).unwrap();
    let start = text.find("pasted").unwrap();

    assert_eq!(message["pasteRanges"], json!([[start, text.len(), 2]]));
    assert_eq!(outgoing.params["input"], json!([
        {"type": "text", "text": text}, {"type": "localImage", "path": "/tmp/image.png"}
    ]));
}

#[test]
fn a_patch_names_only_what_changed() {
    let mut session = opened();
    session.begin_send("hi", &[], None, None, false).unwrap();
    session.take_patch();

    session.event(&event(json!({"method": "item/agentMessage/delta", "params": {"threadId": "T", "itemId": "a", "delta": "x"}})));
    let first = session.take_patch().unwrap();
    session.event(&event(json!({"method": "item/agentMessage/delta", "params": {"threadId": "T", "itemId": "a", "delta": "y"}})));
    let second = session.take_patch().unwrap();

    assert!(first.contains_key("rowOrder") && first.contains_key("rowUpdates"));
    assert_eq!(second.keys().collect::<Vec<_>>(), ["items"]);
    assert_eq!(second["items"][0]["text"], "xy");
    assert_eq!(session.take_patch(), None);
}

#[test]
fn keeps_an_approval_until_the_turn_ends() {
    let mut session = opened();

    session.request(json!(731), "item/commandExecution/requestApproval", json!({"threadId": "T", "itemId": "c"}).as_object().unwrap());
    let held = session.metadata()["permissions"][0]["rpcID"].clone();
    session.event(&event(json!({"method": "turn/completed", "params": {"threadId": "T", "turn": {"id": "U", "status": "completed"}}})));

    assert_eq!(held, json!(731));
    assert!(session.permissions.is_empty());
}

#[test]
fn declines_a_request_it_does_not_know() {
    let mut session = opened();

    let effects = session.request(json!(4), "item/tool/call", json!({"threadId": "T"}).as_object().unwrap());

    assert_eq!(effects, [Effect::Decline { id: json!(4), method: "item/tool/call".into() }]);
    assert_eq!(kinds(&session), ["notice"]);
}

#[test]
fn codexs_question_tool_is_asked_as_a_question() {
    let mut session = opened();
    let options = [json!({"label": "A", "description": ""}), json!({"label": "B", "description": ""})];
    let call = json!({"threadId": "T", "tool": "AskUserQuestion", "arguments": {"questions": [{"question": "Which?", "header": "H", "multiSelect": false, "options": options}]}});

    let effects = session.request(json!(5), "item/tool/call", call.as_object().unwrap());

    let asked = &session.metadata()["permissions"][0];
    assert!(effects.is_empty());
    assert_eq!((&asked["method"], &asked["params"]["vcxQuestionTool"], &asked["params"]["questions"][0]["id"]), (&json!("item/tool/requestUserInput"), &json!(true), &json!("question-0")));
}

#[test]
fn an_answered_question_stays_in_the_chat_and_an_answered_approval_does_not() {
    let mut session = opened();
    let asked = json!({"questions": [{"id": "q", "header": "H", "question": "Which?", "options": []}]}).as_object().unwrap().clone();
    let question = Permission { id: "P1".into(), rpc_id: json!(5), method: "item/tool/requestUserInput".into(), params: asked };
    let approval = Permission { id: "P2".into(), rpc_id: json!(6), method: "item/commandExecution/requestApproval".into(), params: Object::new() };

    session.answered(&question, json!({"answers": {"q": {"answers": ["B"]}}}).as_object().unwrap());
    session.answered(&approval, json!({"decision": "accept"}).as_object().unwrap());

    let snapshot = session.snapshot();
    let rows = &snapshot["rows"];
    assert_eq!(kinds(&session), ["answered"]);
    assert_eq!((&rows[0]["items"][0]["type"], &rows[0]["items"][0]["questions"]), (&json!("answeredQuestion"), &json!([{"header": "H", "question": "Which?", "answers": ["B"]}])));
}

#[test]
fn an_invalid_question_is_refused_to_the_agent_without_asking() {
    let mut session = opened();
    let call = json!({"threadId": "T", "tool": "AskUserQuestion", "arguments": {"questions": []}});

    let effects = session.request(json!(6), "item/tool/call", call.as_object().unwrap());

    assert_eq!(effects, [Effect::Respond { id: json!(6), result: crate::question::refused() }]);
    assert!(session.permissions.is_empty());
}

#[test]
fn the_metadata_names_the_fleet_label_and_the_progress_and_task_files() {
    let mut session = opened();
    session.fleet_context_file = crate::fleet::create();
    std::fs::write(&session.fleet_context_file, "Build feature\n").unwrap();

    let meta = session.metadata();
    crate::fleet::remove(&session.fleet_context_file);

    let folder = std::path::Path::new(&session.fleet_context_file).parent().unwrap();
    assert_eq!(meta["fleetContext"], json!("Build feature"));
    assert_eq!((&meta["progressFile"], &meta["taskFile"]), (&json!(folder.join("task.progress")), &json!(folder.join("task.goal"))));
}

#[test]
fn a_failed_send_takes_the_row_back_and_restores_the_draft() {
    let mut session = opened();
    let draft = vec![json!({"type": "text", "text": "hi"})];
    session.set_draft(draft.clone(), 1);
    let outgoing = session.begin_send("hi", &[], Some(draft.clone()), Some(1), false).unwrap();

    session.send_failed(&outgoing, "boom");

    assert_eq!(kinds(&session), ["notice"]);
    assert_eq!(session.draft, draft);
    assert_eq!((session.busy, session.status.as_str()), (false, "Send failed"));
}

#[test]
fn repeated_escape_waits_for_the_turn_to_start_and_interrupts_it_once() {
    let mut session = opened();
    let outgoing = session.begin_send("hi", &[], None, None, false).unwrap();
    session.send_succeeded(&outgoing.id, &json!({"turn": {"id": "U"}}));

    let early = session.begin_stop("Escape key");
    let started = session.event(&event(json!({"method": "turn/started", "params": {"threadId": "T", "turn": {"id": "U"}}})));
    let stop = session.begin_stop("Escape key");
    let repeated = session.begin_stop("Escape key");
    session.event(&event(json!({"method": "turn/completed", "params": {"threadId": "T", "turn": {"id": "U", "status": "interrupted"}}})));
    session.stop_failed("T", "U", "no active turn to interrupt");

    assert_eq!(early, None);
    assert_eq!(started, [Effect::Stop]);
    assert_eq!(stop, Some(("T".into(), "U".into())));
    assert_eq!(repeated, None);
    assert_eq!((session.needs_attention, session.status.as_str()), (false, "Stopped"));
    assert_eq!(session.item(session.rows().last().unwrap().items[0].as_str()).unwrap()["text"], "Work interrupted. Stop requested by Escape key. Send a message to continue.");
}

#[test]
fn a_resumed_thread_shows_its_history_and_a_recovery_notice() {
    let mut session = Session::new("/tmp", "/tmp/state");
    let history = [json!({"id": "U", "status": "completed", "items": [
        {"id": "u", "type": "userMessage", "content": [{"type": "text", "text": "before"}]},
        {"id": "c", "type": "commandExecution", "command": "ls"},
        {"id": "a", "type": "agentMessage", "text": "after"}
    ]})];

    session.opened(json!({"thread": {"id": "T"}}).as_object().unwrap(), &history, false);
    session.recovered(json!({"draft": [{"type": "text", "text": "unsent"}], "draftGeneration": 4, "interrupted": true}).as_object().unwrap());

    assert_eq!(kinds(&session), ["user", "activity", "assistant", "notice"]);
    assert_eq!((session.draft_generation, session.status.as_str(), session.busy), (4, "Interrupted", false));
}

#[test]
fn a_codex_turn_carries_the_mode_chosen_during_the_session() {
    let mut session = opened();
    (session.provider, session.active_mode, session.mode_override) = (Provider::Codex, "ask".into(), true);

    let outgoing = session.begin_send("hi", &[], None, None, false).unwrap();

    assert_eq!(outgoing.params["approvalPolicy"], "on-request");
    assert_eq!(outgoing.params["sandboxPolicy"]["type"], "workspaceWrite");
}

#[test]
fn tells_a_usage_limit_from_a_rate_limit_when_a_turn_fails() {
    let failed = |error: Value| json!({"method": "turn/completed", "params": {"threadId": "T", "turn": {"id": "U", "status": "failed", "error": error}}});
    let mut session = opened();
    session.begin_send("hi", &[], None, None, false).unwrap();

    let limited = session.event(&event(failed(json!({"message": "You've hit your usage limit.", "codexErrorInfo": "usageLimitExceeded"}))));
    let throttled = session.event(&event(failed(json!({"message": "429 Too Many Requests"}))));

    assert!(matches!(limited.as_slice(), [Effect::Limit(_)]));
    assert_eq!(throttled, [Effect::RateLimited]);
}

fn scratch() -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("vcx-session-{}", new_id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn claude(state: &Path, home: &Path) -> Session {
    let mut session = Session::new(&home.to_string_lossy(), &state.to_string_lossy());
    (session.provider, session.provider_label, session.model) = (Provider::Claude, "Claude".into(), "Claude".into());
    session.account = json!({"id": "claude-default", "provider": "claude", "home": home});
    session.opened(json!({"thread": {"id": "T"}, "model": "Claude"}).as_object().unwrap(), &[], false);
    session
}

fn texts(session: &Session) -> Vec<String> {
    session.rows().iter().filter_map(|row| session.item(&row.items[0])?.get("text")?.as_str().map(str::to_owned)).collect()
}

#[test]
fn a_new_session_connects_before_any_token_is_reported() {
    let session = Session::new("/tmp", "/tmp/state");

    assert_eq!((session.status.as_str(), session.tokens.as_str()), ("Connecting…", "Not reported"));
}

#[test]
fn a_resolved_claude_model_takes_its_remembered_window_and_configured_effort() {
    let (state, home) = (scratch(), scratch());
    std::fs::write(state.join(CONTEXT_WINDOWS_FILE), r#"{"claude-opus-5-5": 1000000}"#).unwrap();
    std::fs::write(home.join("settings.json"), r#"{"effortLevel": "high", "modelSettings": {"claude-opus-5-5": {"effortLevel": "xhigh"}}}"#).unwrap();
    let mut session = claude(&state, &home);

    session.event(&event(json!({"method": "vcx/model", "params": {"model": "claude-opus-5-5"}})));

    assert_eq!(session.model, "claude-opus-5-5");
    assert_eq!((session.context_limit, session.default_effort.as_deref()), (Some(1_000_000), Some("xhigh")));
    let _ = (std::fs::remove_dir_all(state), std::fs::remove_dir_all(home));
}

#[test]
fn a_reported_context_window_is_remembered_for_the_next_session_of_that_model() {
    let (state, home) = (scratch(), scratch());
    let mut first = claude(&state, &home);
    first.event(&event(json!({"method": "vcx/context", "params": {"used": 1200, "model": "claude-fixture"}})));
    first.event(&event(json!({"method": "vcx/context", "params": {"limit": 200000, "model": "claude-fixture"}})));
    let mut next = claude(&state, &home);

    next.event(&event(json!({"method": "vcx/context", "params": {"used": 3400, "model": "claude-fixture"}})));

    assert_eq!((first.context_used, first.context_limit), (Some(1200), Some(200_000)));
    assert_eq!((next.context_used, next.context_limit), (Some(3400), Some(200_000)));
    let _ = (std::fs::remove_dir_all(state), std::fs::remove_dir_all(home));
}

#[test]
fn token_counts_carry_thousands_separators() {
    let mut claude = opened();
    let mut codex = opened();

    claude.event(&event(json!({"method": "vcx/tokens", "params": {"input": 12345, "output": 678}})));
    codex.event(&event(json!({"method": "thread/tokenUsage/updated", "params": {"threadId": "T", "tokenUsage": {"total": {"totalTokens": 1234567}}}})));

    assert_eq!(claude.tokens, "12,345 in · 678 out");
    assert_eq!(codex.tokens, "1,234,567 total");
}

#[test]
fn counts_the_agents_background_tasks() {
    let mut session = opened();

    let tasks = json!([{"id": "a", "kind": "local_agent", "agent": "Explore"}, {"id": "b", "kind": "local_bash"}]);

    session.event(&event(json!({"method": "vcx/backgroundTasks", "params": {"count": 2, "tasks": tasks}})));

    assert_eq!((&session.metadata()["backgroundTasks"], &session.metadata()["backgroundList"]), (&json!(2), &tasks));
}

#[test]
fn counts_codex_subagents_once_and_drops_them_on_exit() {
    let mut session = opened();
    let activity = |kind, id| event(json!({"method": "item/completed", "params": {"threadId": "T", "item": {
        "id": kind, "type": "subAgentActivity", "kind": kind, "agentThreadId": id
    }}}));
    let states = event(json!({"method": "item/completed", "params": {"threadId": "T", "item": {
        "id": "tool", "type": "collabAgentToolCall", "agentsStates": {"one": {"status": "running"}, "two": {"status": "pendingInit"}}
    }}}));

    session.event(&activity("started", "one"));
    session.event(&states);
    assert_eq!(session.metadata()["codexSubagents"], json!(2));

    session.event(&activity("completed", "one"));
    assert_eq!(session.metadata()["codexSubagents"], json!(1));

    session.disconnected("test disconnect", false);
    assert_eq!(session.metadata()["codexSubagents"], json!(0));
}

#[test]
fn a_queued_prompt_is_flagged_until_the_agent_reads_it() {
    let mut session = opened();
    let outgoing = session.begin_send("later", &[], None, None, false).unwrap();

    session.event(&event(json!({"method": "vcx/userQueue", "params": {"id": outgoing.id, "queued": true}})));
    let queued = session.item(&outgoing.id).unwrap().get("queued").cloned();
    session.event(&event(json!({"method": "vcx/userQueue", "params": {"id": outgoing.id, "queued": false}})));

    assert_eq!(queued, Some(json!(true)));
    assert!(!session.item(&outgoing.id).unwrap().contains_key("queued"));
}

#[test]
fn a_providers_model_list_is_offered_to_every_session_before_it_switches() {
    let state = scratch();
    let mut codex = Session::new("/tmp", &state.to_string_lossy());
    let other = Session::new("/tmp", &state.to_string_lossy());
    let catalog = json!({"data": [{"id": "gpt-6.2", "supportedReasoningEfforts": [{"reasoningEffort": "low"}], "defaultReasoningEffort": "low"}]});

    codex.apply_catalog(catalog.as_object().unwrap());

    let offered = &other.metadata()["providerModels"]["codex"];
    assert_eq!((&offered["models"], &offered["modelEfforts"], &offered["modelDefaultEfforts"]), (&json!(["gpt-6.2"]), &json!({"gpt-6.2": ["low"]}), &json!({"gpt-6.2": "low"})));
    let _ = std::fs::remove_dir_all(state);
}

#[test]
fn the_claude_catalog_sets_the_models_their_aliases_and_efforts() {
    let mut session = opened();
    let models = json!([
        {"value": "opus", "resolvedModel": "claude-opus-5-5", "supportedEffortLevels": ["low", "high"]},
        {"value": "haiku", "supportsEffort": false, "supportedEffortLevels": ["low"]}
    ]);

    session.event(&event(json!({"method": "vcx/catalog", "params": {"models": models}})));

    assert_eq!(session.models, ["opus", "haiku"]);
    assert_eq!(session.metadata()["modelAliases"], json!({"opus": "claude-opus-5-5"}));
    assert_eq!(Value::Object(session.model_efforts.clone()), json!({"opus": ["low", "high"], "haiku": []}));
}

#[test]
fn the_model_in_use_is_found_in_the_list_of_its_provider_by_the_alias_that_runs_it() {
    let mut session = opened();
    let models = json!([{"value": "opus", "resolvedModel": "claude-opus-5-5"}, {"value": "claude-opus-5", "resolvedModel": "claude-opus-5"}]);
    session.event(&event(json!({"method": "vcx/catalog", "params": {"models": models}})));

    let listed: Vec<String> = ["claude-opus-5-5", "claude-opus-5", "opus", "unlisted"]
        .map(|model| {
            session.model = model.to_owned();
            session.listed_model().to_owned()
        })
        .into();

    assert_eq!(listed, ["opus", "claude-opus-5", "opus", "unlisted"]);
}

#[test]
fn retries_keep_one_notice_updated_until_the_agent_makes_progress() {
    let mut session = opened();
    session.begin_send("hi", &[], None, None, false).unwrap();
    session.event(&event(json!({"method": "turn/started", "params": {"threadId": "T", "turn": {"id": "U"}}})));
    let retry = |attempt: &str| json!({"method": "error", "params": {"threadId": "T", "willRetry": true, "error": {"message": attempt}}});

    session.event(&event(retry("Reconnecting 1/5")));
    session.event(&event(retry("Reconnecting 2/5")));
    let during = (kinds(&session).len(), texts(&session).last().cloned(), session.status.clone());
    session.event(&event(json!({"method": "item/agentMessage/delta", "params": {"threadId": "T", "itemId": "a", "delta": "back"}})));

    assert_eq!(during, (2, Some("Reconnecting 2/5".into()), "Reconnecting…".into()));
    assert_eq!(kinds(&session), ["user", "assistant"]);
    assert_eq!(session.status, "Working…");
}

#[test]
fn the_websockets_fallback_warning_is_a_retry_notice() {
    let mut session = opened();
    let warning = json!({"method": "warning", "params": {"threadId": "T", "message": "Falling back from WebSockets to HTTPS transport: closed"}});

    session.event(&event(warning.clone()));
    session.event(&event(warning));

    assert_eq!(kinds(&session), ["notice"]);
    assert_eq!(session.status, "Reconnecting…");
}

#[test]
fn codex_losing_its_debug_logs_shows_nothing_while_other_warnings_still_show() {
    let mut session = opened();
    session.provider = Provider::Codex;
    let warning = |message: &str| event(json!({"method": "warning", "params": {"threadId": null, "message": message}}));

    session.event(&warning("Codex couldn't save diagnostic logs to its local database. Use /feedback with logs included before closing Codex, or run `codex doctor` for diagnostics."));
    session.event(&warning("Codex couldn't save diagnostic logs to its local database. Run `codex doctor` for diagnostics."));
    session.event(&warning("The model is overloaded."));

    assert_eq!(texts(&session), ["The model is overloaded."]);
}

#[test]
fn what_the_agent_reports_without_a_message_names_the_provider_that_runs() {
    for provider in Provider::ALL {
        let mut session = opened();
        session.provider_label = provider.label().into();

        session.event(&event(json!({"method": "vcx/error", "params": {}})));
        session.event(&event(json!({"method": "error", "params": {}})));
        session.event(&event(json!({"method": "configWarning", "params": {}})));
        session.agent_stopped(json!({"ended": true}).as_object().unwrap());

        let (failed, warned) = (format!("{} reported an error.", provider.label()), format!("{} reported a configuration warning.", provider.label()));
        assert_eq!(texts(&session), [failed.as_str(), &failed, &warned, &failed]);
        assert_eq!(session.status, "Ended");
    }
}

#[test]
fn a_used_up_codex_window_rests_the_account_and_a_claude_one_does_not() {
    let reset = 4_000_000_000.0;
    let limits = json!({"method": "account/rateLimits/updated", "params": {"rateLimits": {"primary": {"usedPercent": 100.0, "windowDurationMins": 300, "resetsAt": reset}}}});
    let mut session = opened();

    let rested = session.event(&event(limits.clone()));
    session.provider = Provider::Claude;
    let kept = session.event(&event(limits));

    assert_eq!(rested, [Effect::Rest(reset)]);
    assert!(kept.is_empty());
    assert!(session.usage.starts_with("100% usage - reset "), "{}", session.usage);
    assert!(!session.usage_loading);
}

#[test]
fn a_turn_reporting_only_the_weekly_window_keeps_the_five_hour_one() {
    let state = scratch();
    let mut session = Session::new("/tmp", &state.to_string_lossy());
    (session.provider, session.account) = (Provider::Claude, json!({"id": "claude-a", "provider": "claude"}));
    let full = json!({"primary": {"usedPercent": 3.0, "windowDurationMins": 300, "resetsAt": 4e9}, "secondary": {"usedPercent": 70.0, "windowDurationMins": 10080}});

    session.rate_limits(full.as_object().unwrap());
    session.rate_limits(json!({"secondary": {"usedPercent": 71.0, "windowDurationMins": 10080}}).as_object().unwrap());

    let shared = vcx_config::usage::read(&state, "claude-a").map(|(rate, _)| rate);
    let _ = std::fs::remove_dir_all(&state);
    let expected = json!({"primary": {"usedPercent": 3.0, "windowDurationMins": 300, "resetsAt": 4e9}, "secondary": {"usedPercent": 71.0, "windowDurationMins": 10080}});
    assert_eq!((Value::Object(session.last_rate.clone()), shared), (expected.clone(), Some(expected)));
}

#[test]
fn a_session_shows_the_newer_usage_another_session_read_on_the_same_account() {
    let state = scratch();
    let session = |account: &str| {
        let mut session = Session::new("/tmp", &state.to_string_lossy());
        (session.provider, session.ready, session.account) = (Provider::Claude, true, json!({"id": account, "provider": "claude"}));
        session
    };
    let (mut reader, mut other, mut elsewhere) = (session("claude-a"), session("claude-a"), session("claude-b"));
    let rate = json!({"primary": {"usedPercent": 42.0, "windowDurationMins": 300}});

    reader.rate_limits(rate.as_object().unwrap());
    other.begin_usage_refresh(false, crate::fallback::now());
    elsewhere.begin_usage_refresh(false, crate::fallback::now());

    let _ = std::fs::remove_dir_all(&state);
    assert_eq!((other.usage.as_str(), elsewhere.usage.as_str()), (reader.usage.as_str(), ""));
    assert!(other.usage.starts_with("42%"), "{}", other.usage);
}

#[test]
fn a_periodic_refresh_reads_codex_usage_once_a_minute_and_never_polls_claude() {
    let now = 1_000_000.0;
    let state = scratch();
    let mut codex = opened();
    let mut claude = opened();
    for session in [&mut codex, &mut claude] {
        session.state_directory = state.to_string_lossy().into_owned();
    }
    claude.provider = Provider::Claude;
    claude.last_rate = json!({"primary": {"usedPercent": 5.0, "windowDurationMins": 300, "resetsAt": now + 120.0}}).as_object().unwrap().clone();

    let codex_reads = [codex.begin_usage_refresh(false, now), codex.begin_usage_refresh(false, now + 59.0), codex.begin_usage_refresh(false, now + 60.0), codex.begin_usage_refresh(true, now + 61.0)];
    let claude_reads = [claude.begin_usage_refresh(false, now), claude.begin_usage_refresh(false, now + 600.0), claude.begin_usage_refresh(true, now + 601.0)];

    assert_eq!(codex_reads, [true, false, true, true]);
    assert_eq!(claude_reads, [false, false, true]);
    let _ = std::fs::remove_dir_all(&state);
    assert_eq!(claude.usage, "5% usage - reset now");
}

#[test]
fn a_turn_whose_last_edit_is_in_another_folder_reads_the_repository_again() {
    let completed = json!({"method": "turn/completed", "params": {"threadId": "T", "turn": {"id": "U", "status": "completed"}}});
    let edit = |path: &str| json!({"method": "item/completed", "params": {"threadId": "T", "item": {"id": path, "type": "commandExecution", "command": format!("Edit\n{}", json!({"file_path": path}))}}});
    let mut session = opened();

    session.event(&event(edit("/work/a/one.txt")));
    let moved = session.event(&event(completed.clone()));
    session.event(&event(edit("/work/a/two.txt")));
    let same = session.event(&event(completed.clone()));
    let unedited = session.event(&event(completed));

    assert_eq!(moved, [Effect::RefreshRepository]);
    assert!(same.is_empty() && unedited.is_empty());
    assert_eq!(session.edited_folder.as_deref(), Some("/work/a"));
}

fn started(session: &mut Session) {
    session.event(&event(json!({"method": "turn/started", "params": {"threadId": "T", "turn": {"id": "U"}}})));
}

#[test]
fn shift_return_on_codex_stops_the_turn_and_a_turn_without_input_answers_the_waiting_prompt() {
    let mut session = opened();
    session.begin_send("first", &[], None, None, false).unwrap();
    started(&mut session);
    let waiting = session.begin_send("now", &[], None, None, false).unwrap();

    let choice = session.begin_send_now();
    session.begin_stop("Shift+Return");
    let effects = session.event(&event(json!({"method": "turn/completed", "params": {"threadId": "T", "turn": {"id": "U", "status": "interrupted"}}})));
    let params = session.continue_with(&waiting.id).unwrap();

    assert_eq!(choice, Some(SendNow::Interrupt));
    assert_eq!(effects, [Effect::ContinueWith(waiting.id.clone())]);
    assert_eq!(kinds(&session), ["user", "user"], "no interruption notice");
    assert_eq!((params["input"].clone(), session.busy, session.status.as_str()), (json!([]), true, "Working…"));
}

#[test]
fn shift_return_on_claude_sends_only_a_prompt_still_in_its_queue() {
    let mut session = opened();
    session.provider = Provider::Claude;
    session.begin_send("first", &[], None, None, false).unwrap();
    started(&mut session);
    let waiting = session.begin_send("now", &[], None, None, false).unwrap();

    let read = session.begin_send_now();
    session.event(&event(json!({"method": "vcx/userQueue", "params": {"id": waiting.id, "queued": true}})));
    let queued = session.begin_send_now();

    assert_eq!((read, queued), (None, Some(SendNow::Queued(waiting.id))));
}

#[test]
fn a_withdrawn_queued_prompt_leaves_the_chat_and_the_turns_input() {
    let mut session = opened();
    session.begin_send("first", &["/a.png".into()], None, None, false).unwrap();
    started(&mut session);
    let later = session.begin_send("later", &["/b.png".into()], None, None, false).unwrap();

    session.unsent(&later.id);

    assert_eq!(session.pending_input, Some(("first".into(), vec!["/a.png".into()])));
    assert_eq!(kinds(&session), ["user"]);
}

#[test]
fn escape_before_any_output_takes_the_prompt_back_into_the_draft_without_a_notice() {
    let mut session = opened();
    let sent_generation = 5;
    session.set_draft(Vec::new(), sent_generation);
    session.begin_send("fix [Image #1]", &["/a.png".into()], Some(Vec::new()), Some(sent_generation), false).unwrap();
    started(&mut session);

    session.begin_stop("Escape");
    session.event(&event(json!({"method": "turn/completed", "params": {"threadId": "T", "turn": {"id": "U", "status": "interrupted"}}})));

    assert!(kinds(&session).is_empty());
    assert_eq!(session.draft, [json!({"type": "text", "text": "fix "}), json!({"type": "localImage", "path": "/a.png"})]);
    assert!(session.draft_generation > sent_generation + 1, "the page, one past its send, would ignore generation {}", session.draft_generation);
    assert_eq!((session.status.as_str(), session.needs_attention), ("Ready", false));
}

#[test]
fn a_claude_conversation_opens_at_the_effort_his_settings_give_its_model() {
    let (state, home) = (scratch(), scratch());
    std::fs::write(home.join("settings.json"), r#"{"effortLevel": "high"}"#).unwrap();

    let session = claude(&state, &home);

    assert_eq!(session.default_effort.as_deref(), Some("high"));
    let _ = (std::fs::remove_dir_all(state), std::fs::remove_dir_all(home));
}

#[test]
fn a_codex_model_change_keeps_the_selection_over_the_threads_old_model_and_takes_its_default_effort() {
    let mut session = opened();
    session.model_default_efforts = json!({"next": "medium"}).as_object().unwrap().clone();

    session.model_changed(json!({"model": "old"}).as_object().unwrap(), "next", None);

    assert_eq!((session.model.as_str(), session.default_effort.as_deref(), session.effective_effort().as_deref()), ("next", Some("medium"), Some("medium")));
}

fn hook_text(session: &Session, id: &str) -> Vec<String> {
    session.item(id).and_then(|item| item.get("hooks")).and_then(Value::as_array).into_iter().flatten().filter_map(|hook| hook["text"].as_str()).map(str::to_owned).collect()
}

#[test]
fn shows_each_hook_under_the_prompt_it_came_with_and_keeps_it_in_the_record() {
    let hook = |text: &str| event(json!({"method": "vcx/hook", "params": {"hook": {"event": "PreToolUse", "tool": "Bash", "text": text}}}));
    let mut session = opened();

    session.event(&hook("session rules"));
    session.event(&hook("session rules"));
    let first = session.begin_send("look", &[], None, None, false).unwrap().id;
    session.event(&hook("tool rules"));
    session.event(&event(json!({"method": "turn/completed", "params": {"turn": {"id": "t", "status": "completed"}}})));
    let second = session.begin_send("again", &[], None, None, false).unwrap().id;

    assert_eq!(hook_text(&session, &first), ["session rules", "tool rules"]);
    assert!(hook_text(&session, &second).is_empty());
    let saved = session.record(Choices::default());
    assert_eq!(saved["rows"][0]["items"][0]["hooks"].as_array().map(Vec::len), Some(2));
}

#[test]
fn hands_the_agent_only_the_linked_replies_shown_since_his_last_prompt() {
    let mut session = opened();
    session.linked_report("OLD", "answer:1", "Old task", "seen before");
    session.begin_send("hi", &[], None, None, false).unwrap();
    session.linked_report("NEW", "tasks", "New task", "```session-tasks\n[]\n```");
    session.linked_report("NEW", "answer:2", "New task", "Fixed the CI");

    let note = session.linked_replies_note().unwrap();

    assert!(note.contains("<linked-reply session=\"New task\" id=\"NEW\">\nFixed the CI\n</linked-reply>"));
    assert!(!note.contains("seen before") && !note.contains("session-tasks"));
}

#[test]
fn sends_a_long_request_with_the_note_asking_to_say_it_back() {
    let request = "add a hook to VCX that makes every agent say back what I asked when it is not sure";

    let long = opened().begin_send(request, &[], None, None, false).unwrap();
    let short = opened().begin_send("send it", &[], None, None, false).unwrap();

    assert!(long.params["input"][1]["text"].as_str().unwrap().starts_with(crate::recall::MARKER));
    assert_eq!(short.params["input"].as_array().unwrap().len(), 1);
}

#[test]
fn only_a_close_by_vcx_ends_clean_and_the_term_it_sends_adds_no_other_end() {
    let state = scratch();
    let mut session = opened();
    session.state_directory = state.to_string_lossy().into_owned();
    session.tracing = true;

    session.agent_stopped(json!({"ended": true}).as_object().unwrap());
    session.agent_stopped(json!({"reason": "killed by signal 9"}).as_object().unwrap());
    session.recovered(&Object::new());
    session.closing = true;
    session.ended(true);
    session.agent_stopped(json!({"ended": true}).as_object().unwrap());

    let trace = std::fs::read_to_string(state.join(crate::trace::TRACE_FILE)).unwrap();
    let _ = std::fs::remove_dir_all(&state);
    let ends: Vec<bool> = trace.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()).filter(|line| line["type"] == "ended").filter_map(|line| line["clean"].as_bool()).collect();
    assert_eq!(ends, [false, false, false, true]);
}

/// One turn answering `answer`, its item `id` completed whole.
fn answered(session: &mut Session, id: &str, answer: &str) -> Vec<Effect> {
    session.event(&event(json!({"method": "turn/started", "params": {"threadId": "T", "turn": {"id": "U"}}})));
    session.event(&event(json!({"method": "item/completed", "params": {"threadId": "T", "item": {"id": id, "type": "agentMessage", "text": answer}}})));
    session.event(&event(json!({"method": "turn/completed", "params": {"threadId": "T", "turn": {"id": "U", "status": "completed"}}})))
}

#[test]
fn sends_back_once_an_answer_that_says_done_while_a_session_task_is_open() {
    let mut session = opened();
    session.begin_send("mark the columns", &[], None, None, false).unwrap();
    let tasks = r#"```session-tasks
[{"id":"pea","title":"Flag non-PEA products","status":"done"},{"id":"costs","title":"Add costs and cash rate","status":"todo"}]
```"#;

    let first = answered(&mut session, "a", &format!("Columns marked.\n\n{tasks}\n\n✓ Done: PEA columns marked."));
    let params = session.start_check("check").unwrap();
    let second = answered(&mut session, "b", "✓ Done: still done.");

    let [Effect::CheckDone(prompt)] = first.as_slice() else { panic!("no check: {first:?}") };
    assert!(prompt.contains("\"Add costs and cash rate\"") && !prompt.contains("Flag non-PEA"));
    assert_eq!(params["input"][0]["text"], "check");
    assert!(second.iter().all(|effect| !matches!(effect, Effect::CheckDone(_))), "a second Done is left as it is");
    assert_eq!(kinds(&session), ["user", "assistant", "assistant"], "the check has no row of its own");
}

#[test]
fn leaves_a_done_answer_alone_once_every_task_is_done_or_removed() {
    let mut session = opened();
    session.begin_send("finish it", &[], None, None, false).unwrap();
    let tasks = r#"```session-tasks
[{"id":"a","title":"Do A","status":"done"},{"id":"b","title":"Do B","status":"removed"}]
```"#;

    let effects = answered(&mut session, "a", &format!("{tasks}\n\n✓ Done: all of it."));

    assert!(effects.iter().all(|effect| !matches!(effect, Effect::CheckDone(_))));
}
