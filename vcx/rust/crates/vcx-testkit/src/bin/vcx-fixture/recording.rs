//! How the recordings in `fixtures/streams` are made: `record` keeps one real turn, every line both ways, and
//! `sanitize` turns that raw file into a fixture with nothing of the account in it.

mod claude;
mod codex;
mod record;
mod sanitize;

use serde_json::Value;

pub use record::run as record;
pub use sanitize::run as sanitize;

/// A provider whose turns can be recorded.
struct Recorded {
    name: &'static str,
    command: fn() -> Vec<String>,
    /// Speaks to the agent from its first message to the end of one turn.
    converse: fn(&record::Agent, &str),
    /// What VCX answers a message that asks something: yes to every approval.
    answer: fn(&Value) -> Option<Value>,
    /// Puts neutral values where a message names the account or what is installed; `None` drops it.
    neutral: fn(Value) -> Option<Value>,
}

const RECORDED: [Recorded; 2] = [codex::RECORDED, claude::RECORDED];

fn recorded(name: &str) -> Option<&'static Recorded> {
    RECORDED.iter().find(|provider| provider.name == name)
}

/// The entries of `object` replaced by those of `with`.
fn update(object: &mut Value, with: Value) {
    if let (Some(object), Value::Object(with)) = (object.as_object_mut(), with) {
        object.extend(with);
    }
}

/// The value at `pointer`, when the message holds something there.
fn at<'a>(message: &'a mut Value, pointer: &str) -> Option<&'a mut Value> {
    message.pointer_mut(pointer).filter(|value| !value.is_null())
}
