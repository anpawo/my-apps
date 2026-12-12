//! A fake Ollama behind a fake SOCKS5 proxy, for the tests that run Qwen, and a fake GateGuard.
// Each test file compiles this module on its own and uses only part of it.
#![allow(dead_code)]

use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const SOCKS_GREETING: [u8; 3] = [5, 1, 0];
const SOCKS_CHOSEN: [u8; 2] = [5, 0];
const SOCKS_CONNECTED: [u8; 10] = [5, 0, 0, 1, 0, 0, 0, 0, 0, 0];
const SOCKS_HEAD: usize = 5;
const SOCKS_PORT: usize = 2;

pub fn streams() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/streams").canonicalize().unwrap()
}

/// A GateGuard in the test's home that hands over `rule` for any prompt, under its "Builds" section.
pub fn gateguard(home: &Path, rule: &str) {
    let (program, errors) = (home.join(".local/bin/claude-hooks"), home.join(".claude/ERRORS.tools.md"));
    for file in [&program, &errors] {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    }
    std::fs::write(&errors, format!("## Builds\n- {rule}\n")).unwrap();
    std::fs::write(&program, format!("#!/bin/sh\ncat > /dev/null\nprintf '%s\\n' 'Section \"Builds\":' '- {rule}'\n")).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
}

/// The recording's answers, one per request: the lines Ollama sent after each one the client sent.
pub fn answers(name: &str) -> Vec<Vec<String>> {
    let mut answers: Vec<Vec<String>> = Vec::new();
    for line in std::fs::read_to_string(streams().join(name)).unwrap().lines() {
        let record: Value = serde_json::from_str(line).unwrap();
        match record["dir"].as_str() {
            Some("send") => answers.push(Vec::new()),
            _ => answers.last_mut().unwrap().push(record["message"].to_string()),
        }
    }
    answers
}

/// A local server that takes each connection's SOCKS5 CONNECT, then answers its `/api/chat` with the next
/// recorded answer, chunked as Ollama streams it. A plain GET is a model list Qwen's menu asks for: it costs no
/// recorded answer, so asking does not spend what the turn needs.
pub struct Ollama {
    pub address: String,
    bodies: Arc<Mutex<Vec<String>>>,
}

impl Ollama {
    pub fn serve(answers: Vec<Vec<String>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let received = Arc::clone(&bodies);
        std::thread::spawn(move || {
            let mut left = answers;
            loop {
                let Ok((mut stream, _)) = listener.accept() else { return };
                socks(&mut stream);
                let (request, body) = read_request(&mut stream);
                if !request.starts_with("POST") {
                    let list = if request.contains("/api/tags") { r#"{"models":[]}"# } else { "" };
                    let status = if list.is_empty() { "404 Not Found" } else { "200 OK" };
                    let response = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{list}", list.len());
                    let _ = stream.write_all(response.as_bytes());
                    continue;
                }
                received.lock().unwrap().push(body);
                let answer = if left.is_empty() { Vec::new() } else { left.remove(0) };
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nTransfer-Encoding: chunked\r\n\r\n").unwrap();
                for line in answer {
                    stream.write_all(format!("{:x}\r\n{line}\n\r\n", line.len() + 1).as_bytes()).unwrap();
                }
                stream.write_all(b"0\r\n\r\n").unwrap();
            }
        });
        Ollama { address, bodies }
    }

    pub fn requests(&self) -> usize {
        self.bodies.lock().unwrap().len()
    }

    /// The request bodies received so far, in order.
    pub fn bodies(&self) -> Vec<String> {
        self.bodies.lock().unwrap().clone()
    }
}

fn socks(stream: &mut TcpStream) {
    let mut greeting = [0u8; 3];
    stream.read_exact(&mut greeting).unwrap();
    assert_eq!(greeting, SOCKS_GREETING, "the worker goes through the proxy his settings name");
    stream.write_all(&SOCKS_CHOSEN).unwrap();
    let mut head = [0u8; SOCKS_HEAD];
    stream.read_exact(&mut head).unwrap();
    let mut rest = vec![0u8; usize::from(head[SOCKS_HEAD - 1]) + SOCKS_PORT];
    stream.read_exact(&mut rest).unwrap();
    stream.write_all(&SOCKS_CONNECTED).unwrap();
}

/// A request's first line (its method and path) and its body.
fn read_request(stream: &mut TcpStream) -> (String, String) {
    let mut reader = BufReader::new(stream);
    let mut length = 0;
    let mut request = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
            break;
        }
        if request.is_empty() {
            request = line.trim().to_owned();
        }
        if let Some(value) = line.strip_prefix("Content-Length: ") {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).unwrap();
    (request, String::from_utf8_lossy(&body).into_owned())
}
