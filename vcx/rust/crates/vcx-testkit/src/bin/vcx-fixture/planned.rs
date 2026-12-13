//! The command a background run starts for a provider, giving the answers its test planned.
//!
//! `planned <provider> <the provider's arguments…>` reads `$HOME/plan.json`: for each provider (`<provider> sign-in` for
//! its sign-in check), an answer per call, the last one given again to any further call. An answer holds the lines of
//! `out` (a text as it is, anything else as JSON), `err`, `exit`, and `hangs`: it starts a child, leaves both process ids in
//! `$HOME/hanging`, and waits. Every call is kept in `$HOME/calls.jsonl`.

use crate::wire::text;
use serde_json::{Value, json};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

const HANGS: Duration = Duration::from_secs(30);
const SIGN_IN: [&[&str]; 2] = [&["auth", "status", "--json"], &["login", "status"]];

pub fn run(arguments: &[String]) -> ExitCode {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let (provider, arguments) = arguments.split_first().unwrap();
    let signs_in = SIGN_IN.iter().any(|words| arguments == *words);
    let name = if signs_in { format!("{provider} sign-in") } else { provider.clone() };
    let plan: Value = serde_json::from_str(&fs::read_to_string(home.join("plan.json")).unwrap()).unwrap();
    let answers = plan[&name].as_array().cloned().unwrap_or_default();
    let before = keep_call(&home, &name, arguments);
    let answer = answers.get(before).or(answers.last()).unwrap_or(&Value::Null);

    for line in answer["out"].as_array().into_iter().flatten() {
        println!("{}", line.as_str().map_or_else(|| line.to_string(), str::to_owned));
    }
    eprint!("{}", text(&answer["err"]));
    if answer["hangs"] == true {
        hang(&home);
    }
    ExitCode::from(u8::try_from(answer["exit"].as_u64().unwrap_or(0)).unwrap())
}

/// Keeps the call and says how many `name` had before it.
fn keep_call(home: &Path, name: &str, arguments: &[String]) -> usize {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    let environment: serde_json::Map<String, Value> = std::env::vars().map(|(key, value)| (key, value.into())).collect();
    let calls = home.join("calls.jsonl");
    let known = fs::read_to_string(&calls).unwrap_or_default();
    let before = known.lines().filter(|line| serde_json::from_str::<Value>(line).unwrap()["name"] == name).count();
    let call = json!({"name": name, "arguments": arguments, "input": input, "environment": environment, "cwd": std::env::current_dir().unwrap()});
    writeln!(OpenOptions::new().append(true).create(true).open(calls).unwrap(), "{call}").unwrap();
    before
}

fn hang(home: &Path) {
    let child = Command::new("/bin/sleep").arg(HANGS.as_secs().to_string()).stdin(Stdio::null()).spawn().unwrap();
    let written = home.join("hanging.part");
    fs::write(&written, json!([std::process::id(), child.id()]).to_string()).unwrap();
    fs::rename(written, home.join("hanging")).unwrap();
    std::thread::sleep(HANGS);
}
