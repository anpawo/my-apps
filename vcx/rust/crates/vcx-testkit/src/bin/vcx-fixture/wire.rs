//! JSON lines on the standard streams.

use serde_json::Value;
use std::io::{BufRead, Write};

/// Writes `value` as one line, whole: lines of two threads never mix.
pub fn send(value: &Value) {
    let mut out = std::io::stdout().lock();
    // A reader that left ends the fake at its next read, not here.
    let _ = writeln!(out, "{value}").and_then(|()| out.flush());
}

pub fn receive() -> Option<Value> {
    let mut line = String::new();
    match std::io::stdin().lock().read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(serde_json::from_str(&line).unwrap_or_else(|error| panic!("not JSON ({error}): {line}"))),
    }
}

/// Every message until the input closes.
pub fn messages() -> impl Iterator<Item = Value> {
    std::iter::from_fn(receive)
}

pub fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// The text of a turn's input pieces.
pub fn prompt(parameters: &Value) -> String {
    let pieces = parameters["input"].as_array().into_iter().flatten();
    pieces.map(|piece| piece["text"].as_str().unwrap_or_default()).collect::<Vec<_>>().join(" ")
}
