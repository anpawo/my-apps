use host::{offscreen, page::FontMetrics};
use objc2_app_kit::{NSEventModifierFlags, NSEventType};
use js::dom::input::Button;
use objc2::{MainThreadMarker, rc::autoreleasepool};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, mpsc::{self, Receiver}};
use std::time::{Duration, Instant};
use vcx_proto::AttachRequest;
use vcx_shell::{check, input, snapshot};
use vcx_shell::pane::{Note, Options, Pane, PaneEvent};
use vcx_shell::session::Source;
use vcx_testkit::{RustWorker, built_worker};

#[path = "support/panes.rs"]
mod panes;
use panes::{LIMIT, SIZE, TITLEBAR};

const FRAME_MS: f64 = 1000. / 60.;
const POLL: Duration = Duration::from_millis(5);

fn bundle() -> Option<PathBuf> {
    let mut args = std::env::args_os();
    args.find(|word| word == "--bundle")?;
    let path = PathBuf::from(args.next().expect("--bundle needs a path to the app"));
    Some(path.canonicalize().unwrap().join("Contents"))
}

struct Chat {
    pane: Pane,
    events: Receiver<PaneEvent>,
    notes: Vec<Note>,
}

impl Chat {
    fn new(source: Source, template: Option<PathBuf>) -> Self {
        let template = template.or_else(|| bundle().map(|root| root.join("Resources/template")));
        let options = Options { template, chart_pages: None, wait_for_answer: true, quiet: true, titlebar: TITLEBAR };
        let (tx, events) = mpsc::channel();
        let emit = Arc::new(move |event| drop(tx.send(event)));
        // Saved page references come from Playwright. Worker sessions use the attached Mac view's metrics.
        let metrics = match source { Source::Demo(_) => FontMetrics::Fractional, Source::Worker { .. } => FontMetrics::Rounded };
        let pane = Pane::offscreen(source, &options, emit, SIZE, metrics).unwrap();
        Self { pane, events, notes: Vec::new() }
    }

    fn wait(&mut self, ready: impl Fn(&[Note]) -> bool) {
        let deadline = Instant::now() + LIMIT;
        while !ready(&self.notes) {
            assert!(Instant::now() < deadline, "timed out with {:?}", self.notes);
            if let Ok(event) = self.events.recv_timeout(POLL) {
                self.notes.extend(self.pane.on(event));
            }
            self.pane.webview().webview().tick(FRAME_MS);
        }
    }

    fn read(&self, script: &str) -> String {
        let (tx, rx) = mpsc::channel();
        self.pane.read(script, move |s| tx.send(s).unwrap());
        rx.recv_timeout(LIMIT).unwrap()
    }

    fn report(&self) -> Value {
        check::unwrap(&self.read(check::DUMP)).unwrap()
    }
}

impl Drop for Chat {
    fn drop(&mut self) {
        self.pane.close();
    }
}

fn shown(notes: &[Note]) -> bool {
    notes.iter().any(|note| matches!(note, Note::Shown(n) if notes.contains(&Note::Rendered(*n))))
}

fn answered(notes: &[Note]) -> bool {
    notes.iter().any(|note| matches!(note, Note::Settled(n) if notes.contains(&Note::Rendered(*n))))
}

fn demo() -> Source {
    Source::Demo(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/demo_state.json"))
}

fn redraws_the_saved_session_after_reload() {
    let mut chat = Chat::new(demo(), None);
    chat.wait(answered);
    let report = chat.report();
    let rows = report["rows"].as_array().unwrap();

    assert_eq!(report["viewport"], json!([SIZE.0 as u32, SIZE.1 as u32]));
    assert_eq!(report["status"], "Ready");
    assert_eq!(rows.iter().map(|r| r["kind"].as_str().unwrap()).collect::<Vec<_>>(), ["user", "assistant", "notice", "user"]);
    assert!(rows.iter().all(|r| r["box"][3].as_i64().unwrap() > 0));
    assert!(report["html"].as_str().unwrap().contains("<table"));
    assert_eq!(chat.read("[...document.querySelectorAll('.bubble')].every(b => b.clientWidth <= b.parentElement.clientWidth)"), "true");
    assert_eq!(chat.read("document.querySelector('code.language-rust').textContent.trim()"), r#""let client = Client::connect(&socket, on_event)?;""#);
    assert_eq!(chat.read("document.documentElement.style.getPropertyValue('--titlebar')"), format!(r#""{TITLEBAR}px""#));
    let (tx, rx) = mpsc::channel();
    snapshot::take(chat.pane.webview(), move |png| tx.send(png.unwrap()).unwrap());
    let png = rx.recv_timeout(LIMIT).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let scale = chat.pane.webview().webview().page().window().device_pixel_ratio;
    let dimensions = [SIZE.0, SIZE.1].map(|n| ((n * scale) as u32).to_be_bytes());
    assert_eq!(&png[16..24], dimensions.concat());

    chat.notes.clear();
    assert_eq!(chat.pane.on(PaneEvent::PageCrashed), [Note::Reloading]);
    chat.wait(shown);
    assert_eq!(chat.report()["rows"], report["rows"]);
    println!("Saved chat, Markdown, code, snapshot and page reload passed");
}

fn worker_chat(name: &str) -> (RustWorker, Chat) {
    attach(RustWorker::start(&<Chat as panes::Client>::worker(), name))
}

fn attach(worker: RustWorker) -> (RustWorker, Chat) {
    let request = AttachRequest {
        session_id: uuid::Uuid::new_v4().to_string(), cwd: worker.directory.to_string_lossy().into_owned(), ..Default::default()
    };
    let mut chat = Chat::new(Source::Worker { socket: worker.socket.clone(), request }, None);
    chat.wait(shown);
    (worker, chat)
}

fn sends_composed_text_to_the_worker_and_draws_the_answer() {
    const TEXT: &str = "かな変換é";
    let (_worker, mut chat) = worker_chat("webstone");
    let aim = check::unwrap(&chat.read(input::AIM)).unwrap();
    assert_eq!(aim["focused"], true);
    let webview = chat.pane.webview();
    input::mark(webview, "kana");
    input::commit(webview, TEXT);
    assert_eq!(chat.read(input::TYPED), json!(TEXT).to_string());
    let view = webview.webview();
    view.tick(FRAME_MS);
    let (x, y) = (aim["send"][0].as_f64().unwrap(), aim["send"][1].as_f64().unwrap());
    view.mouse_move(x, y);
    view.mouse_down(x, y, Button::Left, 1);
    view.mouse_up(x, y, Button::Left, 1);
    chat.wait(answered);

    assert!(chat.notes.contains(&Note::Sent));
    let report = chat.report();
    let rows = report["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["text"].as_str().unwrap().trim(), TEXT);
    assert!(rows[1]["text"].as_str().unwrap().contains("Fixture answer"));
    assert!(report["html"].as_str().unwrap().contains("<strong>bold</strong>"));
    println!("Marked text, click, VCX worker socket, fixture answer and rich text passed");
}

fn check_picture_in_private_home() {
    // The shell saves clipboard images asynchronously in its own state folder, outside the worker's.
    let home = std::env::temp_dir().join(format!("vcx-pictures-{}", uuid::Uuid::new_v4()));
    vcx_config::private_folder(&home).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(std::env::args_os().skip(1)).arg("--picture-home").arg(&home)
        .env("HOME", &home).envs(vcx_config::Homes::under(&home).environment())
        .status().unwrap();
    assert!(status.success());
    std::fs::remove_dir_all(home).unwrap();
}

fn sends_a_pasted_picture_with_the_original_bytes(home: PathBuf) {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypePNG};
    use objc2_foundation::NSData;
    const PNG: &[u8] = include_bytes!("../../../template/nets/teams.png");
    const DETACHED: isize = 0;
    assert!(home.starts_with(std::env::temp_dir()));
    let attachments = vcx_shell::composer::attachments_folder();
    assert!(attachments.starts_with(&home));
    let (worker, mut chat) = attach(RustWorker::start_with_history(&<Chat as panes::Client>::worker(), "image"));
    chat.read(input::AIM);
    let view = chat.pane.webview().webview();
    let board = NSPasteboard::pasteboardWithUniqueName();
    assert!(board.setData_forType(Some(&NSData::with_bytes(PNG)), unsafe { NSPasteboardTypePNG }));

    view.paste_from(&board);
    let _: () = unsafe { objc2::msg_send![&*board, releaseGlobally] };
    let deadline = Instant::now() + LIMIT;
    while chat.read(input::TYPED) != json!("Image\u{a0}#1 ").to_string() {
        assert!(Instant::now() < deadline, "picture did not attach");
        if let Ok(event) = chat.events.recv_timeout(POLL) {
            chat.notes.extend(chat.pane.on(event));
        }
        view.tick(FRAME_MS);
    }
    let width = u32::from_be_bytes(PNG[16..20].try_into().unwrap());
    assert_eq!(chat.read("document.querySelector('.picture img').naturalWidth"), width.to_string());
    let key = input::Key::Return;
    view.keyDown(&key.event(NSEventType::KeyDown, input::NONE, DETACHED).unwrap());
    view.keyUp(&key.event(NSEventType::KeyUp, input::NONE, DETACHED).unwrap());
    chat.wait(answered);

    assert_eq!(chat.notes.iter().filter(|n| **n == Note::Sent).count(), 1);
    let history: Value = serde_json::from_slice(&std::fs::read(worker.directory.join("history.json")).unwrap()).unwrap();
    let turns = history.as_object().unwrap().values().next().unwrap().as_array().unwrap();
    assert_eq!(turns.len(), 1);
    let content = &turns[0]["items"][0]["content"];
    assert_eq!(content[0]["text"], "[Image #1]");
    assert_eq!(content[1]["type"], "localImage");
    let file = PathBuf::from(content[1]["path"].as_str().unwrap());
    assert_eq!(file.parent(), Some(attachments.as_path()));
    assert_eq!(std::fs::read(file).unwrap(), PNG);
    println!("Private image paste, preview, worker delivery and exact PNG passed");
}

fn sends_multiline_text_and_restores_a_folded_paste() {
    const PASTE: &str = "line one of a long paste\nline two\nline three";
    const DETACHED: isize = 0;
    let (_worker, mut chat) = worker_chat("webstone-keys");
    let webview = chat.pane.webview();
    let view = webview.webview();
    let press_return = |flags: NSEventModifierFlags| {
        let key = input::Key::Return;
        view.keyDown(&key.event(NSEventType::KeyDown, flags, DETACHED).unwrap());
        view.keyUp(&key.event(NSEventType::KeyUp, flags, DETACHED).unwrap());
    };
    chat.read(input::AIM);
    input::commit(webview, "first");
    press_return(input::OPTION);
    assert_eq!(chat.read(input::TYPED), r#""first""#);
    press_return(input::SHIFT);
    input::commit(webview, "second ");
    assert_eq!(chat.read(input::TYPED), r#""first\nsecond ""#);

    view.paste_text(PASTE);
    let folded = chat.read(input::TYPED);
    assert_eq!(folded, json!("first\nsecond Paste\u{a0}#1 ").to_string());
    // Hand the menu actions to the responder directly without a key window.
    unsafe { let _: () = objc2::msg_send![&*view, undo: Option::<&objc2::runtime::AnyObject>::None]; }
    assert_eq!(chat.read(input::TYPED), r#""first\nsecond ""#);
    unsafe { let _: () = objc2::msg_send![&*view, redo: Option::<&objc2::runtime::AnyObject>::None]; }
    assert_eq!(chat.read(input::TYPED), folded);
    press_return(input::NONE);
    chat.wait(answered);

    assert_eq!(chat.read(input::TYPED), r#""""#);
    assert_eq!(chat.notes.iter().filter(|n| **n == Note::Sent).count(), 1);
    let report = chat.report();
    let text = report["rows"][0]["text"].as_str().unwrap();
    assert_eq!(text.trim(), format!("first\nsecond {PASTE}"));
    println!("AppKit Return, Shift-Return, Option-Return, paste, undo, redo and worker delivery passed");
}

fn transcript(view: &host::view::PageView) -> String {
    use objc2_app_kit::{NSAccessibility, NSAccessibilityElement};
    use objc2_foundation::NSString;
    let items = view.accessibilityChildren().unwrap();
    (0..items.count()).filter_map(|i| {
        let item = items.objectAtIndex(i).downcast::<NSAccessibilityElement>().ok()?;
        if item.accessibilityRole()?.to_string() != "AXStaticText" { return None; }
        Some(item.accessibilityValue()?.downcast::<NSString>().ok()?.to_string())
    }).collect()
}

fn observes_the_answer(view: &objc2::rc::Retained<host::view::PageView>) -> impl Fn() -> bool + 'static {
    use objc2_app_kit::NSAccessibilityLayoutChangedNotification;
    use std::{cell::Cell, rc::Rc};
    let read = Rc::new(Cell::new(false));
    let observed = read.clone();
    let weak = objc2::rc::Weak::from_retained(view);
    offscreen::observe_accessibility(view, move |_, name| {
        if name != unsafe { NSAccessibilityLayoutChangedNotification } || observed.get() { return; }
        observed.set(transcript(&weak.load().unwrap()).contains("Fixture answer"));
    });
    move || read.get()
}

fn sends_and_reads_a_worker_reply_through_accessibility() {
    use objc2_app_kit::{NSAccessibility, NSAccessibilityElement};
    use objc2_foundation::{NSRange, NSString};
    let (_worker, mut chat) = worker_chat("webstone-accessibility");
    let view = chat.pane.webview().webview();
    let elements = || {
        let items = view.accessibilityChildren().unwrap();
        (0..items.count()).map(move |i| items.objectAtIndex(i).downcast::<NSAccessibilityElement>().unwrap())
    };
    let control = |label: &str| elements().find(|e| e.accessibilityLabel().is_some_and(|s| s.to_string() == label));
    let notified = observes_the_answer(&view);
    let input = control("Message").unwrap();
    let send = control("Send").unwrap();
    assert!(control("Stop").is_none());
    assert_eq!(input.accessibilityRole().unwrap().to_string(), "AXTextArea");
    assert_eq!(send.accessibilityRole().unwrap().to_string(), "AXButton");
    assert!(input.isAccessibilityFocused());
    assert!(send.accessibilityFrame().size.width > 0.);

    unsafe { input.setAccessibilityValue(Some(&NSString::from_str("Test 🐈"))) };
    input.setAccessibilitySelectedTextRange(NSRange::new(5, 2));
    input.setAccessibilitySelectedText(Some(&NSString::from_str("かな")));
    view.tick(FRAME_MS);
    assert_eq!(chat.read(input::TYPED), json!("Test かな").to_string());
    assert!(send.accessibilityPerformPress());
    chat.wait(answered);

    assert_eq!(chat.notes.iter().filter(|n| **n == Note::Sent).count(), 1);
    let text = transcript(&view);
    assert!(text.contains("Test かな"));
    assert!(text.contains("Fixture answer"));
    assert_eq!(input.accessibilityNumberOfCharacters(), 0);
    assert!(notified(), "the transcript changed without notifying accessibility clients");
    println!("AppKit accessibility edited the draft, sent it and read the reply on layout notification");
}

fn checks_the_chart_kit_comes_from_the_open_template(chat: &Chat) {
    let html = r#"<script>parent.postMessage({probe: [window.testKit, typeof window.ipc, typeof vcx.chart]}, '*')</script>"#;
    let id = vcx_model::assets::chart(html);
    chat.read(&format!(r#"(() => {{
        const frame = document.createElement('iframe');
        addEventListener('message', e => {{
            if (e.source === frame.contentWindow && e.data.probe) window.frameResult = e.data.probe;
        }});
        frame.setAttribute('src', 'vcx://chart/{id}');
        document.body.appendChild(frame);
    }})()"#));
    let view = chat.pane.webview().webview();
    let deadline = Instant::now() + LIMIT;
    while chat.read("window.frameResult || null") == "null" {
        assert!(Instant::now() < deadline, "the chart did not report back");
        view.tick(FRAME_MS);
    }
    assert_eq!(chat.read("window.frameResult"), r#"[true,"undefined","function"]"#);
    println!("Custom chart kit and isolated frame messaging passed");
}

fn sends_a_message_after_a_chart_exhausts_its_script_limit() {
    const DETACHED: isize = 0;
    const TEXT: &str = "Still here";
    let (_worker, mut chat) = worker_chat("webstone-chart-limit");
    let id = vcx_model::assets::chart(r#"<script>
        addEventListener('message', e => {
            if (e.data === 'spin') {
                try { for (let i=0; i<10000000; ++i) {} } catch (e) {}
                parent.postMessage({probe:'finished'}, '*');
            } else if (e.data === 'ping') parent.postMessage({probe:'pong'}, '*');
        });
        parent.postMessage({probe:'ready'}, '*');
    </script>"#);
    chat.read(&format!(r#"(() => {{
        const frame = window.probeFrame = document.createElement('iframe');
        addEventListener('message', e => {{
            if (e.source === frame.contentWindow && e.data.probe) window.probe = e.data.probe;
        }});
        frame.setAttribute('src', 'vcx://chart/{id}');
        document.body.appendChild(frame);
    }})()"#));
    let webview = chat.pane.webview();
    let view = webview.webview();
    view.tick(FRAME_MS);
    assert_eq!(chat.read("window.probe"), r#""ready""#);
    chat.read("probeFrame.contentWindow.postMessage('spin','*')");
    let start = Instant::now();
    view.tick(FRAME_MS);
    let elapsed = start.elapsed();
    chat.read("probeFrame.contentWindow.postMessage('ping','*')");
    view.tick(FRAME_MS);
    assert_eq!(chat.read("window.probe"), r#""ready""#);

    chat.read(input::AIM);
    input::commit(webview, TEXT);
    let key = input::Key::Return;
    view.keyDown(&key.event(NSEventType::KeyDown, input::NONE, DETACHED).unwrap());
    view.keyUp(&key.event(NSEventType::KeyUp, input::NONE, DETACHED).unwrap());
    chat.wait(answered);
    let report = chat.report();
    assert_eq!(report["rows"][0]["text"].as_str().unwrap().trim(), TEXT);
    assert!(report["rows"][1]["text"].as_str().unwrap().contains("Fixture answer"));
    println!("Busy chart stopped in {elapsed:?}, Return and worker reply passed");
}

fn control_scroll_and_pinch_zoom_the_embedded_time_series() {
    let mut chat = Chat::new(demo(), None);
    chat.wait(answered);
    let id = vcx_model::assets::chart(r#"<script>
        const data = Array.from({length: 80}, (_,i) => ({time: 1700000000 + i * 60, value: 100 + i}));
        vcx.chart({data, height: 200}).then(({chart}) => {
            const report = () => {
                const r = chart.timeScale().getVisibleLogicalRange();
                if (r) parent.postMessage({span: r.to - r.from}, '*');
            };
            chart.timeScale().subscribeVisibleLogicalRangeChange(report);
            requestAnimationFrame(report);
        }).catch(e => parent.postMessage({error:String(e)}, '*'));
    </script>"#);
    chat.read(&format!(r#"(() => {{
        const frame = document.createElement('iframe');
        frame.style.cssText='position:fixed;left:40px;top:50px;width:600px;height:340px;margin:0;border:0;z-index:9999';
        window.zoomSpan = null;
        addEventListener('message', e => {{
            if (e.source === frame.contentWindow && (e.data.span || e.data.error)) window.zoomSpan = e.data.span || e.data.error;
        }});
        frame.setAttribute('src', 'vcx://chart/{id}');
        document.body.appendChild(frame);
    }})()"#));
    let view = chat.pane.webview().webview();
    let settle = || {
        const FRAMES: usize = 6;
        for _ in 0..FRAMES { view.tick(FRAME_MS); }
        let result = chat.read("zoomSpan");
        result.parse::<f64>().unwrap_or_else(|_| panic!("missing chart range: {result}"))
    };
    let before = settle();
    view.modifiers(js::dom::input::CONTROL);
    view.wheel(340., 190., 0., -50.);
    view.modifiers(0);
    let after = settle();
    use objc2_app_kit::NSEventPhase as Phase;
    view.magnify(Phase::Began, 340., 190., 0.);
    view.magnify(Phase::Changed, 340., 190., 0.25);
    let first = settle();
    view.magnify(Phase::Changed, 340., 190., 0.25);
    view.magnify(Phase::Ended, 340., 190., 0.);
    let last = settle();

    // WebKit 26.6 with this chart kit, Control-wheel delta and cumulative scales 1.25 and 1.5625.
    const WEBKIT_SPANS: [f64; 4] = [79., 75.19047619047619, 60.152380952380945, 48.12190476190475];
    assert_eq!([before, after, first, last], WEBKIT_SPANS);
    println!("Control-scroll and pinch zoomed the embedded time series from {before} to {after}, {first} and {last} bars");
}

fn delivers_live_chart_updates_without_retaining_scripts() {
    const UPDATES: usize = 128;
    const BYTES: usize = 16 * 1024;
    const LAST: &str = "it's \"quoted\" \\ \n東京";
    let mut chat = Chat::new(demo(), None);
    chat.wait(answered);
    let id = vcx_model::assets::chart(r#"<script>
        let count = 0, ordered = true;
        vcx.live('fixture:chart', 1, data => {
            if (typeof data === 'string') parent.postMessage({result: [count, ordered, data]}, '*');
            else ordered = data.n === count++ && ordered;
        });
    </script>"#);
    chat.read(&format!(r#"(() => {{
        const frame = document.createElement('iframe');
        addEventListener('message', e => {{
            if (e.source !== frame.contentWindow) return;
            if (e.data.vcx === 'live') window.feed = [Number(frame.dataset.frame), e.data.id];
            if (e.data.result) window.result = e.data.result;
        }});
        frame.setAttribute('src', 'vcx://chart/{id}');
        document.body.appendChild(frame);
    }})()"#));
    let view = chat.pane.webview().webview();
    let deadline = Instant::now() + LIMIT;
    while chat.read("window.feed || null") == "null" {
        assert!(Instant::now() < deadline, "the chart did not subscribe");
        view.tick(FRAME_MS);
    }
    let [frame, id]: [u64; 2] = serde_json::from_str(&chat.read("window.feed")).unwrap();
    const RESULT: &str = "window.result ?? null";
    assert_eq!(chat.read(RESULT), "null");
    let scripts = || view.page().with_vm(|vm| vm.protos.len());
    let before = scripts();
    let data = "x".repeat(BYTES);
    for n in 0..=UPDATES {
        let body = if n == UPDATES { LAST.to_owned() } else { json!({ "n": n, "data": data }).to_string() };
        chat.pane.on(PaneEvent::Chart(vcx_shell::chart::Update { frame, id, body }));
        view.tick(FRAME_MS);
        if n < UPDATES { assert_eq!(chat.read(RESULT), "null"); }
    }
    assert_eq!(chat.read(RESULT), json!([UPDATES, true, LAST]).to_string());
    let after = scripts();
    assert_eq!(after, before, "chart updates retained extra scripts");
    println!("{UPDATES} live chart updates and plain text delivered without retaining scripts");
}

fn restores_the_last_working_template() {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../template");
    let folder = std::env::temp_dir().join(format!("vcx-webstone-{}", uuid::Uuid::new_v4()));
    assert!(std::process::Command::new("/bin/cp").arg("-R").arg(source).arg(&folder).status().unwrap().success());
    let kit = folder.join("chart/kit.js");
    std::fs::write(&kit, std::fs::read_to_string(&kit).unwrap() + "\nwindow.testKit = true;").unwrap();
    let app = folder.join("app.js");
    let original = std::fs::read_to_string(&app).unwrap();
    let broken = "import './missing-module.js';";
    std::fs::write(&app, broken).unwrap();
    let mut chat = Chat::new(demo(), Some(folder.clone()));
    chat.wait(answered);
    let initial = chat.report();
    assert!(initial["notice"].as_str().unwrap().contains("Could not load"));

    chat.notes.clear();
    std::fs::write(&app, format!("{original}\ndocument.body.dataset.edited = 'yes';")).unwrap();
    chat.wait(shown);
    assert_eq!(chat.read("document.body.dataset.edited"), r#""yes""#);

    chat.notes.clear();
    let css = folder.join("style.css");
    let original = std::fs::read_to_string(&css).unwrap();
    std::fs::write(css, original + "\nbody { background: rgb(1, 2, 3); }").unwrap();
    chat.wait(|notes| notes.contains(&Note::Edited));
    assert_eq!(chat.pane.loads(), 1);
    assert_eq!(chat.report()["background"], "rgb(1, 2, 3)");

    chat.notes.clear();
    std::fs::write(&app, broken).unwrap();
    chat.wait(shown);
    assert_eq!(chat.read("document.body.dataset.edited"), r#""yes""#);
    let restored = chat.report();
    assert!(restored["notice"].as_str().unwrap().contains("Could not reload"));
    assert_eq!(restored["rows"].as_array().unwrap().len(), initial["rows"].as_array().unwrap().len());
    checks_the_chart_kit_comes_from_the_open_template(&chat);
    drop(chat);
    std::fs::remove_dir_all(folder).unwrap();
    println!("Missing module, live script and style edits and rollback passed");
}

impl panes::Client for Chat {
    fn worker() -> PathBuf {
        bundle().map_or_else(built_worker, |root| root.join("MacOS/vcx-worker"))
    }

    fn open(worker: RustWorker) -> (RustWorker, Self) {
        attach(worker)
    }

    fn send(&mut self, message: vcx_shell::session::Message, ready: impl Fn(&[Note]) -> bool) -> Vec<Note> {
        self.notes.clear();
        self.pane.tell(message);
        self.wait(ready);
        std::mem::take(&mut self.notes)
    }

    fn draw(&self) {
        let view = self.pane.webview().webview();
        let before = view.draws();
        let scale = view.page().window().device_pixel_ratio;
        let frame = offscreen::snapshot(&view, scale);
        assert!(view.draws() > before);
        assert_eq!((frame.width as isize, frame.height as isize), panes::PIXELS);
        assert!(frame.pixels().chunks_exact(4).any(|p| p[3] != 0));
    }

    fn report(&self) -> Value { self.report() }

    fn idle(&self) {
        const IDLE_MS: f64 = 1500.;
        self.pane.webview().webview().tick(IDLE_MS);
    }

    fn check_processes(_: usize, processes: u64) { assert_eq!(processes, 0); }

    fn release_check(&self) -> impl Fn() -> bool + 'static {
        let view = objc2::rc::Weak::from_retained(&self.pane.webview().webview());
        move || view.load().is_none()
    }
}

fn main() {
    autoreleasepool(|_| {
        offscreen::forbid_on_screen(MainThreadMarker::new().unwrap());
        if let Some(root) = bundle() {
            vcx_shell::template::Template::load(&root.join("Resources/template")).unwrap();
            println!("Testing the template and worker under {}", root.display());
        }
        if std::env::args().any(|arg| arg == "--measure-panes") {
            panes::run::<Chat>();
            assert_eq!(offscreen::own_windows(), 0);
            return;
        }
        let mut args = std::env::args_os();
        if args.any(|arg| arg == "--picture-home") {
            sends_a_pasted_picture_with_the_original_bytes(args.next().unwrap().into());
            assert_eq!(offscreen::own_windows(), 0);
            return;
        }
        check_picture_in_private_home();
        redraws_the_saved_session_after_reload();
        sends_composed_text_to_the_worker_and_draws_the_answer();
        sends_multiline_text_and_restores_a_folded_paste();
        sends_and_reads_a_worker_reply_through_accessibility();
        control_scroll_and_pinch_zoom_the_embedded_time_series();
        delivers_live_chart_updates_without_retaining_scripts();
        sends_a_message_after_a_chart_exhausts_its_script_limit();
        restores_the_last_working_template();
        assert_eq!(offscreen::own_windows(), 0);
        println!("No windows created");
    });
}
