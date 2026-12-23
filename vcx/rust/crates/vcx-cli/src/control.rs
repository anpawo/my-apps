//! The client side of the app's control socket (`<state>/control.sock`): one JSON line each way. The app serves it
//! (`vcx-app`'s `control::serve`).

use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

/// The app may read every window's page before it answers a report.
const CLIENT_WAIT: Duration = Duration::from_secs(90);

/// Asks the running app; `None` when no app answers on the socket.
pub fn ask(socket: &Path, body: &Value) -> Option<Value> {
    try_ask(socket, body).ok()
}

/// `ask`, with what went wrong when no answer came.
pub fn try_ask(socket: &Path, body: &Value) -> Result<Value, String> {
    let mut stream = UnixStream::connect(socket).map_err(|_| "No VCX Rust app is running.".to_owned())?;
    let line = (|| {
        stream.set_read_timeout(Some(CLIENT_WAIT))?;
        stream.write_all(format!("{body}\n").as_bytes())?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).map(|_| line)
    })();
    let line = line.map_err(|error: std::io::Error| format!("The app gave no answer: {error}."))?;
    serde_json::from_str(&line).map_err(|error| format!("The app gave an answer of {} bytes that cannot be read: {error}.", line.len()))
}

/// The answer, or the app's own `error`, or that no app runs.
pub fn request(socket: &Path, body: &Value) -> Result<Value, String> {
    let answer = try_ask(socket, body)?;
    match answer["error"].as_str() {
        Some(problem) => Err(problem.to_owned()),
        None => Ok(answer),
    }
}
