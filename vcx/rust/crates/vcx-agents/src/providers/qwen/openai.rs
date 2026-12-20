//! Qwen on an OpenAI-compatible server (llama-server's `/v1/chat/completions`, streamed as SSE): the turn loop keeps
//! its history in Ollama's shape, translated here on the way out and back.

use crate::Object;
use crate::shape::{new_id, object};
use serde_json::{Value, json};
use std::collections::VecDeque;

/// What a failed request shows of the server's own error: enough for llama-server's template or load error.
const ERROR_SHOWN: usize = 300;
/// Qwen thinks at high effort by default everywhere (21/12/2026): no turn runs with thinking off.
pub const REASONING_EFFORT: &str = "high";
/// Ollama takes thinking as a switch, not a level.
pub const OLLAMA_THINK: bool = true;

/// The Ollama path is `/api/chat`; anything ending in `/chat/completions` speaks the OpenAI API.
pub fn is_openai(url: &str) -> bool {
    url.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/').ends_with("/chat/completions")
}

fn image_url(data: &str) -> Value {
    let kind = [("iVBOR", "png"), ("/9j/", "jpeg"), ("R0lG", "gif"), ("UklGR", "webp")].iter().find(|(start, _)| data.starts_with(start)).map_or("png", |kind| kind.1);
    json!({"type": "image_url", "image_url": {"url": format!("data:image/{kind};base64,{data}")}})
}

/// Ollama's messages in the OpenAI shape: images become content parts, a call's arguments a JSON string, and each tool
/// result takes the id of the call it answers, in order (Ollama pairs them by position).
pub fn messages(history: &[Object]) -> Vec<Value> {
    let mut ids: VecDeque<String> = VecDeque::new();
    history
        .iter()
        .map(|message| {
            let role = message.get("role").and_then(Value::as_str).unwrap_or_default();
            let content = message.get("content").and_then(Value::as_str).unwrap_or_default();
            match role {
                "assistant" if message.get("tool_calls").and_then(Value::as_array).is_some_and(|calls| !calls.is_empty()) => {
                    let calls: Vec<Value> = message["tool_calls"].as_array().into_iter().flatten().map(|call| {
                        let id = call["id"].as_str().map_or_else(new_id, str::to_owned);
                        ids.push_back(id.clone());
                        let arguments = match &call["function"]["arguments"] {
                            Value::String(text) => text.clone(),
                            other => other.to_string(),
                        };
                        json!({"id": id, "type": "function", "function": {"name": call["function"]["name"], "arguments": arguments}})
                    }).collect();
                    json!({"role": "assistant", "content": content, "tool_calls": calls})
                }
                "tool" => json!({"role": "tool", "tool_call_id": ids.pop_front().unwrap_or_else(new_id), "content": content}),
                _ => match message.get("images").and_then(Value::as_array).filter(|images| !images.is_empty()) {
                    Some(images) => {
                        let parts: Vec<Value> = std::iter::once(json!({"type": "text", "text": content})).chain(images.iter().filter_map(Value::as_str).map(image_url)).collect();
                        json!({"role": role, "content": parts})
                    }
                    None => json!({"role": role, "content": content}),
                },
            }
        })
        .collect()
}

/// The request body; thinking at REASONING_EFFORT, as `think: true` asks of Ollama.
pub fn body(model: &str, history: &[Object], stream: bool, tools: Option<Value>) -> Value {
    let mut body = json!({"model": model, "messages": messages(history), "stream": stream, "reasoning_effort": REASONING_EFFORT});
    if stream {
        body["stream_options"] = json!({"include_usage": true});
    }
    if let Some(tools) = tools {
        body["tools"] = tools;
    }
    body
}

/// The server's error text in a failed answer, from either API (`{"error": "..."}` or `{"error": {"message": "..."}}`),
/// on one line.
pub fn error_message(body: &[u8]) -> Option<String> {
    let body: Value = serde_json::from_slice(body).ok()?;
    let error = body.get("error")?;
    let text = error.as_str().or_else(|| error["message"].as_str())?;
    let line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!line.is_empty()).then(|| line.chars().take(ERROR_SHOWN).collect())
}

/// The message of a non-streamed answer, from either API, in Ollama's shape.
pub fn reply(response: &Value) -> Option<Object> {
    let Some(message) = response.pointer("/choices/0/message") else { return response["message"].as_object().cloned() };
    let content = message["content"].as_str().unwrap_or_default();
    let mut reply = object(json!({"role": "assistant", "content": content}));
    let calls: Vec<Value> = message["tool_calls"].as_array().into_iter().flatten().map(|call| {
        let arguments = call["function"]["arguments"].as_str().and_then(|text| serde_json::from_str::<Value>(text).ok()).filter(Value::is_object);
        json!({"id": call["id"], "function": {"name": call["function"]["name"], "arguments": arguments.unwrap_or_else(|| json!({}))}})
    }).collect();
    if !calls.is_empty() {
        reply.insert("tool_calls".into(), calls.into());
    }
    Some(reply)
}

/// The text of a non-streamed answer.
pub fn answer(response: &Value) -> Option<&str> {
    response.pointer("/choices/0/message/content").and_then(Value::as_str)
}

#[derive(Default)]
struct Call {
    id: String,
    name: String,
    arguments: String,
}

/// One streamed answer, fed line by line.
#[derive(Default)]
pub struct Stream {
    calls: Vec<Call>,
    /// A finish reason or `[DONE]` came: a stream closed before either was cut.
    pub finished: bool,
    /// Prompt and answer tokens, from the usage chunk.
    pub usage: Option<(u64, u64)>,
}

impl Stream {
    /// The text the line adds; an error the server sent ends the answer.
    pub fn feed(&mut self, line: &str) -> Result<Option<String>, String> {
        let Some(data) = line.strip_prefix("data:").map(str::trim) else { return Ok(None) };
        if data == "[DONE]" {
            self.finished = true;
            return Ok(None);
        }
        let Ok(event) = serde_json::from_str::<Value>(data) else { return Ok(None) };
        if let Some(error) = event.get("error") {
            return Err(error["message"].as_str().map_or_else(|| error.to_string(), str::to_owned));
        }
        if let Some(usage) = event.get("usage").filter(|usage| usage.is_object()) {
            self.usage = Some((usage["prompt_tokens"].as_u64().unwrap_or(0), usage["completion_tokens"].as_u64().unwrap_or(0)));
        }
        let Some(choice) = event.pointer("/choices/0") else { return Ok(None) };
        // extensa ends with "error" a reply it cut (one turned to noise, 09/12): its text is no answer.
        if choice["finish_reason"] == "error" {
            return Err("Qwen's server stopped this answer on an error. Send your message again.".into());
        }
        if choice["finish_reason"].is_string() {
            self.finished = true;
        }
        for piece in choice.pointer("/delta/tool_calls").and_then(Value::as_array).into_iter().flatten() {
            let index = piece["index"].as_u64().map_or(self.calls.len().saturating_sub(1), |index| index as usize);
            while self.calls.len() <= index {
                self.calls.push(Call::default());
            }
            let call = &mut self.calls[index];
            call.id.push_str(piece["id"].as_str().unwrap_or_default());
            call.name.push_str(piece.pointer("/function/name").and_then(Value::as_str).unwrap_or_default());
            call.arguments.push_str(piece.pointer("/function/arguments").and_then(Value::as_str).unwrap_or_default());
        }
        Ok(choice.pointer("/delta/content").and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_owned))
    }

    /// The calls in Ollama's shape; arguments that are not a JSON object stay a string, which the turn refuses.
    pub fn calls(&self) -> Vec<Value> {
        self.calls
            .iter()
            .map(|call| {
                let arguments = serde_json::from_str::<Value>(&call.arguments).ok().filter(Value::is_object).unwrap_or_else(|| call.arguments.clone().into());
                let id = if call.id.is_empty() { new_id() } else { call.id.clone() };
                json!({"id": id, "function": {"name": call.name, "arguments": arguments}})
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_the_openai_path_from_ollamas() {
        assert!(is_openai("http://mr-pc:8080/v1/chat/completions"));
        assert!(is_openai("http://host/v1/chat/completions/"));
        assert!(!is_openai("http://mr-pc:11434/api/chat"));
    }

    #[test]
    fn pairs_each_tool_result_with_the_call_it_answers() {
        let history = [
            object(json!({"role": "user", "content": "look", "images": ["iVBORw0"]})),
            object(json!({"role": "assistant", "content": "", "tool_calls": [{"id": "a", "function": {"name": "run_command", "arguments": {"command": "ls"}}}, {"function": {"name": "run_command", "arguments": {"command": "pwd"}}}]})),
            object(json!({"role": "tool", "tool_name": "run_command", "content": "Exit: 0"})),
            object(json!({"role": "tool", "tool_name": "run_command", "content": "Exit: 1"})),
        ];

        let sent = messages(&history);

        assert_eq!(sent[0]["content"][1]["image_url"]["url"], "data:image/png;base64,iVBORw0");
        assert_eq!(sent[1]["tool_calls"][0]["function"]["arguments"], r#"{"command":"ls"}"#);
        assert_eq!(sent[2], json!({"role": "tool", "tool_call_id": "a", "content": "Exit: 0"}));
        assert_eq!(sent[3]["tool_call_id"], sent[1]["tool_calls"][1]["id"]);
    }

    #[test]
    fn reads_a_whole_answer_of_either_api_in_one_shape() {
        let call = |arguments: &str| json!({"id": "c1", "type": "function", "function": {"name": "run_command", "arguments": arguments}});
        let openai = json!({"choices": [{"message": {"role": "assistant", "content": null, "tool_calls": [call(r#"{"command": "ls"}"#), call("{cut")]}}]});
        let ollama = json!({"message": {"role": "assistant", "content": "done"}});

        let (calls, said) = (reply(&openai).unwrap(), reply(&ollama).unwrap());

        assert_eq!(calls["content"], "");
        assert_eq!(calls["tool_calls"][0], json!({"id": "c1", "function": {"name": "run_command", "arguments": {"command": "ls"}}}));
        assert_eq!(calls["tool_calls"][1]["function"]["arguments"], json!({}));
        assert_eq!((said["content"].as_str(), reply(&json!({"done": true}))), (Some("done"), None));
    }

    #[test]
    fn joins_streamed_tool_call_pieces_and_reads_the_usage() {
        let mut stream = Stream::default();
        let lines = [
            r#"data: {"choices":[{"index":0,"delta":{"role":"assistant","content":"Running"}}]}"#,
            "",
            r#"data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"run_command","arguments":"{\"comm"}}]}}]}"#,
            r#"data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"and\":\"ls\"}"}}]}}]}"#,
            r#"data: {"choices":[{"index":0,"finish_reason":"tool_calls","delta":{}}]}"#,
            r#"data: {"choices":[],"usage":{"prompt_tokens":120,"completion_tokens":9}}"#,
            "data: [DONE]",
        ];

        let text: Vec<String> = lines.iter().filter_map(|line| stream.feed(line).unwrap()).collect();

        assert_eq!(text, ["Running"]);
        assert_eq!(stream.calls(), [json!({"id": "c1", "function": {"name": "run_command", "arguments": {"command": "ls"}}})]);
        assert!(stream.finished);
        assert_eq!(stream.usage, Some((120, 9)));
    }

    #[test]
    fn reads_the_error_either_server_sends_on_one_line() {
        let openai = br#"{"error":{"code":500,"message":"\n---\nError: Jinja Exception: Unexpected item type in content.","type":"server_error"}}"#;

        let (llama, ollama) = (error_message(openai), error_message(br#"{"error":"model requires more system memory"}"#));

        assert_eq!(llama.as_deref(), Some("--- Error: Jinja Exception: Unexpected item type in content."));
        assert_eq!(ollama.as_deref(), Some("model requires more system memory"));
        assert_eq!(error_message(b"<html>Bad gateway</html>"), None);
    }

    #[test]
    fn stops_on_an_error_the_server_streams() {
        let mut stream = Stream::default();

        let outcome = stream.feed(r#"data: {"error":{"code":500,"message":"context full"}}"#);

        assert_eq!(outcome, Err("context full".into()));
        assert!(!stream.finished);
    }

    #[test]
    fn fails_an_answer_the_server_ends_with_an_error_finish() {
        let mut stream = Stream::default();

        let outcome = stream.feed(r#"data: {"choices":[{"index":0,"finish_reason":"error","delta":{}}]}"#);

        assert!(outcome.is_err());
        assert!(!stream.finished);
    }
}
