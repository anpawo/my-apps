//! What crosses between the page and the core: the page posts JSON messages, the core calls `vcx.receive`.

use crate::chart;
use objc2::AnyThread;
use objc2_app_kit::{NSImage, NSPasteboard, NSPasteboardTypeTIFF};
use objc2_foundation::NSString;
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::io::Write;
use std::num::NonZeroU32;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use vcx_config::Provider;

const TEMPLATE_ORIGIN: &str = "vcx://template/";
const EXTERNAL_SCHEMES: [&str; 3] = ["https://", "http://", "mailto:"];
const FILE_SCHEME: &str = "file://";
const OPEN: &str = "/usr/bin/open";
const VIEWER_BUNDLE: &str = "com.mr.viewer";
const PBCOPY: &str = "/usr/bin/pbcopy";
/// Where the core serves a picture the user attached; the rest of the address is its name in `vcx_model::assets`.
pub(crate) const IMAGE_ORIGIN: &str = "vcx://image/";
/// Files a click would run rather than show: they are only revealed in the Finder.
const RUNNABLE_EXTENSIONS: [&str; 16] = ["app", "command", "tool", "sh", "bash", "zsh", "py", "rb", "pl", "pkg", "mpkg", "scpt", "applescript", "workflow", "terminal", "jar"];
const EXECUTABLE_BITS: u32 = 0o111;
/// What the page may ask the worker to read again, and the worker action that does it.
const REFRESHES: [(&str, &str); 5] = [("usage", "refreshUsage"), ("repository", "refreshRepository"), ("capabilities", "refreshCapabilities"), ("catalog", "refreshCatalog"), ("providers", "refreshProviders")];
/// A session a chart may reopen: a window id, an agent's session id or `native:<record>`, never a path or an option.
const MAX_SESSION_CHARS: usize = 120;
/// How `Facts::processes` names one started in a terminal, not by an SDK client such as VCX's worker.
const TERMINAL_ENTRYPOINT: &str = "cli";

#[derive(Debug, PartialEq)]
pub enum FromPage {
    DocumentStarted,
    Ready { contract: u64 },
    StartupError(String),
    RetryTemplate,
    /// The draft and its generation let the worker drop the saved draft this message came from.
    Send { text: String, images: Vec<String>, draft: Option<Value>, generation: Option<i64> },
    /// The worker takes an Escape stop before any output as taking the prompt back into the composer.
    Stop { source: Option<String> },
    Rendered { serial: u64 },
    Restyled { version: u64 },
    Open { href: String },
    /// An answer to a request the worker holds open: `{rpcID, method, result}`, the worker action `answer`'s params.
    Answer { session: Option<String>, params: Value },
    /// The status line's popup of a linked session's chat opened or shut.
    LinkedChat { session: String, open: bool },
    /// A message typed in that popup, for the linked session.
    LinkedSend { session: String, text: String },
    Copy { text: String },
    /// The previewed picture, by the file its `vcx://image/` address was given for.
    CopyImage { path: PathBuf },
    /// The composer's own requests (`draft`, `files`, `image`, `sendNow`), the whole message.
    Composer(Value),
    /// The todo button's `todos` and `todoAdd` (`todos.rs`), the whole message.
    Todos(Value),
    /// A slash command from the chrome's popovers, as typed: `/model claude opus high`.
    Command { text: String },
    Title { text: String },
    /// Another window's card in the task bar, and how far the clicked bar is scrolled.
    Focus { id: String, scroll: f64 },
    /// The line of a message to or from another session: its agent's process and when that started.
    FocusPeer { pid: i64, started_at: f64 },
    /// A chart's `vcx.open`: the session to bring up or resume, and the folder it resumes in.
    Reopen { session: String, cwd: String },
    Quota,
    /// The machine block asks for its levels, and with `open` for its details.
    Machine { open: bool },
    Settings,
    /// A shortcut changed in the Keys panel: its keys, its name, or both; an empty one brings the shortcut's own back.
    Shortcut { id: String, keys: Option<String>, name: Option<String> },
    /// What `/resume <query>` looks for among every saved conversation.
    SearchSaved { query: String },
    /// The worker action that reads `what` again: `refreshUsage`, `refreshRepository`, `refreshCapabilities`, `refreshCatalog`.
    Refresh { action: &'static str },
    ChooseDirectory,
    /// A press on the page's top band, where the title bar was: the window follows the mouse.
    DragWindow,
}

/// What a link in the transcript opens.
#[derive(Debug, PartialEq)]
pub enum Target {
    Web(String),
    /// A document or a folder, opened with its app.
    File(PathBuf),
    FileAtLine(PathBuf, NonZeroU32),
    /// An app or a script: shown in the Finder, never run.
    Reveal(PathBuf),
}

pub fn parse(body: &str) -> Option<FromPage> {
    let message: Value = serde_json::from_str(body).ok()?;
    let text = |key: &str| message.get(key).and_then(Value::as_str).map(str::to_owned);
    let number = |key: &str| message.get(key).and_then(Value::as_u64);
    match message.get("type")?.as_str()? {
        "documentStarted" => Some(FromPage::DocumentStarted),
        "ready" => Some(FromPage::Ready { contract: number("contract")? }),
        "startupError" => Some(FromPage::StartupError(text("text")?)),
        "retryTemplate" => Some(FromPage::RetryTemplate),
        "send" => {
            let images = match message.get("images") {
                None => Vec::new(),
                Some(images) => images.as_array()?.iter().map(|image| image.as_str().map(str::to_owned)).collect::<Option<_>>()?,
            };
            let draft = message.get("draft").filter(|draft| draft.is_array()).cloned();
            Some(FromPage::Send { text: text("text")?, images, draft, generation: message.get("generation").and_then(Value::as_i64) })
        }
        "stop" => Some(FromPage::Stop { source: text("source") }),
        "rendered" => Some(FromPage::Rendered { serial: number("serial")? }),
        "restyled" => Some(FromPage::Restyled { version: number("version")? }),
        "open" => Some(FromPage::Open { href: text("href")? }),
        "answer" => {
            let session = text("session");
            let mut params = json!({"rpcID": message.get("rpcID")?, "method": text("method")?, "result": message.get("result").filter(|result| result.is_object())?});
            if session.is_some() {
                params["requestId"] = json!(text("requestId")?);
            }
            Some(FromPage::Answer { session, params })
        }
        "linkedChat" => Some(FromPage::LinkedChat { session: text("session")?, open: message.get("open")?.as_bool()? }),
        "linkedSend" => Some(FromPage::LinkedSend { session: text("session")?, text: text("text").filter(|text| !text.trim().is_empty())? }),
        "copy" => Some(FromPage::Copy { text: text("text")? }),
        "copyImage" => Some(FromPage::CopyImage { path: vcx_model::assets::image_path(text("src")?.strip_prefix(IMAGE_ORIGIN)?)? }),
        "draft" | "files" | "image" | "sendNow" | "unsend" | "dropped" | "run" | "runInput" | "runStop" | "draftState" | "draftResolve" | "draftSend" => Some(FromPage::Composer(message)),
        "todos" | "todoAdd" => Some(FromPage::Todos(message)),
        "command" => Some(FromPage::Command { text: text("text")? }),
        "title" => Some(FromPage::Title { text: text("text")? }),
        "focus" => Some(FromPage::Focus { id: text("id")?, scroll: message.get("scroll").and_then(Value::as_f64).unwrap_or_default() }),
        "focusPeer" => Some(FromPage::FocusPeer { pid: message.get("pid")?.as_i64().filter(|pid| *pid > 0)?, started_at: message.get("startedAt")?.as_f64()? }),
        "chartOpen" => Some(FromPage::Reopen { session: text("session").filter(|session| is_session(session))?, cwd: text("cwd").unwrap_or_default() }),
        "quota" => Some(FromPage::Quota),
        "machine" => Some(FromPage::Machine { open: message.get("open").and_then(Value::as_bool).unwrap_or_default() }),
        "settings" => Some(FromPage::Settings),
        "shortcut" => Some(FromPage::Shortcut { id: text("id")?, keys: text("keys"), name: text("name") }),
        "searchSaved" => Some(FromPage::SearchSaved { query: text("query")? }),
        "refresh" => Some(FromPage::Refresh { action: REFRESHES.iter().find(|(what, _)| Some(*what) == message.get("what").and_then(Value::as_str))?.1 }),
        "chooseDirectory" => Some(FromPage::ChooseDirectory),
        "dragWindow" => Some(FromPage::DragWindow),
        _ => None,
    }
}

/// The script that hands a message to the page. A page still loading has no `vcx` yet and gets a full state once ready.
pub fn deliver(message: &Value) -> String {
    format!("window.vcx&&vcx.receive({message})")
}

/// Only the template's own pages may talk to the core or be navigated to: an embedded frame is neither.
pub fn is_template(uri: &str) -> bool {
    uri.starts_with(TEMPLATE_ORIGIN)
}

/// What the web view may load: the template, and chart frames inside it. wry asks for every frame, not only the page.
pub fn may_load(uri: &str) -> bool {
    is_template(uri) || chart::is_frame(uri)
}

/// A link the system may open: a web page or a mail, never a file or an app scheme chosen by an agent's answer.
pub fn is_external(href: &str) -> bool {
    EXTERNAL_SCHEMES.iter().any(|scheme| href.starts_with(scheme))
}

/// What a link opens: a web page or a mail, or a file on this Mac by its absolute path
/// (`~/` is the home folder). A relative path or another scheme opens nothing, and nor does a file that is not there.
pub fn target(href: &str, home: Option<&Path>) -> Option<Target> {
    if is_external(href) {
        return Some(Target::Web(href.to_owned()));
    }
    let path = match href.strip_prefix(FILE_SCHEME) {
        Some(rest) => PathBuf::from(decoded(rest.split(['?', '#']).next().unwrap_or_default())?),
        None if href.starts_with('/') => PathBuf::from(href),
        None => home?.join(href.strip_prefix("~/")?),
    };
    let path = if path.exists() {
        path
    } else {
        let text = path.to_str()?;
        if let Some((file, line)) = text.rsplit_once(':')
            && let Ok(line) = line.parse::<NonZeroU32>()
        {
            let file = PathBuf::from(file);
            if file.is_absolute() && file.is_file() {
                return Some(Target::FileAtLine(file, line));
            }
            if !href.starts_with(FILE_SCHEME)
                && let Some(file) = decoded(file.to_str()?).map(PathBuf::from)
                && file.is_absolute() && file.is_file()
            {
                return Some(Target::FileAtLine(file, line));
            }
        }
        PathBuf::from(text.split('#').next()?)
    };
    let meta = path.metadata().ok()?;
    let runnable = path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| RUNNABLE_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()));
    let executable = meta.is_file() && meta.permissions().mode() & EXECUTABLE_BITS != 0;
    Some(if runnable || executable { Target::Reveal(path) } else { Target::File(path) })
}

/// `%20` and the like in a `file://` link. A broken escape or bytes that are not UTF-8 open nothing.
fn decoded(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let pair = [rest.next()?, rest.next()?];
        bytes.push(u8::from_str_radix(std::str::from_utf8(&pair).ok()?, 16).ok()?);
    }
    String::from_utf8(bytes).ok()
}

fn viewer_line_url(path: &Path, line: NonZeroU32) -> String {
    let mut url = String::from("mr-viewer://open");
    for &byte in path.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            url.push(char::from(byte));
        } else {
            write!(url, "%{byte:02X}").unwrap();
        }
    }
    write!(url, "#{line}").unwrap();
    url
}

pub fn open(target: &Target) {
    let mut command = Command::new(OPEN);
    match target {
        Target::Web(url) => command.arg(url),
        Target::File(path) => command.arg(path),
        Target::FileAtLine(path, line) => command.args(["-b", VIEWER_BUNDLE]).arg(viewer_line_url(path, *line)),
        Target::Reveal(path) => command.arg("-R").arg(path),
    };
    if let Err(error) = command.spawn() {
        eprintln!("vcx: cannot open {target:?}: {error}");
    }
}

/// Whether `pid` is still the agent's process that started at `started_at`, not a later one that reused its pid.
pub fn peer_running(pid: i64, started_at: f64, sessions: &Path) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    let alive = i32::try_from(pid).is_ok_and(|pid| unsafe { libc::kill(pid, 0) } == 0);
    let entry: Option<Value> = std::fs::read(sessions.join(format!("{pid}.json"))).ok().and_then(|data| serde_json::from_slice(&data).ok());
    alive && entry.and_then(|entry| entry.get("startedAt").and_then(Value::as_f64)) == Some(started_at)
}

fn is_session(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_SESSION_CHARS && !id.starts_with('-') && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':'))
}

/// The running terminal process of session `id`, as `(pid, startedAt)`: those VCX's own workers started are left
/// out, their window is found by its thread instead.
pub fn terminal_session(id: &str, sessions: &Path) -> Option<(i64, f64)> {
    std::fs::read_dir(sessions).ok()?.flatten().find_map(|file| {
        let entry: Value = serde_json::from_slice(&std::fs::read(file.path()).ok()?).ok()?;
        if entry.get("sessionId")?.as_str()? != id || entry.get("entrypoint").and_then(Value::as_str) != Some(TERMINAL_ENTRYPOINT) {
            return None;
        }
        let (pid, started_at) = (entry.get("pid")?.as_i64()?, entry.get("startedAt")?.as_f64()?);
        peer_running(pid, started_at, sessions).then_some((pid, started_at))
    })
}

fn process_folders(home: &Path) -> impl Iterator<Item = PathBuf> {
    Provider::ALL.into_iter().filter_map(|provider| provider.facts().processes).map(|folder| home.join(folder))
}

/// The process of the terminal session `id`, if one runs it.
pub fn terminal_process(id: &str) -> Option<i32> {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    process_folders(&home).find_map(|folder| terminal_session(id, &folder)).and_then(|(pid, _)| i32::try_from(pid).ok())
}

/// The session a peer's process runs; none once that process is gone.
pub fn peer_session(pid: i64, started_at: f64) -> Option<String> {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    process_folders(&home).find_map(|folder| session_of(pid, started_at, &folder))
}

fn session_of(pid: i64, started_at: f64, sessions: &Path) -> Option<String> {
    if !peer_running(pid, started_at, sessions) {
        return None;
    }
    let entry: Value = serde_json::from_slice(&std::fs::read(sessions.join(format!("{pid}.json"))).ok()?).ok()?;
    entry.get("sessionId").and_then(Value::as_str).filter(|id| is_session(id)).map(str::to_owned)
}

/// Puts a code block's text on the pasteboard, when Marius clicked its copy button.
pub fn copy(text: &str) {
    let child = Command::new(PBCOPY).stdin(Stdio::piped()).spawn();
    let written = child.and_then(|mut child| {
        child.stdin.take().expect("a piped stdin").write_all(text.as_bytes())?;
        child.wait()
    });
    if let Err(error) = written {
        eprintln!("vcx: cannot copy: {error}");
    }
}

/// Puts the picture itself on `pasteboard`. False when it cannot be read.
pub fn write_image(pasteboard: &NSPasteboard, path: &Path) -> bool {
    let Some(image) = NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(&path.to_string_lossy())) else { return false };
    let Some(tiff) = image.TIFFRepresentation() else { return false };
    pasteboard.clearContents();
    // SAFETY: an AppKit constant, set once at load.
    pasteboard.setData_forType(Some(&tiff), unsafe { NSPasteboardTypeTIFF })
}

/// Puts the previewed picture on the pasteboard, when Marius clicked it.
pub fn copy_image(path: &Path) {
    if !write_image(&NSPasteboard::generalPasteboard(), path) {
        eprintln!("vcx: cannot copy the picture {}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A 1×1 PNG.
    const PNG_1X1: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
        0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xfc, 0xcf, 0xc0, 0x50, 0x0f, 0x00, 0x04, 0x85, 0x01, 0x80, 0x84, 0xa9, 0x8c, 0x21, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
        0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    #[test]
    fn reads_each_message_the_page_posts() {
        let bodies = [
            r#"{"type":"ready","contract":1}"#, r#"{"type":"send","text":"hi"}"#, r#"{"type":"stop"}"#, r#"{"type":"stop","source":"Escape"}"#, r#"{"type":"rendered","serial":7}"#, r#"{"type":"restyled","version":2}"#,
            r#"{"type":"open","href":"https://example.com"}"#, r#"{"type":"answer","rpcID":7,"method":"item/tool/requestUserInput","result":{"answers":{}}}"#, r#"{"type":"copy","text":"ls"}"#,
        ];

        let parsed: Vec<FromPage> = bodies.iter().filter_map(|body| parse(body)).collect();

        let expected = [
            FromPage::Ready { contract: 1 },
            FromPage::Send { text: "hi".into(), images: Vec::new(), draft: None, generation: None },
            FromPage::Stop { source: None },
            FromPage::Stop { source: Some("Escape".into()) },
            FromPage::Rendered { serial: 7 },
            FromPage::Restyled { version: 2 },
            FromPage::Open { href: "https://example.com".into() },
            FromPage::Answer { session: None, params: json!({"rpcID": 7, "method": "item/tool/requestUserInput", "result": {"answers": {}}}) },
            FromPage::Copy { text: "ls".into() },
        ];
        assert_eq!(parsed, expected);
    }

    #[test]
    fn ignores_what_is_not_a_known_message() {
        let bodies = ["not json", r#"{"type":"eval","code":"1"}"#, r#"{"type":"send"}"#, r#"{"type":"rendered"}"#, r#"{"type":"answer","rpcID":7,"method":"m","result":"yes"}"#, r#"{"type":"answer","method":"m","result":{}}"#, r#"{"type":"send","text":"hi","images":[3]}"#, r#"{"type":"refresh","what":"everything"}"#, r#"{"type":"chartOpen","session":"--help"}"#, r#"{"type":"chartOpen","session":"a/../b"}"#];

        let parsed: Vec<FromPage> = bodies.iter().filter_map(|body| parse(body)).collect();

        assert_eq!(parsed, []);
    }

    #[test]
    fn reads_the_composer_and_chrome_messages() {
        let bodies = [
            r#"{"type":"send","text":"hi","images":["/tmp/a.png"],"draft":[],"generation":4}"#, r#"{"type":"sendNow"}"#, r#"{"type":"command","text":"/model claude opus high"}"#,
            r#"{"type":"title","text":"Fix the bar"}"#, r#"{"type":"focus","id":"A1","scroll":120}"#, r#"{"type":"focusPeer","pid":42,"startedAt":1700000000000}"#, r#"{"type":"quota"}"#, r#"{"type":"machine","open":true}"#, r#"{"type":"refresh","what":"usage"}"#, r#"{"type":"chooseDirectory"}"#, r#"{"type":"settings"}"#,
            r#"{"type":"shortcut","id":"find","keys":"cmd+j"}"#,
            r#"{"type":"chartOpen","session":"native:R1","cwd":"/tmp"}"#,
        ];

        let parsed: Vec<FromPage> = bodies.iter().filter_map(|body| parse(body)).collect();

        let expected = [
            FromPage::Send { text: "hi".into(), images: vec!["/tmp/a.png".into()], draft: Some(json!([])), generation: Some(4) },
            FromPage::Composer(json!({"type": "sendNow"})),
            FromPage::Command { text: "/model claude opus high".into() },
            FromPage::Title { text: "Fix the bar".into() },
            FromPage::Focus { id: "A1".into(), scroll: 120.0 },
            FromPage::FocusPeer { pid: 42, started_at: 1_700_000_000_000.0 },
            FromPage::Quota,
            FromPage::Machine { open: true },
            FromPage::Refresh { action: "refreshUsage" },
            FromPage::ChooseDirectory,
            FromPage::Settings,
            FromPage::Shortcut { id: "find".into(), keys: Some("cmd+j".into()), name: None },
            FromPage::Reopen { session: "native:R1".into(), cwd: "/tmp".into() },
        ];
        assert_eq!(parsed, expected);
    }

    #[test]
    fn takes_a_peer_as_running_only_while_its_registry_names_the_same_start() {
        let folder = folder("peers");
        let pid = i64::from(std::process::id());
        std::fs::write(folder.0.join(format!("{pid}.json")), r#"{"pid":1,"startedAt":1700000000000,"sessionId":"s1"}"#).unwrap();

        let running = [1_700_000_000_000.0, 1_800_000_000_000.0].map(|started| peer_running(pid, started, &folder.0));
        let unlisted = peer_running(i64::from(i32::MAX), 1_700_000_000_000.0, &folder.0);

        assert_eq!(running, [true, false]);
        assert_eq!([1_700_000_000_000.0, 1_800_000_000_000.0].map(|started| session_of(pid, started, &folder.0)), [Some("s1".to_owned()), None]);
        assert!(!unlisted);
    }

    #[test]
    fn finds_only_a_terminal_claude_running_the_session() {
        let folder = folder("terminal-sessions");
        let pid = i64::from(std::process::id());
        std::fs::write(folder.0.join(format!("{pid}.json")), format!(r#"{{"pid":{pid},"sessionId":"s1","entrypoint":"cli","startedAt":5}}"#)).unwrap();
        std::fs::write(folder.0.join("1.json"), r#"{"pid":1,"sessionId":"s2","entrypoint":"sdk-cli","startedAt":5}"#).unwrap();

        let found = ["s1", "s2", "s3"].map(|id| terminal_session(id, &folder.0));

        assert_eq!(found, [Some((pid, 5.0)), None, None]);
    }

    #[test]
    fn hands_the_page_a_message_as_one_call() {
        let script = deliver(&json!({"text": "it's \"quoted\""}));

        assert_eq!(script, r#"window.vcx&&vcx.receive({"text":"it's \"quoted\""})"#);
    }

    #[test]
    fn accepts_only_the_template_as_a_page() {
        assert!(is_template("vcx://template/index.html"));
        assert!(!is_template("vcx://chart/1"));
        assert!(!is_template("https://example.com/vcx://template/"));
    }

    #[test]
    fn loads_chart_frames_beside_the_template_and_nothing_else() {
        assert!(may_load("vcx://template/index.html"));
        assert!(may_load("vcx://chart/0123456789abcdef"));
        assert!(!may_load("vcx://image/0123456789abcdef"));
        assert!(!may_load("https://example.com"));
    }

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn folder(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("vcx-bridge-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(path.join("Tool.app")).unwrap();
        std::fs::write(path.join("notes file.md"), "notes").unwrap();
        std::fs::write(path.join("run"), "#!/bin/sh").unwrap();
        std::fs::set_permissions(path.join("run"), std::fs::Permissions::from_mode(0o755)).unwrap();
        Folder(path)
    }

    #[test]
    fn opens_a_document_by_its_path_and_only_reveals_what_would_run() {
        let folder = folder("targets");
        let notes = folder.0.join("notes file.md");

        let by_path = target(&format!("{}#L3", notes.display()), None);
        let by_url = target(&format!("file://{}", notes.display()).replace(' ', "%20"), None);
        let by_home = target("~/notes file.md", Some(&folder.0));
        let app = target(&folder.0.join("Tool.app").to_string_lossy(), None);
        let script = target(&folder.0.join("run").to_string_lossy(), None);

        assert_eq!(by_path, Some(Target::File(notes.clone())));
        assert_eq!(by_url, Some(Target::File(notes.clone())));
        assert_eq!(by_home, Some(Target::File(notes)));
        assert_eq!(app, Some(Target::Reveal(folder.0.join("Tool.app"))));
        assert_eq!(script, Some(Target::Reveal(folder.0.join("run"))));
    }

    #[test]
    fn opens_nothing_for_a_relative_path_a_missing_file_or_another_scheme() {
        let folder = folder("refused");

        let refused = ["docs/a.md", "notes file.md", "/no/such/file", "javascript:alert(1)", "vcx://template/index.html", "file:///bad%zz"].map(|href| target(href, Some(&folder.0)));

        assert_eq!(refused, [None, None, None, None, None, None]);
        assert_eq!(target("https://example.com/a", None), Some(Target::Web("https://example.com/a".into())));
    }

    #[test]
    fn opens_escaped_paths_at_a_line_and_prefers_literal_filenames() {
        let folder = folder("line");
        let file = folder.0.join("café #%.md");
        std::fs::write(&file, "first\nsecond").unwrap();
        let escaped = file.to_str().unwrap().replace("é #%","%C3%A9%20%23%25");
        let line = NonZeroU32::new(2).unwrap();
        let literal = folder.0.join("notes file.md:2");
        std::fs::write(&literal, "literal").unwrap();

        assert_eq!(target(&format!("{}:2", file.display()), None), Some(Target::FileAtLine(file.clone(), line)));
        assert_eq!(target(&format!("{escaped}:2"), None), Some(Target::FileAtLine(file.clone(), line)));
        assert_eq!(target(&format!("file://{escaped}:2"), None), Some(Target::FileAtLine(file.clone(), line)));
        assert_eq!(target(&format!("{escaped}:0"), None), None);
        assert_eq!(target(literal.to_str().unwrap(), None), Some(Target::File(literal)));
        assert!(viewer_line_url(&file, line).ends_with("/caf%C3%A9%20%23%25.md#2"));
    }

    #[test]
    fn reads_a_picture_copy_only_for_a_picture_the_core_served() {
        let id = vcx_model::assets::image("/tmp/shot.png");

        let served = parse(&json!({"type": "copyImage", "src": format!("vcx://image/{id}")}).to_string());
        let refused = [json!({"type": "copyImage", "src": "vcx://image/0000000000000000"}), json!({"type": "copyImage", "src": format!("file:///{id}")}), json!({"type": "copyImage"})].map(|body| parse(&body.to_string()));

        assert_eq!(served, Some(FromPage::CopyImage { path: PathBuf::from("/tmp/shot.png") }));
        assert_eq!(refused, [None, None, None]);
    }

    #[test]
    fn puts_the_picture_itself_on_a_pasteboard_and_nothing_for_a_missing_file() {
        let folder = folder("picture");
        let picture = folder.0.join("shot.png");
        std::fs::write(&picture, PNG_1X1).unwrap();
        // A pasteboard of its own: the test never touches Marius's.
        let pasteboard = NSPasteboard::pasteboardWithUniqueName();

        let written = write_image(&pasteboard, &picture);
        let tiff = pasteboard.dataForType(unsafe { NSPasteboardTypeTIFF }).map(|data| data.to_vec());
        let missing = write_image(&pasteboard, &folder.0.join("gone.png"));
        // SAFETY: a method with no argument on a pasteboard this test made; objc2 does not bind it.
        let () = unsafe { objc2::msg_send![&*pasteboard, releaseGlobally] };

        assert!(written);
        let image = tiff.as_deref().and_then(|bytes| NSImage::initWithData(NSImage::alloc(), &objc2_foundation::NSData::with_bytes(bytes)));
        assert_eq!(image.map(|image| image.size()), Some(objc2_foundation::NSSize::new(1.0, 1.0)));
        assert!(!missing);
    }

    #[test]
    fn opens_only_web_and_mail_links_outside() {
        assert!(is_external("https://example.com"));
        assert!(is_external("mailto:someone@example.com"));
        assert!(!is_external("file:///etc/passwd"));
        assert!(!is_external("javascript:alert(1)"));
    }
}
