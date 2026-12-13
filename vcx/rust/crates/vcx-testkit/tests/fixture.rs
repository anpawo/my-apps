//! The made-up agents as the tests start them. Having a test here is also what makes `cargo test --workspace` build them.

use std::io::Write;
use std::process::{Command, Stdio};
use vcx_testkit::{fake, installed_fake};

#[test]
fn a_link_named_after_a_fake_runs_it_without_naming_it_again() {
    let folder = std::env::temp_dir().join(format!("vcx-fixture-{}", vcx_testkit::session_id()));
    std::fs::create_dir(&folder).unwrap();
    let asked = "{\"id\":1,\"method\":\"initialize\",\"params\":{}}\n";

    let named = said(&fake(&["codex"]), asked);
    let linked = said(&[installed_fake("codex", &folder).to_string_lossy().into_owned()], asked);

    std::fs::remove_dir_all(&folder).unwrap();
    assert!(named.contains("\"id\":1"), "{named}");
    assert_eq!(linked, named);
}

#[test]
fn a_sanitized_recording_names_no_one_and_gives_an_id_the_same_fake_each_time() {
    let folder = std::env::temp_dir().join(format!("vcx-sanitize-{}", vcx_testkit::session_id()));
    std::fs::create_dir(&folder).unwrap();
    let (raw, clean) = (folder.join("raw.jsonl"), folder.join("clean.jsonl"));
    let id = "0B9DDE4C-1B5F-4F6B-9C57-7C9E6D3C1A11";
    let message = serde_json::json!({"type": "assistant", "text": format!("{id} in {} by someone@mail.org", folder.display()), "again": id});
    std::fs::write(&raw, format!("{}\n", serde_json::json!({"t": 1, "dir": "recv", "message": message}))).unwrap();

    said(&fake(&["sanitize", "claude", raw.to_str().unwrap(), folder.to_str().unwrap(), clean.to_str().unwrap()]), "");

    let kept = std::fs::read_to_string(&clean).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    let kept: serde_json::Value = serde_json::from_str(&kept).unwrap();
    assert_eq!(kept["message"]["again"], "00000000-0000-4000-8000-000000000001");
    assert_eq!(kept["message"]["text"], "00000000-0000-4000-8000-000000000001 in /tmp/vcx-fixture/project by user@example.com");
}

fn said(command: &[String], input: &str) -> String {
    let mut child = Command::new(&command[0]).args(&command[1..]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
}
