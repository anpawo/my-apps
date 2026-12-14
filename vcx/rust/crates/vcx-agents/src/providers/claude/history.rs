//! A conversation read back from the transcript Claude keeps: what a session opened cold shows, since `claude --resume`
//! prints none of it.

use super::stream::{ClaudePaths, ClaudeStream, remote_content};
use crate::Object;
use crate::shape::{Effect, object, text};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const MILLISECONDS: f64 = 1000.0;
/// The model of the lines Claude Code writes in an answer's place ("No response requested.").
const SYNTHETIC_MODEL: &str = "<synthetic>";
/// The fence field that has the page send a draft without a click.
const SEND_NOW: &str = " send=now";

/// The transcript's prompts, answers and tool calls as one finished turn in `thread/turns/list`'s shape.
pub fn turns(transcript: &str, thread: &str, cwd: &str, paths: ClaudePaths) -> Vec<Value> {
    let lines: Vec<Object> = transcript.lines().filter_map(|line| serde_json::from_str(line).ok()).filter(shown).collect();
    let acting = acting(&lines);
    let mut stream = ClaudeStream::new(cwd, "ask", paths);
    stream.thread = thread.to_owned();
    let mut items = Items::default();
    for line in &lines {
        if let Some(prompt) = prompt(line, &stream.paths.attachments) {
            items.put(prompt);
            continue;
        }
        let body = line.get("message").and_then(Value::as_object);
        let message = body.and_then(|body| text(body, "id"));
        let ended = body.and_then(|body| text(body, "stop_reason")) == Some("end_turn");
        for mut item in stream.receive(line).into_iter().filter_map(item) {
            if text(&item, "type") == Some("agentMessage") {
                // Each line holds one block, so every text of a message would get the id of its first.
                item.insert("id".into(), json!(text(line, "uuid")));
                item.insert("thought".into(), json!(message.is_some_and(|id| acting.contains(id))));
                item.insert("endedTurn".into(), json!(ended));
                let held = held(text(&item, "text").unwrap_or_default());
                item.insert("text".into(), json!(held));
            }
            items.put(item);
        }
    }
    vec![json!({"status": "completed", "items": items.finished()})]
}

/// `answer` with its drafts waiting for his click: reopening an old conversation must not send a message by itself, as it
/// did to a colleague on 14/12, fifteen minutes after the kill.
fn held(answer: &str) -> String {
    answer.split('\n').map(|line| if line.trim_start().starts_with("```") { line.replace(SEND_NOW, "") } else { line.to_owned() }).collect::<Vec<_>>().join("\n")
}

/// The transcript of `id`, whichever project folder holds it.
pub(super) fn read(id: &str, config: &Path) -> Option<String> {
    let projects = std::fs::read_dir(config.join("projects")).ok()?;
    let bytes = projects.flatten().find_map(|project| std::fs::read(project.path().join(format!("{id}.jsonl"))).ok())?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Left out: what a subagent did, what Claude Code told the model on its own, and its summary of a compacted conversation.
fn shown(line: &Object) -> bool {
    let synthetic = line.get("message").is_some_and(|message| message["model"] == SYNTHETIC_MODEL);
    !synthetic && !["isSidechain", "isMeta", "isCompactSummary"].iter().any(|key| line.get(*key) == Some(&Value::Bool(true)))
}

/// The messages that called a tool: their text was a thought on the way, not the answer.
fn acting(lines: &[Object]) -> HashSet<String> {
    lines.iter().filter_map(|line| line.get("message")).filter(|message| has_block(message, "tool_use")).filter_map(|message| message["id"].as_str().map(str::to_owned)).collect()
}

fn has_block(message: &Value, kind: &str) -> bool {
    message["content"].as_array().is_some_and(|blocks| blocks.iter().any(|block| block["type"] == kind))
}

/// A prompt he or another session sent: a `user` line, or a `queued_command` when the running turn took it in.
fn prompt(line: &Object, attachments: &Path) -> Option<Object> {
    let (id, body) = match text(line, "type")? {
        "user" if !line.contains_key("origin") || line["origin"]["kind"] == "human" => (text(line, "uuid")?, line.get("message")?["content"].clone()),
        "attachment" => {
            let queued = line.get("attachment")?.as_object().filter(|queued| text(queued, "type") == Some("queued_command") && text(queued, "commandMode") == Some("prompt"))?;
            (text(queued, "source_uuid").or_else(|| text(line, "uuid"))?, queued.get("prompt")?.clone())
        }
        _ => return None,
    };
    let body = body.as_str().and_then(slash_command).map_or(body, Value::String);
    let message = json!({"content": body});
    if has_block(&message, "tool_result") {
        return None;
    }
    let content = remote_content(&object(json!({"message": message})), attachments);
    let mut item = object(json!({"id": id, "type": "userMessage", "content": content}));
    if let Some(sent) = line.get("sentAtMs").and_then(Value::as_f64) {
        item.insert("sentAt".into(), json!(sent / MILLISECONDS));
    }
    (!content.is_empty()).then_some(item)
}

/// `/name args` as it was typed, from the tags Claude Code keeps it in.
fn slash_command(prompt: &str) -> Option<String> {
    let tag = |name: &str| Some(prompt.split_once(&format!("<{name}>"))?.1.split_once(&format!("</{name}>"))?.0.trim());
    Some(format!("{} {}", tag("command-name")?, tag("command-args").unwrap_or_default()).trim().to_owned())
}

fn item(effect: Effect) -> Option<Object> {
    match effect {
        Effect::Event(event) => event.get("params")?.get("item")?.as_object().cloned(),
        _ => None,
    }
}

/// Each item once, where it first appeared, as it last was.
#[derive(Default)]
struct Items {
    list: Vec<Object>,
    places: HashMap<String, usize>,
}

impl Items {
    fn put(&mut self, item: Object) {
        let Some(id) = text(&item, "id").map(str::to_owned) else { return };
        match self.places.get(&id) {
            Some(place) => self.list[*place] = item,
            None => {
                self.places.insert(id, self.list.len());
                self.list.push(item);
            }
        }
    }

    /// A call with no result was cut short with its process.
    fn finished(mut self) -> Vec<Object> {
        for item in self.list.iter_mut().filter(|item| text(item, "status") == Some("inProgress")) {
            item.insert("status".into(), json!("failed"));
        }
        self.list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths() -> ClaudePaths {
        let root = std::env::temp_dir().join("vcx-history-none");
        ClaudePaths { config: root.join("config"), sessions: root.join("sessions"), attachments: root.join("attachments"), added: Vec::new() }
    }

    fn items(lines: &[Value]) -> Vec<Value> {
        let transcript: String = lines.iter().map(|line| format!("{line}\n")).collect();
        turns(&transcript, "claude:T", "/p", paths())[0]["items"].as_array().unwrap().clone()
    }

    fn answer(uuid: &str, message: &str, stop: &str, block: Value) -> Value {
        json!({"type": "assistant", "uuid": uuid, "message": {"id": message, "model": "opus", "stop_reason": stop, "content": [block]}})
    }

    #[test]
    fn shows_a_killed_conversation_with_its_prompts_calls_and_answers_in_order() {
        let lines = [
            json!({"type": "user", "uuid": "U1", "sentAtMs": 2000, "message": {"content": [{"type": "text", "text": "fix it"}]}}),
            answer("A1", "M1", "tool_use", json!({"type": "text", "text": "Looking."})),
            answer("A2", "M1", "tool_use", json!({"type": "tool_use", "id": "T1", "name": "Bash", "input": {"command": "ls"}})),
            json!({"type": "user", "uuid": "R1", "message": {"content": [{"type": "tool_result", "tool_use_id": "T1", "content": "a.rs"}]}}),
            json!({"type": "attachment", "uuid": "Q0", "attachment": {"type": "queued_command", "commandMode": "prompt", "source_uuid": "U2", "prompt": [{"type": "text", "text": "and the test"}]}}),
            answer("A3", "M2", "end_turn", json!({"type": "text", "text": "Fixed."})),
            answer("A4", "M3", "tool_use", json!({"type": "tool_use", "id": "T2", "name": "Bash", "input": {"command": "sleep 9"}})),
        ];

        let items = items(&lines);

        assert_eq!(items.iter().map(|item| item["id"].as_str().unwrap()).collect::<Vec<_>>(), ["U1", "A1", "T1", "U2", "A3", "T2"]);
        assert_eq!(items[0]["sentAt"], 2.0);
        assert_eq!((&items[1]["thought"], &items[4]["thought"], &items[4]["endedTurn"]), (&json!(true), &json!(false), &json!(true)));
        assert_eq!((&items[2]["status"], &items[2]["aggregatedOutput"]), (&json!("completed"), &json!("a.rs")));
        assert_eq!(items[5]["status"], "failed", "the call the kill cut short is not shown as running");
    }

    #[test]
    fn keeps_a_draft_marked_to_go_by_itself_for_a_click() {
        let text = "Done.\n```draft Ping to=\"Mat\" via=teams send=now watch=yes\nuse send=now\n```";

        let items = items(&[answer("A1", "M1", "end_turn", json!({"type": "text", "text": text}))]);

        assert_eq!(items[0]["text"], "Done.\n```draft Ping to=\"Mat\" via=teams watch=yes\nuse send=now\n```");
    }

    #[test]
    fn leaves_out_what_nobody_typed_and_what_subagents_did() {
        let lines = [
            json!({"type": "user", "uuid": "1", "isMeta": true, "message": {"content": "[Image: source]"}}),
            json!({"type": "user", "uuid": "2", "isCompactSummary": true, "message": {"content": "This session is being continued"}}),
            json!({"type": "user", "uuid": "3", "origin": {"kind": "task-notification"}, "message": {"content": "<task-notification>"}}),
            json!({"type": "user", "uuid": "4", "isSidechain": true, "message": {"content": "explore"}}),
            json!({"type": "assistant", "uuid": "5", "message": {"id": "M", "model": SYNTHETIC_MODEL, "content": [{"type": "text", "text": "No response requested."}]}}),
            json!({"type": "user", "uuid": "6", "message": {"content": "<command-message>s14</command-message>\n<command-name>/s14</command-name>\n<command-args>pr</command-args>"}}),
        ];

        let items = items(&lines);

        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["content"], json!([{"type": "text", "text": "/s14 pr"}]));
    }
}
