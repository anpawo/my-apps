//! `settings.json` in its compact style and in the one Python wrote, read and written back on copies in scratch folders.
//! The fixtures hold a compact file with the same keys, order and spelling as his, and one a Python
//! background run left after it marked a limit, with made-up accounts.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;
use vcx_config::homes::home_directory;
use vcx_config::json::Json;
use vcx_config::provider::qwen::Qwen;
use vcx_config::{Account, Provider, SettingsFile, Style};

const COMPACT: &[u8] = include_bytes!("fixtures/compact-settings.json");
const PYTHON: &[u8] = include_bytes!("fixtures/python-settings.json");
/// How long the other writer holds the lock; a write must wait it out.
const HELD: Duration = Duration::from_millis(600);
const WRITERS: usize = 8;

struct Scratch(PathBuf);

impl Scratch {
    fn new(bytes: Option<&[u8]>) -> Scratch {
        let root = std::env::temp_dir().join(format!("vcx-config-settings-{}-{}", std::process::id(), uuid::Uuid::new_v4().simple()));
        vcx_config::private_folder(&root).unwrap();
        if let Some(bytes) = bytes {
            fs::write(root.join("settings.json"), bytes).unwrap();
        }
        Scratch(root)
    }

    fn file(&self) -> SettingsFile {
        SettingsFile::new(&self.0)
    }

    fn bytes(&self) -> Vec<u8> {
        fs::read(self.0.join("settings.json")).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn writes_a_compact_file_back_byte_for_byte() {
    let scratch = Scratch::new(Some(COMPACT));

    let settings = scratch.file().update(|_| {}).unwrap();

    assert!(scratch.bytes() == COMPACT, "the compact file changed on a write with no change");
    assert_eq!(settings.style(), Style::Compact);
    assert_eq!(settings.default_provider(), "claude");
    assert_eq!(settings.accounts().len(), 3);
    assert_eq!(settings.accounts()[2].name, "Compte é \"deux\" 🚀\tTab");
    assert!(!settings.accounts()[2].enabled);
    assert_eq!(settings.limit("claude-default"), Some(1764095623.512978));
    assert!(settings.qwen().wake);
}

#[test]
fn writes_a_python_written_file_back_byte_for_byte() {
    let scratch = Scratch::new(Some(PYTHON));

    let settings = scratch.file().update(|_| {}).unwrap();

    assert!(scratch.bytes() == PYTHON, "the Python file changed on a write with no change");
    assert_eq!(settings.style(), Style::Python);
    assert_eq!(settings.accounts()[2].name, "Compte é \"deux\" 🚀\tTab");
}

#[test]
fn writes_his_own_settings_file_back_byte_for_byte_on_a_copy() {
    let real = home_directory().join("Library/Application Support/VCX/settings.json");
    let Ok(bytes) = fs::read(&real) else {
        eprintln!("no settings file at the default place: only the fixtures were checked");
        return;
    };
    let scratch = Scratch::new(Some(&bytes));

    let settings = scratch.file().update(|_| {}).unwrap();

    // His accounts stay out of the test output: only whether the bytes match is said.
    assert!(scratch.bytes() == bytes, "his settings file did not come back byte for byte");
    assert!(!settings.accounts().is_empty());
}

#[test]
fn changes_only_the_limit_it_sets_and_keeps_a_key_it_does_not_know() {
    let mut original: Vec<u8> = COMPACT[..COMPACT.len() - 1].to_vec();
    original.extend_from_slice(br#","rustOnly":{"x":[1,2]}}"#);
    let scratch = Scratch::new(Some(&original));

    scratch.file().update(|settings| settings.set_limit("codex-default", 1764000300.25).unwrap()).unwrap();

    let written = String::from_utf8(scratch.bytes()).unwrap();
    let expected = String::from_utf8(original).unwrap().replace(r#""codex-default":1764000000"#, r#""codex-default":1764000300.25"#);
    assert_eq!(written, expected);
}

#[test]
fn writes_a_new_account_and_limit_in_the_style_of_the_file() {
    let scratch = Scratch::new(Some(COMPACT));
    let account = Account { id: "A1".into(), name: "Third/é".into(), provider: Provider::Codex, home: Some("/tmp/codex home".into()), enabled: true };

    scratch.file().update(|settings| {
        settings.add_account(&account);
        settings.set_limit("A1", 1764000000.0).unwrap();
    }).unwrap();

    let written = String::from_utf8(scratch.bytes()).unwrap();
    let settings = scratch.file().load().unwrap();
    assert!(written.contains(r#"{"id":"A1","name":"Third\/é","provider":"codex","home":"\/tmp\/codex home","enabled":true}"#));
    assert_eq!(settings.accounts()[3].home.as_deref(), Some("/tmp/codex home"));
    assert!(written.contains(r#""A1":1764000000"#) && !written.contains("1764000000.0"), "{written}");
    assert_eq!(settings.default_provider(), "claude");
}

#[test]
fn a_limited_account_rests_until_its_limit_passes() {
    let scratch = Scratch::new(Some(PYTHON));
    let reset = scratch.file().update(|settings| settings.set_limit("claude-default", 1764000000.5).unwrap()).unwrap().limit("claude-default").unwrap();
    let settings = scratch.file().load().unwrap();

    let rests = [reset - 1.0, reset + 1.0].map(|now| settings.available(Some(Provider::Claude), now).iter().all(|account| account.id != "claude-default"));

    assert_eq!((settings.style(), rests), (Style::Python, [true, false]));
}

#[test]
fn waits_for_the_lock_another_writer_holds() {
    let scratch = Scratch::new(Some(COMPACT));
    let lock = fs::File::create(scratch.0.join("settings.lock")).unwrap();
    let (held, holds) = mpsc::channel();
    let released = Arc::new(AtomicBool::new(false));
    let releasing = released.clone();
    let holder = std::thread::spawn(move || {
        lock.lock().unwrap();
        held.send(()).unwrap();
        std::thread::sleep(HELD);
        releasing.store(true, Ordering::SeqCst);
    });
    holds.recv().unwrap();

    scratch.file().update(|settings| settings.set_mode("default")).unwrap();

    let waited = released.load(Ordering::SeqCst);
    holder.join().unwrap();
    assert!(waited, "the write went through while another writer held the lock");
    assert_eq!(scratch.file().load().unwrap().mode(), "default");
}

#[test]
fn loses_no_write_when_several_writers_race() {
    let scratch = Scratch::new(None);

    std::thread::scope(|scope| {
        for writer in 0..WRITERS {
            let file = scratch.file();
            scope.spawn(move || file.update(|settings| settings.set_limit(&format!("w{writer}"), writer as f64).unwrap()).unwrap());
        }
    });

    let settings = scratch.file().load().unwrap();
    assert_eq!(settings.limits().len(), WRITERS);
    assert_eq!(settings.get("limits").and_then(|limits| limits.get("w3")).and_then(Json::as_f64), Some(3.0));
}

#[test]
fn leaves_a_broken_file_as_it_is() {
    let scratch = Scratch::new(Some(b"{\"mode\":"));

    let refused = scratch.file().update(|settings| settings.set_mode("default"));

    assert!(refused.is_err());
    assert_eq!(scratch.bytes(), b"{\"mode\":");
}

#[test]
fn makes_a_missing_file_in_the_compact_style() {
    let scratch = Scratch::new(None);

    scratch.file().update(|settings| settings.set_qwen(&Qwen { url: "http://localhost:11434/api/chat".into(), proxy: String::new(), ..settings.qwen() })).unwrap();

    assert_eq!(String::from_utf8(scratch.bytes()).unwrap(), r#"{"qwenURL":"http:\/\/localhost:11434\/api\/chat","qwenProxy":""}"#);
}

#[test]
fn keeps_the_servers_he_added_beside_the_pc_ones() {
    let scratch = Scratch::new(None);
    let file = scratch.file();
    let mut taken = false;
    let settings = file.update(|settings| taken = settings.add_qwen_server("http://10.0.0.5:9000/v1/chat/completions")).unwrap();
    assert!(taken);
    assert_eq!(settings.qwen().servers, ["http://10.0.0.5:9000/v1/chat/completions"]);

    let mut twice = true;
    file.update(|settings| twice = settings.add_qwen_server("http://10.0.0.5:9000/v1/chat/completions")).unwrap();
    assert!(!twice, "the same URL twice is one row");
    assert_eq!(file.load().unwrap().qwen().servers.len(), 1);

    let mut removed = false;
    let settings = file.update(|settings| removed = settings.remove_qwen_server("http://10.0.0.5:9000/v1/chat/completions")).unwrap();
    assert!(removed);
    assert!(settings.qwen().servers.is_empty());
}
