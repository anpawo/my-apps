//! The transcript in a window that is never shown: each test hands the page a session built by `vcx-model`, as the
//! core does, then reads what it drew and drives it with real clicks and keys. What the page asks of the core (open a
//! link, copy, answer) is read from its messages and parsed by the bridge; nothing is opened and the pasteboard is
//! never touched. Its own `main` on the main thread: AppKit and WebKit live there.

#[allow(dead_code, unused_imports)]
#[path = "../src/bridge.rs"]
mod bridge;
#[allow(dead_code, unused_imports)]
#[path = "../src/chart.rs"]
mod chart;
#[allow(dead_code, unused_imports)]
#[path = "../src/input.rs"]
mod input;
#[allow(dead_code, unused_imports)]
#[path = "../src/template.rs"]
mod template;
#[path = "support/releases.rs"]
mod releases;

use bridge::{FromPage, Target};
use input::{COMMAND, Key, NONE, SHIFT};
use objc2_app_kit::{NSEvent, NSEventType};
use objc2_foundation::{MainThreadMarker, NSDate, NSPoint, NSProcessInfo, NSRunLoop, NSString};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tao::dpi::LogicalSize;
use tao::event_loop::{EventLoop, EventLoopBuilder};
use tao::window::{Window, WindowBuilder};
use vcx_model::SessionState;
use vcx_model::view;
use wry::{BackgroundThrottlingPolicy, WebView, WebViewBuilder, WebViewExtMacOS};

const WAIT: Duration = Duration::from_secs(10);
const SPIN_SECONDS: f64 = 0.005;
/// The size of a VCX window, so the transcript lays out as it does on screen.
// A question this tall, pinned open, would cover a third of the transcript; it takes at most this share.
const PINNED_QUESTION_LINES: usize = 14;
const PINNED_SHARE: f64 = 0.2;
const WINDOW_SIZE: LogicalSize<f64> = LogicalSize { width: 980.0, height: 720.0 };
/// A 1×1 PNG.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
const QUESTION_METHOD: &str = "item/tool/requestUserInput";
/// Enough paragraphs for an answer several screens tall.
const LONG_ANSWER_PARAGRAPHS: usize = 120;
/// The M10 thread: 5,000 rows, four to a section.
const LONG_THREAD_SECTIONS: usize = 1250;
/// The page draws only the sections near the view: a few screens of a long thread, never all of it.
const DRAWN_ROWS_CAP: u64 = 100;
/// A thread many screens tall, each section a question and a short answer.
const FAR_THREAD_SECTIONS: usize = 200;
/// How far up the reader scrolls from the end, in screens, to bring sections never drawn into view.
const SCROLL_UP_SCREENS: f64 = 1.5;
/// The key code of `f` on the ANSI layout.
const F_KEY: u16 = 3;
/// A hidden window draws no frames, so its motion never runs on its own: the test ends it.
/// How long the page says a copy was made, less a margin for the timers: the picture, the cell.
const COPIED_IMAGE_SHOWN: Duration = Duration::from_millis(1400);
const COPIED_CELL_SHOWN: Duration = Duration::from_millis(1100);
/// A place that has not moved for this long is where a click goes.
const SETTLED_FOR: Duration = Duration::from_millis(40);
const FINISH_MOTION: &str = "document.getAnimations().forEach(motion => motion.finish())";
/// How far each streamed patch pushes the answer down, and how many patches carry the work block past the pointer.
const STREAM_STEP_LINES: usize = 3;
const STREAM_STEPS: usize = 12;
/// The resting pointer sits this far above the work block's header when the answer starts streaming.
const POINTER_ABOVE_BLOCK_PX: f64 = 60.0;
/// How far the reader has scrolled past the top of an open message when it pins.
const SCROLLED_UNDER_PX: i64 = 80;
/// The most that stands between a message and the answer under it.
const ROW_GAP_CAP_PX: i64 = 40;

struct Page {
    webview: WebView,
    posts: Arc<Mutex<Vec<(String, String)>>>,
    scratch: PathBuf,
    _window: Window,
}

fn spin() {
    NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(SPIN_SECONDS));
}

fn check(condition: bool, what: impl Into<String>) -> Result<(), String> {
    if condition { Ok(()) } else { Err(what.into()) }
}

/// The message the core sends for a saved session: the model's own view of it.
fn full(snapshot: Value) -> Value {
    let state = SessionState::from_snapshot(snapshot.as_object().expect("a snapshot is an object"));
    let mut message = view::full(&state);
    message["type"] = json!("full");
    message["serial"] = json!(1);
    message
}

fn user(id: &str, text: &str) -> Value {
    json!({"id": id, "kind": "user", "items": [{"id": format!("{id}u"), "type": "userMessage", "content": [{"type": "text", "text": text}]}]})
}

fn long_peer_message() -> String {
    let lines = (1..=40).map(|line| format!("line {line} of the brief")).collect::<Vec<_>>().join("\n");
    format!("claude from [Rust app]: \"{lines}\"")
}

fn assistant(id: &str, text: &str, ended: bool) -> Value {
    json!({"id": id, "kind": "assistant", "items": [{"id": format!("{id}a"), "type": "agentMessage", "text": text, "provider": "Claude", "endedTurn": ended}]})
}

fn final_answer(id: &str, text: &str, ended: bool) -> Value {
    let mut row = assistant(id, text, ended);
    row["items"][0]["provider"] = json!("Codex");
    row["items"][0]["phase"] = json!("final_answer");
    row
}

impl Page {
    fn open(event_loop: &EventLoop<()>) -> Page {
        let window = WindowBuilder::new().with_title("VCX transcript test").with_inner_size(WINDOW_SIZE).with_visible(false).build(event_loop).unwrap();
        let (store, problem) = template::Store::open(None);
        assert!(problem.is_none(), "{problem:?}");
        let posts = Arc::new(Mutex::new(Vec::new()));
        let received = posts.clone();
        let webview = WebViewBuilder::new()
            .with_custom_protocol(template::SCHEME.into(), move |_, request| store.respond(request.uri().host(), request.uri().path()))
            .with_ipc_handler(move |request| received.lock().unwrap().push((request.uri().to_string(), request.body().clone())))
            .with_navigation_handler(|url| bridge::may_load(&url))
            .with_background_throttling(BackgroundThrottlingPolicy::Disabled)
            .with_initialization_script(releases::COUNT)
            .with_url(template::HOME)
            .build(&window)
            .unwrap();
        let scratch = std::env::temp_dir().join(format!("vcx-transcript-{}", std::process::id()));
        let _ = fs::remove_dir_all(&scratch);
        fs::create_dir_all(&scratch).unwrap();
        Page { webview, posts, scratch, _window: window }
    }

    fn wait(&self, what: &str, done: impl Fn(&Page) -> bool) -> Result<(), String> {
        let deadline = Instant::now() + WAIT;
        while !done(self) {
            if Instant::now() > deadline {
                return Err(format!("timed out waiting for {what}"));
            }
            spin();
        }
        Ok(())
    }

    /// Runs `script` in the page and gives back what it evaluates to.
    fn eval(&self, script: &str) -> Result<Value, String> {
        let result = Arc::new(Mutex::new(None));
        let slot = result.clone();
        self.webview.evaluate_script_with_callback(&format!("JSON.stringify(({script}))"), move |value| *slot.lock().unwrap() = Some(value)).map_err(|error| error.to_string())?;
        self.wait(script, |_| result.lock().unwrap().is_some())?;
        let text = result.lock().unwrap().take().unwrap();
        if text.is_empty() {
            return Ok(Value::Null);
        }
        match serde_json::from_str(&text).map_err(|error| format!("{script}: {error}: {text}"))? {
            Value::String(json) => serde_json::from_str(&json).map_err(|error| format!("{script}: {error}: {json}")),
            other => Ok(other),
        }
    }

    /// Waits until `script` evaluates to something `accept` takes, and gives it back.
    fn until(&self, what: &str, script: &str, accept: impl Fn(&Value) -> bool) -> Result<Value, String> {
        let deadline = Instant::now() + WAIT;
        loop {
            let value = self.eval(script)?;
            if accept(&value) {
                return Ok(value);
            }
            if Instant::now() > deadline {
                return Err(format!("{what}: the page has {value}"));
            }
            spin();
        }
    }

    /// What `script` evaluates to once it stops changing: the page scrolls back to its end after a scroll or a resize,
    /// and a place read before that is where the click misses.
    fn settled(&self, script: &str) -> Result<Value, String> {
        let deadline = Instant::now() + WAIT;
        let (mut last, mut since) = (self.eval(script)?, Instant::now());
        while since.elapsed() < SETTLED_FOR {
            if Instant::now() > deadline {
                return Err(format!("{script} never settles, now {last}"));
            }
            spin();
            let now = self.eval(script)?;
            if now != last {
                (last, since) = (now, Instant::now());
            }
        }
        Ok(last)
    }

    fn reload(&self) -> Result<(), String> {
        self.posts.lock().unwrap().clear();
        self.webview.load_url(template::HOME).map_err(|error| error.to_string())?;
        self.wait("the page to report ready", |page| !page.posted("ready").is_empty())?;
        input::focus(&self.webview)
    }

    fn show(&self, snapshot: Value) -> Result<(), String> {
        self.webview.evaluate_script(&bridge::deliver(&full(snapshot))).map_err(|error| error.to_string())?;
        self.until("the page to draw the session", "document.querySelectorAll('#rows .row').length", |count| count.as_u64() > Some(0)).map(drop)
    }

    /// The bodies the page posted of `kind`, oldest first.
    fn posted(&self, kind: &str) -> Vec<String> {
        let posts = self.posts.lock().unwrap();
        posts.iter().filter(|(_, body)| serde_json::from_str::<Value>(body).is_ok_and(|post| post["type"] == kind)).map(|(_, body)| body.clone()).collect()
    }

    /// What the core reads from the page's last message of `kind`, once it came.
    fn heard(&self, kind: &str) -> Result<FromPage, String> {
        self.wait(&format!("the page to post {kind}"), |page| !page.posted(kind).is_empty())?;
        let body = self.posted(kind).pop().unwrap();
        bridge::parse(&body).ok_or_else(|| format!("the core cannot read {body}"))
    }

    /// A real click on the middle of the first element `selector` names, once the page has handled it: the click
    /// reaches the page on its own way, after a script sent at the same time.
    fn click(&self, selector: &str) -> Result<(), String> {
        self.click_with(selector, NONE, 1)
    }

    /// `click`, with `modifiers` held, as the `count`th click of a run (2 for the second of a double-click).
    fn click_with(&self, selector: &str, modifiers: objc2_app_kit::NSEventModifierFlags, count: isize) -> Result<(), String> {
        let count_script = "(window.__clicks || (window.__clicks = 0, addEventListener('click', () => window.__clicks++, true), 0), window.__clicks)";
        let before = self.eval(count_script)?;
        self.eval(&format!("document.querySelector({selector:?})?.scrollIntoView({{block: 'center'}})"))?;
        let place = self.settled(&format!("(() => {{ const node = document.querySelector({selector:?}); const box = node?.getClientRects()[0]; if (!box) return null; const x = box.x + box.width / 2, y = box.y + box.height / 2; const hit = document.elementFromPoint(x, y); return [x, y, node.contains(hit), hit && hit.outerHTML.slice(0, 120)]; }})()"))?;
        let (Some(x), Some(y)) = (place[0].as_f64(), place[1].as_f64()) else { return Err(format!("{selector} is not on the page")) };
        if place[2] != true {
            return Err(format!("a click on {selector} would land on {}", place[3]));
        }
        input::click_with(&self.webview, x, y, modifiers, count)?;
        self.until(&format!("the click on {selector}"), count_script, |now| now.as_u64() > before.as_u64()).map(drop)
    }

    /// Presses `key` and waits for the page to have heard it.
    fn press(&self, key: Key, modifiers: objc2_app_kit::NSEventModifierFlags) -> Result<(), String> {
        self.released(1, || input::press(&self.webview, key, modifiers))
    }

    /// Types `text` and waits for the page to have heard each of its keys.
    fn type_text(&self, text: &str) -> Result<(), String> {
        let keys = text.chars().filter(|key| input::key_code(*key).is_some()).count() as u64;
        self.released(keys, || input::type_text(&self.webview, text))
    }

    /// Sends input with `send` and returns once the page has seen `count` more releases.
    fn released(&self, count: u64, send: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let before = self.eval(releases::READ)?.as_u64().unwrap_or_default();
        send()?;
        self.until("the page to handle the keys", releases::READ, |now| now.as_u64() >= Some(before + count)).map(drop)
    }

    /// ⌘F as AppKit hands it to the key window: the window is never shown, so never key, and the application would
    /// drop a key equivalent sent through it.
    fn find(&self) -> Result<(), String> {
        let window = self.webview.ns_window();
        let letter = NSString::from_str("f");
        let uptime = NSProcessInfo::processInfo().systemUptime();
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(NSEventType::KeyDown, NSPoint::ZERO, COMMAND, uptime, window.windowNumber(), None, &letter, &letter, false, F_KEY);
        let event = event.ok_or("AppKit made no key event.")?;
        if !window.performKeyEquivalent(&event) {
            window.sendEvent(&event);
        }
        self.until("the find bar", "!document.getElementById('find').hidden && document.activeElement.id", |focused| focused != false).map(drop)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.scratch.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn picture(&self) -> PathBuf {
        let encoded = self.file("shot.b64", PNG.as_bytes());
        let picture = self.scratch.join("shot.png");
        let status = Command::new("/usr/bin/base64").arg("-D").arg("-i").arg(&encoded).arg("-o").arg(&picture).status().unwrap();
        assert!(status.success());
        picture
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.scratch);
    }
}

fn shows_a_pasted_picture_served_by_the_core_and_previews_it(page: &Page) -> Result<(), String> {
    let picture = page.picture();
    let text = "look [Image #1] then pasted\nlines\n after";
    let item = json!({"id": "u1", "type": "userMessage", "content": [
        {"type": "text", "text": text}, {"type": "localImage", "path": picture}, {"type": "localImage", "path": "/no/such.png"}
    ], "pasteRanges": [[text.find("pasted").unwrap(), text.find(" after").unwrap(), 1]]});
    page.show(json!({"rows": [{"id": "R1", "kind": "user", "items": [item]}]}))?;

    let drawn = page.until("the picture pills to load", "[...document.querySelectorAll('.picture.image-pill')].map(p => ({text: p.innerText.trim(), loaded: p.querySelector('img') ? p.querySelector('img').naturalWidth : -1}))", |pictures| pictures[0]["loaded"] == 1 && pictures[1]["loaded"] == -1)?;
    let expanded = page.eval("document.querySelector('.message').innerText")?;
    let line_tops = page.eval("(() => { const top = (node, last) => { const range = document.createRange(); range.selectNodeContents(node); const rects = [...range.getClientRects()]; return Math.round(rects.at(last ? -1 : 0).top); }; const paste = document.querySelector('.paste-attachment'), text = paste.querySelector('.paste-text').firstChild; return {before: top(paste.previousSibling, true), start: top(text), end: top(text, true), after: top(paste.nextSibling)}; })()")?;
    page.eval("document.querySelector('.paste-attachment').open = false")?;
    let collapsed = page.eval("document.querySelector('.message').innerText")?;
    let underlined = page.eval("['.paste-pill', '.image-pill'].map(pill => { const style = getComputedStyle(document.querySelector(pill)); return [style.textDecorationLine, style.backgroundColor]; })")?;
    page.click(".picture")?;
    page.eval(FINISH_MOTION)?;
    let opened = page.eval("({shown: !document.getElementById('preview').hidden, glass: document.querySelector('#preview .glass').classList.contains('open'), src: document.querySelector('#preview img').src})")?;
    let over_sidebar = page.eval("(() => { const s = document.getElementById('session').getBoundingClientRect(); return document.elementFromPoint(s.left + s.width / 2, s.top + s.height / 2).closest('#preview') !== null; })()")?;
    page.press(Key::Escape, NONE)?;
    page.eval(FINISH_MOTION)?;
    let closed = page.eval("document.getElementById('preview').hidden")?;

    check(drawn[0]["text"] == "Image #1" && drawn[1]["text"] == "Image #2", format!("the pictures read {drawn}"))?;
    check(collapsed.as_str().is_some_and(|text| text.starts_with("look Image #1 then ") && text.contains("Paste #1") && !text.contains("pasted")) && expanded.as_str().is_some_and(|text| text.contains("then pasted\nlines after") && !text.contains("Paste #1")), format!("collapsed: {collapsed}, expanded: {expanded}"))?;
    check(line_tops["before"] == line_tops["start"] && line_tops["end"] == line_tops["after"], format!("an expanded paste stays on the lines of the text around it: {line_tops}"))?;
    check(underlined == json!([["underline", "rgba(0, 0, 0, 0)"], ["underline", "rgba(0, 0, 0, 0)"]]), format!("the paste and picture tokens read {underlined}"))?;
    check(drawn[1]["loaded"] == -1, "a picture with no file shows its placeholder")?;
    check(opened["shown"] == true && opened["glass"] == true && opened["src"].as_str().is_some_and(|src| src.starts_with("vcx://image/")), format!("the preview is {opened}"))?;
    check(over_sidebar == true, "the preview covers the session sidebar")?;
    check(closed == true, "Escape closes the preview")
}

fn shows_a_local_picture_of_an_answer_at_half_the_chat_width_and_enlarges_it(page: &Page) -> Result<(), String> {
    let picture = page.picture();
    let text = page.file("notes.txt", b"text");
    let answer = format!("Here: ![shot](file://{}) and ![notes](file://{})", picture.display(), text.display());
    page.show(json!({"rows": [assistant("R1", &answer, true)]}))?;

    let drawn = page.until("the answer's picture to load", "[...document.querySelectorAll('.prose img')].map(image => ({src: image.getAttribute('src'), loaded: image.naturalWidth, fits: image.getBoundingClientRect().width <= image.closest('.prose').getBoundingClientRect().width / 2, cap: getComputedStyle(image).maxWidth}))", |images| images[0]["loaded"] == 1)?;
    page.click(".prose img[src^='vcx://image/']")?;
    page.eval(FINISH_MOTION)?;
    let opened = page.eval("({shown: !document.getElementById('preview').hidden, src: document.querySelector('#preview img').getAttribute('src')})")?;
    page.press(Key::Escape, NONE)?;
    page.eval(FINISH_MOTION)?;

    check(drawn[0]["src"].as_str().is_some_and(|src| src.starts_with("vcx://image/")) && drawn[0]["fits"] == true && drawn[0]["cap"] == "50%", format!("the answer's picture is {drawn}"))?;
    check(drawn[1]["src"].as_str().is_some_and(|src| src.starts_with("file://")) && drawn[1]["loaded"] == 0, format!("a text file stays refused: {drawn}"))?;
    check(opened["shown"] == true && opened["src"] == drawn[0]["src"], format!("the preview is {opened}"))
}

fn shows_only_what_he_typed_without_the_draft_notes_vcx_put_ahead_of_it(page: &Page) -> Result<(), String> {
    let text = "<draft-edits>\nI edited these drafts myself.\n<draft title=\"Ping Mat\">\nsalut\n</draft>\n</draft-edits>\n\n<draft-sent>\"Reviews EIP\" sent to EIP on WhatsApp at 22:36</draft-sent>\n\nwhat are the deadlines?";
    page.show(json!({"rows": [user("R1", text)]}))?;

    let drawn = page.eval("document.querySelector('.question .message').innerText")?;

    check(drawn == "what are the deadlines?", format!("the bubble reads {drawn}"))
}

fn draws_a_waiting_prompt_and_a_message_from_another_window(page: &Page) -> Result<(), String> {
    let queued = json!({"id": "u1", "type": "userMessage", "queued": true, "recalled": ["24/11: one rule"], "content": [{"type": "text", "text": "next step"}]});
    let peer = json!({"id": "u2", "type": "userMessage", "content": [{"type": "text", "text": "claude from [Rust app]: \"rebuilt\""}]});
    page.show(json!({"rows": [{"id": "R1", "kind": "user", "items": [queued]}, {"id": "R2", "kind": "user", "items": [peer]}]}))?;

    let drawn = page.eval("[...document.querySelectorAll('.question')].map(q => ({text: q.querySelector('.message').innerText, from: q.querySelector('.from') && q.querySelector('.from').textContent, unread: q.querySelector('.unread') && q.querySelector('.unread').innerText, queued: q.querySelector('.bubble').classList.contains('queued')}))")?;
    page.click(".bubble .message")?;
    page.eval(FINISH_MOTION)?;
    let clicked = page.eval("document.querySelector('.question').innerText")?;

    check(drawn[0]["queued"] == true && drawn[0]["unread"].as_str().is_some_and(|text| text.starts_with("Not read yet")), format!("the waiting prompt reads {}", drawn[0]))?;
    check(clicked.as_str().is_some_and(|text| !text.contains("24/11")), format!("a click on the prompt shows its ERRORS note: {clicked}"))?;
    check(drawn[1]["from"] == "from claude-Rust app" && drawn[1]["text"] == "rebuilt", format!("the message from another window reads {}", drawn[1]))
}

fn answers_a_question_card_by_click_and_by_number(page: &Page) -> Result<(), String> {
    let questions = json!([
        {"id": "style", "header": "Button", "question": "Which style?", "options": [{"label": "Shared", "description": "Follows the theme."}, {"label": "Fixed"}]},
        {"id": "extras", "question": "Anything else?", "multiSelect": true, "options": [{"label": "Dark"}, {"label": "Wide"}, {"label": "Loud"}]}
    ]);
    let permissions = json!([{"id": "P1", "rpcID": 7, "method": QUESTION_METHOD, "params": {"questions": questions}}]);
    page.show(json!({"permissions": permissions, "rows": [user("R1", "pick one")]}))?;

    let first = page.eval("document.getElementById('question').innerText")?;
    page.click("#question .option[data-number='1']")?;
    let second = page.eval("document.querySelector('.question-title').textContent")?;
    page.press(Key::Char('3'), NONE)?;
    page.press(Key::Char('1'), NONE)?;
    page.press(Key::Return, NONE)?;
    let answer = page.heard("answer")?;
    let hidden = page.eval("document.getElementById('question').hidden")?;

    check(first.as_str().is_some_and(|text| text.starts_with("Question 1 of 2 · Button")), format!("the card reads {first}"))?;
    check(first.as_str().is_some_and(|text| text.contains("Which style?") && text.contains("Follows the theme.")), format!("the card reads {first}"))?;
    check(second == "Question 2 of 2", format!("after a choice the card reads {second}"))?;
    let expected = json!({"rpcID": 7, "method": QUESTION_METHOD, "result": {"answers": {"style": {"answers": ["Shared"]}, "extras": {"answers": ["Dark", "Loud"]}}}});
    check(answer == FromPage::Answer { session: None, params: expected }, format!("the core read {answer:?}"))?;
    check(hidden == true, "the card goes once answered")
}

fn cancels_a_question_with_no_answer(page: &Page) -> Result<(), String> {
    let permissions = json!([{"id": "P2", "rpcID": "q", "method": QUESTION_METHOD, "params": {"questions": [{"question": "Go?", "options": [{"label": "Yes"}]}]}}]);
    page.show(json!({"permissions": permissions, "rows": [user("R1", "ask me")]}))?;

    page.click(".question-cancel")?;
    let answer = page.heard("answer")?;

    check(answer == FromPage::Answer { session: None, params: json!({"rpcID": "q", "method": QUESTION_METHOD, "result": {"answers": {}}}) }, format!("the core read {answer:?}"))
}

fn keeps_an_answered_question_in_the_chat_where_he_answered_it(page: &Page) -> Result<(), String> {
    let kept = json!({"id": "q1", "type": "answeredQuestion", "dismissed": false, "questions": [{"header": "Button", "question": "Which style?", "answers": ["Shared"]}]});
    let dropped = json!({"id": "q2", "type": "answeredQuestion", "dismissed": true, "questions": [{"header": "", "question": "Go?", "answers": []}]});
    let rows = json!([user("R1", "pick one"), assistant("R2", "Asking.", true), {"id": "R3", "kind": "answered", "items": [kept]}, {"id": "R4", "kind": "answered", "items": [dropped]}, assistant("R5", "Done.", true)]);
    page.show(json!({"rows": rows}))?;

    let drawn = page.eval("({cards: [...document.querySelectorAll('.asked')].map(card => [...card.querySelectorAll('p')].map(line => line.textContent)), dismissed: [...document.querySelectorAll('.asked')].map(card => card.classList.contains('dismissed')), order: [...document.querySelector('.turn').children].map(row => row.dataset.kind || row.className), folded: document.querySelectorAll('.work').length})")?;

    check(drawn["cards"] == json!([["Your answer · Button", "Which style?", "Shared"], ["Question dismissed", "Go?"]]), format!("the answered questions read {drawn}"))?;
    check(drawn["dismissed"] == json!([false, true]), format!("only the cancelled question is marked dismissed: {drawn}"))?;
    check(drawn["order"] == json!(["user", "assistant", "answered", "answered", "assistant"]) && drawn["folded"] == 0, format!("his answers stand between the agent's, outside the actions: {drawn}"))
}

fn streams_the_first_chunk_in_the_chat_before_any_tool_starts(page: &Page) -> Result<(), String> {
    let prompt = user("R1", "go");
    let mut note = assistant("R2", "Checking", false);
    let placement = "[document.getElementById('status-doing').textContent, document.querySelectorAll('.row[data-kind=assistant]').length]";

    page.show(json!({"busy": true, "rows": [prompt, note]}))?;
    let first = page.eval(placement)?;
    page.show(json!({"busy": true, "rows": [prompt, note, user("R3", "also this")]}))?;
    let steered = page.eval(placement)?;
    note["items"][0]["phase"] = json!("commentary");
    page.show(json!({"busy": false, "rows": [prompt, note, user("R3", "also this"), assistant("R4", "Done.", true)]}))?;
    let finished = page.eval(placement)?;
    page.show(json!({"busy": false, "rows": [prompt, assistant("R2", "Checking done.", true)]}))?;
    let done = page.eval(placement)?;

    check(first == json!(["", 1]), format!("no command and the chunk in the chat: {first}"))?;
    check(steered == first, format!("the same after a mid-turn message: {steered}"))?;
    check(finished == json!(["", 2]), format!("the thought and the answer after a mid-turn message: {finished}"))?;
    check(done == json!(["", 1]), format!("the unmarked answer once the turn ends: {done}"))
}

fn keeps_thoughts_in_the_chat_above_the_answer_being_written_with_its_bands(page: &Page) -> Result<(), String> {
    let mut thought = assistant("R2", "Reading the code.", false);
    thought["items"][0]["provider"] = json!("Codex");
    thought["items"][0]["thought"] = json!(true);
    let rows = |busy: bool| json!({"busy": busy, "rows": [user("R1", "go"), thought.clone(), final_answer("R3", "⟶ It works.\n\nDetails.\n\n✓ Done: shipped.\n\n⟶ Next: ship it?", !busy)]});
    let bands = "[...document.querySelectorAll('.row[data-kind=assistant]')].map(row => ({id: row.dataset.row, thought: row.classList.contains('thought'), bands: [...row.querySelectorAll('.prose > p')].map(p => getComputedStyle(p).backgroundColor)}))";
    page.show(rows(true))?;
    let working = page.eval(bands)?;
    let command = page.eval("document.getElementById('status-doing').textContent")?;
    page.show(rows(false))?;
    let done = page.eval(bands)?;
    let ls = json!([{"id": "t1", "type": "commandExecution", "command": "ls", "status": "inProgress"}]);
    page.show(json!({"busy": true, "rows": [user("R1", "go"), assistant("R2", "Checking those now.", false), {"id": "R3", "kind": "activity", "items": ls}]}))?;
    let checking = page.eval(bands)?;
    let running = page.eval("document.getElementById('status-doing').textContent")?;
    let note = json!({"id": "R2a", "type": "agentMessage", "text": "Now the amend.", "provider": "Claude", "endedTurn": false, "thought": true});
    page.show(json!({"busy": true, "rows": [user("R1", "go"), {"id": "R2", "kind": "assistant", "items": [note]}]}))?;
    let calling = page.eval(bands)?;

    let clear = "rgba(0, 0, 0, 0)";
    let (green, violet, blue) = ("color(srgb 0.239216 0.819608 0.34902 / 0.12)", "color(srgb 0.588235 0.470588 0.921569 / 0.12)", "color(srgb 0.270588 0.619608 1 / 0.12)");
    let answer = json!([{"id": "R2", "thought": true, "bands": [clear]}, {"id": "R3", "thought": false, "bands": [green, clear, violet, blue]}]);
    check(working == answer, format!("the thought above the answer being written: {working}"))?;
    check(command == "", format!("no command while none ran: {command}"))?;
    check(done == answer, format!("the thought kept above the finished answer: {done}"))?;
    check(checking == json!([{"id": "R2", "thought": true, "bands": [clear]}]), format!("a last message that work follows is the current thought: {checking}"))?;
    check(running == "· ls", format!("the running command beside thinking: {running}"))?;
    check(calling == json!([{"id": "R2", "thought": true, "bands": [clear]}]), format!("a thought whose tool call is still being written is in the chat: {calling}"))
}

fn shows_only_the_newest_of_the_answers_he_did_not_reply_to(page: &Page) -> Result<(), String> {
    let first = |id: &str| assistant(id, "⟶ Started.\n\n- detail\n\n⟶ Next: raise the limit?", true);
    let last = |id: &str| assistant(id, "⟶ All three run again.\n\n⟶ Next: dig further?", true);
    let chained = json!({"busy": false, "rows": [user("R1", "go"), first("R2"), assistant("R3", "⟶ Nothing new.", true), last("R4")]});
    let one = json!({"busy": false, "rows": [user("S1", "go"), first("S2")]});
    let followed = json!({"busy": false, "rows": [user("S1", "go"), first("S2"), last("S3")]});
    let replied = json!({"busy": false, "rows": [user("T1", "go"), assistant("T2", "⟶ Started.", true), user("T3", "and?"), assistant("T4", "⟶ All three run again.", true)]});
    let shown = |page: &Page| {
        page.eval("document.getAnimations().forEach(motion => motion.finish())")?;
        page.eval("[...document.querySelectorAll('.prose > p.answer')].map(p => p.textContent)")
    };

    page.show(chained)?;
    let drawn = shown(page)?;
    page.show(one)?;
    page.show(followed)?;
    let replaced = shown(page)?;
    page.show(replied)?;
    let apart = shown(page)?;

    check(drawn == json!(["All three run again.", "dig further?"]), format!("a thread drawn anew shows only the newest answer to a question: {drawn}"))?;
    check(replaced == json!(["All three run again.", "dig further?"]), format!("a newer answer takes the place of the one on the page: {replaced}"))?;
    check(apart == json!(["Started.", "All three run again."]), format!("answers to two questions both stay: {apart}"))
}

fn draws_a_debate_round_with_each_model_in_its_colour(page: &Page) -> Result<(), String> {
    let output = "<<debate claude>>\nmy point\n<<debate codex gpt-6.3-astra>>\nits answer";
    let item = json!({"id": "d1", "type": "commandExecution", "command": "~/bin/ask-codex.sh brief.md", "aggregatedOutput": output, "exitCode": 0, "status": "completed"});
    page.show(json!({"model": "claude-fable-5-2", "ready": true, "rows": [user("R1", "debate it"), {"id": "R2", "kind": "activity", "items": [item]}, assistant("R3", "Settled.", true)]}))?;

    let turns = page.eval("[...document.querySelectorAll('.debate .turn-bubble')].map(turn => ({name: turn.querySelector('.speaker').textContent, left: turn.getBoundingClientRect().left === turn.parentElement.getBoundingClientRect().left, color: getComputedStyle(turn.querySelector('.speaker')).color, behind: getComputedStyle(turn.querySelector('.speaker')).backgroundColor, fill: getComputedStyle(turn).backgroundColor, text: turn.querySelector('.prose').innerText.trim()}))")?;
    let folded = page.eval("document.querySelectorAll('.work').length")?;

    check(turns.as_array().map(Vec::len) == Some(2), format!("the round shows {turns}"))?;
    check(turns[0]["name"] == "Fable 5.2" && turns[0]["left"] == true && turns[0]["text"] == "my point", format!("this session's turn is {}", turns[0]))?;
    check(turns[1]["name"] == "Astra 6.3" && turns[1]["left"] == true && turns[1]["color"] == "rgb(10, 122, 102)" && turns[1]["behind"] == "rgba(0, 0, 0, 0)" && turns[1]["fill"] == "rgba(10, 122, 102, 0.07)", format!("Codex's turn is {}", turns[1]))?;
    check(folded == 0, "a debate stays out of the folded work")
}

fn folds_a_sections_actions_into_one_block_with_each_actions_detail(page: &Page) -> Result<(), String> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64();
    let items = json!([
        {"id": "t1", "type": "commandExecution", "command": "ls -la", "description": "List files", "aggregatedOutput": "a\nb", "exitCode": 0, "status": "completed", "seconds": 75},
        {"id": "t2", "type": "commandExecution", "command": "false", "exitCode": 1, "status": "failed"}
    ]);
    let running = json!([{"id": "t3", "type": "reasoning", "description": "Thinking", "status": "inProgress", "stepStartedAt": now - 5.0}]);
    page.show(json!({"rows": [user("R1", "look"), {"id": "R2", "kind": "activity", "items": items}, assistant("R3", "Looking.", false), {"id": "R4", "kind": "activity", "items": running}, assistant("R5", "Found it.", true)]}))?;

    let block = page.eval("({count: document.querySelectorAll('.work').length, title: document.querySelector('.trigger.actions').textContent})")?;
    page.click(".trigger.actions")?;
    // The popup zooms in: in a window that draws no frames, the test ends its motion.
    page.eval(FINISH_MOTION)?;
    let popup = page.eval("document.querySelectorAll('#turn-details .work').length")?;
    page.click(".action > summary")?;
    let action = page.eval("[...document.querySelectorAll('.action')].map(a => ({title: a.querySelector('.title').textContent, failed: a.classList.contains('failed'), clock: a.querySelector('.clock') && a.querySelector('.clock').textContent, detail: [...a.querySelectorAll('pre')].map(p => p.textContent), open: a.open}))")?;
    let order = page.eval("[...document.querySelector('.turn:last-child').children].map(node => node.dataset.kind || node.className.split(' ')[0])")?;
    let ticked = page.until("the running step's clock to tick", "document.querySelectorAll('.action')[2].querySelector('.clock').textContent", |clock| clock.as_str().is_some_and(|clock| clock != action[2]["clock"]))?;

    check(block["count"] == 0 && block["title"] == "3 actions" && popup == 1, format!("the work block is {block}, {popup} in the popup"))?;
    check(action[0]["open"] == true && action[0]["title"] == "List files" && action[0]["clock"] == "1:15" && action[0]["detail"] == json!(["ls -la", "a\nb\nExit: 0"]), format!("the first action is {}", action[0]))?;
    check(action[1]["failed"] == true && action[1]["title"] == "false", format!("the failed action is {}", action[1]))?;
    check(action[2]["clock"].as_str().is_some_and(|clock| clock.starts_with("0:0")) && ticked.as_str().is_some_and(|clock| clock.starts_with("0:")), format!("the running step shows {} then {ticked}", action[2]["clock"]))?;
    check(order == json!(["user", "counts", "assistant", "assistant"]), format!("the section reads {order}, its note in the chat"))
}

fn counts_the_hooks_of_a_question_under_its_bubble_and_opens_what_each_said(page: &Page) -> Result<(), String> {
    let mut asked = user("R1", "look");
    asked["items"][0]["hooks"] = json!([{"event": "UserPromptSubmit", "tool": null, "text": "Reply format\nshort"}, {"event": "PreToolUse", "tool": "Bash", "text": "use grep -r"}]);
    page.show(json!({"rows": [asked, assistant("R2", "Found it.", true), user("R3", "thanks"), assistant("R4", "Welcome.", true)]}))?;

    let shut = page.eval("(() => { const bubble = document.querySelector('.bubble').getBoundingClientRect(), trigger = document.querySelector('.trigger.hooks'), word = trigger.getBoundingClientRect(); return {blocks: document.querySelectorAll('details.hooks').length, text: trigger.textContent, inside: bubble.right - word.right, under: word.top - bubble.bottom}; })()")?;
    page.click(".trigger.hooks")?;
    page.eval(FINISH_MOTION)?;
    page.click("#turn-details details.hooks .action > summary")?;
    page.eval(FINISH_MOTION)?;
    let open = page.eval("({titles: [...document.querySelectorAll('#turn-details details.hooks .title')].map(title => title.textContent), said: document.querySelector('#turn-details details.hooks .action pre').textContent})")?;

    check(shut["blocks"] == 0 && shut["text"] == "2 hooks", format!("the shut line is {shut}"))?;
    check(shut["inside"].as_f64().is_some_and(|gap| (gap - 6.0).abs() < 0.5) && shut["under"].as_f64().is_some_and(|gap| (0.0..12.0).contains(&gap)), format!("the line stands at {shut}"))?;
    check(open == json!({"titles": ["With your message · Reply format", "Before Bash · use grep -r"], "said": "Reply format\nshort"}), format!("opened, it shows {open}"))
}

fn keeps_the_actions_on_the_left_of_the_hooks_and_above_them_in_the_popup(page: &Page) -> Result<(), String> {
    let mut asked = user("R1", "look");
    asked["items"][0]["hooks"] = json!([{"event": "UserPromptSubmit", "tool": null, "text": "Reply format"}]);
    let items = json!([{"id": "t1", "type": "commandExecution", "command": "ls", "exitCode": 0, "status": "completed"}]);
    page.show(json!({"rows": [asked, {"id": "R2", "kind": "activity", "items": items}, assistant("R3", "Found it.", true)]}))?;
    let line = "(() => { const at = path => document.querySelector(path).getBoundingClientRect(), turn = at('.turn'), actions = at('.trigger.actions'), hooks = at('.trigger.hooks'); return {left: Math.round(actions.left - turn.left), right: Math.round(turn.right - hooks.right), apart: Math.round(actions.top - hooks.top), under: Math.round(actions.top - at('.bubble').bottom)}; })()";

    page.eval(FINISH_MOTION)?;
    let shut = page.eval(line)?;
    page.click(".trigger.hooks")?;
    page.eval(FINISH_MOTION)?;
    let hooks_open = page.eval(line)?;
    let blocks = page.eval("[...document.querySelectorAll('#turn-details .part')].map(part => [part.dataset.kind, part.querySelector('.band').textContent])")?;
    let stacked = page.eval("document.querySelector('#turn-details .work .action').getBoundingClientRect().bottom < document.querySelector('#turn-details details.hooks .action').getBoundingClientRect().top")?;

    check(shut["left"] == 0 && shut["right"] == 6 && shut["apart"] == 0, format!("the line stands at {shut}"))?;
    check(hooks_open == shut, format!("opening moved the line from {shut} to {hooks_open}"))?;
    check(blocks == json!([["actions", "1 action"], ["hooks", "1 hook"]]), format!("the popup's blocks are {blocks}"))?;
    check(stacked == true, "the actions stand above the hooks in the popup")
}

fn times_the_prompt_beside_its_actions_opens_them_in_a_popup_and_shuts_it_on_escape(page: &Page) -> Result<(), String> {
    let long = (0..LONG_ANSWER_PARAGRAPHS).map(|line| format!("Paragraph {line} of an earlier answer.")).collect::<Vec<_>>().join("\n\n");
    let items: Vec<Value> = (1..=40).map(|n| json!({"id": format!("t{n}"), "type": "commandExecution", "command": format!("echo {n}"), "exitCode": 0, "status": "completed"})).collect();
    let mut answer = assistant("R3", "Found it.", true);
    answer["items"][0]["turnSeconds"] = json!(83);
    page.show(json!({"rows": [user("R0", "first"), assistant("R0a", &long, true), user("R1", "look"), {"id": "R2", "kind": "activity", "items": items}, answer]}))?;
    page.eval("(() => { const t = document.getElementById('transcript'); t.scrollTop = t.scrollHeight; t.dispatchEvent(new Event('scroll')); return 0; })()")?;
    let top = "Math.round(document.querySelector('[data-row=R3]').getBoundingClientRect().top)";

    let title = page.eval("document.querySelector('.trigger.actions').textContent")?;
    page.eval(FINISH_MOTION)?;
    let before = page.eval(top)?;
    page.click(".trigger.actions")?;
    page.eval(FINISH_MOTION)?;
    let after = page.eval(top)?;
    let opened = page.eval("(() => { const popup = document.getElementById('turn-details'); return {shown: !popup.hidden, actions: popup.querySelectorAll('.work .action').length, title: popup.querySelector('.bar p').textContent}; })()")?;
    page.click("#turn-details .action > summary")?;
    page.eval(FINISH_MOTION)?;
    let kept = page.eval("(() => { document.querySelector('#turn-details .work').dispatchEvent(new PointerEvent('pointerenter')); const key = new KeyboardEvent('keydown', {key: 'Escape', bubbles: true, cancelable: true}); document.dispatchEvent(key); return key.defaultPrevented; })()")?;
    page.eval(FINISH_MOTION)?;
    let escaped = page.until("the popup to close", "document.getElementById('turn-details').hidden", |hidden| hidden == true)?;

    check(title == "40 actions in 1m 23s", format!("the actions read {title}"))?;
    check(opened == json!({"shown": true, "actions": 40, "title": "look"}) && before == after, format!("opened, the popup is {opened} and the answer moved from {before} to {after}"))?;
    check(kept == true && escaped == true, "Escape closes the popup and leaves the turn alone")
}

fn leaves_the_answer_in_place_when_the_question_s_hook_arrives_mid_turn(page: &Page) -> Result<(), String> {
    let rows = |hooks: bool| {
        let mut asked = user("R1", "look");
        if hooks {
            asked["items"][0]["hooks"] = json!([{"event": "UserPromptSubmit", "tool": null, "text": "Reply format"}]);
        }
        json!({"busy": true, "rows": [asked, assistant("R2", "Looking.", false)]})
    };
    let top = "Math.round(document.querySelector('[data-row=R2]').getBoundingClientRect().top - document.querySelector('[data-row=R1] .bubble').getBoundingClientRect().bottom)";

    page.show(rows(false))?;
    page.eval(FINISH_MOTION)?;
    let before = page.eval(top)?;
    page.show(rows(true))?;
    page.eval(FINISH_MOTION)?;
    let after = page.eval(top)?;

    check(before == after, format!("the hook moved the answer from {before} to {after} px under the question"))
}

fn holds_the_actions_back_until_the_turn_ends(page: &Page) -> Result<(), String> {
    let items = json!([{"id": "t1", "type": "commandExecution", "command": "ls", "exitCode": 0, "status": "completed"}]);
    let rows = |busy: bool| json!({"busy": busy, "rows": [user("R1", "look"), {"id": "R2", "kind": "activity", "items": items}, final_answer("R3", "Found it.", !busy)]});
    let order = "[...document.querySelector('.turn').children].map(node => node.dataset.kind || node.className.split(' ')[0])";
    let line = "[...document.querySelectorAll('.trigger')].map(trigger => trigger.textContent)";

    page.show(rows(true))?;
    page.eval(FINISH_MOTION)?;
    let (running, alone) = (page.eval(order)?, page.eval(line)?);
    page.show(rows(false))?;
    page.eval(FINISH_MOTION)?;
    let (ended, joined) = (page.eval(order)?, page.eval(line)?);

    check(running == json!(["user", "counts", "assistant"]) && alone == json!([]), format!("while the turn runs the section reads {running} and {alone}"))?;
    check(ended == json!(["user", "counts", "assistant"]) && joined == json!(["1 action"]), format!("once it ends the section reads {ended} and {joined}"))
}

fn opens_a_count_on_click_or_with_command_held_over_it(page: &Page) -> Result<(), String> {
    let items = json!([{"id": "t1", "type": "commandExecution", "command": "ls", "exitCode": 0, "status": "completed"}]);
    page.show(json!({"rows": [user("R1", "look"), {"id": "R2", "kind": "activity", "items": items}, assistant("R3", "Found it.", true)]}))?;

    let previews = page.eval(r#"(() => {
      const line = document.querySelector('.counts'), word = line.querySelector('.trigger.actions'), popup = document.getElementById('turn-details');
      const open = () => !popup.hidden && !popup.classList.contains('closing');
      const enter = (node, metaKey) => node.dispatchEvent(new PointerEvent('pointerenter', {metaKey}));
      const leave = () => {
        word.dispatchEvent(new PointerEvent('pointerleave'));
        line.dispatchEvent(new PointerEvent('pointerleave'));
      };
      const close = () => {
        document.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true, cancelable: true}));
        document.getAnimations().forEach(motion => motion.finish());
      };
      const command = () => document.dispatchEvent(new KeyboardEvent('keydown', {key: 'Meta', metaKey: true}));
      enter(line, true);
      command();
      const overLine = open();
      leave();
      enter(word, false);
      const plain = open();
      leave();
      command();
      const away = open();
      enter(word, true);
      const commandFirst = open();
      leave();
      const afterLeave = open();
      close();
      enter(word, false);
      command();
      const hoverFirst = open();
      close();
      leave();
      return {overLine, plain, away, commandFirst, afterLeave, hoverFirst};
    })()"#)?;
    check(previews == json!({"overLine": false, "plain": false, "away": false, "commandFirst": true, "afterLeave": true, "hoverFirst": true}), format!("Actions opens: {previews}"))?;

    page.until("the popup to close", "document.getElementById('turn-details').hidden", |hidden| hidden == true)?;
    page.click(".trigger.actions")?;
    page.eval(FINISH_MOTION)?;
    let clicked = page.eval("!document.getElementById('turn-details').hidden")?;
    page.click("#turn-details .x")?;
    page.eval(FINISH_MOTION)?;
    let shut = page.until("the popup to close", "document.getElementById('turn-details').hidden", |_| true)?;
    check(clicked == true, "a click opens the popup")?;
    check(shut == true, "its cross closes it")
}

fn shows_no_tooltip_anywhere_in_the_conversation(page: &Page) -> Result<(), String> {
    let items = json!([{"id": "t1", "type": "commandExecution", "command": "ls", "exitCode": 0, "status": "completed"}]);
    let answer = "See [the docs](https://example.com \"Docs\") and `sudo ls`.\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```sh\nls\n```";
    page.show(json!({"rows": [user("R1", "look"), {"id": "R2", "kind": "activity", "items": items}, assistant("R3", answer, true)]}))?;
    page.click(".trigger.actions")?;
    page.eval(FINISH_MOTION)?;
    page.eval("document.querySelector('.prose td').dispatchEvent(new MouseEvent('mouseover', {bubbles: true}))")?;

    let titled = page.eval("[...document.querySelectorAll('[title]')].map(node => node.outerHTML.slice(0, 80))")?;

    check(titled == json!([]), format!("these elements show a tooltip: {titled}"))
}

fn draws_a_notice_with_its_log_and_messages_between_sessions(page: &Page) -> Result<(), String> {
    let home = std::env::var("HOME").unwrap();
    let notice = json!({"id": "n1", "type": "notice", "text": "The worker restarted.", "link": format!("{home}/Library/Logs/vcx.log")});
    let sent = json!({"id": "p1", "type": "peerMessage", "direction": "sent", "name": "Rust app", "text": "rebuilt\nmore"});
    let received = json!({"id": "p2", "type": "peerMessage", "direction": "received", "name": "Rust report", "text": "thanks"});
    page.show(json!({"rows": [user("R1", "tell them"), assistant("R2", "Told.", true), {"id": "R3", "kind": "peer", "items": [sent]}, {"id": "R4", "kind": "notice", "items": [notice]}, {"id": "R5", "kind": "peer", "items": [received]}]}))?;

    let drawn = page.eval("({notice: document.querySelector('.notice-text').textContent, link: document.querySelector('.notice-link').textContent, sent: document.querySelector('.work.sent > summary').innerText.trim(), peers: [...document.querySelectorAll('.peer-line')].map(p => p.dataset.direction + ' ' + p.textContent), sections: document.querySelectorAll('.turn').length})")?;
    page.click(".notice-link")?;
    let opened = page.heard("open")?;

    check(drawn["notice"] == "The worker restarted." && drawn["link"] == "~/Library/Logs/vcx.log", format!("the notice reads {drawn}"))?;
    check(drawn["sent"] == "1 message sent" && drawn["peers"] == json!(["sent Sent to Rust app · rebuilt", "received Message from Rust report · thanks"]), format!("the messages read {drawn}"))?;
    check(drawn["sections"] == 2, "a message from another session opens its own section")?;
    check(opened == FromPage::Open { href: format!("{home}/Library/Logs/vcx.log") }, format!("the log link asks for {opened:?}"))?;
    let preview = page.eval("(() => { const block = document.querySelector('.work.sent'); block.querySelector('.chevron').dispatchEvent(new PointerEvent('pointerenter')); return block.classList.contains('opened'); })()")?;
    check(preview == true, "sent messages still preview on plain hover")
}

fn asks_for_the_window_of_the_session_a_message_came_from(page: &Page) -> Result<(), String> {
    let received = json!({"id": "p2", "type": "peerMessage", "direction": "received", "name": "Rust report", "text": "thanks", "pid": 4242, "startedAt": 1_700_000_000_000_u64});
    page.show(json!({"rows": [user("R1", "tell them"), assistant("R2", "Told.", true), {"id": "R3", "kind": "peer", "items": [received]}]}))?;

    page.click(".peer-line[data-direction=received]")?;

    let asked = page.heard("focusPeer")?;
    check(asked == FromPage::FocusPeer { pid: 4242, started_at: 1_700_000_000_000.0 }, format!("the core read {asked:?}"))
}

fn finds_in_questions_and_answers_ignoring_case_and_accents(page: &Page) -> Result<(), String> {
    page.show(json!({"rows": [user("R1", "Où est le café ?"), assistant("R2", "cafe in a note", false), assistant("R3", "Le **CAFE** est ici, cafe encore.", true)]}))?;

    page.find()?;
    let focused = page.eval("document.activeElement.id")?;
    page.type_text("cafe")?;
    let found = page.until("the matches", "document.getElementById('find-count').textContent", |count| count == "1 of 3")?;
    let painted = page.eval("CSS.highlights.get('vcx-find').size")?;
    page.press(Key::Return, NONE)?;
    let next = page.eval("document.getElementById('find-count').textContent")?;
    page.press(Key::Return, SHIFT)?;
    let back = page.eval("document.getElementById('find-count').textContent")?;
    page.press(Key::Escape, NONE)?;
    let closed = page.eval("({hidden: document.getElementById('find').hidden, painted: CSS.highlights.has('vcx-find')})")?;

    check(focused == "find-input", format!("⌘F gives the keyboard to {focused}"))?;
    check(found == "1 of 3" && painted == 3, format!("found {found}, painted {painted}: the note is not searched"))?;
    check(next == "2 of 3" && back == "1 of 3", format!("Return went to {next}, Shift-Return back to {back}"))?;
    check(closed == json!({"hidden": true, "painted": false}), format!("Escape left {closed}"))
}

/// WebKit up to 26.6 repaints only what a highlight's own clear and add touch: one dropped with its ranges still in it
/// leaves them coloured on screen.
fn clears_the_earlier_matches_as_the_search_narrows_and_closes(page: &Page) -> Result<(), String> {
    page.show(json!({"rows": [user("R1", "foo boo"), assistant("R2", "olis", true)]}))?;
    page.find()?;
    page.type_text("o")?;
    page.until("every o", "document.getElementById('find-count').textContent", |count| count == "1 of 5")?;
    page.eval("(window.__first = CSS.highlights.get('vcx-find')).size")?;

    page.type_text("lis")?;
    page.until("the one word", "document.getElementById('find-count').textContent", |count| count == "1 of 1")?;
    let narrowed = page.eval("[...window.__first].map(String)")?;
    page.press(Key::Escape, NONE)?;
    let closed = page.eval("window.__first.size")?;

    check(narrowed == json!(["olis"]), format!("the first highlight still holds {narrowed}"))?;
    check(closed == 0, format!("closing leaves {closed} matches in the highlight"))
}

fn steps_through_the_matches_with_up_and_down_in_the_find_field(page: &Page) -> Result<(), String> {
    page.show(json!({"rows": [user("R1", "cafe one"), assistant("R2", "cafe two, cafe three", true)]}))?;
    page.find()?;
    page.type_text("cafe")?;
    page.until("the matches", "document.getElementById('find-count').textContent", |count| count == "1 of 3")?;

    let count = "document.getElementById('find-count').textContent";

    page.press(Key::Down, NONE)?;
    page.until("Down to the second match", count, |shown| shown == "2 of 3")?;
    page.press(Key::Up, NONE)?;
    page.until("Up back to the first", count, |shown| shown == "1 of 3")?;
    page.press(Key::Up, NONE)?;

    page.until("Up from the first to the last", count, |shown| shown == "3 of 3").map(drop)
}

fn tells_no_match_and_keeps_its_matches_as_rows_arrive(page: &Page) -> Result<(), String> {
    page.show(json!({"rows": [user("R1", "alpha"), assistant("R2", "beta", true)]}))?;
    page.find()?;
    page.type_text("gamma")?;
    let none = page.until("the count", "document.getElementById('find-count').textContent", |count| count != "")?;

    page.show(json!({"rows": [user("R1", "alpha"), assistant("R2", "gamma", true)]}))?;
    let later = page.until("the new match", "document.getElementById('find-count').textContent", |count| count == "1 of 1")?;
    page.press(Key::Escape, NONE)?;

    check(none == "No match", format!("an absent word reads {none}"))?;
    check(later == "1 of 1", "a row that arrives is searched")
}

fn greys_out_the_find_arrows_while_nothing_matches(page: &Page) -> Result<(), String> {
    let arrows = "[document.getElementById('find-previous').disabled, document.getElementById('find-next').disabled]";
    page.show(json!({"rows": [user("R1", "alpha"), assistant("R2", "beta", true)]}))?;
    page.find()?;
    let empty = page.eval(arrows)?;

    page.type_text("gamma")?;
    page.until("the count", "document.getElementById('find-count').textContent", |count| count == "No match")?;
    let none = page.eval(arrows)?;
    page.show(json!({"rows": [user("R1", "alpha"), assistant("R2", "gamma", true)]}))?;
    page.until("the new match", "document.getElementById('find-count').textContent", |count| count == "1 of 1")?;
    let found = page.eval(arrows)?;

    check(empty == json!([true, true]) && none == json!([true, true]), format!("the arrows with nothing typed {empty}, with no match {none}"))?;
    check(found == json!([false, false]), format!("the arrows once a row matches {found}"))
}

fn steps_with_the_find_arrows_and_closes_with_its_button(page: &Page) -> Result<(), String> {
    page.show(json!({"rows": [user("R1", "cafe one"), assistant("R2", "cafe two, cafe three", true)]}))?;
    page.find()?;
    page.type_text("cafe")?;
    let count = "document.getElementById('find-count').textContent";
    page.until("the matches", count, |shown| shown == "1 of 3")?;

    page.click("#find-next")?;
    page.until("Next to the second match", count, |shown| shown == "2 of 3")?;
    page.click("#find-previous")?;
    page.until("Previous back to the first", count, |shown| shown == "1 of 3")?;
    page.click("#find-previous")?;
    page.until("Previous from the first to the last", count, |shown| shown == "3 of 3")?;
    page.click("#find-close")?;

    page.until("the bar to close", "[document.getElementById('find').hidden, document.activeElement.id]", |state| *state == json!([true, "input"])).map(drop)
}

fn opens_and_shuts_another_agent_s_long_message_on_clicks_with_no_arrow(page: &Page) -> Result<(), String> {
    page.show(json!({"rows": [user("R1", &long_peer_message()), assistant("R2", "Read.", true)]}))?;
    page.until("the message to fold", "document.querySelectorAll('.bubble.from-agent.long').length", |count| *count == 1)?;
    let state = "(() => { const bubble = document.querySelector('.bubble.long'); return {open: bubble.classList.contains('open'), buttons: bubble.querySelectorAll('button').length, height: bubble.offsetHeight}; })()";

    let folded = page.eval(state)?;
    page.click(".bubble.long")?;
    page.eval(FINISH_MOTION)?;
    let opened = page.eval(state)?;
    page.click(".bubble.long")?;
    page.eval(FINISH_MOTION)?;
    let shut = page.eval(state)?;

    check(folded["open"] == false && folded["buttons"] == 0, format!("the long message is first {folded}"))?;
    check(opened["open"] == true && opened["height"].as_i64() > folded["height"].as_i64(), format!("a click left the message {opened}"))?;
    check(shut == folded, format!("a second click left the message {shut}, first {folded}"))
}

fn keeps_the_question_he_sent_last_whole_and_folds_it_once_another_follows(page: &Page) -> Result<(), String> {
    let text = (0..6).map(|line| format!("line {line} of a question")).collect::<Vec<_>>().join("\n");
    let first = json!({"rows": [user("R1", &text), assistant("R2", "Read.", true)]});
    let folded = "document.querySelector('[data-row=\"R1\"] .bubble').classList.contains('long')";
    page.show(first)?;
    page.until("the first question to be measured", "document.querySelectorAll('.bubble[data-measure]').length", |count| *count == 0)?;
    let last = page.eval(folded)?;

    page.show(json!({"rows": [user("R1", &text), assistant("R2", "Read.", true), user("R3", "next"), assistant("R4", "Done.", true)]}))?;
    page.until("the earlier question to fold", folded, |long| *long == json!(true))?;

    check(last == json!(false), "the question he sent last folded at six lines")
}

fn opens_a_long_question_whole_in_its_place_with_no_scroll_inside_it(page: &Page) -> Result<(), String> {
    let text = (0..LONG_ANSWER_PARAGRAPHS).map(|line| format!("line {line} of a long question")).collect::<Vec<_>>().join("\n");
    page.show(json!({"rows": [user("R1", &text), assistant("R2", "Read.", true)]}))?;
    page.until("the question to fold", "document.querySelectorAll('.bubble.long').length", |count| *count == 1)?;
    page.eval("(() => { const t = document.getElementById('transcript'); t.dispatchEvent(new WheelEvent('wheel', {deltaY: -1})); t.scrollTop = 0; t.dispatchEvent(new Event('scroll')); return 0; })()")?;

    page.click(".bubble.long")?;
    page.eval(FINISH_MOTION)?;

    let state = page.eval("(() => { const message = document.querySelector('.bubble.long .message'); return {open: message.parentElement.classList.contains('open'), hidden: message.scrollHeight - message.clientHeight, taller: message.clientHeight > document.getElementById('transcript').clientHeight}; })()")?;
    check(state["open"] == true && state["taller"] == true && state["hidden"].as_i64().is_some_and(|hidden| hidden <= 1), format!("the question opened in its place is {state}"))
}

fn leaves_no_hole_under_a_long_message_opened_in_its_place_then_shut_while_pinned(page: &Page) -> Result<(), String> {
    let long = (0..LONG_ANSWER_PARAGRAPHS).map(|line| format!("Paragraph {line} of a long answer.")).collect::<Vec<_>>().join("\n\n");
    page.show(json!({"rows": [user("R1", &long_peer_message()), assistant("R2", &long, true)]}))?;
    page.until("the message to fold", "document.querySelectorAll('.bubble.long').length", |count| *count == 1)?;
    page.eval("(() => { const t = document.getElementById('transcript'); t.dispatchEvent(new WheelEvent('wheel', {deltaY: -1})); t.scrollTop = 0; t.dispatchEvent(new Event('scroll')); return 0; })()")?;
    page.until("the message to stand in its place", "Boolean(document.querySelector('[data-row=R1].stuck'))", |stuck| *stuck == false)?;
    page.click(".bubble.long")?;
    page.eval(FINISH_MOTION)?;
    page.eval(&format!("(() => {{ const t = document.getElementById('transcript'); t.dispatchEvent(new WheelEvent('wheel', {{deltaY: 1}})); t.scrollTop += document.querySelector('.turn').getBoundingClientRect().top - t.getBoundingClientRect().top + {SCROLLED_UNDER_PX}; t.dispatchEvent(new Event('scroll')); return 0; }})()"))?;
    page.until("the open message to pin", "Boolean(document.querySelector('[data-row=R1].stuck .bubble.open'))", |stuck| *stuck == true)?;

    let at = page.eval("(() => { const box = document.querySelector('.bubble.long').getBoundingClientRect(); return {x: box.x + box.width / 2, y: box.y + box.height / 2}; })()")?;
    input::click_with(&page.webview, at["x"].as_f64().unwrap_or_default(), at["y"].as_f64().unwrap_or_default(), NONE, 1)?;
    page.until("a click to shut the message", "document.querySelector('.bubble.long').classList.contains('open')", |open| *open == false)?;
    page.eval(FINISH_MOTION)?;

    let gap = "(() => { const [message, answer] = ['R1', 'R2'].map(id => document.querySelector(`[data-row=${id}]`)); return Math.round(answer.getBoundingClientRect().top - message.querySelector('.bubble').getBoundingClientRect().bottom); })()";
    page.until("the answer to come up right under the shut message", gap, |gap| gap.as_i64().is_some_and(|gap| (0..=ROW_GAP_CAP_PX).contains(&gap))).map(drop)
}

fn pins_a_short_question_whole_with_no_gap_under_its_bubble(page: &Page) -> Result<(), String> {
    let long = (0..LONG_ANSWER_PARAGRAPHS).map(|line| format!("Paragraph {line} of a long answer.")).collect::<Vec<_>>().join("\n\n");
    page.show(json!({"rows": [user("R1", "first line\nsecond line\nthird line"), assistant("R2", &long, true)]}))?;
    page.eval(FINISH_MOTION)?;
    page.eval("(() => { const t = document.getElementById('transcript'); t.dispatchEvent(new WheelEvent('wheel', {deltaY: -1})); t.scrollTop = document.querySelector('[data-row=R1]').closest('.turn').getBoundingClientRect().top - t.getBoundingClientRect().top + t.scrollTop + 20; t.dispatchEvent(new Event('scroll')); return 0; })()")?;

    let pinned = page.until("the question to pin", "(() => { const row = document.querySelector('[data-row=R1]'), bubble = row.querySelector('.bubble'), message = bubble.querySelector('.message'); return {stuck: row.classList.contains('stuck'), gap: Math.round(row.getBoundingClientRect().bottom - bubble.getBoundingClientRect().bottom), lines: Math.round(message.clientHeight / parseFloat(getComputedStyle(message).lineHeight))}; })()", |state| state["stuck"] == true)?;

    check(pinned["lines"] == 3 && pinned["gap"].as_i64().is_some_and(|gap| gap.abs() <= 1), format!("the pinned short question is {pinned}"))
}

fn folds_a_question_made_long_by_its_paste(page: &Page) -> Result<(), String> {
    let pasted = (0..PINNED_QUESTION_LINES * 2).map(|line| format!("pasted line {line}")).collect::<Vec<_>>().join("\n");
    let text = format!("explain this\n\n{pasted} thanks");
    let item = json!({"id": "u1", "type": "userMessage", "content": [{"type": "text", "text": text}], "pasteRanges": [[text.find("pasted").unwrap(), text.find(" thanks").unwrap(), 1]]});

    page.show(json!({"rows": [{"id": "R1", "kind": "user", "items": [item]}, assistant("R2", "Read.", true)]}))?;
    let folded = page.until("the question to fold", "(() => { const message = document.querySelector('[data-row=R1] .message'); return {long: message.parentElement.classList.contains('long'), lines: Math.round(message.clientHeight / parseFloat(getComputedStyle(message).lineHeight))}; })()", |state| state["long"] == true)?;

    check(folded["lines"] == 1, format!("the question made long by its paste shows {folded}"))
}

fn hands_each_link_to_the_core_which_opens_only_what_is_safe(page: &Page) -> Result<(), String> {
    let notes = page.file("notes.md", b"notes");
    let script = page.file("run.command", b"#!/bin/sh");
    let text = format!("[web](https://example.com/a) [notes]({0}) [script]({1}) [relative](docs/a.md) [bad](javascript:alert(1)) see https://example.com/bare. [line two]({0}:2)", notes.display(), script.display());
    page.show(json!({"rows": [user("R1", "links"), assistant("R2", &text, true)]}))?;

    let mut targets = Vec::new();
    for index in 1..=7 {
        page.posts.lock().unwrap().clear();
        page.click(&format!(".prose a:nth-of-type({index})"))?;
        let FromPage::Open { href } = page.heard("open")? else { return Err("a link click posted another message".into()) };
        targets.push(bridge::target(&href, None));
    }
    let still = page.eval("location.href")?;

    check(targets[0] == Some(Target::Web("https://example.com/a".into())), format!("the web link opens {:?}", targets[0]))?;
    check(targets[1] == Some(Target::File(notes.clone())), format!("the notes open {:?}", targets[1]))?;
    check(targets[2] == Some(Target::Reveal(script)), format!("the script is {:?}", targets[2]))?;
    check(targets[3].is_none() && targets[4].is_none(), format!("a relative path and javascript: open {:?} and {:?}", targets[3], targets[4]))?;
    check(targets[5] == Some(Target::Web("https://example.com/bare".into())), format!("the bare address opens {:?}", targets[5]))?;
    check(targets[6] == Some(Target::FileAtLine(notes, 2.try_into().unwrap())), format!("the line link opens {:?}", targets[6]))?;
    check(still == template::HOME, format!("the page stayed on {still}"))
}

fn copies_a_code_block_through_the_core_and_shows_it_was_copied(page: &Page) -> Result<(), String> {
    page.show(json!({"rows": [user("R1", "code"), assistant("R2", "```sh\necho \"hi\"\n```\n\n````\n# Plan\n\n```js\nx()\n```\n````", true)]}))?;

    let heads = page.eval("[...document.querySelectorAll('figure.code')].map(f => f.querySelector('.language').textContent)")?;
    // The whole header band copies.
    page.click("figure.code > figcaption > .language")?;
    let copied = page.heard("copy")?;
    let marked = page.eval("document.querySelector('figure.code button.copy').classList.contains('copied')")?;
    page.posts.lock().unwrap().clear();
    page.click("figure.code.markdown > figcaption > .language")?;
    let source = page.heard("copy")?;

    check(heads == json!(["sh", "Markdown", "js"]), format!("the code blocks are labelled {heads}"))?;
    check(copied == FromPage::Copy { text: "echo \"hi\"\n".into() } && marked == true, format!("the core read {copied:?}, the button shows copied: {marked}"))?;
    check(source == FromPage::Copy { text: "# Plan\n\n```js\nx()\n```\n".into() }, format!("a Markdown block copies its source: {source:?}"))
}

fn clears_a_code_blocks_copied_mark_once_the_pointer_leaves_it(page: &Page) -> Result<(), String> {
    page.show(json!({"rows": [user("R1", "code"), assistant("R2", "```sh\necho \"hi\"\n```", true)]}))?;
    let marked = "document.querySelector('figure.code button.copy').classList.contains('copied')";
    page.click("figure.code > figcaption > .language")?;
    page.heard("copy")?;
    let before = page.eval(marked)?;

    page.eval("document.querySelector('figure.code').dispatchEvent(new PointerEvent('pointerleave'))")?;

    check(before == true, "the click marked the block copied")?;
    check(page.eval(marked)? == false, "the copied mark stayed once the pointer left")
}

fn copies_the_previewed_picture_on_a_click_and_shows_it_was_copied(page: &Page) -> Result<(), String> {
    let picture = page.picture();
    let item = json!({"id": "u1", "type": "userMessage", "content": [{"type": "localImage", "path": picture}]});
    page.show(json!({"rows": [{"id": "R1", "kind": "user", "items": [item]}]}))?;
    page.until("the picture to load", "document.querySelector('.picture img')?.naturalWidth", |width| width == 1)?;
    page.click(".picture")?;
    page.eval(FINISH_MOTION)?;

    let clicked = Instant::now();
    page.click("#preview img")?;
    let copied = page.heard("copyImage")?;
    let shown = page.eval("({label: document.querySelector('#preview .copied')?.innerText.trim(), open: !document.getElementById('preview').hidden, tooltip: document.querySelector('#preview img').title})")?;
    page.until("the Copied label to go", &format!("({FINISH_MOTION}, !document.querySelector('#preview .copied'))"), |gone| gone == true)?;
    let held = clicked.elapsed();
    page.press(Key::Escape, NONE)?;

    check(copied == FromPage::CopyImage { path: picture }, format!("the core read {copied:?}"))?;
    check(shown["label"] == "Copied" && shown["open"] == true && shown["tooltip"] == "", format!("after the click the preview shows {shown}"))?;
    check(held >= COPIED_IMAGE_SHOWN, format!("the Copied label went after {held:?}"))
}

fn copies_a_cell_on_command_click_and_its_row_on_command_double_click(page: &Page) -> Result<(), String> {
    let table = "| Name | Site |\n|---|---|\n| alpha | [web](https://example.com/a) |\n| beta | two |";
    page.show(json!({"rows": [user("R1", "table"), assistant("R2", table, true)]}))?;

    page.click(".prose tbody tr:nth-child(2) td")?;
    let plain = page.posted("copy").len();
    let clicked = Instant::now();
    page.click_with(".prose td a", COMMAND, 1)?;
    let cell = page.heard("copy")?;
    let cell_marked = page.eval("document.querySelector('.prose td:has(a)').classList.contains('copied')")?;
    page.posts.lock().unwrap().clear();
    page.click_with(".prose tbody tr:nth-child(2) td", COMMAND, 1)?;
    page.click_with(".prose tbody tr:nth-child(2) td", COMMAND, 2)?;
    page.wait("the row copy", |page| page.posted("copy").len() == 2)?;
    let row = page.heard("copy")?;
    let marked = page.eval("[...document.querySelectorAll('.prose .copied')].map(node => node.tagName)")?;
    page.until("the veil to go", "document.querySelectorAll('.prose .copied').length", |count| count == 0)?;
    let held = clicked.elapsed();

    check(plain == 0, "a click without ⌘ copies nothing")?;
    check(cell == FromPage::Copy { text: "web".into() } && cell_marked == true, format!("a ⌘-click on a link's cell copied {cell:?}, veiled: {cell_marked}"))?;
    check(page.posted("open").is_empty(), "a ⌘-click on a link in a cell does not open it")?;
    check(row == FromPage::Copy { text: "beta\ttwo".into() } && marked == json!(["TR"]), format!("a ⌘-double-click copied {row:?}, veiled {marked}"))?;
    check(held >= COPIED_CELL_SHOWN, format!("the veil went after {held:?}"))
}

/// A cell one line tall measures a line plus a rounded border, never a second line.
const ONE_LINE_SLACK: f64 = 1.5;

fn scrolls_a_wide_table_sideways_keeping_its_short_columns_whole(page: &Page) -> Result<(), String> {
    let long = "Each run recomputes the whole Break history inside the run's lock, so as history grows other runs give up.";
    let table = format!("| Finding | Severity | My view |\n|---|---|---|\n| {long} | medium | {long} |\n| {long} | low | {long} |");
    page.show(json!({"rows": [user("R1", "table"), assistant("R2", &table, true)]}))?;

    let laid = page.eval("(() => { const card = document.querySelector('.prose .table'); const severity = card.querySelectorAll('thead th')[2]; return {line: parseFloat(getComputedStyle(severity).lineHeight), height: severity.getBoundingClientRect().height - parseFloat(getComputedStyle(severity).paddingTop) - parseFloat(getComputedStyle(severity).paddingBottom), scrolls: card.scrollWidth > card.clientWidth, bar: card.offsetHeight - card.clientHeight - 2, overflow: getComputedStyle(card).overflowX}; })()")?;

    check(laid["height"].as_f64().unwrap_or(f64::MAX) < laid["line"].as_f64().unwrap_or(0.0) * ONE_LINE_SLACK, format!("the Severity header wraps: {laid}"))?;
    check(laid["scrolls"] == true && laid["overflow"] == "auto", format!("the table does not scroll sideways: {laid}"))?;
    check(laid["bar"].as_f64() == Some(0.0), format!("the table shows a scroll bar: {laid}"))
}

fn keeps_a_chart_frame_in_place_while_its_answer_streams(page: &Page) -> Result<(), String> {
    let snapshot = json!({"rows": [user("R1", "chart it"), assistant("R2", "Here:\n\n```chart\n<p>cards</p>\n```\n", false)]});
    let html = full(snapshot.clone())["rows"][1]["items"][0]["html"].as_str().unwrap_or_default().to_owned();
    page.show(snapshot)?;
    page.eval("(() => { window.__frame = document.querySelector('[data-row=R2] iframe'); window.__watch = new MutationObserver(() => {}); window.__watch.observe(document.getElementById('rows'), {subtree: true, childList: true}); return 0; })()")?;

    let streamed = json!({"type": "patch", "serial": 2, "rows": [{"id": "R2", "kind": "assistant", "items": [{"id": "R2a", "type": "agentMessage", "html": format!("{html}<p>And more.</p>"), "provider": "Claude", "endedTurn": true}]}]});
    page.webview.evaluate_script(&bridge::deliver(&streamed)).map_err(|error| error.to_string())?;
    let kept = page.until("the streamed text", "(() => { const removed = window.__watch.takeRecords().flatMap(record => [...record.removedNodes]).filter(node => node.nodeType === 1 && (node.matches('iframe, .answer-item, .prose') || node.querySelector('iframe'))).length; return {same: document.querySelector('[data-row=R2] iframe') === window.__frame, removed, last: document.querySelector('[data-row=R2] .prose').lastElementChild.textContent}; })()", |state| state["last"] == "And more.")?;

    check(kept["same"] == true && kept["removed"] == 0, format!("the chart frame was replaced or moved: {kept}"))
}

fn keeps_the_question_on_top_of_its_exchange_and_offers_the_way_back(page: &Page) -> Result<(), String> {
    let long = (0..LONG_ANSWER_PARAGRAPHS).map(|line| format!("Paragraph {line} of a long answer.")).collect::<Vec<_>>().join("\n\n");
    let second = (0..PINNED_QUESTION_LINES).map(|line| format!("second, line {line}")).collect::<Vec<_>>().join("\n");
    page.show(json!({"rows": [user("R1", "first"), assistant("R2", "short", true), user("R3", &second), assistant("R4", &long, true)]}))?;

    // A window never shown runs no animation frames: the rows would stay at the first frame of their entry.
    page.eval("(() => { document.getAnimations().filter(rise => rise.animationName === 'rise').forEach(rise => rise.finish()); const t = document.getElementById('transcript'); t.scrollTop = t.scrollHeight; t.dispatchEvent(new WheelEvent('wheel', {deltaY: -1})); t.scrollTop = t.scrollHeight - t.clientHeight * 3; t.dispatchEvent(new Event('scroll')); return 0; })()")?;
    let pinned = page.until("the way back", "({top: Math.round(document.querySelector('[data-row=R3]').getBoundingClientRect().top - document.getElementById('transcript').getBoundingClientRect().top), latest: !document.getElementById('latest').hidden, share: document.querySelector('[data-row=R3] .bubble').getBoundingClientRect().height / document.getElementById('transcript').clientHeight})", |state| state["latest"] == true)?;
    page.click("#latest")?;
    let back = page.until("the end", "(() => { const t = document.getElementById('transcript'); return t.scrollHeight - t.scrollTop - t.clientHeight; })()", |gap| gap.as_f64().is_some_and(|gap| gap < 2.0))?;

    check(pinned["top"].as_i64().is_some_and(|top| top.abs() <= 1), format!("the question sits {} px from the top", pinned["top"]))?;
    check(pinned["share"].as_f64().is_some_and(|share| share <= PINNED_SHARE + 0.005), format!("the pinned question takes {} of the transcript", pinned["share"]))?;
    check(back.as_f64().is_some_and(|gap| gap < 2.0), "Back to latest goes to the end")
}

fn unpins_the_question_while_the_next_question_is_in_view(page: &Page) -> Result<(), String> {
    let long = (0..LONG_ANSWER_PARAGRAPHS).map(|line| format!("Paragraph {line} of a long answer.")).collect::<Vec<_>>().join("\n\n");
    page.show(json!({"rows": [user("R1", "first"), assistant("R2", &long, true), user("R3", "second"), assistant("R4", &long, true)]}))?;
    page.eval(FINISH_MOTION)?;
    page.eval("(() => { const t = document.getElementById('transcript'); t.dispatchEvent(new WheelEvent('wheel', {deltaY: -1})); t.scrollTop = 0; t.dispatchEvent(new Event('scroll')); return 0; })()")?;
    page.until("the first section drawn", "Boolean(document.querySelector('[data-row=R1]'))", |drawn| *drawn == true)?;
    page.eval(FINISH_MOTION)?;
    // Scrolls so the first section's end, where the next question starts, sits this far above the transcript's bottom (negative: below it).
    page.eval("(window.__showNext = above => { const t = document.getElementById('transcript'), view = t.getBoundingClientRect(); const next = document.querySelector('[data-row=R1]').closest('.turn').getBoundingClientRect().bottom - view.top + t.scrollTop; t.scrollTop = window.__placed = next - t.clientHeight + above; window.__above = above; t.dispatchEvent(new WheelEvent('wheel', {deltaY: -1})); t.dispatchEvent(new Event('scroll')); return 0; }, 0)")?;
    let first = "(() => { const row = document.querySelector('[data-row=R1]'), view = document.getElementById('transcript').getBoundingClientRect(); return {stuck: row.classList.contains('stuck'), unpinned: row.classList.contains('unpinned'), top: Math.round(row.getBoundingClientRect().top - view.top), placed: Math.round(row.getBoundingClientRect().top - row.closest('.turn').getBoundingClientRect().top)}; })()";
    // WebKit's scrolling process can put back the last step's scroll after this one's: each read scrolls again where
    // the step placed the view if it moved, and ends the slide that started, which a hidden window never plays.
    let first_settled = format!("(Math.abs(document.getElementById('transcript').scrollTop - window.__placed) > 1 && window.__showNext(window.__above), {FINISH_MOTION}, {first})");

    page.eval("window.__showNext(-200)")?;
    let pinned = page.until("the first question pinned", first, |state| state["stuck"] == true)?;
    page.eval("window.__showNext(100)")?;
    let midway = page.eval("(() => { const row = document.querySelector('[data-row=R1]'), slide = row.getAnimations()[0]; if (!slide) return null; slide.currentTime = slide.effect.getTiming().duration / 2; return Number(getComputedStyle(row).opacity); })()")?;
    page.eval(FINISH_MOTION)?;
    let crowded = page.until("the first question left in its place", &first_settled, |state| state["unpinned"] == true)?;
    page.eval("window.__showNext(-200)")?;
    page.eval(FINISH_MOTION)?;
    let back = page.until("the first question pinned again", &first_settled, |state| state["stuck"] == true)?;

    check(pinned["top"].as_i64().is_some_and(|top| top.abs() <= 1), format!("alone in view, the first question is {pinned}"))?;
    check(midway.as_f64().is_some_and(|opacity| opacity > 0.0 && opacity < 1.0), format!("halfway off, the first question's opacity is {midway}"))?;
    check(crowded["stuck"] == false && crowded["top"].as_i64().is_some_and(|top| top < 0) && crowded["placed"] == 0, format!("with the next question in view, the first question is {crowded}"))?;
    check(back["unpinned"] == false && back["top"].as_i64().is_some_and(|top| top.abs() <= 1), format!("once the next question left the view, the first question is {back}"))
}

fn shows_a_pinned_question_s_first_line_and_opens_and_shuts_it_on_clicks(page: &Page) -> Result<(), String> {
    let long = (0..LONG_ANSWER_PARAGRAPHS).map(|line| format!("Paragraph {line} of a long answer.")).collect::<Vec<_>>().join("\n\n");
    let second = (0..PINNED_QUESTION_LINES).map(|line| format!("second, line {line}")).collect::<Vec<_>>().join("\n");
    page.show(json!({"rows": [user("R1", "first"), assistant("R2", "short", true), user("R3", &second), assistant("R4", &long, true)]}))?;
    page.eval(&format!("(() => {{ {FINISH_MOTION}; const t = document.getElementById('transcript'); t.scrollTop = t.scrollHeight; t.dispatchEvent(new WheelEvent('wheel', {{deltaY: -1}})); t.scrollTop = t.scrollHeight - t.clientHeight * 3; t.dispatchEvent(new Event('scroll')); return 0; }})()"))?;
    page.until("the question to pin", "Boolean(document.querySelector('[data-row=R3].stuck'))", |stuck| *stuck == true)?;
    let state = "(() => { const bubble = document.querySelector('[data-row=R3] .bubble'), message = bubble.querySelector('.message'), box = bubble.getBoundingClientRect(); return {open: bubble.classList.contains('open'), lines: Math.round(message.clientHeight / parseFloat(getComputedStyle(message).lineHeight)), x: box.x + box.width / 2, y: box.y + box.height / 2}; })()";
    let pinned = page.eval(state)?;
    let click = |at: &Value| input::click_with(&page.webview, at["x"].as_f64().unwrap_or_default(), at["y"].as_f64().unwrap_or_default(), NONE, 1);

    click(&pinned)?;
    page.until("a click to open the question", state, |now| now["open"] == true)?;
    page.eval(FINISH_MOTION)?;
    let opened = page.eval(state)?;
    click(&page.eval(state)?)?;
    page.until("a second click to shut the question", state, |now| now["open"] == false)?;
    page.eval(FINISH_MOTION)?;
    let shut = page.eval(state)?;

    check(pinned["lines"] == 1, format!("the pinned question shows {} lines", pinned["lines"]))?;
    check(opened["lines"].as_i64().is_some_and(|lines| lines > 1), format!("the opened question shows {} lines", opened["lines"]))?;
    check(shut["lines"] == 1, format!("the shut question shows {} lines", shut["lines"]))
}

fn keeps_following_the_answer_as_its_counts_slide_under_a_resting_pointer(page: &Page) -> Result<(), String> {
    let long = (0..LONG_ANSWER_PARAGRAPHS).map(|line| format!("Paragraph {line} of an earlier answer.")).collect::<Vec<_>>().join("\n\n");
    let actions = json!([{"id": "t1", "type": "commandExecution", "command": "ls", "aggregatedOutput": "a\nb\nc\nd\ne\nf", "exitCode": 0, "status": "completed"}]);
    page.show(json!({"rows": [user("R1", "first"), assistant("R2", &long, true), user("R3", "second"), {"id": "R4", "kind": "activity", "items": actions}, assistant("R5", "Starting.", false)]}))?;
    // A hidden window gets no mouse moves: the page is handed the events WebKit makes up at a resting pointer after
    // each scroll, an enter when the header sweeps across it and a leave when the block has gone past it.
    page.eval(&format!("(() => {{ {FINISH_MOTION}; const t = document.getElementById('transcript'); t.scrollTop = t.scrollHeight; t.dispatchEvent(new Event('scroll')); const title = document.querySelector('.trigger.actions'), box = title.getBoundingClientRect(); const at = {{clientX: box.x + 5, clientY: box.y - {POINTER_ABOVE_BLOCK_PX}, metaKey: true}}; const popup = document.getElementById('turn-details'); window.__opened = false; new MutationObserver(() => {{ if (!popup.hidden) window.__opened = true; }}).observe(popup, {{attributes: true}}); document.dispatchEvent(new PointerEvent('pointermove', at)); window.__replay = before => {{ const now = title.getBoundingClientRect(); if (now.top <= at.clientY && before.bottom >= at.clientY) title.dispatchEvent(new PointerEvent('pointerenter', at)); }}; return 0; }})()"))?;

    let mut text = String::from("Starting.");
    for step in 0..STREAM_STEPS {
        for line in 0..STREAM_STEP_LINES {
            text.push_str(&format!("\n\nStreamed line {step}.{line}."));
        }
        let row = full(json!({"rows": [assistant("R5", &text, false)]}))["rows"][0].clone();
        let patch = json!({"type": "patch", "serial": step + 2, "rows": [row]});
        page.eval("(window.__before = document.querySelector('.trigger.actions').getBoundingClientRect().toJSON(), 0)")?;
        page.webview.evaluate_script(&bridge::deliver(&patch)).map_err(|error| error.to_string())?;
        page.until("the streamed line", "document.querySelector('[data-row=R5]').textContent", |drawn| drawn.as_str().is_some_and(|drawn| drawn.contains(&format!("Streamed line {step}."))))?;
        page.eval(&format!("(() => {{ window.__replay(window.__before); {FINISH_MOTION}; document.getElementById('transcript').dispatchEvent(new Event('scroll')); return 0; }})()"))?;
    }
    let state = page.until("the view to settle", "(() => { const t = document.getElementById('transcript'); return {opened: window.__opened, latest: !document.getElementById('latest').hidden, top: Math.round(t.scrollTop), end: Math.round(t.scrollHeight - t.clientHeight)}; })()", |_| true)?;

    check(state["opened"] == false, format!("the popup opened as the count slid under a resting pointer: {state}"))?;
    check(state["latest"] == false && state["top"] == state["end"], format!("the view left the streaming answer: {state}"))
}

/// Grows the last row by a screen with no frame drawn, as a picture loading in a hidden window does, then hands the
/// page a new row; answers how far the view ends above the transcript's end.
const GROW_THEN_DELIVER: &str = "(() => { const t = document.getElementById('transcript'); const tall = document.createElement('div'); tall.style.height = `${t.clientHeight}px`; document.querySelector('[data-row=R4]').append(tall); return 0; })()";
const GAP_TO_END: &str = "(() => { const t = document.getElementById('transcript'); return Math.round(t.scrollHeight - t.scrollTop - t.clientHeight); })()";

fn deliver_new_row(page: &Page) -> Result<Value, String> {
    let patch = json!({"type": "patch", "serial": 2, "rows": [full(json!({"rows": [user("R5", "third")]}))["rows"][0].clone()], "order": ["R1", "R2", "R3", "R4", "R5"]});
    page.webview.evaluate_script(&bridge::deliver(&patch)).map_err(|error| error.to_string())?;
    // Its section is there even where the reader, scrolled far up, does not see it drawn.
    page.until("the new row", "Boolean(document.querySelector('[data-section=R5]'))", |drawn| drawn == &json!(true))?;
    page.eval(GAP_TO_END)
}

fn follows_new_rows_after_the_transcript_grew_in_a_window_drawing_no_frames(page: &Page) -> Result<(), String> {
    let long = (0..LONG_ANSWER_PARAGRAPHS).map(|line| format!("Paragraph {line} of a long answer.")).collect::<Vec<_>>().join("\n\n");
    page.show(json!({"rows": [user("R1", "first"), assistant("R2", "short", true), user("R3", "second"), assistant("R4", &long, true)]}))?;
    page.eval(&format!("(() => {{ {FINISH_MOTION}; const t = document.getElementById('transcript'); t.scrollTop = t.scrollHeight; t.dispatchEvent(new Event('scroll')); return 0; }})()"))?;
    page.eval(GROW_THEN_DELIVER)?;
    page.eval("(document.getElementById('transcript').dispatchEvent(new Event('scroll')), 0)")?;

    let gap = deliver_new_row(page)?;

    check(gap.as_f64().is_some_and(|gap| gap < 2.0), format!("the view stopped {gap} px above the end"))
}

fn stays_where_the_reader_scrolled_up_as_new_rows_arrive(page: &Page) -> Result<(), String> {
    let long = (0..LONG_ANSWER_PARAGRAPHS).map(|line| format!("Paragraph {line} of a long answer.")).collect::<Vec<_>>().join("\n\n");
    page.show(json!({"rows": [user("R1", "first"), assistant("R2", "short", true), user("R3", "second"), assistant("R4", &long, true)]}))?;
    page.eval(&format!("(() => {{ {FINISH_MOTION}; const t = document.getElementById('transcript'); t.scrollTop = t.scrollHeight; t.dispatchEvent(new WheelEvent('wheel', {{deltaY: -1}})); t.scrollTop = t.scrollHeight - t.clientHeight * 3; t.dispatchEvent(new Event('scroll')); return 0; }})()"))?;

    let gap = deliver_new_row(page)?;

    check(gap.as_f64().is_some_and(|gap| gap > 2.0), "a new row pulled the reader back to the end")
}

fn hides_back_to_latest_once_the_thread_no_longer_scrolls(page: &Page) -> Result<(), String> {
    let long = (0..LONG_ANSWER_PARAGRAPHS).map(|line| format!("Paragraph {line} of a long answer.")).collect::<Vec<_>>().join("\n\n");
    page.show(json!({"rows": [user("R1", "first"), assistant("R2", &long, true)]}))?;
    page.eval(&format!("(() => {{ {FINISH_MOTION}; const t = document.getElementById('transcript'); t.scrollTop = t.scrollHeight; t.dispatchEvent(new WheelEvent('wheel', {{deltaY: -1}})); t.scrollTop = t.scrollHeight - t.clientHeight * 3; t.dispatchEvent(new Event('scroll')); return 0; }})()"))?;
    page.until("Back to latest", "!document.getElementById('latest').hidden", |shown| shown == &json!(true))?;

    page.show(json!({"rows": [user("R1", "first"), assistant("R2", "short", true)]}))?;

    let state = page.eval("(() => { const t = document.getElementById('transcript'); return {latest: !document.getElementById('latest').hidden, room: t.scrollHeight - t.clientHeight}; })()")?;
    check(state["latest"] == false, format!("Back to latest stayed up over a thread with nothing below: {state}"))
}

fn streams_into_a_thread_of_five_thousand_rows_touching_only_its_row(page: &Page) -> Result<(), String> {
    let mut rows = Vec::new();
    for section in 0..LONG_THREAD_SECTIONS {
        rows.push(user(&format!("U{section}"), &format!("question {section}")));
        rows.push(json!({"id": format!("T{section}"), "kind": "activity", "items": [{"id": format!("T{section}c"), "type": "commandExecution", "command": "ls", "aggregatedOutput": "a", "status": "completed"}]}));
        rows.push(assistant(&format!("N{section}"), "a note with **bold** text", false));
        rows.push(assistant(&format!("A{section}"), "the final answer, with a [link](https://example.com).", true));
    }
    page.show(json!({"rows": rows}))?;
    let last = format!("A{}", LONG_THREAD_SECTIONS - 1);

    let touched = page.eval(&format!("(() => {{ const watch = new MutationObserver(() => {{}}); watch.observe(document.getElementById('rows'), {{subtree: true, childList: true, attributes: true, characterData: true}}); vcx.receive({{type: 'patch', serial: 2, rows: [{{id: '{last}', kind: 'assistant', items: [{{id: '{last}a', type: 'agentMessage', provider: 'Claude', html: '<p>streamed</p>', endedTurn: true}}]}}]}}); const own = document.querySelector('[data-row={last}]'); const outside = watch.takeRecords().filter(record => !own.contains(record.target)).map(record => record.target.className || record.target.nodeName); watch.disconnect(); return outside.slice(0, 5); }})()"))?;
    let drawn = page.eval(&format!("({{rows: document.querySelectorAll('#rows .row').length, text: document.querySelector('[data-row={last}] .prose').textContent}})"))?;

    check(drawn["rows"].as_u64().is_some_and(|rows| rows > 0 && rows < DRAWN_ROWS_CAP) && drawn["text"] == "streamed", format!("the thread reads {drawn}: only the sections near the view are drawn"))?;
    check(touched == json!([]), format!("a streamed patch also rewrote {touched}: each of the {} rows is laid out again", LONG_THREAD_SECTIONS * 3))
}

fn keeps_the_drawn_rows_when_a_reconnect_sends_the_whole_session_again(page: &Page) -> Result<(), String> {
    page.show(json!({"rows": [user("K1", "first"), assistant("K2", "an answer", true), user("K3", "dropped")]}))?;
    page.eval(FINISH_MOTION)?;
    page.eval("document.querySelector('[data-row=K1]').kept = true")?;

    page.webview.evaluate_script(&bridge::deliver(&full(json!({"rows": [user("K1", "first"), assistant("K2", "an answer, edited", true)]})))).map_err(|error| error.to_string())?;
    let drawn = page.until("the second full to draw", "document.querySelector('[data-row=K2] .prose')?.textContent.trim() ?? ''", |text| text == "an answer, edited")?;
    let kept = page.eval("({kept: document.querySelector('[data-row=K1]').kept === true, fading: document.querySelector('[data-row=K1]').getAnimations().length, rows: [...document.querySelectorAll('#rows .row')].map(row => row.dataset.row)})")?;

    check(drawn == "an answer, edited", format!("the edited row reads {drawn}"))?;
    check(kept == json!({"kept": true, "fading": 0, "rows": ["K1", "K2"]}), format!("after the second full the transcript reads {kept}: a reconnect fades it in again"))
}

/// A thread many screens tall: section 0 has a work block, `needle` is in the answer A3 and in the question U150.
fn far_thread() -> Value {
    let mut rows = Vec::new();
    for section in 0..FAR_THREAD_SECTIONS {
        let question = if section == 150 { "a question with a needle".to_owned() } else { format!("question {section}") };
        rows.push(user(&format!("U{section}"), &question));
        if section == 0 {
            rows.push(json!({"id": "T0", "kind": "activity", "items": [{"id": "T0c", "type": "commandExecution", "command": "ls", "aggregatedOutput": "a", "exitCode": 0, "status": "completed"}]}));
        }
        let answer = if section == 3 { "The needle is here.\n\nA second paragraph.".to_owned() } else { format!("Answer {section}, first paragraph.\n\nAnswer {section}, second paragraph.") };
        rows.push(assistant(&format!("A{section}"), &answer, true));
    }
    json!({"rows": rows})
}

const SCROLL_TO_TOP: &str = "(() => { const t = document.getElementById('transcript'); t.dispatchEvent(new WheelEvent('wheel', {deltaY: -1})); t.scrollTop = 0; t.dispatchEvent(new Event('scroll')); return 0; })()";

fn draws_only_the_sections_near_the_view_and_far_ones_once_scrolled_to(page: &Page) -> Result<(), String> {
    page.show(far_thread())?;
    let drawn = "(() => { const t = document.getElementById('transcript'); const top = id => { const row = document.querySelector(`[data-row=${id}]`); return row ? Math.round(row.getBoundingClientRect().top - t.getBoundingClientRect().top) : null; }; return {rows: document.querySelectorAll('#rows .row').length, first: top('U0'), last: top('A199'), latest: !document.getElementById('latest').hidden, gap: Math.round(t.scrollHeight - t.scrollTop - t.clientHeight)}; })()";
    let at_end = page.eval(drawn)?;

    // Scrolled up past what was drawn, the row in the middle of the view stays where it was as the sections above
    // it are drawn at their real height.
    let held = page.eval(&format!("(() => {{ const t = document.getElementById('transcript'); t.dispatchEvent(new WheelEvent('wheel', {{deltaY: -1}})); t.scrollTop -= t.clientHeight * {SCROLL_UP_SCREENS}; const view = t.getBoundingClientRect(), middle = view.top + view.height / 2; const row = [...document.querySelectorAll('#rows [data-row]')].find(node => node.getBoundingClientRect().bottom > middle); const before = row.getBoundingClientRect().top; t.dispatchEvent(new Event('scroll')); return {{row: row.dataset.row, moved: Math.round(row.getBoundingClientRect().top - before), connected: row.isConnected}}; }})()"))?;

    page.eval(SCROLL_TO_TOP)?;
    let at_top = page.until("the first section", drawn, |state| state["first"].is_number())?;
    page.click("[data-section=U0] .trigger.actions")?;
    page.eval(FINISH_MOTION)?;
    let popup = page.eval("document.querySelectorAll('#turn-details .work .action').length")?;
    page.eval(&format!("(document.dispatchEvent(new KeyboardEvent('keydown', {{key: 'Escape', bubbles: true, cancelable: true}})), {FINISH_MOTION})"))?;
    page.until("the popup to close", "document.getElementById('turn-details').hidden", |hidden| hidden == true)?;
    page.click("#latest")?;
    let back = page.until("the end", drawn, |state| state["last"].is_number() && state["gap"].as_i64().is_some_and(|gap| gap < 2))?;
    page.eval(SCROLL_TO_TOP)?;
    page.until("the first section again", "document.querySelector('[data-section=U0] .trigger.actions') !== null", |drawn| drawn == true)?;
    page.click("[data-section=U0] .trigger.actions")?;
    page.eval(FINISH_MOTION)?;
    let reopened = page.eval("document.querySelectorAll('#turn-details .work .action').length")?;

    check(at_end["first"].is_null() && at_end["last"].is_number() && at_end["rows"].as_u64().is_some_and(|rows| rows < DRAWN_ROWS_CAP), format!("at the end the page drew {at_end}"))?;
    check(held["connected"] == true && held["moved"] == 0, format!("scrolling up moved the row in view: {held}"))?;
    check(at_top["first"].as_i64().is_some_and(|top| (0..=60).contains(&top)) && at_top["last"].is_null() && at_top["latest"] == true, format!("at the top the page drew {at_top}"))?;
    check(back["first"].is_null(), format!("Back to latest left the top drawn: {back}"))?;
    check(popup == 1 && reopened == 1, format!("the popup showed {popup} action, then {reopened} once the section was drawn again"))
}

fn finds_a_match_in_a_section_far_from_the_view_and_lands_on_it(page: &Page) -> Result<(), String> {
    page.show(far_thread())?;
    let undrawn = page.eval("[...['A3', 'U150']].filter(id => document.querySelector(`[data-row=${id}]`))")?;
    let landed = "(() => { const t = document.getElementById('transcript').getBoundingClientRect(), current = CSS.highlights.get('vcx-find-current'); const range = current && [...current][0]; if (!range) return null; const box = range.getBoundingClientRect(); return {row: range.startContainer.parentElement.closest('[data-row]').dataset.row, inside: box.top >= t.top && box.bottom <= t.bottom, count: document.getElementById('find-count').textContent}; })()";

    page.find()?;
    page.type_text("NEEDLE")?;
    let first = page.until("the first match in view", landed, |state| state["count"] == "1 of 2" && state["inside"] == true)?;
    page.press(Key::Return, NONE)?;
    let second = page.until("the second match in view", landed, |state| state["row"] == "U150" && state["inside"] == true)?;
    page.press(Key::Escape, NONE)?;

    check(undrawn == json!([]), format!("{undrawn} were drawn at the end of the thread"))?;
    check(first == json!({"row": "A3", "inside": true, "count": "1 of 2"}), format!("the first match is {first}"))?;
    check(second == json!({"row": "U150", "inside": true, "count": "2 of 2"}), format!("the second match is {second}"))
}

type Test = fn(&Page) -> Result<(), String>;

const TESTS: [(&str, Test); 51] = [
    ("leaves_the_answer_in_place_when_the_question_s_hook_arrives_mid_turn", leaves_the_answer_in_place_when_the_question_s_hook_arrives_mid_turn),
    ("streams_the_first_chunk_in_the_chat_before_any_tool_starts", streams_the_first_chunk_in_the_chat_before_any_tool_starts),
    ("keeps_the_actions_on_the_left_of_the_hooks_and_above_them_in_the_popup", keeps_the_actions_on_the_left_of_the_hooks_and_above_them_in_the_popup),
    ("counts_the_hooks_of_a_question_under_its_bubble_and_opens_what_each_said", counts_the_hooks_of_a_question_under_its_bubble_and_opens_what_each_said),
    ("draws_only_the_sections_near_the_view_and_far_ones_once_scrolled_to", draws_only_the_sections_near_the_view_and_far_ones_once_scrolled_to),
    ("finds_a_match_in_a_section_far_from_the_view_and_lands_on_it", finds_a_match_in_a_section_far_from_the_view_and_lands_on_it),
    ("keeps_the_drawn_rows_when_a_reconnect_sends_the_whole_session_again", keeps_the_drawn_rows_when_a_reconnect_sends_the_whole_session_again),
    ("steps_with_the_find_arrows_and_closes_with_its_button", steps_with_the_find_arrows_and_closes_with_its_button),
    ("opens_and_shuts_another_agent_s_long_message_on_clicks_with_no_arrow", opens_and_shuts_another_agent_s_long_message_on_clicks_with_no_arrow),
    ("opens_a_long_question_whole_in_its_place_with_no_scroll_inside_it", opens_a_long_question_whole_in_its_place_with_no_scroll_inside_it),
    ("keeps_the_question_he_sent_last_whole_and_folds_it_once_another_follows", keeps_the_question_he_sent_last_whole_and_folds_it_once_another_follows),
    ("leaves_no_hole_under_a_long_message_opened_in_its_place_then_shut_while_pinned", leaves_no_hole_under_a_long_message_opened_in_its_place_then_shut_while_pinned),
    ("pins_a_short_question_whole_with_no_gap_under_its_bubble", pins_a_short_question_whole_with_no_gap_under_its_bubble),
    ("folds_a_question_made_long_by_its_paste", folds_a_question_made_long_by_its_paste),
    ("shows_no_tooltip_anywhere_in_the_conversation", shows_no_tooltip_anywhere_in_the_conversation),
    ("shows_a_local_picture_of_an_answer_at_half_the_chat_width_and_enlarges_it", shows_a_local_picture_of_an_answer_at_half_the_chat_width_and_enlarges_it),
    ("shows_a_pasted_picture_served_by_the_core_and_previews_it", shows_a_pasted_picture_served_by_the_core_and_previews_it),
    ("draws_a_waiting_prompt_and_a_message_from_another_window", draws_a_waiting_prompt_and_a_message_from_another_window),
    ("shows_only_what_he_typed_without_the_draft_notes_vcx_put_ahead_of_it", shows_only_what_he_typed_without_the_draft_notes_vcx_put_ahead_of_it),
    ("answers_a_question_card_by_click_and_by_number", answers_a_question_card_by_click_and_by_number),
    ("cancels_a_question_with_no_answer", cancels_a_question_with_no_answer),
    ("keeps_an_answered_question_in_the_chat_where_he_answered_it", keeps_an_answered_question_in_the_chat_where_he_answered_it),
    ("keeps_thoughts_in_the_chat_above_the_answer_being_written_with_its_bands", keeps_thoughts_in_the_chat_above_the_answer_being_written_with_its_bands),
    ("shows_only_the_newest_of_the_answers_he_did_not_reply_to", shows_only_the_newest_of_the_answers_he_did_not_reply_to),
    ("draws_a_debate_round_with_each_model_in_its_colour", draws_a_debate_round_with_each_model_in_its_colour),
    ("folds_a_sections_actions_into_one_block_with_each_actions_detail", folds_a_sections_actions_into_one_block_with_each_actions_detail),
    ("times_the_prompt_beside_its_actions_opens_them_in_a_popup_and_shuts_it_on_escape", times_the_prompt_beside_its_actions_opens_them_in_a_popup_and_shuts_it_on_escape),
    ("holds_the_actions_back_until_the_turn_ends", holds_the_actions_back_until_the_turn_ends),
    ("opens_a_count_on_click_or_with_command_held_over_it", opens_a_count_on_click_or_with_command_held_over_it),
    ("draws_a_notice_with_its_log_and_messages_between_sessions", draws_a_notice_with_its_log_and_messages_between_sessions),
    ("asks_for_the_window_of_the_session_a_message_came_from", asks_for_the_window_of_the_session_a_message_came_from),
    ("finds_in_questions_and_answers_ignoring_case_and_accents", finds_in_questions_and_answers_ignoring_case_and_accents),
    ("clears_the_earlier_matches_as_the_search_narrows_and_closes", clears_the_earlier_matches_as_the_search_narrows_and_closes),
    ("steps_through_the_matches_with_up_and_down_in_the_find_field", steps_through_the_matches_with_up_and_down_in_the_find_field),
    ("tells_no_match_and_keeps_its_matches_as_rows_arrive", tells_no_match_and_keeps_its_matches_as_rows_arrive),
    ("greys_out_the_find_arrows_while_nothing_matches", greys_out_the_find_arrows_while_nothing_matches),
    ("hands_each_link_to_the_core_which_opens_only_what_is_safe", hands_each_link_to_the_core_which_opens_only_what_is_safe),
    ("copies_a_code_block_through_the_core_and_shows_it_was_copied", copies_a_code_block_through_the_core_and_shows_it_was_copied),
    ("clears_a_code_blocks_copied_mark_once_the_pointer_leaves_it", clears_a_code_blocks_copied_mark_once_the_pointer_leaves_it),
    ("copies_the_previewed_picture_on_a_click_and_shows_it_was_copied", copies_the_previewed_picture_on_a_click_and_shows_it_was_copied),
    ("copies_a_cell_on_command_click_and_its_row_on_command_double_click", copies_a_cell_on_command_click_and_its_row_on_command_double_click),
    ("scrolls_a_wide_table_sideways_keeping_its_short_columns_whole", scrolls_a_wide_table_sideways_keeping_its_short_columns_whole),
    ("keeps_a_chart_frame_in_place_while_its_answer_streams", keeps_a_chart_frame_in_place_while_its_answer_streams),
    ("keeps_the_question_on_top_of_its_exchange_and_offers_the_way_back", keeps_the_question_on_top_of_its_exchange_and_offers_the_way_back),
    ("unpins_the_question_while_the_next_question_is_in_view", unpins_the_question_while_the_next_question_is_in_view),
    ("shows_a_pinned_question_s_first_line_and_opens_and_shuts_it_on_clicks", shows_a_pinned_question_s_first_line_and_opens_and_shuts_it_on_clicks),
    ("keeps_following_the_answer_as_its_counts_slide_under_a_resting_pointer", keeps_following_the_answer_as_its_counts_slide_under_a_resting_pointer),
    ("follows_new_rows_after_the_transcript_grew_in_a_window_drawing_no_frames", follows_new_rows_after_the_transcript_grew_in_a_window_drawing_no_frames),
    ("stays_where_the_reader_scrolled_up_as_new_rows_arrive", stays_where_the_reader_scrolled_up_as_new_rows_arrive),
    ("hides_back_to_latest_once_the_thread_no_longer_scrolls", hides_back_to_latest_once_the_thread_no_longer_scrolls),
    ("streams_into_a_thread_of_five_thousand_rows_touching_only_its_row", streams_into_a_thread_of_five_thousand_rows_touching_only_its_row),
];

fn main() -> ExitCode {
    MainThreadMarker::new().expect("the transcript test runs on the main thread");
    let event_loop = EventLoopBuilder::new().build();
    let page = Page::open(&event_loop);
    let filter: Vec<String> = std::env::args().skip(1).filter(|argument| !argument.starts_with('-')).collect();
    let mut failed = 0;
    for (name, test) in TESTS {
        if !filter.is_empty() && !filter.iter().any(|wanted| name.contains(wanted.as_str())) {
            continue;
        }
        match page.reload().and_then(|()| test(&page)) {
            Ok(()) => println!("test {name} ... ok"),
            Err(problem) => {
                failed += 1;
                println!("test {name} ... FAILED: {problem}");
            }
        }
    }
    if failed == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
