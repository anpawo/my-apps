//! Plays an agent from a recording: each line the client sent in the recording waits for one line on stdin, then the
//! agent's lines up to the next one are printed. Ids the client chose (JSON-RPC `id`, Claude's `request_id`, a
//! prompt's `uuid`) are mapped to the ones it chose this time. `vcx-fixture replay <recording.jsonl>`

use crate::wire::{messages, receive, send};
use serde_json::Value;
use std::collections::HashMap;
use std::process::ExitCode;

const CHOSEN: [&str; 3] = ["id", "request_id", "uuid"];

pub fn run(arguments: &[String]) -> ExitCode {
    let recording = std::fs::read_to_string(&arguments[0]).unwrap();
    let mut ids = HashMap::new();
    for line in recording.lines() {
        let mut record: Value = serde_json::from_str(line).unwrap();
        let message = record["message"].take();
        if record["dir"] == "send" {
            let Some(sent) = receive() else { return ExitCode::SUCCESS };
            for key in CHOSEN {
                if let (Some(recorded), Some(chosen)) = (message.get(key), sent.get(key)) {
                    ids.insert(recorded.to_string(), chosen.clone());
                }
            }
        } else if record["dir"] == "recv" {
            send(&mapped(message, &ids));
        }
    }
    messages().for_each(drop);
    ExitCode::SUCCESS
}

fn mapped(mut message: Value, ids: &HashMap<String, Value>) -> Value {
    let swap = |slot: Option<&mut Value>| {
        if let Some(slot) = slot && let Some(chosen) = ids.get(&slot.to_string()) {
            *slot = chosen.clone();
        }
    };
    CHOSEN.iter().for_each(|key| swap(message.get_mut(*key)));
    swap(message.get_mut("response").and_then(|response| response.get_mut("request_id")));
    message
}
