//! A worker that holds its sessions in the state its last argument gives and refuses to close any, as one that cannot
//! save the conversation does.

use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::ExitCode;

const PRIVATE: u32 = 0o600;

pub fn run(arguments: &[String]) -> ExitCode {
    let socket = arguments.iter().position(|argument| argument == "--runtime-worker").map(|at| &arguments[at + 1]).unwrap();
    let state: Value = serde_json::from_str(arguments.last().unwrap()).unwrap();
    let server = UnixListener::bind(socket).unwrap();
    fs::set_permissions(socket, fs::Permissions::from_mode(PRIVATE)).unwrap();
    for connection in server.incoming().flatten() {
        let state = state.clone();
        std::thread::spawn(move || serve(connection, &state));
    }
    ExitCode::SUCCESS
}

fn serve(mut connection: UnixStream, state: &Value) {
    let requests = BufReader::new(connection.try_clone().unwrap());
    for line in requests.lines().map_while(Result::ok) {
        let request: Value = serde_json::from_str(&line).unwrap();
        let mut answer = answer(&request, state);
        answer["id"] = request["id"].clone();
        if writeln!(connection, "{answer}").is_err() {
            return;
        }
    }
}

fn answer(request: &Value, state: &Value) -> Value {
    let parameters = &request["params"];
    match request["method"].as_str() {
        Some("hello") => json!({"result": {"protocol": 1, "build": "refusing", "pid": std::process::id()}}),
        Some("attach") => {
            let mut held = json!({"cwd": parameters["cwd"], "ready": true});
            held.as_object_mut().unwrap().extend(state.as_object().unwrap().clone());
            json!({"result": {"sessionId": parameters["sessionId"], "lease": "L", "revision": 1, "state": held}})
        }
        Some("perform") if parameters["action"] == "close" => json!({"error": {"code": "actionFailed", "message": "Could not save the current conversation."}}),
        _ => json!({"result": {}}),
    }
}
