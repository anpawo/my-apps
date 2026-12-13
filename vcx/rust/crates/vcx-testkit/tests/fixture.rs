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

fn said(command: &[String], input: &str) -> String {
    let mut child = Command::new(&command[0]).args(&command[1..]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
}
