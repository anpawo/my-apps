//! What every provider's stream is read into: a checked event, and the rows its tools leave in the saved conversation.

use super::{Failure, text, truthy};
use vcx_config::Json;

pub const UNKNOWN_OUTCOME: &str = "Outcome unknown: do not repeat without checking.";
/// The parts of an event that are objects wherever they are given.
const PARTS: [&str; 5] = ["item", "message", "event", "error", "usage"];

fn check(valid: bool, what: &str) -> Result<(), Failure> {
    if valid { Ok(()) } else { Err(Failure::Failed(format!("The provider returned {what}."))) }
}

fn kind<'a>(value: &'a Json) -> Option<&'a str> {
    text(value, "type")
}

fn is_text(value: Option<&Json>) -> bool {
    value.is_some_and(|value| value.as_str().is_some())
}

/// Text, or left out.
fn may_be_text(value: &Json, key: &str) -> bool {
    value.get(key).is_none_or(|value| value.as_str().is_some())
}

/// The pieces of a message event.
pub fn content(event: &Json) -> &[Json] {
    event.get("message").and_then(|message| message.get("content")).and_then(Json::as_array).unwrap_or_default()
}

/// The block a partial message starts.
pub fn block(event: &Json) -> Option<&Json> {
    event.get("event")?.get("content_block")
}

/// The event of one line; none for a line that is no JSON or that is only a notice.
pub fn parse(line: &[u8]) -> Result<Option<Json>, Failure> {
    if !line.starts_with(b"{") {
        return Ok(None);
    }
    let value = Json::loads(line)?;
    if kind(&value) == Some("error") && is_text(value.get("message")) {
        return Ok(Some(value));
    }
    // Claude Code tells a refused tool call twice: a notice whose message is a string ("type": "system", "subtype":
    // "permission_denied"), then the tool result the model reads. The notice is no chat message: only the result is kept.
    if kind(&value) == Some("system") && is_text(value.get("message")) {
        return Ok(None);
    }
    for part in PARTS {
        // Claude Code tags an API error message with a string: "error": "rate_limit", "server_error"...
        let told = value.get(part).is_none_or(|found| matches!(found, Json::Object(_)) || part == "error" && found.as_str().is_some());
        check(told, &format!("an invalid {part} event"))?;
    }
    check_message(&value)?;
    check_item(&value)?;
    Ok(Some(value))
}

fn check_message(value: &Json) -> Result<(), Failure> {
    let pieces = value.get("message").and_then(|message| message.get("content"));
    let listed = pieces.is_none_or(|pieces| pieces.as_array().is_some_and(|pieces| pieces.iter().all(|piece| matches!(piece, Json::Object(_)))));
    check(listed, "invalid message content")?;
    check(block(value).is_none_or(|block| matches!(block, Json::Object(_))), "an invalid content block")?;
    for piece in block(value).into_iter().chain(content(value)) {
        let named: &[&str] = match kind(piece) {
            Some("tool_use") => &["id", "name"],
            Some("tool_result") => &["tool_use_id"],
            _ => &[],
        };
        check(named.iter().all(|field| is_text(piece.get(field))), "an invalid tool event")?;
    }
    Ok(())
}

fn check_item(value: &Json) -> Result<(), Failure> {
    if let Some(item) = value.get("item") {
        check(kind(item) != Some("command_execution") || is_text(item.get("id")) && may_be_text(item, "command"), "an invalid command event")?;
        check(kind(item) != Some("agent_message") || is_text(item.get("text")), "an invalid answer event")?;
    }
    check(kind(value) != Some("thread.started") || is_text(value.get("thread_id")), "an invalid thread identifier")?;
    check(kind(value) != Some("result") || may_be_text(value, "result"), "an invalid result")?;
    check(value.get("error").is_none_or(|error| may_be_text(error, "message")), "an invalid error event")
}

/// One thing a tool did, as the saved conversation keeps it.
pub fn row(id: &str, command: &str, output: impl Into<Json>, status: &str) -> Json {
    let item = Json::from([("id", id.into()), ("type", "commandExecution".into()), ("command", command.into()), ("aggregatedOutput", output.into()), ("status", status.into())]);
    Json::from([("kind", "activity".into()), ("items", Json::Array(vec![item]))])
}

/// The rows of the tools these message events call.
pub fn activity(events: &[Json]) -> Vec<Json> {
    let (mut calls, mut outputs) = (Vec::<(&str, &Json)>::new(), Vec::<(&str, &Json)>::new());
    for event in events {
        for piece in block(event).into_iter().chain(content(event)) {
            let (list, id) = match kind(piece) {
                Some("tool_use") => (&mut calls, text(piece, "id")),
                Some("tool_result") => (&mut outputs, text(piece, "tool_use_id")),
                _ => continue,
            };
            let id = id.unwrap_or_default();
            match list.iter_mut().find(|(known, _)| *known == id) {
                Some((_, kept)) => *kept = piece,
                None => list.push((id, piece)),
            }
        }
    }
    calls.into_iter().map(|(id, call)| {
        let output = outputs.iter().find(|(answered, _)| *answered == id).map(|(_, output)| output);
        let input = call.get("input").map_or_else(|| "{}".to_owned(), Json::dumps);
        let printed = output.map(|output| output.get("content").map_or_else(|| "\"\"".to_owned(), Json::dumps));
        let failed = output.is_none_or(|output| truthy(output.get("is_error")));
        row(id, &format!("{} {input}", text(call, "name").unwrap_or_default()), printed.as_deref().unwrap_or(UNKNOWN_OUTCOME), if failed { "failed" } else { "completed" })
    }).collect()
}

pub fn tool_use(id: &str, command: &str) -> Json {
    let piece = Json::from([("type", "tool_use".into()), ("id", id.into()), ("name", "Bash".into()), ("input", Json::from([("command", command.into())]))]);
    Json::from([("type", "assistant".into()), ("message", Json::from([("content", Json::Array(vec![piece]))]))])
}

pub fn tool_result(id: &str, output: Json, is_error: bool) -> Json {
    let piece = Json::from([("type", "tool_result".into()), ("tool_use_id", id.into()), ("content", output), ("is_error", is_error.into())]);
    Json::from([("type", "user".into()), ("message", Json::from([("content", Json::Array(vec![piece]))]))])
}

pub fn said(answer: &str) -> Json {
    let piece = Json::from([("type", "text".into()), ("text", answer.into())]);
    Json::from([("type", "assistant".into()), ("message", Json::from([("role", "assistant".into()), ("content", Json::Array(vec![piece]))]))])
}

/// The message events that tell `rows` to a program reading a stream.
pub fn told(rows: &[Json]) -> Vec<Json> {
    rows.iter().flat_map(|row| row.get("items").and_then(Json::as_array).unwrap_or_default()).flat_map(|item| {
        let field = |key: &str| text(item, key).unwrap_or_default();
        [tool_use(field("id"), field("command")), tool_result(field("id"), field("aggregatedOutput").into(), field("status") != "completed")]
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(line: &str) -> String {
        match parse(line.as_bytes()) {
            Err(Failure::Failed(reason)) => reason,
            other => panic!("{line} was read as {other:?}"),
        }
    }

    #[test]
    fn refuses_an_event_whose_parts_have_the_wrong_shape() {
        let cases = [
            (r#"{"type":"item.completed","item":null}"#, "an invalid item event"),
            (r#"{"type":"stream_event","event":{"content_block":null}}"#, "an invalid content block"),
            (r#"{"type":"stream_event","event":{"content_block":[]}}"#, "an invalid content block"),
            (r#"{"type":"assistant","message":{"content":{}}}"#, "invalid message content"),
            (r#"{"type":"assistant","message":{"content":"invalid"}}"#, "invalid message content"),
            (r#"{"type":"assistant","message":{"content":[null]}}"#, "invalid message content"),
            (r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash"}]}}"#, "an invalid tool event"),
            (r#"{"type":"item.completed","item":{"type":"agent_message"}}"#, "an invalid answer event"),
            (r#"{"type":"thread.started"}"#, "an invalid thread identifier"),
            (r#"{"type":"result","result":1}"#, "an invalid result"),
            (r#"{"type":"turn.failed","error":{"message":1}}"#, "an invalid error event"),
        ];

        let said = cases.map(|(line, _)| refused(line));

        assert_eq!(said, cases.map(|(_, what)| format!("The provider returned {what}.")));
    }

    #[test]
    fn a_claude_api_error_is_an_event_and_its_notice_of_a_refused_tool_call_is_none() {
        let error = parse(br#"{"type":"assistant","error":"rate_limit","message":{"content":[{"type":"text","text":"API Error"}]}}"#);
        let notice = parse(br#"{"type":"system","subtype":"permission_denied","message":"denied"}"#);
        let plain = parse(b"Warning: {");

        assert!(matches!(error, Ok(Some(_))));
        assert_eq!((notice, plain), (Ok(None), Ok(None)));
    }

    #[test]
    fn keeps_each_call_with_its_output_and_says_when_none_came() {
        let events = [tool_use("a", "ls"), tool_result("a", "x".into(), false), tool_use("b", "rm")];

        let rows = activity(&events);

        assert_eq!(rows, [row("a", "Bash {\"command\": \"ls\"}", "\"x\"", "completed"), row("b", "Bash {\"command\": \"rm\"}", UNKNOWN_OUTCOME, "failed")]);
    }
}
