//! The finished turns of each thread, kept in a file as Codex keeps its rollouts.

use super::{opened_as_asked, result};
use crate::wire::text;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

const SUFFIX: usize = 12;

pub fn unique(kind: &str) -> String {
    format!("{kind}-{}", &uuid::Uuid::new_v4().simple().to_string()[..SUFFIX])
}

fn load(file: &Path) -> Value {
    fs::read(file).map_or_else(|_| json!({}), |bytes| serde_json::from_slice(&bytes).unwrap())
}

fn save(file: &Path, threads: &Value) {
    let draft = file.with_extension("json.tmp");
    fs::write(&draft, threads.to_string()).unwrap();
    fs::rename(draft, file).unwrap();
}

pub fn keep(file: &Path, thread: &str, turn: Value) {
    let mut threads = load(file);
    match threads[thread].as_array_mut() {
        Some(turns) => turns.push(turn),
        None => threads[thread] = json!([turn]),
    }
    save(file, &threads);
}

pub fn answer(file: &Path, method: &str, parameters: &Value) -> Result<Value, Value> {
    let thread = text(&parameters["threadId"]);
    let turns = || load(file).get(&thread).cloned().ok_or_else(|| json!({"code": -32600, "message": format!("thread not found: {thread}")}));
    let mut answer = opened_as_asked(method, result(method), parameters);
    match method {
        "thread/start" => {
            let thread = unique("fixture-thread");
            let mut threads = load(file);
            threads[&thread] = json!([]);
            save(file, &threads);
            answer["thread"] = json!({"id": thread});
        }
        "thread/resume" => {
            turns()?;
            answer["thread"] = json!({"id": thread});
        }
        "thread/turns/list" => answer = json!({"data": turns()?, "nextCursor": null}),
        "turn/start" => answer = json!({"turn": {"id": unique("fixture-turn")}}),
        _ => {}
    }
    Ok(answer)
}
