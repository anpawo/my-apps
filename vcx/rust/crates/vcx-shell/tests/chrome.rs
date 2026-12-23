//! The window's chrome (session panel, status line, status bar and its popovers, permission prompt, task bar, notices,
//! title) in a window that is never shown, fed the session state the core builds with `vcx-model` and clicked with
//! real `NSEvent`s.
//! Its own `main` on the main thread: AppKit and WebKit live there, and the test harness runs tests elsewhere.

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

use objc2_app_kit::NSEventModifierFlags;
use objc2_foundation::{MainThreadMarker, NSDate, NSRunLoop};
use serde_json::{Value, json};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tao::dpi::LogicalSize;
use tao::event_loop::{EventLoop, EventLoopBuilder};
use tao::window::{Window, WindowBuilder};
use vcx_config::provider::{Provider, Subagents};
use vcx_config::each_provider;
use vcx_model::{SessionState, view};
use wry::{BackgroundThrottlingPolicy, WebView, WebViewBuilder};

/// The size the app opens a window at: the task bar and the column both fit.
const WINDOW_SIZE: LogicalSize<f64> = LogicalSize { width: 980.0, height: 720.0 };
const WAIT: Duration = Duration::from_secs(30);
const SPIN: f64 = 0.005;
const LONG_THOUGHT_REPEATS: usize = 40;
/// A fixed moment for the page's clock, so the elapsed time of a turn is read, not raced.
const TURN_START_MS: u64 = 1_800_000_000_000;
const SEVENTY_FIVE_SECONDS_MS: u64 = 75_000;
const APPROVAL: &str = "item/commandExecution/requestApproval";

struct Page {
    webview: WebView,
    posts: Arc<Mutex<Vec<Value>>>,
    serial: Cell<u64>,
    _window: Window,
}

fn spin() {
    NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(SPIN));
}

fn repo(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(relative)
}

impl Page {
    fn open(event_loop: &EventLoop<()>) -> Page {
        let window = WindowBuilder::new().with_title("VCX chrome test").with_inner_size(WINDOW_SIZE).with_visible(false).build(event_loop).unwrap();
        let (store, problem) = template::Store::open(Some(&repo("template")));
        assert!(problem.is_none(), "{problem:?}");
        let posts = Arc::new(Mutex::new(Vec::new()));
        let received = posts.clone();
        let webview = WebViewBuilder::new()
            .with_custom_protocol(template::SCHEME.into(), move |_, request| store.respond(request.uri().host(), request.uri().path()))
            .with_ipc_handler(move |request| received.lock().unwrap().push(serde_json::from_str(request.body()).unwrap_or(Value::Null)))
            .with_background_throttling(BackgroundThrottlingPolicy::Disabled)
            // Its own storage, kept in memory: runs at once (two sessions testing) would otherwise share what the page stores.
            .with_incognito(true)
            .with_initialization_script(releases::COUNT)
            .with_url(template::HOME)
            .build(&window)
            .unwrap();
        Page { webview, posts, serial: 0.into(), _window: window }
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

    /// Ends every animation running: a hidden window draws no frames, so none would end on its own.
    fn settle(&self) -> Result<(), String> {
        self.eval("document.getAnimations().forEach(motion => { try { motion.finish(); } catch { /* an endless one */ } })").map(drop)
    }

    /// Types `text` into the field `selector` finds, as a keystroke would leave it.
    fn type_into(&self, selector: &str, text: &str) -> Result<(), String> {
        self.eval(&format!("(() => {{ const field = document.querySelector({selector:?}); field.value = {text:?}; field.dispatchEvent(new Event('input')); }})()")).map(drop)
    }

    /// Waits for `script` to evaluate to `expected`: a pill swaps its word in after its fade.
    fn until(&self, script: &str, expected: Value) -> Result<(), String> {
        self.wait(script, |page| page.eval(script).is_ok_and(|value| value == expected))
    }

    /// Runs `script` in the page and gives back what it evaluates to, as JSON.
    fn eval(&self, script: &str) -> Result<Value, String> {
        let result = Arc::new(Mutex::new(None));
        let slot = result.clone();
        self.webview.evaluate_script_with_callback(&format!("JSON.stringify(({script}))"), move |value| *slot.lock().unwrap() = Some(value)).map_err(|error| error.to_string())?;
        self.wait(script, |_| result.lock().unwrap().is_some())?;
        let text = result.lock().unwrap().take().unwrap();
        if text.is_empty() {
            return Ok(Value::Null);
        }
        let inner: Value = serde_json::from_str(&text).map_err(|error| format!("{script}: {error}: {text}"))?;
        match inner {
            Value::String(json) => serde_json::from_str(&json).map_err(|error| format!("{script}: {error}: {json}")),
            other => Ok(other),
        }
    }

    fn dump(&self) -> Result<Value, String> {
        self.eval("window.vcxChrome.dump()")
    }

    fn posted(&self, kind: &str) -> Vec<Value> {
        self.posts.lock().unwrap().iter().filter(|post| post["type"] == kind).cloned().collect()
    }

    fn reload(&self) -> Result<(), String> {
        self.posts.lock().unwrap().clear();
        self.webview.load_url(template::HOME).map_err(|error| error.to_string())?;
        self.wait("the page to report ready", |page| !page.posted("ready").is_empty())
    }

    /// Hands the page a message as the core does: `vcx.receive`, numbered.
    fn deliver(&self, mut message: Value) -> Result<(), String> {
        self.serial.set(self.serial.get() + 1);
        message["serial"] = json!(self.serial.get());
        self.webview.evaluate_script(&format!("window.vcx.receive({message})")).map_err(|error| error.to_string())
    }

    /// The session's full state, built by `vcx-model` from a worker snapshot as the core builds it.
    fn show(&self, snapshot: &Value) -> Result<SessionState, String> {
        let state = SessionState::from_snapshot(snapshot.as_object().ok_or("a snapshot is an object")?);
        let mut message = view::full(&state);
        message["type"] = json!("full");
        self.deliver(message)?;
        Ok(state)
    }

    fn patch(&self, state: &mut SessionState, patch: Value) -> Result<(), String> {
        let changes = state.apply_patch(patch.as_object().ok_or("a patch is an object")?);
        let mut message = view::patch(state, &changes);
        message["type"] = json!("patch");
        self.deliver(message)
    }

    /// A real mouse click in the middle of the element `selector` finds, once the page's motion has ended: a hidden
    /// window draws no frames, so an animation (the task bar growing to its cards) would otherwise never end.
    fn click(&self, selector: &str) -> Result<(), String> {
        self.click_made(selector, input::now())
    }

    /// The same click, dated `timestamp` by AppKit.
    fn click_made(&self, selector: &str, timestamp: f64) -> Result<(), String> {
        self.settle()?;
        let script = format!("(() => {{ const node = document.querySelector({selector:?}); if (node.closest('#chips')) node.scrollIntoView({{block: 'nearest', inline: 'nearest', behavior: 'instant'}}); const r = node.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; }})()");
        let point = self.eval(&script)?;
        let (x, y) = (point[0].as_f64().ok_or(format!("{selector} is not on the page"))?, point[1].as_f64().unwrap_or_default());
        self.handled(|| input::click_at(&self.webview, x, y, NSEventModifierFlags::empty(), 1, timestamp))
    }

    /// Presses `key` and waits for the page to have heard it. The window sends keys to its first responder, which a
    /// click on a hidden window does not always make the web view.
    fn press(&self, key: input::Key, modifiers: NSEventModifierFlags) -> Result<(), String> {
        input::focus(&self.webview)?;
        self.handled(|| input::press(&self.webview, key, modifiers))
    }

    /// Sends a click or a key with `send` and returns once the page has run its handlers.
    fn handled(&self, send: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let before = self.eval(releases::READ)?;
        send()?;
        self.wait("the page to handle the input", |page| page.eval(releases::READ).is_ok_and(|now| now != before))
    }

    /// Clicks a status-bar chip for real and waits for the popover it opens.
    fn open_popover(&self, kind: &str, popover: &str) -> Result<(), String> {
        self.click(&format!("[data-chip={kind}]"))?;
        let deadline = Instant::now() + WAIT;
        while self.eval("window.vcxChrome.dump().popover?.kind ?? null")? != json!(popover) {
            if Instant::now() > deadline {
                return Err(format!("the {kind} chip opened no {popover} popover"));
            }
            spin();
        }
        Ok(())
    }

    fn wait_post(&self, kind: &str) -> Result<Value, String> {
        self.wait(&format!("a {kind} post"), |page| !page.posted(kind).is_empty())?;
        Ok(self.posted(kind).last().cloned().unwrap_or_default())
    }
}

fn check(condition: bool, what: impl Into<String>) -> Result<(), String> {
    if condition { Ok(()) } else { Err(what.into()) }
}

fn same(found: &Value, expected: Value, what: &str) -> Result<(), String> {
    check(*found == expected, format!("{what}: expected {expected}, the page has {found}"))
}

fn demo() -> Result<Value, String> {
    let text = std::fs::read_to_string(repo("fixtures/demo_state.json")).map_err(|error| error.to_string())?;
    serde_json::from_str(&text).map_err(|error| error.to_string())
}

fn chip<'a>(dump: &'a Value, kind: &str) -> &'a Value {
    dump["chips"].as_array().and_then(|chips| chips.iter().find(|chip| chip["kind"] == kind)).map_or(&Value::Null, |chip| &chip["text"])
}

fn kinds(dump: &Value) -> Value {
    json!(dump["chips"].as_array().into_iter().flatten().map(|chip| chip["kind"].clone()).collect::<Vec<_>>())
}

fn shows_ready_and_the_status_bar_of_a_connected_session(page: &Page) -> Result<(), String> {
    let snapshot = demo()?;

    page.show(&snapshot)?;

    let dump = page.dump()?;
    same(&dump["status"], json!("Ready"), "the status")?;
    same(&dump["tone"], json!("ready"), "the dot")?;
    same(&kinds(&dump), json!(["settings", "directory", "model", "mode", "tokens", "repo"]), "the chips")?;
    same(chip(&dump, "directory"), json!("~/projects/vcx"), "the directory")?;
    same(chip(&dump, "model"), json!("Fable 5.2 - high"), "the model and effort")?;
    same(chip(&dump, "mode"), json!("ask"), "the mode")?;
    same(chip(&dump, "tokens"), json!("42K tokens"), "the consumed tokens")?;
    same(chip(&dump, "repo"), json!("@main"), "the repository")?;
    same(&dump["chips"][1]["color"], json!("rgb(71 92 179)"), "the directory's colour")
}

fn wraps_the_status_bar_when_the_window_is_narrow(page: &Page) -> Result<(), String> {
    const WIDE_WINDOW_WIDTH: f64 = 1400.0;
    const LAYOUT: &str = "(() => {
        const bar = document.getElementById('chips');
        const chips = [...bar.querySelectorAll('[data-chip]')];
        const rows = new Set(chips.map(chip => chip.offsetTop)).size;
        return { rows, fits: bar.scrollWidth <= bar.clientWidth };
    })()";
    page.show(&demo()?)?;
    page.deliver(json!({"type": "progress", "label": "Building", "detail": "45%", "fraction": 0.45}))?;
    page.settle()?;

    let narrow = page.eval(LAYOUT)?;
    page._window.set_inner_size(LogicalSize::new(WIDE_WINDOW_WIDTH, WINDOW_SIZE.height));
    let wide = page.until("innerWidth", json!(WIDE_WINDOW_WIDTH as i32)).and_then(|()| page.eval(LAYOUT));
    page._window.set_inner_size(WINDOW_SIZE);
    page.until("innerWidth", json!(WINDOW_SIZE.width as i32))?;

    same(&narrow, json!({"rows": 2, "fits": true}), "the narrow status bar")?;
    same(&wide?, json!({"rows": 1, "fits": true}), "the wide status bar")
}

fn moves_a_chip_up_to_the_first_row_it_fits_and_separates_only_chips_of_a_row(page: &Page) -> Result<(), String> {
    const LONG_BRANCH: &str = "feat/a-branch-name-long-enough-to-wrap-on-its-own-row-of-the-status-bar";
    // The bar holds every chip but the branch, so the pull request after it fits beside the others.
    const NARROW: &str = "(() => {
        const bar = document.getElementById('chips'), style = getComputedStyle(bar);
        const live = [...bar.children].filter(node => !node.dataset.ghost);
        const others = live.filter(node => node.dataset.chip && node.dataset.chip !== 'repo');
        const sep = live.find(node => node.classList.contains('sep')).getBoundingClientRect().width;
        const width = others.reduce((sum, node) => sum + node.getBoundingClientRect().width + sep, -sep)
            + (others.length - 1) * 2 * parseFloat(style.columnGap);
        bar.style.width = `${Math.ceil(width + parseFloat(style.paddingLeft) + parseFloat(style.paddingRight))}px`;
    })()";
    const LAYOUT: &str = "(() => {
        const bar = document.getElementById('chips'), live = [...bar.children].filter(node => !node.dataset.ghost);
        const row = node => node.offsetTop + node.offsetHeight / 2;
        const chips = live.filter(node => node.dataset.chip);
        const sameRow = (a, b) => Math.abs(row(a) - row(b)) < 4;
        const between = live.filter(node => node.classList.contains('sep') && !node.hidden).every(sep =>
            chips.some(chip => sameRow(chip, sep) && chip.offsetLeft < sep.offsetLeft) && chips.some(chip => sameRow(chip, sep) && chip.offsetLeft > sep.offsetLeft));
        const firstRow = chips.filter(chip => sameRow(chip, chips[0])).sort((a, b) => a.offsetLeft - b.offsetLeft).map(chip => chip.dataset.chip);
        const result = { firstRow, between, fits: bar.scrollWidth <= bar.clientWidth };
        bar.style.width = '';
        return result;
    })()";
    let mut snapshot = demo()?;
    snapshot["branch"] = json!(LONG_BRANCH);
    snapshot["pullRequest"] = json!("PRs: 2 to review");
    let mut state = page.show(&snapshot)?;
    page.settle()?;
    page.eval(NARROW)?;
    page.patch(&mut state, json!({"meta": {"contextUsed": 9}}))?;

    let layout = page.eval(LAYOUT)?;

    same(&layout, json!({"firstRow": ["settings", "directory", "model", "mode", "tokens", "pullRequest"], "between": true, "fits": true}), "the packed status bar")
}

fn hides_the_mode_in_bypass_and_the_branch_outside_a_repository(page: &Page) -> Result<(), String> {
    let mut state = page.show(&demo()?)?;

    page.patch(&mut state, json!({"meta": {"activeMode": "bypass", "branch": ""}}))?;

    same(&kinds(&page.dump()?), json!(["settings", "directory", "model", "tokens"]), "the remaining chips")?;
    same(&page.eval("document.querySelectorAll('#chips .sep').length")?, json!(2), "the remaining separators")
}

fn updating_tokens_keeps_the_status_bar_height(page: &Page) -> Result<(), String> {
    let mut snapshot = demo()?;
    snapshot["contextUsed"] = json!(100000);
    let mut state = page.show(&snapshot)?;
    let height = "document.getElementById('chips').offsetHeight";
    page.eval("(() => {
        const bar = document.getElementById('chips');
        const style = getComputedStyle(bar);
        for (const sep of bar.querySelectorAll('.sep')) sep.hidden = false;
        const children = [...bar.children];
        const width = children.reduce((sum, node) => sum + node.getBoundingClientRect().width, 0);
        bar.style.width = `${Math.ceil(width + (children.length - 1) * parseFloat(style.columnGap) + parseFloat(style.paddingLeft) + parseFloat(style.paddingRight))}px`;
    })()")?;
    page.patch(&mut state, json!({"meta": {"contextUsed": 9}}))?;
    let before = page.eval(height)?;

    page.patch(&mut state, json!({"meta": {"contextUsed": 100000}}))?;
    same(chip(&page.dump()?, "tokens"), json!("100K tokens"), "the new count without a transition delay")?;
    page.settle()?;

    same(&page.eval(height)?, before, "the status bar height after the token count grows")
}

fn keeps_pills_the_same_height_with_long_labels_and_progress(page: &Page) -> Result<(), String> {
    let mut snapshot = demo()?;
    snapshot["cwd"] = json!(format!("/tmp/{}", "long project folder/".repeat(LONG_THOUGHT_REPEATS)));
    snapshot["usageLoading"] = json!(true);
    page.show(&snapshot)?;
    page.deliver(json!({"type": "progress", "label": "Building", "detail": "45%", "fraction": 0.45}))?;

    let pills = page.eval("(() => {
        const chips = [...document.querySelectorAll('footer [data-chip]')];
        const label = chips.find(chip => chip.dataset.chip === 'directory').firstElementChild;
        return { heights: [...new Set(chips.map(chip => chip.offsetHeight))],
            clipped: label.scrollWidth > label.clientWidth, overflow: getComputedStyle(label).textOverflow };
    })()")?;

    same(&pills, json!({"heights": [23], "clipped": true, "overflow": "ellipsis"}), "single-line pills with equal height")
}

fn shows_no_tooltip_on_the_chips_or_the_sidebar(page: &Page) -> Result<(), String> {
    let mut snapshot = demo()?;
    snapshot["usage"] = json!("42% · 2h");
    snapshot["repositoryChanges"] = json!(["M src/main.rs", "?? notes.txt"]);
    snapshot["pullRequest"] = json!("#12");
    snapshot["pullRequestURL"] = json!("https://github.com/demo/vcx/pull/12");

    page.show(&snapshot)?;

    let titled = page.eval("[...document.querySelectorAll('[title]')].map(node => node.outerHTML.slice(0, 80))")?;
    same(&titled, json!([]), "the elements with a tooltip")
}

fn moves_the_weekly_reset_to_the_usage_tooltip(page: &Page) -> Result<(), String> {
    let mut snapshot = demo()?;
    snapshot["usage"] = json!("63% wk - reset Thu 17h26 - 18% usage - reset 2h50m");
    let mut state = page.show(&snapshot)?;
    let title = "document.querySelector('[data-chip=usage]').getAttribute('title')";

    same(chip(&page.dump()?, "usage"), json!("63% wk - 18% usage - reset 2h50m"), "the visible usage")?;
    same(&page.eval(title)?, json!("reset Thu 17h26"), "the tooltip")?;

    page.patch(&mut state, json!({"meta": {"usage": "63% wk"}}))?;

    same(&page.eval(title)?, Value::Null, "the tooltip after the reset is cleared")
}

fn shows_weekly_usage_without_a_loading_pill(page: &Page) -> Result<(), String> {
    let mut snapshot = demo()?;
    snapshot["usageLoading"] = json!(true);
    let mut state = page.show(&snapshot)?;

    same(chip(&page.dump()?, "usage"), Value::Null, "usage before the first reading")?;
    page.patch(&mut state, json!({"meta": {"usage": "42% wk", "usageLoading": true}}))?;

    same(chip(&page.dump()?, "usage"), json!("42% wk"), "cached weekly usage during a refresh")?;
    same(&page.eval("document.querySelector('[data-chip=usage]').classList.contains('loading')")?, json!(false), "the usage spinner")
}

fn names_the_window_after_its_folder_and_tells_the_core(page: &Page) -> Result<(), String> {
    let mut state = page.show(&demo()?)?;

    page.patch(&mut state, json!({"meta": {"cwd": "/Users/demo/projects/fleet"}}))?;

    same(&page.dump()?["title"], json!("fleet · Vibe Code X"), "the title")?;
    let titles: Vec<Value> = page.posted("title").into_iter().map(|post| post["text"].clone()).collect();
    same(&json!(titles), json!(["Vibe Code X", "vcx · Vibe Code X", "fleet · Vibe Code X"]), "the titles posted")
}

fn shows_thinking_the_running_command_its_count_and_the_elapsed_time(page: &Page) -> Result<(), String> {
    page.eval(&format!("window.vcxChrome.setClock(() => {TURN_START_MS})"))?;
    let step = json!({"id": "t9", "type": "commandExecution", "command": "cargo build -p vcx-shell", "status": "inProgress"});
    let snapshot = json!({"model": "claude-fable-5-2", "providerLabel": "Claude", "ready": true, "busy": true, "status": "Working",
        "rows": [{"id": "R1", "kind": "activity", "items": [step]}]});

    let mut state = page.show(&snapshot)?;
    page.eval(&format!("window.vcxChrome.setClock(() => {})", TURN_START_MS + SEVENTY_FIVE_SECONDS_MS))?;

    let dump = page.dump()?;
    same(&dump["status"], json!("Thinking"), "the status")?;
    same(&dump["tone"], json!("busy"), "the dot")?;
    same(&json!([&dump["doing"], &dump["actions"]]), json!(["· cargo build -p vcx-shell", "· 1 action"]), "the running command and the count")?;
    same(&dump["elapsed"], json!("· 1:15"), "the elapsed time")?;
    page.patch(&mut state, json!({"meta": {"busy": false, "status": "Ready"}}))?;
    page.until("window.vcxChrome.dump().status", json!("Ready"))?;
    let dump = page.dump()?;
    same(&json!([&dump["status"], &dump["doing"], &dump["elapsed"]]), json!(["Ready", "", ""]), "the status once the turn ended")
}

fn keeps_the_command_through_a_message_sent_mid_turn_until_the_answer(page: &Page) -> Result<(), String> {
    let user = |id: &str| json!({"id": id, "kind": "user", "items": [{"id": format!("{id}u"), "type": "userMessage", "content": [{"type": "text", "text": "and also"}]}]});
    let thought = json!({"id": "R2", "kind": "assistant", "items": [{"id": "R2a", "type": "agentMessage", "text": "Checking the logins.", "thought": true}]});
    let step = |id: &str, command: &str| json!({"id": id, "kind": "activity", "items": [{"id": format!("{id}t"), "type": "commandExecution", "command": command, "status": "inProgress"}]});
    let mut state = page.show(&json!({"ready": true, "busy": true, "status": "Working", "rows": [user("R1"), thought, step("R3", "ls"), user("R4"), step("R5", "git status")]}))?;
    let steered = page.dump()?;

    page.patch(&mut state, json!({"items": [{"id": "R6a", "type": "agentMessage", "text": "All done.", "endedTurn": true}],
        "rowUpdates": [{"id": "R6", "kind": "assistant", "itemIDs": ["R6a"]}], "rowOrder": ["R1", "R2", "R3", "R4", "R5", "R6"]}))?;
    let answered = page.dump()?;

    same(&json!([&steered["doing"], &steered["actions"]]), json!(["· git status", "· 2 actions"]), "the newest command and the count after his mid-turn message")?;
    same(&answered["doing"], json!(""), "no command once the answer is there")
}

const CHAT: &str = "[...document.querySelectorAll('.row[data-kind=assistant]')].map(node => [node.dataset.row, node.classList.contains('thought'), node.closest('#transcript') !== null && node.getClientRects().length > 0])";
const IN_POPUP: &str = "[...document.querySelectorAll('#turn-details:not([hidden]) .row[data-kind=assistant]')].map(node => node.dataset.row)";
const CLOSE_POPUP: &str = "(() => { const key = new KeyboardEvent('keydown', {key: 'Escape', bubbles: true, cancelable: true}); document.dispatchEvent(key); \
    document.getElementById('turn-details').getAnimations({subtree: true}).forEach(motion => motion.finish()); return key.defaultPrevented; })()";
const THOUGHTS_COUNT: &str = "[...document.querySelectorAll('#transcript .trigger.thoughts')].map(node => node.textContent)";
const OPEN_THOUGHTS: &str = "(document.querySelector('#transcript .trigger.thoughts').click(), document.getAnimations().forEach(motion => motion.finish()))";

fn shows_the_current_thought_and_folds_them_into_their_count_once_answered(page: &Page) -> Result<(), String> {
    let user = json!({"id": "R1", "kind": "user", "items": [{"id": "R1u", "type": "userMessage", "content": [{"type": "text", "text": "fix the PRs"}]}]});
    let thought = |id: &str, text: &str| json!({"id": id, "kind": "assistant", "items": [{"id": format!("{id}a"), "type": "agentMessage", "text": text, "thought": true}]});
    let step = |id: &str| json!({"id": id, "kind": "activity", "items": [{"id": format!("{id}t"), "type": "commandExecution", "command": "ls", "status": "inProgress"}]});
    let mut state = page.show(&json!({"ready": true, "busy": true, "status": "Working", "rows": [user, thought("R2", "Pushed the fixes to #2045.\nDetails."), step("R3"),
        thought("R4", "Verified #2016 and #2029."), step("R5")]}))?;
    let running = page.eval(CHAT)?;
    page.eval(OPEN_THOUGHTS)?;
    let popup = page.eval(IN_POPUP)?;
    same(&page.eval(CLOSE_POPUP)?, json!(true), "Escape is the popup's")?;
    page.until("document.getElementById('turn-details').hidden", json!(true))?;
    let closed = page.eval(CHAT)?;

    page.patch(&mut state, json!({"items": [{"id": "R6a", "type": "agentMessage", "text": "All fixed.", "endedTurn": true}],
        "rowUpdates": [{"id": "R6", "kind": "assistant", "itemIDs": ["R6a"]}], "rowOrder": ["R1", "R2", "R3", "R4", "R5", "R6"], "meta": {"busy": false, "status": "Ready"}}))?;
    page.until("window.vcxChrome.dump().status", json!("Ready"))?;
    let answered = page.eval(CHAT)?;
    let count = page.eval(THOUGHTS_COUNT)?;
    page.eval(OPEN_THOUGHTS)?;
    let after = page.eval(IN_POPUP)?;
    page.eval(CLOSE_POPUP)?;

    same(&running, json!([["R2", true, false], ["R4", true, true]]), "only the current thought while the turn runs")?;
    same(&popup, json!(["R2", "R4"]), "every thought in the popup once its count is clicked")?;
    same(&closed, running.clone(), "the current thought back in the chat once the popup closes")?;
    same(&answered, json!([["R2", true, false], ["R4", true, false], ["R6", false, true]]), "the thoughts folded once answered")?;
    same(&count, json!(["2 thoughts"]), "their count in their place")?;
    same(&after, json!(["R2", "R4"]), "every thought in the popup once its count is clicked after the answer")
}

fn answers_a_question_sent_mid_turn_while_the_work_goes_on(page: &Page) -> Result<(), String> {
    let user = |id: &str, text: &str| json!({"id": id, "kind": "user", "items": [{"id": format!("{id}u"), "type": "userMessage", "content": [{"type": "text", "text": text}]}]});
    let thought = |id: &str, text: &str| json!({"id": id, "kind": "assistant", "items": [{"id": format!("{id}a"), "type": "agentMessage", "text": text, "thought": true}]});
    let step = |id: &str| json!({"id": id, "kind": "activity", "items": [{"id": format!("{id}t"), "type": "commandExecution", "command": "ls", "status": "inProgress"}]});
    let mut state = page.show(&json!({"ready": true, "busy": true, "status": "Working", "rows": [user("R1", "fix the PRs"), thought("R2", "Reading the reviews."), step("R3"),
        user("R4", "what are you doing?"), thought("R5", "Fixing #2045 and #2046, two left."), step("R6"), thought("R7", "Pushed #2045."), step("R8")]}))?;
    let running = page.eval(CHAT)?;

    page.patch(&mut state, json!({"items": [{"id": "R9a", "type": "agentMessage", "text": "All four fixed.", "endedTurn": true}],
        "rowUpdates": [{"id": "R9", "kind": "assistant", "itemIDs": ["R9a"]}], "rowOrder": ["R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8", "R9"], "meta": {"busy": false, "status": "Ready"}}))?;
    page.until("window.vcxChrome.dump().status", json!("Ready"))?;

    same(&running, json!([["R2", true, false], ["R7", true, true], ["R5", false, true]]), "the first question's thoughts folded, the current thought then the reply under his mid-turn one")?;
    same(&page.eval(CHAT)?, json!([["R2", true, false], ["R7", true, false], ["R5", false, true], ["R9", false, true]]), "the reply kept beside the turn's answer")
}

fn keeps_only_the_commands_in_a_finished_turns_actions(page: &Page) -> Result<(), String> {
    const OPENED: &str = "(() => { document.querySelector('#transcript .trigger.actions').click(); const block = document.querySelector('#turn-details details.work.trail'); \
        return { count: block.querySelector('.count').textContent, inside: [...block.children].slice(1).map(node => node.dataset.row) }; })()";
    let user = json!({"id": "R1", "kind": "user", "items": [{"id": "R1u", "type": "userMessage", "content": [{"type": "text", "text": "fix the PRs"}]}]});
    let thought = |id: &str, text: &str| json!({"id": id, "kind": "assistant", "items": [{"id": format!("{id}a"), "type": "agentMessage", "text": text, "thought": true}]});
    let step = |id: &str| json!({"id": id, "kind": "activity", "items": [{"id": format!("{id}t"), "type": "commandExecution", "command": "ls", "status": "completed", "exitCode": 0}]});
    let answer = json!({"id": "R6", "kind": "assistant", "items": [{"id": "R6a", "type": "agentMessage", "text": "All fixed.", "endedTurn": true}]});
    page.show(&json!({"ready": true, "busy": false, "status": "Ready", "rows": [user, step("R2"), thought("R3", "Found 4 PRs."), step("R4"), thought("R5", "Pushed #2045."), answer]}))?;

    let opened = page.eval(OPENED)?;
    page.eval(CLOSE_POPUP)?;

    same(&opened, json!({"count": "2 actions", "inside": ["R2", "R4"]}), "only the commands inside the actions")?;
    same(&page.eval(CHAT)?, json!([["R3", true, false], ["R5", true, false], ["R6", false, true]]), "the thoughts folded above the answer")
}

fn shows_the_newest_commands_title_in_grey_beside_thinking(page: &Page) -> Result<(), String> {
    let step = json!({"id": "t9", "type": "commandExecution", "description": "List the files\nin the repo", "command": "ls", "status": "inProgress"});
    let note = json!({"id": "R2a", "type": "agentMessage", "text": "Checking the logins.\nThen the rest.", "endedTurn": false});
    let snapshot = json!({"ready": true, "busy": true, "status": "Working", "rows": [
        {"id": "R1", "kind": "user", "items": [{"id": "R1u", "type": "userMessage", "content": [{"type": "text", "text": "go"}]}]},
        {"id": "R2", "kind": "assistant", "items": [note]}, {"id": "R3", "kind": "activity", "items": [step]}]});

    page.show(&snapshot)?;
    let followed = page.dump()?["doing"].clone();
    let counted = page.dump()?["actions"].clone();
    let colours = page.eval("[getComputedStyle(document.getElementById('status-doing')).color, getComputedStyle(document.getElementById('status-elapsed')).color]")?;
    let thought = json!({"id": "R2a", "type": "agentMessage", "text": "Now the amend.", "endedTurn": false, "thought": true});
    page.show(&json!({"ready": true, "busy": true, "status": "Working", "rows": [{"id": "R2", "kind": "assistant", "items": [thought]}]}))?;

    same(&followed, json!("· List the files"), "the first line of the command's title")?;
    same(&counted, json!("· 1 action"), "the actions this turn ran, beside the command")?;
    same(&colours, json!(["rgb(138, 138, 142)", "rgb(138, 138, 142)"]), "the command muted like the time")?;
    same(&page.dump()?["doing"], json!(""), "no command before the first one starts")
}

fn keeps_thinking_and_the_elapsed_time_whole_before_a_long_command(page: &Page) -> Result<(), String> {
    let step = json!({"id": "t9", "type": "commandExecution", "description": "Checking the logins. ".repeat(LONG_THOUGHT_REPEATS), "command": "ls", "status": "inProgress"});
    let snapshot = json!({"ready": true, "busy": true, "status": "Working", "rows": [
        {"id": "R1", "kind": "user", "items": [{"id": "R1u", "type": "userMessage", "content": [{"type": "text", "text": "go"}]}]},
        {"id": "R3", "kind": "activity", "items": [step]}]});

    page.show(&snapshot)?;

    let layout = page.eval("(() => { const box = id => document.getElementById(id).getBoundingClientRect(), whole = id => { const n = document.getElementById(id); return n.scrollWidth <= n.clientWidth; }; \
        return { order: [...document.getElementById('status').children].map(n => n.id).filter(Boolean), \
        whole: whole('status-pill') && whole('status-elapsed'), inside: box('status-doing').right <= box('status').right + 0.5 }; })()")?;
    same(&layout["order"], json!(["dot", "status-pill", "status-elapsed", "status-actions", "status-doing", "status-left", "status-linked"]), "the order of the status line")?;
    same(&json!([&layout["whole"], &layout["inside"]]), json!([true, true]), "thinking and the time whole, the command inside the line")
}

fn says_not_connected_and_why(page: &Page) -> Result<(), String> {
    let snapshot = json!({"model": "Codex", "ready": false, "busy": false, "status": "Connecting to the worker…", "rows": []});

    page.show(&snapshot)?;

    let dump = page.dump()?;
    same(&json!([&dump["status"], &dump["tone"], &dump["note"]]), json!(["Not connected", "off", "Connecting to the worker…"]), "the status line")?;
    same(chip(&dump, "model"), json!("Not connected"), "the model chip")
}

fn shows_a_pending_action_while_background_tasks_run(page: &Page) -> Result<(), String> {
    let snapshot = json!({"model": "gpt-6.2", "providerLabel": "Codex", "ready": true, "busy": false, "backgroundTasks": 2, "rows": []});

    page.show(&snapshot)?;

    let dump = page.dump()?;
    same(&json!([&dump["status"], &dump["tone"]]), json!(["Pending action", "pending"]), "the status line")
}

fn approval(id: &str, rpc: &str, params: Value) -> Value {
    json!({"model": "claude-fable-5-2", "providerLabel": "Claude", "ready": true, "busy": true, "rows": [],
        "permissions": [{"id": id, "rpcID": rpc, "method": APPROVAL, "params": params}]})
}

fn asks_for_permission_and_answers_allow_through_a_real_click(page: &Page) -> Result<(), String> {
    page.show(&approval("P2", "a", json!({"command": "rm -rf build", "reason": "Cleans the build."})))?;
    let asked = page.dump()?;
    same(&asked["permission"]["request"], json!("P2"), "the request shown")?;
    same(&asked["note"], json!("Your answer is needed"), "the status line")?;
    check(asked["permission"]["text"].as_str().is_some_and(|text| text.contains("Cleans the build.") && text.contains("rm -rf build")), format!("the card says what it asks: {}", asked["permission"]))?;

    page.click("#permission [data-decision=accept]")?;

    let answer = page.wait_post("answer")?;
    same(&answer, json!({"type": "answer", "rpcID": "a", "method": APPROVAL, "result": {"decision": "accept"}}), "the answer")?;
    same(&page.dump()?["permission"]["disabled"], json!(["cancel", "decline", "accept"]), "the buttons once answered")
}

fn declines_and_cancels_through_the_answer_action(page: &Page) -> Result<(), String> {
    let mut state = page.show(&approval("P4", "d", json!({"command": "git push"})))?;

    page.click("#permission [data-decision=decline]")?;
    let declined = page.wait_post("answer")?;
    page.patch(&mut state, json!({"meta": {"permissions": [{"id": "P5", "rpcID": "e", "method": APPROVAL, "params": {"command": "rm x"}}]}}))?;
    page.click("#permission [data-decision=cancel]")?;
    page.wait("a second answer", |page| page.posted("answer").len() == 2)?;

    same(&declined["result"], json!({"decision": "decline"}), "the first answer")?;
    same(&page.posted("answer")[1], json!({"type": "answer", "rpcID": "e", "method": APPROVAL, "result": {"decision": "cancel"}}), "the second answer")?;
    page.patch(&mut state, json!({"meta": {"permissions": []}}))?;
    same(&page.dump()?["permission"], Value::Null, "the card once nothing is asked")
}

fn cannot_allow_an_empty_file_change(page: &Page) -> Result<(), String> {
    let mut snapshot = approval("P3", "b", json!({"changes": []}));
    snapshot["permissions"][0]["method"] = json!("item/fileChange/requestApproval");

    page.show(&snapshot)?;

    same(&page.dump()?["permission"]["disabled"], json!(["accept"]), "the disabled buttons")
}

fn leaves_a_question_to_the_question_card(page: &Page) -> Result<(), String> {
    let snapshot = json!({"model": "claude-fable-5-2", "ready": true, "rows": [], "permissions": [{"id": "Q1", "rpcID": 3, "method": "item/tool/requestUserInput",
        "params": {"questions": [{"question": "Which style?", "options": [{"label": "Shared"}]}]}}]});

    page.show(&snapshot)?;

    let dump = page.dump()?;
    same(&json!([&dump["permission"], &dump["note"]]), json!([null, null]), "the chrome for a question")
}

fn rows_each_model_of_a_debate_with_its_effort_tokens_and_usage(page: &Page) -> Result<(), String> {
    let output = "<<debate claude>>\nmine\n<<debate codex gpt-6.3-astra effort=low tokens=20000>>\nfirst\n<<debate codex gpt-6.3-astra effort=high tokens=115435>>\ntheirs\n<<debate muse web>>\nsite\n<<debate deepseek web>>\nopen\n<<debate qwen>>\nlocal";
    let snapshot = json!({"model": "claude-fable-5-2", "providerLabel": "Claude", "ready": true,
        "rows": [{"id": "R1", "kind": "activity", "items": [{"id": "d1", "type": "commandExecution", "command": "ask-codex.sh brief", "aggregatedOutput": output, "exitCode": 0}]}]});
    page.show(&snapshot)?;
    page.wait_post("quota")?;

    page.deliver(json!({"type": "quota", "lines": [{"agent": "Claude · Work", "fiveHour": "12%", "week": "40%"}, {"agent": "Codex · Work", "fiveHour": "–", "week": "9% - reset Thu 18h00"},
        {"agent": "Meta AI web", "fiveHour": "–", "week": "0 today"}, {"agent": "Muse web", "fiveHour": "–", "week": "1 today"},
        {"agent": "DeepSeek web", "fiveHour": "–", "week": "3 today"}]}))?;
    page.wait("Codex's usage", |page| page.dump().is_ok_and(|dump| *chip(&dump, "usage:Astra 6.3") == json!("9% wk")))?;

    let rows = page.eval("(cells => Array.from({ length: cells.length / 3 }, (_, row) => cells.slice(row * 3, row * 3 + 3)))([...document.querySelectorAll('#chips [data-group] .pill')].map(pill => pill.textContent))")?;
    same(&rows, json!([["Fable 5.2", "0 tokens", "– wk"], ["Astra 6.3 - high", "115K tokens", "9% wk"], ["Muse web", "– tokens", "1 today"], ["DeepSeek web", "– tokens", "3 today"], ["Qwen", "– tokens", "– wk"]]), "a row per model")?;
    let lefts = page.eval("new Set([...document.querySelectorAll('#chips [data-group] .pill')].map(pill => Math.round(pill.getBoundingClientRect().left))).size")?;
    same(&lefts, json!(3), "the columns the pills start on")?;
    page.settle()?;
    let cut = page.eval("[...document.querySelectorAll('#chips [data-group] .pill > span')].filter(word => word.scrollWidth > word.clientWidth).map(word => word.textContent)")?;
    same(&cut, json!([]), "the words cut while the bar has room")?;
    let bar = page.eval("[...document.querySelectorAll('#chips > :not([hidden])')].sort((a, b) => a.style.order - b.style.order).map(node => node.dataset.chip || node.dataset.group || node.textContent).slice(0, 4)")?;
    same(&bar, json!(["settings", "directory", "|", "models"]), "the bar around the rows")?;
    same(&page.eval("document.querySelector('[data-chip=\"usage:Astra 6.3\"]').title")?, json!("reset Thu 18h00"), "when its week resets")?;
    same(&json!(page.posted("quota").len()), json!(2), "the quota asked once for the round and once by the Models panel as it opens")
}

fn opens_the_pickers_from_the_first_row_of_a_debate(page: &Page) -> Result<(), String> {
    let mut snapshot = picker_snapshot();
    snapshot["rows"] = json!([{"id": "R1", "kind": "debate", "items": [{"id": "d1", "type": "debateRound", "text": "<<debate claude>>\nmine\n<<debate qwen>>\nlocal"}]}]);
    page.show(&snapshot)?;

    page.open_popover("model", "model")?;

    page.open_popover("tokens", "quota")
}

fn names_every_models_id_by_one_rule(page: &Page) -> Result<(), String> {
    page.show(&json!({"model": "claude-fable-5-2", "providerLabel": "Claude", "ready": true, "rows": []}))?;

    let names = page.eval("['claude-opus-5-5', 'fable-5-2', 'claude-sonnet-5', 'claude-haiku-4-5', 'Codex gpt-6.2-sol', 'gpt-6.2 sol', 'gpt-6.2', 'gemini-3.8-flash-high', 'Astra 6.3', 'Codex'].map(window.vcxModels.name)")?;
    let speakers = page.eval("[['codex', 'gpt-6.3-astra'], ['agy', 'gemini-3.8-flash-high'], ['gemini', 'web'], ['meta', 'AI web'], ['qwen', '']].map(([speaker, model]) => window.vcxModels.speaker({ speaker, model }, {}))")?;

    same(&names, json!(["Opus 5.5", "Fable 5.2", "Sonnet 5", "Haiku 4.5", "Sol 6.2", "Sol 6.2", "GPT 6.2", "Gemini 3.8 Flash High", "Astra 6.3", "Codex"]), "the names")?;
    same(&speakers, json!(["Astra 6.3", "Gemini 3.8 Flash High", "Gemini web", "Meta AI web", "Qwen"]), "the speakers")
}

/// Each provider with its page file: one without its file stops this test from building.
macro_rules! page_files {
    ($($(#[$attribute:meta])* $variant:ident => $module:ident),+ $(,)?) => {
        const PAGE_FILES: &[(Provider, &str, &str)] = &[$((Provider::$variant, concat!("providers/", stringify!($module), ".js"), include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../template/providers/", stringify!($module), ".js")))),+];
    };
}

each_provider!(page_files);

fn knows_each_provider_as_the_app_does(page: &Page) -> Result<(), String> {
    let index = std::fs::read_to_string(repo("template/index.html")).map_err(|error| error.to_string())?;
    let loaded: Vec<Option<usize>> = PAGE_FILES.iter().map(|(_, file, _)| index.find(&format!("<script src=\"{file}\">"))).collect();
    let stated: Vec<Value> = Provider::ALL.into_iter().map(|provider| {
        let facts = provider.facts();
        json!({"name": facts.name, "label": facts.label, "isDefault": provider == Provider::default(), "signIn": facts.login.is_some(), "token": provider.token().is_some(),
            "fallbackEffort": facts.fallback_effort,
            "leavesWork": facts.subagents == Subagents::Background, "settingsCommand": facts.settings_command.as_ref().map(|own| json!([own.command, own.detail]))})
    }).collect();

    let drawn = page.eval("window.vcxProviders.all.map(({ name, label, isDefault, signIn, tokenHint, fallbackEffort, leavesWork, settingsCommand }) => ({ name, label, isDefault, signIn, token: tokenHint !== null, fallbackEffort, leavesWork, settingsCommand }))")?;

    check(loaded.iter().all(Option::is_some) && loaded.is_sorted(), format!("index.html loads each provider's file, in their order: {loaded:?}"))?;
    same(&drawn, Value::Array(stated), "the providers")
}

fn refuses_a_provider_that_leaves_a_piece_out(page: &Page) -> Result<(), String> {
    let refused = page.eval("(() => { try { const { color, ...rest } = window.vcxProviders.all[0]; window.vcxProviders.add({ ...rest, name: 'fifth', extra: 1 }); return null; } catch (error) { return error.message; } })()")?;

    same(&refused, json!("providers/fifth.js: missing, mistyped or unknown: extra, color"), "the refusal")?;
    same(&page.eval("window.vcxProviders.all.length")?, json!(Provider::ALL.len()), "the providers kept")
}

fn picker_snapshot() -> Value {
    json!({"model": "claude-opus-5-5", "providerLabel": "Claude", "ready": true, "effort": "high", "rows": [],
        "models": ["opus", "fable", "claude-sonnet-5-5"], "modelAliases": {"opus": "claude-opus-5-5", "fable": "claude-fable-5-2"},
        "modelEfforts": {"claude-opus-5-5": ["low", "high", "max"], "opus": ["low", "high", "max"], "fable": ["low", "high"], "claude-sonnet-5-5": ["low", "medium"]},
        "modelDefaultEfforts": {"claude-sonnet-5-5": "medium"}})
}

fn pressed(page: &Page) -> Result<Value, String> {
    page.eval("[...document.querySelectorAll('#popover [aria-pressed=true]')].map(node => node.textContent)")
}

fn opens_a_model_picker_from_the_model_chip_with_the_one_in_use_marked(page: &Page) -> Result<(), String> {
    let mut snapshot = demo()?;
    for (key, value) in picker_snapshot().as_object().unwrap().iter().filter(|(key, _)| *key != "rows") {
        snapshot[key] = value.clone();
    }
    page.show(&snapshot)?;

    page.open_popover("model", "model")?;

    let shown = page.dump()?["popover"]["text"].clone();
    let lines: Vec<&str> = shown.as_str().unwrap_or_default().lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    same(&json!(lines), json!(["PROVIDER", "Claude", "Codex", "Qwen", "Antigravity", "Kimi", "DeepSeek", "Qwen", "GLM", "MODEL", "Opus 5.5", "opus", "Fable 5.2", "fable", "claude-sonnet-5-5", "EFFORT", "low", "high", "max"]), "the picker")?;
    same(&pressed(page)?, json!(["Claude", "Opus 5.5opus", "high"]), "what is in use")?;
    let covered = page.eval("[...document.querySelectorAll('#popover button')].filter(node => { const box = node.getBoundingClientRect(); return !document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2)?.closest('#popover'); }).map(node => node.textContent)")?;
    same(&covered, json!([]), "the picker's buttons drawn over the chat")?;
    same(&page.eval("document.getElementById('input').value")?, json!(""), "the composer left alone")
}

fn lists_each_kinds_newest_model_only_and_keeps_an_older_one_in_use(page: &Page) -> Result<(), String> {
    let mut snapshot = picker_snapshot();
    snapshot["models"] = json!(["opus", "fable", "claude-sonnet-5-5", "claude-opus-5", "claude-opus-4-8"]);
    snapshot["latestModels"] = json!(["opus", "fable", "claude-sonnet-5-5"]);
    snapshot["model"] = json!("claude-opus-4-8");
    page.show(&snapshot)?;

    page.open_popover("model", "model")?;

    let rows = page.eval("[...document.querySelectorAll('#popover .model-row')].map(node => node.textContent)")?;
    same(&rows, json!(["Opus 5.5opus", "Fable 5.2fable", "claude-sonnet-5-5", "claude-opus-4-8"]), "the model rows")
}

fn changes_the_model_with_a_click_keeping_an_effort_it_has(page: &Page) -> Result<(), String> {
    page.show(&picker_snapshot())?;
    page.open_popover("model", "model")?;

    page.click("#popover .model-row:nth-of-type(2)")?;

    same(&page.wait_post("command")?["text"], json!("/model claude fable high"), "the model command")?;
    same(&page.dump()?["popover"], Value::Null, "the picker closed")
}

fn shows_the_picked_model_in_its_chip_before_the_worker_answers(page: &Page) -> Result<(), String> {
    page.show(&picker_snapshot())?;
    let chip = "document.querySelector('#chips [data-chip=model] span').textContent";
    let before = page.eval(chip)?;
    page.open_popover("model", "model")?;

    page.click("#popover .model-row:nth-of-type(2)")?;

    page.until(chip, json!("Fable 5.2 - high"))?;
    check(before != json!("Fable 5.2 - high"), "the chip named the model before the click")
}

fn takes_a_models_default_effort_when_it_lacks_the_one_in_use(page: &Page) -> Result<(), String> {
    page.show(&picker_snapshot())?;
    page.open_popover("model", "model")?;

    page.click("#popover .model-row:nth-of-type(3)")?;

    same(&page.wait_post("command")?["text"], json!("/model claude claude-sonnet-5-5 medium"), "the model command")
}

fn changes_the_effort_with_a_click(page: &Page) -> Result<(), String> {
    page.show(&picker_snapshot())?;
    page.open_popover("model", "model")?;

    page.click("#popover .choices:last-of-type .choice:nth-of-type(3)")?;

    same(&page.wait_post("command")?["text"], json!("/effort max"), "the effort command")
}

fn lists_another_providers_models_and_switches_only_once_one_is_picked(page: &Page) -> Result<(), String> {
    let mut snapshot = picker_snapshot();
    snapshot["providerModels"] = json!({"codex": {"models": ["gpt-6.2", "gpt-6.1"], "latestModels": ["gpt-6.2"], "modelEfforts": {"gpt-6.2": ["low", "high"]}}});
    page.show(&snapshot)?;
    page.open_popover("model", "model")?;
    let before = page.posted("command").len();

    page.click("#popover .choices .choice:nth-of-type(2)")?;
    let listed = (pressed(page)?, page.eval("[...document.querySelectorAll('#popover .model-row .name')].map(node => node.textContent)")?);
    let sent = page.posted("command").len() - before;
    page.click("#popover .model-row")?;

    same(&json!([listed.0, listed.1]), json!([["Codex"], ["gpt-6.2"]]), "Codex's newest model listed")?;
    same(&json!(sent), json!(0), "commands sent before a model is picked")?;
    same(&page.wait_post("command")?["text"], json!("/model codex gpt-6.2 high"), "the switch with the effort kept")
}

fn offers_the_switch_to_a_provider_whose_models_no_session_has_listed(page: &Page) -> Result<(), String> {
    page.show(&picker_snapshot())?;
    page.open_popover("model", "model")?;

    page.click("#popover .choices .choice:nth-of-type(3)")?;
    same(&page.eval("document.querySelector('#popover .model-row .name').textContent")?, json!("Switch to Qwen"), "the offered switch")?;
    page.click("#popover .model-row")?;

    same(&page.wait_post("command")?["text"], json!("/model qwen"), "the provider command")
}

fn puts_the_perms_command_in_the_composer_from_the_mode_chip(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;

    page.click("[data-chip=mode]")?;

    same(&page.eval("document.getElementById('input').value")?, json!("/perms "), "the composer's command")?;
    same(&page.eval("!document.getElementById('palette').hidden")?, json!(true), "the palette open on it")
}

const DRAFT: &str = "Keep this prompt";

fn composer_value(page: &Page) -> Result<Value, String> {
    page.eval("document.getElementById('input').value")
}

fn escape_in_the_composer(page: &Page) -> Result<(), String> {
    page.eval("document.getElementById('input').dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}))").map(drop)
}

fn puts_the_draft_back_on_escape_after_the_mode_chip_wrote_its_command(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    page.type_into("#input", DRAFT)?;

    page.click("[data-chip=mode]")?;
    let command = composer_value(page)?;
    escape_in_the_composer(page)?;

    same(&command, json!("/perms "), "the composer's command")?;
    same(&composer_value(page)?, json!(DRAFT), "the draft after Escape")?;
    same(&page.eval("document.getElementById('palette').classList.contains('open')")?, json!(false), "the palette after Escape")
}

fn puts_the_draft_back_once_the_command_the_mode_chip_opened_ran(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    page.type_into("#input", DRAFT)?;
    page.click("[data-chip=mode]")?;

    page.click("#palette .palette-option:nth-child(2)")?;

    same(&page.wait_post("send")?["text"], json!("/perms ask"), "the command sent")?;
    same(&composer_value(page)?, json!(DRAFT), "the draft once the command ran")
}

fn asks_the_core_for_the_quota_and_draws_it(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    page.open_popover("tokens", "quota")?;
    page.wait_post("quota")?;
    check(page.dump()?["popover"]["text"].as_str().is_some_and(|text| text.contains("Loading…")), "the quota says it is loading")?;

    page.deliver(json!({"type": "quota", "lines": [{"agent": "Claude", "fiveHour": "12%", "week": "40%"}, {"agent": "Codex", "fiveHour": "3%", "week": "9%"}]}))?;

    let cells = page.eval("[...document.querySelectorAll('#popover .vcx-table th, #popover .vcx-table td')].map(node => node.textContent)")?;
    same(&cells, json!(["Agent", "5 hours", "Week", "Claude", "12%", "40%", "Codex", "3%", "9%"]), "the quota grid")
}

fn shows_every_quota_line_whole_in_a_rounded_popover(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    page.open_popover("tokens", "quota")?;
    let long = json!({"agent": "Antigravity · Gemini", "fiveHour": "100% - reset 4h59m", "week": "100% - reset Wed 18h00"});

    page.deliver(json!({"type": "quota", "lines": [long, {"agent": "Meta AI web", "fiveHour": "–", "week": "3 today"}]}))?;

    let layout = page.eval("(() => { const layer = document.getElementById('popover'), box = layer.getBoundingClientRect(); \
        const cells = [...layer.querySelectorAll('td')].map(cell => cell.getBoundingClientRect()); \
        const web = layer.querySelector('tr.web-first td'); \
        return { cut: layer.scrollWidth > layer.clientWidth || cells.some(cell => cell.right > box.right), inside: box.left >= 0 && box.right <= innerWidth, radius: getComputedStyle(layer).borderRadius, \
            webGap: web && [web.textContent, getComputedStyle(web).paddingTop] }; })()")?;
    same(&layout, json!({"cut": false, "inside": true, "radius": "12px", "webGap": ["Meta AI web", "10px"]}), "the quota popover")
}

fn asks_the_core_to_choose_a_directory_from_its_chip(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;

    page.click("[data-chip=directory]")?;

    same(&page.wait_post("chooseDirectory")?, json!({"type": "chooseDirectory"}), "the post")
}

fn refreshes_the_usage_and_opens_the_quota_from_the_usage_chip(page: &Page) -> Result<(), String> {
    let mut snapshot = demo()?;
    snapshot["usage"] = json!("42% · 2h");
    page.show(&snapshot)?;

    page.open_popover("usage", "quota")?;

    same(&page.wait_post("refresh")?, json!({"type": "refresh", "what": "usage"}), "the refresh")?;
    same(&page.wait_post("quota")?, json!({"type": "quota"}), "the quota asked")
}

fn runs_repo_from_the_repository_chip(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;

    page.click("[data-chip=repo]")?;

    same(&page.wait_post("command")?, json!({"type": "command", "text": "/repo"}), "the command")
}

fn opens_the_pull_request_from_its_chip(page: &Page) -> Result<(), String> {
    let mut snapshot = demo()?;
    snapshot["pullRequest"] = json!("PRs: 1 approved · 2 to review");
    snapshot["pullRequestURL"] = json!("https://github.com/demo/vcx/pull/12");
    let mut state = page.show(&snapshot)?;

    page.click("[data-chip=pullRequest]")?;

    same(chip(&page.dump()?, "pullRequest"), snapshot["pullRequest"].clone(), "the review counts")?;
    same(&page.wait_post("open")?, json!({"type": "open", "href": "https://github.com/demo/vcx/pull/12"}), "the link opened")?;
    page.patch(&mut state, json!({"meta": {"pullRequest": "", "pullRequestURL": ""}}))?;
    same(chip(&page.dump()?, "pullRequest"), Value::Null, "the chip after the counts clear")
}

fn shows_the_whole_update_while_the_pointer_is_on_its_chip(page: &Page) -> Result<(), String> {
    let words = "fix: VCX Rust keeps the draft a status chip writes its command over and puts it back on Escape";
    page.show(&demo()?)?;
    page.deliver(json!({"type": "update", "words": words, "fraction": 0.5}))?;
    page.settle()?;
    let bubble = "(() => { const node = document.getElementById('update-words'); return [node.classList.contains('on'), node.textContent]; })()";

    page.eval("document.querySelector('[data-chip=update]').dispatchEvent(new PointerEvent('pointerenter'))")?;
    let hovered = page.eval(bubble)?;
    page.eval("document.querySelector('[data-chip=update]').dispatchEvent(new PointerEvent('pointerleave'))")?;
    let left = page.eval(bubble)?;

    same(&hovered, json!([true, words]), "the bubble on the chip")?;
    same(&left[0], json!(false), "the bubble once the pointer left")
}

/// The loading bar's words, how full it is and where it lies; null while none shows.
const LOADING: &str = "(() => {
    const bar = document.querySelector('#loading.on');
    if (!bar) return null;
    const box = id => document.getElementById(id).getBoundingClientRect(), track = box('loading'), composer = box('composer');
    return { words: document.getElementById('status-left').textContent,
        filled: getComputedStyle(bar).backgroundSize.split(',')[0], thickness: track.height,
        onComposer: track.top >= box('status').bottom && composer.top - track.bottom === 8,
        asWide: track.left === composer.left && track.right === composer.right, wordsAtRightEnd: Math.abs(box('status-left').right - track.right) < 1 };
})()";

fn keeps_the_loading_bar_on_the_composer_while_thinking_and_ready(page: &Page) -> Result<(), String> {
    let thought = json!({"id": "R2a", "type": "agentMessage", "text": "Checking progress.", "endedTurn": false, "thought": true});
    let mut state = page.show(&json!({"ready": true, "busy": true, "rows": [{"id": "R2", "kind": "assistant", "items": [thought]}]}))?;
    page.deliver(json!({"type": "progress", "label": "Qwen4 checked-parser", "fraction": 0.35, "detail": "35% · 1.1 h left"}))?;
    page.settle()?;
    let busy = page.eval(LOADING)?;

    page.patch(&mut state, json!({"meta": {"busy": false, "status": "Ready"}}))?;
    page.until("window.vcxChrome.dump().status", json!("Ready"))?;

    let words = "35% · 1.1 h left";
    same(&busy, json!({"words": words, "filled": "35% 100%", "thickness": 3, "onComposer": true, "asWide": true, "wordsAtRightEnd": true}), "the bar while thinking")?;
    same(&page.eval(LOADING)?, busy, "the bar once ready")?;
    same(&page.dump()?["elapsed"], json!(""), "no time beside Ready")
}

fn keeps_the_percent_and_time_left_whole_in_a_narrow_window(page: &Page) -> Result<(), String> {
    const CUT: &str = "(node => node.scrollWidth > node.clientWidth)(document.getElementById('status-left'))";
    let mut snapshot = demo()?;
    snapshot["busy"] = json!(true);
    page.show(&snapshot)?;

    page.deliver(json!({"type": "progress", "label": "Downloading the Qwen model weights for the PC", "fraction": 0.46, "detail": "46% · 51 s left"}))?;
    page.settle()?;

    same(&page.eval(CUT)?, json!(false), "the words cut in a narrow window")?;
    same(&page.eval(LOADING)?["wordsAtRightEnd"], json!(true), "the words inside the composer's width")
}

fn closes_the_loading_bar_when_the_progress_file_goes(page: &Page) -> Result<(), String> {
    const HEIGHT: &str = "document.getElementById('loading').offsetHeight";
    page.show(&demo()?)?;
    page.deliver(json!({"type": "progress", "label": "Downloading", "fraction": 0.42, "detail": "42%"}))?;
    page.settle()?;
    let open = page.eval(HEIGHT)?;

    page.deliver(json!({"type": "progress"}))?;
    page.settle()?;

    same(&open, json!(3), "the open bar's height")?;
    same(&page.eval(LOADING)?, Value::Null, "the bar once done")?;
    same(&page.eval(HEIGHT)?, json!(0), "the room it leaves")
}

fn draws_how_full_the_memory_and_the_disk_are_under_the_models(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;

    page.deliver(json!({"type": "machine", "ram": {"used": 27_u64 << 30, "total": 36_u64 << 30}, "disk": {"free": 250_000_000_000_u64, "total": 1_000_000_000_000_u64}, "details": null}))?;

    same(&page.eval("[...document.querySelectorAll('#machine .model')].map(row => [...row.querySelectorAll('span, b')].map(part => part.textContent).concat(row.style.getPropertyValue('--share')))")?,
        json!([["RAM", "75%", "36 GB", "75%"], ["Disk", "75%", "250 GB free", "75%"]]), "the two gauges")?;
    same(&page.eval("[...document.querySelectorAll('#side-left > aside')].map(panel => panel.id)")?, json!(["session", "models", "machine"]), "the left column")
}

fn spreads_the_sessions_of_every_desktop_in_columns_until_one_is_chosen(page: &Page) -> Result<(), String> {
    const CARDS: &str = "[...document.querySelectorAll('#tasks .card:not([data-ghost])')].map(card => card.dataset.id)";
    const TOGGLE: &str = "document.body.dispatchEvent(new KeyboardEvent('keydown', { key: '¬', code: 'KeyL', altKey: true, metaKey: true, bubbles: true, cancelable: true }))";
    page.show(&demo()?)?;
    page.deliver(json!({"type": "tasks", "entries": [
        {"id": "W1", "group": "/Users/demo/self/my-apps", "task": "Here", "state": "ready", "current": true},
        {"id": "W2", "group": "/Users/demo/self/s14", "task": "Other desktop", "state": "ready", "current": false, "elsewhere": true}
    ]}))?;
    let before = page.eval(CARDS)?;

    page.eval(TOGGLE)?;
    let open = page.eval(CARDS)?;
    let columns = page.eval("document.querySelectorAll('#tasks .bar-column').length")?;
    page.click("#tasks .card[data-id=W2]")?;

    same(&before, json!(["W1"]), "the cards of this desktop")?;
    same(&open, json!(["W1", "W2"]), "every card once open")?;
    same(&columns, json!(2), "a project of another desktop gets a new column")?;
    same(&page.wait_post("focus")?["id"], json!("W2"), "the window the click brings up")?;
    same(&page.eval(CARDS)?, json!(["W1"]), "the cards once a session is chosen")
}

fn packs_the_projects_in_the_fewest_columns_and_only_grows_sideways(page: &Page) -> Result<(), String> {
    const TOGGLE: &str = "document.body.dispatchEvent(new KeyboardEvent('keydown', { key: '¬', code: 'KeyL', altKey: true, metaKey: true, bubbles: true, cancelable: true }))";
    const SIZE: &str = "(box => [box.offsetWidth, box.offsetHeight])(document.getElementById('session'))";
    const FITS: &str = "(tasks => tasks.scrollHeight <= tasks.clientHeight)(document.getElementById('tasks'))";
    const COLUMNS: &str = "[...document.querySelectorAll('#tasks .bar-column')].map(column => [...column.querySelectorAll('.bar-group')].map(group => (group.querySelector('.bar-head')?.textContent ?? '') + group.querySelectorAll('.card').length))";
    let entries = |sizes: &[(&str, usize)]| json!({"type": "tasks", "entries": sizes.iter().flat_map(|(group, count)| (0..*count).map(move |at|
        json!({"id": format!("{group}{at}"), "group": format!("/Users/demo/self/{group}"), "task": format!("{group} {at}"), "state": "ready", "current": false}))).collect::<Vec<_>>()});
    page.show(&demo()?)?;
    page.deliver(entries(&[("a", 3), ("b", 6), ("c", 3), ("d", 2), ("e", 1), ("f", 1)]))?;
    let before = page.eval(SIZE)?;

    page.eval(TOGGLE)?;
    let (open, columns, fits) = (page.eval(SIZE)?, page.eval(COLUMNS)?, page.eval(FITS)?);
    page.deliver(entries(&[("long", 17)]))?;
    let (long, long_fits) = (page.eval(COLUMNS)?, page.eval(FITS)?);
    page.deliver(entries(&[("a", 40), ("b", 40)]))?;
    let (crowded, inside) = (page.eval(FITS)?, page.eval("document.getElementById('session').getBoundingClientRect().right <= innerWidth")?);
    let height = page.eval(SIZE)?;
    let entry = |group: &str, at: usize, elsewhere: bool| json!({"id": format!("{group}{at}"), "group": format!("/Users/demo/self/{group}"), "task": format!("{group} {at}"), "state": "ready", "current": false, "elsewhere": elsewhere});
    page.deliver(json!({"type": "tasks", "entries": [entry("new", 0, true), entry("new", 1, true), entry("mine", 0, true), entry("mine", 1, false), entry("other", 0, false)]}))?;
    let listed_first = page.eval(COLUMNS)?;
    let mine = page.eval("[...document.querySelectorAll('#tasks .bar-column')][0].querySelector('.card').dataset.id")?;
    page.eval(TOGGLE)?;

    same(&open[1], before[1].clone(), "the height once open")?;
    same(&height[1], before[1].clone(), "the height with more than the window holds")?;
    same(&columns, json!([["a3", "b1"], ["b5"], ["c3", "f1"], ["d2", "e1"]]), "the projects by column")?;
    same(&json!([listed_first, mine]), json!([[["mine2", "other1"], ["new2"]], "mine1"]), "the projects and the session already listed, then the new ones")?;
    same(&json!([fits, long_fits, crowded, inside]), json!([true, true, false, true]), "what fits without scrolling, and the window's edge")?;
    check(open[0].as_i64() > before[0].as_i64(), format!("open it is {open}, first {before}"))?;
    check(long.as_array().is_some_and(|all| all.len() > 1), format!("a long project is in {long}"))
}

fn keeps_the_rows_in_sight_in_the_first_column_and_fades_the_others(page: &Page) -> Result<(), String> {
    const TOGGLE: &str = "document.body.dispatchEvent(new KeyboardEvent('keydown', { key: '¬', code: 'KeyL', altKey: true, metaKey: true, bubbles: true, cancelable: true }))";
    const IN_SIGHT: &str = "(list => [...document.querySelectorAll('#tasks .card')].filter(card => { const box = card.getBoundingClientRect(); return box.top >= list.top && box.bottom <= list.bottom; }).map(card => card.dataset.id))(document.getElementById('tasks').getBoundingClientRect())";
    const FIRST: &str = "[...document.querySelector('#tasks .bar-column').querySelectorAll('.card')].map(card => card.dataset.id)";
    const LARGEST_MOVE: &str = "Math.max(0, ...[...document.querySelectorAll('#tasks :is(.card, .bar-head)')].flatMap(node => node.getAnimations()).map(motion => Math.abs(parseFloat(/translateY\\((.*)px/.exec(motion.effect.getKeyframes()[0].transform)?.[1] ?? 0))))";
    const LEFT_OVER: &str = "[document.querySelectorAll('.bar-leaving').length, document.querySelector('#tasks .bar').getAttribute('style') || '', document.getElementById('session').getAttribute('style') || '', document.getElementById('tasks').scrollTop]";
    page.show(&demo()?)?;
    page.deliver(json!({"type": "tasks", "entries": (["a", "b", "c"].iter().flat_map(|group| (0..6).map(move |at|
        json!({"id": format!("{group}{at}"), "group": format!("/Users/demo/self/{group}"), "task": format!("{group} {at}"), "state": "ready", "current": false}))).collect::<Vec<_>>())}))?;
    // The test window is hidden, and a hidden window moves nothing.
    page.eval("Object.defineProperty(document, 'hidden', { value: false, configurable: true })")?;
    page.eval("document.getElementById('tasks').scrollTop = 150")?;
    let in_sight = page.eval(IN_SIGHT)?;

    page.eval(TOGGLE)?;
    let (first, opening) = (page.eval(FIRST)?, page.eval(LARGEST_MOVE)?);
    let all = page.eval("new Set([...document.querySelectorAll('#tasks .bar .card')].map(card => card.dataset.id)).size")?;
    let fits = page.eval("(tasks => tasks.scrollHeight <= tasks.clientHeight)(document.getElementById('tasks'))")?;
    page.settle()?;
    page.eval(TOGGLE)?;
    let closing = page.eval(LARGEST_MOVE)?;
    page.settle()?;
    let left_over = page.until(LEFT_OVER, json!([0, "", "", 150]));
    page.eval("delete document.hidden")?;

    let ids = |value: &Value| value.as_array().map(|all| all.iter().filter_map(|id| id.as_str().map(str::to_owned)).collect::<Vec<_>>()).unwrap_or_default();
    let (seen, first) = (ids(&in_sight), ids(&first));
    let kept = seen.iter().filter(|id| first.contains(id)).count();
    check(!seen.is_empty() && kept + 1 >= seen.len(), format!("in sight were {seen:?}, the first column has {first:?}"))?;
    check(first.len() <= seen.len() + 1, format!("the first column took rows out of sight: {first:?}, in sight were {seen:?}"))?;
    same(&json!([all, fits]), json!([18, true]), "every session shown, without scrolling")?;
    check([&opening, &closing].iter().all(|moved| moved.as_f64().is_some_and(|px| px < 60.0)), format!("rows moved by {opening} and {closing}"))?;
    left_over.map(drop)
}

fn draws_a_sessions_loading_bar_along_its_cards_lower_border(page: &Page) -> Result<(), String> {
    const BARS: &str = "[...document.querySelectorAll('#tasks .card')].map(card => { const bar = getComputedStyle(card, '::before');
        return bar.content === 'none' ? null : [bar.backgroundSize, bar.backgroundPosition]; })";
    let entries = |progress: Value| json!([
        {"id": "W1", "group": "/Users/demo/self/my-apps", "task": "Rust chrome", "state": "pending", "current": true, "progress": progress},
        {"id": "W2", "group": "/Users/demo/self/my-apps", "task": "Rust composer", "state": "ready", "current": false, "progress": null}
    ]);
    page.show(&demo()?)?;

    page.deliver(json!({"type": "tasks", "entries": entries(json!(0.45))}))?;
    page.settle()?;
    let loading = page.eval(BARS)?;
    page.deliver(json!({"type": "tasks", "entries": entries(Value::Null)}))?;

    same(&loading, json!([["45% 3px", "0% 100%"], null]), "the bar of the session that waits")?;
    same(&page.eval(BARS)?, json!([null, null]), "no bar once its work ends")
}

fn lists_every_windows_task_by_project_and_brings_one_up(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    let entries = json!([
        {"id": "W1", "group": "/Users/demo/self/my-apps", "task": "Rust chrome", "state": "working", "current": true},
        {"id": "W2", "group": "/Users/demo/self/fleet", "task": "Fix Fleet names", "state": "waiting", "current": false},
        {"id": "W3", "group": "/Users/demo/self/my-apps", "task": "Rust composer", "state": "ready", "current": false}
    ]);
    page.deliver(json!({"type": "tasks", "entries": entries}))?;
    let dump = page.dump()?;
    same(&dump["groups"], json!(["my-apps", "fleet"]), "the groups")?;
    same(&dump["tasks"], json!([
        {"text": "Rust chrome", "state": "working", "current": true},
        {"text": "Rust composer", "state": "ready", "current": false},
        {"text": "Fix Fleet names", "state": "waiting", "current": false}
    ]), "the rows")?;

    page.click("#tasks .card[data-state=waiting]")?;

    same(&page.wait_post("focus")?, json!({"type": "focus", "id": "W2", "scroll": 0}), "the focus post")
}

// The web view takes the click that brings its window forward (`front`): AppKit dates it before the page hears of the window.
fn lets_the_click_that_brings_the_window_forward_act_on_the_side_panel_only(page: &Page) -> Result<(), String> {
    page.show(&approval("P7", "f", json!({"command": "ls"})))?;
    page.deliver(json!({"type": "tasks", "entries": [
        {"id": "W1", "group": "/Users/demo/self/my-apps", "task": "Here", "state": "ready", "current": true},
        {"id": "W2", "group": "/Users/demo/self/my-apps", "task": "Behind", "state": "ready", "current": false}
    ]}))?;
    let pressed = input::now();
    page.deliver(json!({"type": "windowKey"}))?;

    page.click_made("#permission [data-decision=accept]", pressed)?;
    page.click_made("#tasks .card[data-id=W2]", pressed)?;

    same(&page.wait_post("focus")?, json!({"type": "focus", "id": "W2", "scroll": 0}), "the card's post")?;
    check(page.posted("answer").is_empty(), "the button outside the side panel stayed unpressed")?;
    page.click("#permission [data-decision=accept]")?;
    same(&page.wait_post("answer")?["result"], json!({"decision": "accept"}), "the next click on that button")
}

// A click brings the other window up, which marks its own card: this one keeps its own, else the mark it left on the
// other card made his next click here, once back, change nothing.
fn keeps_its_own_card_marked_when_a_click_brings_another_window_up(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    page.deliver(json!({"type": "tasks", "entries": [
        {"id": "W1", "group": "/Users/demo/self/my-apps", "task": "Here", "state": "ready", "current": true},
        {"id": "W2", "group": "/Users/demo/self/my-apps", "task": "Behind", "state": "ready", "current": false}
    ]}))?;

    page.click("#tasks .card[data-id=W2]")?;

    same(&page.wait_post("focus")?["id"], json!("W2"), "the window the click brings up")?;
    same(&page.eval("[...document.querySelectorAll('#tasks .card[aria-current]')].map(card => card.dataset.id)")?, json!(["W1"]), "the marked card")
}

// Fleet's sub-cards: a project's own windows first, then each sub-project's under its name, all inside the project.
fn names_each_sub_project_between_the_cards_of_its_project(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    let entries = json!([
        {"id": "W1", "group": "/Users/demo/self/m3-labs", "sub": "abc", "task": "ABC deploy", "state": "ready", "current": false},
        {"id": "W2", "group": "/Users/demo/self/m3-labs", "sub": "", "task": "Labs site", "state": "ready", "current": false},
        {"id": "W3", "group": "/Users/demo/self/m3-labs", "sub": "cmt", "task": "CMT draft", "state": "working", "current": true},
        {"id": "W4", "group": "/Users/demo/self/m3-labs", "sub": "abc", "task": "ABC payments", "state": "ready", "current": false}
    ]);
    page.deliver(json!({"type": "tasks", "entries": entries}))?;

    let order = page.eval("[...document.querySelectorAll('#tasks .bar-group > :not([data-ghost])')].map(node => node.className + ':' + node.textContent)")?;

    same(&order, json!(["card:Labs site", "bar-sub:abc", "card:ABC deploy", "card:ABC payments", "bar-sub:cmt", "card:CMT draft"]), "the cards under their sub-projects")
}

// WebKit's compositor scrolls a box that scrolls by itself, and drew the bar a row away from where its cards stood.
fn scrolls_the_task_bar_under_the_wheel_from_the_page(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    let entries: Vec<_> = (1..=40).map(|n| json!({"id": format!("W{n}"), "group": "/Users/demo/self/my-apps", "task": format!("Task {n}"), "state": "ready", "current": n == 1})).collect();
    page.deliver(json!({"type": "tasks", "entries": entries}))?;
    page.settle()?;
    const TITLE: &str = "document.querySelector('#session header').getBoundingClientRect().top";
    let title = page.eval(TITLE)?;

    page.eval("document.querySelector('#tasks .card[data-id=W3]').dispatchEvent(new WheelEvent('wheel', { deltaY: 90, bubbles: true }))")?;

    same(&page.eval("getComputedStyle(document.getElementById('tasks')).overflowY")?, json!("hidden"), "how the task bar overflows")?;
    same(&page.eval(TITLE)?, title, "the title's place after the wheel")?;
    same(&page.eval("document.getElementById('tasks').scrollTop")?, json!(90), "the task bar scroll after the wheel")
}

// Each window draws its own task bar: the one a click brings up takes the clicked bar's scroll, never its own top.
fn keeps_the_task_bar_scrolled_where_it_was_when_a_card_brings_up_its_window(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    let entries: Vec<_> = (1..=40).map(|n| json!({"id": format!("W{n}"), "group": "/Users/demo/self/my-apps", "task": format!("Task {n}"), "state": "ready", "current": n == 1})).collect();
    page.deliver(json!({"type": "tasks", "entries": entries}))?;
    page.settle()?;
    page.eval("document.getElementById('tasks').scrollTop = 120")?;
    let scrolled = page.eval("document.getElementById('tasks').scrollTop")?;

    page.click("#tasks .card[data-id=W6]")?;
    let posted = page.wait_post("focus")?;
    page.eval("document.getElementById('tasks').scrollTop = 0")?;
    page.deliver(json!({"type": "tasksScroll", "top": 120}))?;

    same(&scrolled, json!(120), "the scroll set by the test")?;
    same(&posted, json!({"type": "focus", "id": "W6", "scroll": 120}), "the focus post")?;
    same(&page.eval("document.getElementById('tasks').scrollTop")?, json!(120), "the task bar scroll once told")
}

fn never_says_there_is_no_session(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;

    page.deliver(json!({"type": "tasks", "entries": []}))?;
    page.settle()?;

    same(&page.eval("document.getElementById('tasks').innerText.includes('No session')")?, json!(false), "the empty words")?;
    same(&page.eval("document.querySelector('#tasks .bar').hidden")?, json!(true), "the empty task bar")
}

// A window behind the one in front is hidden and draws no frames: a motion started there would only play once a click
// on its card brings it up, the whole list sliding and fading in as the page shows.
fn changes_the_task_list_of_a_hidden_window_without_motion(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    let card = |id: &str, group: &str, state: &str| json!({"id": id, "group": group, "task": id, "state": state, "current": id == "W1"});
    page.deliver(json!({"type": "tasks", "entries": [card("W1", "/a", "working"), card("W2", "/b", "ready")]}))?;
    page.settle()?;

    page.deliver(json!({"type": "tasks", "entries": [card("W3", "/a", "waiting"), card("W1", "/a", "ready"), card("W4", "/c", "ready")]}))?;

    same(&page.eval("document.visibilityState")?, json!("hidden"), "the test window's page")?;
    same(&page.eval("document.querySelector('#tasks').getAnimations({ subtree: true }).length")?, json!(0), "the motions left to play")?;
    same(&page.eval("document.querySelectorAll('#tasks [data-ghost]').length")?, json!(0), "the cards left fading out")
}

// A session that starts or ends a turn changes one card's colour: the bar keeps its cards, so it neither jumps nor
// flashes its scroll bar under the pointer.
fn repaints_the_task_cards_in_place_when_only_a_state_changes(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    let entries = |working: u32, current: u32| -> Vec<_> { (1..=40).map(|n| json!({"id": format!("W{n}"), "group": "/Users/demo/self/my-apps", "task": format!("Task {n}"), "state": if n == working { "working" } else { "ready" }, "current": n == current})).collect() };
    page.deliver(json!({"type": "tasks", "entries": entries(0, 1)}))?;
    page.settle()?;
    page.eval("document.getElementById('tasks').scrollTop = 120")?;
    page.eval("document.querySelector('#tasks .card[data-id=W6]').kept = true")?;

    page.deliver(json!({"type": "tasks", "entries": entries(6, 2)}))?;

    let card = page.eval("(card => ({ kept: card.kept === true, state: card.dataset.state, label: card.ariaLabel }))(document.querySelector('#tasks .card[data-id=W6]'))")?;
    same(&card, json!({"kept": true, "state": "working", "label": "Task 6, working"}), "the card whose session started a turn")?;
    same(&page.eval("[...document.querySelectorAll('#tasks .card[aria-current]')].map(card => card.dataset.id)")?, json!(["W2"]), "the current card")?;
    same(&page.eval("document.getElementById('tasks').scrollTop")?, json!(120), "the task bar scroll")
}

fn centers_distinct_errors_over_the_chat_until_dismissed(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    for text in ["First problem", "Another problem", "Another problem"] {
        page.deliver(json!({"type": "notice", "text": text}))?;
    }
    page.settle()?;

    let boxes = page.eval("['notice', 'transcript'].map(id => { const r = document.getElementById(id).getBoundingClientRect(); return [Math.round(r.x + r.width/2), Math.round(r.y + r.height/2)] })")?;
    let errors = page.eval("[...document.querySelectorAll('#notice > li strong')].map(node => node.textContent)")?;
    page.click("#notice .b-ghost")?;

    same(&boxes[0], boxes[1].clone(), "the list and chat centers")?;
    same(&errors, json!(["Another problem", "First problem"]), "one card per distinct error")?;
    same(&page.dump()?["notice"], json!("First problem"), "the undismissed error")
}

fn tells_the_link_and_the_last_problem_apart(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;

    page.deliver(json!({"type": "notice", "text": "The worker stopped."}))?;
    let problem = page.dump()?["notice"].clone();
    page.deliver(json!({"type": "link", "state": "reconnecting", "detail": "Reconnecting to the worker…"}))?;
    let held = page.dump()?["notice"].clone();
    page.until("window.vcxChrome.dump().notice", json!("Reconnecting to the worker… The worker stopped."))?;
    let both = page.dump()?["notice"].clone();
    page.deliver(json!({"type": "notice", "text": ""}))?;
    let link = page.dump()?["notice"].clone();
    page.deliver(json!({"type": "link", "state": "connected"}))?;

    same(&json!([problem, held, both, link]), json!(["The worker stopped.", "The worker stopped.", "Reconnecting to the worker… The worker stopped.", "Reconnecting to the worker…"]), "the notices")?;
    same(&page.dump()?["notice"], Value::Null, "the notice once connected")
}

fn shows_no_card_for_a_reconnect_that_ends_within_its_grace(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;

    page.deliver(json!({"type": "link", "state": "reconnecting", "detail": "The session runtime is moving to a new build…"}))?;
    page.deliver(json!({"type": "link", "state": "connected"}))?;
    std::thread::sleep(RECONNECT_GRACE_PAST);
    page.eval("0")?;

    same(&page.dump()?["notice"], Value::Null, "the notice after a quick swap")
}

type Test = fn(&Page) -> Result<(), String>;

/// Past the page's 4 s grace before a reconnect card shows.
const RECONNECT_GRACE_PAST: std::time::Duration = std::time::Duration::from_millis(4500);
const THREAD: &str = "019a7c3e-thread";

/// What a Claude session reports it loaded, as the worker's snapshot carries it; the view passes it to the page.
fn loaded(page: &Page) -> Result<(), String> {
    let mut snapshot = demo()?;
    let reported = json!({"threadID": THREAD,
        "hooks": ["gateguard.py · PreToolUse · trusted · Checks a tool call before it runs.", "gateguard.py · UserPromptSubmit · configured · Checks a prompt before it is sent.",
            "memory.sh · SessionStart · disabled · Loads context when a session starts."],
        "skills": ["deep", "council"], "mcp": ["lightpanda · connected · Tools: goto"], "instructions": ["~/.claude/CLAUDE.md", "~/self/my-apps/CLAUDE.md"],
        "recalledRules": ["24/11: An S3 HeadObject 403 does not prove denied uploads."],
        "providerCommands": [{"name": "/council", "detail": "Convenes a council"}, {"name": "/deep", "detail": "Deep mode"}], "builtinCommands": []});
    for (key, value) in reported.as_object().ok_or("the report is an object")? {
        snapshot[key] = value.clone();
    }
    page.show(&snapshot).map(drop)
}

fn names(rows: &Value) -> Value {
    json!(rows.as_array().into_iter().flatten().map(|row| row[0].clone()).collect::<Vec<_>>())
}

/// Opens the Settings sheet from its box, clicks one of its side bar's cards for real and waits for its list: the page
/// may take the click after the next read.
fn open_list(page: &Page, card: &str) -> Result<(), String> {
    settings_row(page, card)?;
    page.until("window.vcxChrome.dump().capability?.title ?? null", json!(card))
}

fn counts_what_the_session_loaded_on_its_cards(page: &Page) -> Result<(), String> {
    loaded(page)?;

    let cards = page.dump()?["capabilities"].clone();

    let counts: Vec<(Value, Value)> = cards.as_array().into_iter().flatten().map(|card| (card["title"].clone(), card["count"].clone())).collect();
    same(&json!(counts[..3]), json!([["Hooks", 2], ["Skills", 2], ["Commands", counts[2].1]]), "the first counts")?;
    check(counts[2].1.as_u64().is_some_and(|commands| commands > 0), "the composer's commands are counted")?;
    same(&json!(counts[3..]), json!([["MCP", 1], ["Instructions", 2], ["RAG", 1]]), "the last counts")
}

fn opens_a_capability_list_and_narrows_it_to_what_is_typed(page: &Page) -> Result<(), String> {
    loaded(page)?;
    open_list(page, "Hooks")?;
    let opened = page.dump()?;

    page.type_into("#settings .panel.on .cap input", "memory")?;
    let narrowed = page.dump()?["capability"].clone();
    page.type_into("#settings .panel.on .cap input", "nothing like it")?;
    let none = page.dump()?["capability"]["none"].clone();
    page.eval("document.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}))")?;

    same(&opened["capability"]["title"], json!("Hooks"), "the list opened")?;
    same(&names(&opened["capability"]["rows"]), json!(["gateguard.py", "memory.sh"]), "a hook's events under its one name")?;
    check(opened["capabilities"][0]["open"] == true, "the glass on the Hooks card")?;
    same(&names(&narrowed["rows"]), json!(["memory.sh"]), "the list narrowed")?;
    same(&none, json!("No matches"), "nothing left")?;
    same(&page.dump()?["capability"], Value::Null, "the list after Escape")
}

fn leaves_the_providers_skills_out_of_the_commands(page: &Page) -> Result<(), String> {
    loaded(page)?;

    open_list(page, "Commands")?;

    let rows = names(&page.dump()?["capability"]["rows"]);
    check(!rows.as_array().unwrap().iter().any(|name| name == "council" || name == "deep"), format!("no skill among the commands: {rows}"))?;
    check(rows.as_array().unwrap().iter().any(|name| name == "model"), format!("vcx's own commands are there: {rows}"))
}

fn opens_an_md_file_from_its_list(page: &Page) -> Result<(), String> {
    loaded(page)?;
    open_list(page, "Instructions")?;

    page.click("#settings .panel.on .item")?;

    same(&page.wait_post("open")?, json!({"type": "open", "href": "~/.claude/CLAUDE.md"}), "the file opened")
}

fn names_a_recalled_line_after_its_errors_section(page: &Page) -> Result<(), String> {
    let rules = ["24/11: An S3 HeadObject 403 does not prove denied uploads.", "A line with no date and no known section."];
    page.show(&demo()?)?;
    page.deliver(json!({"type": "patch", "meta": {"ready": true, "recalledRules": rules, "recalledRuleSections": {rules[0]: "Before I say it"}}}))?;

    open_list(page, "RAG")?;

    same(&names(&page.dump()?["capability"]["rows"]), json!(["Before I say it", "ERRORS line"]), "each line named after its section")
}

fn copies_the_session_id_through_the_core(page: &Page) -> Result<(), String> {
    loaded(page)?;

    settings_row(page, "Session")?;
    page.click("#session-id")?;

    same(&page.wait_post("copy")?, json!({"type": "copy", "text": THREAD}), "the copy")?;
    page.until("(document.getAnimations().forEach(motion => motion.finish()), window.vcxChrome.dump().sessionID.label)", json!("COPIED"))
}

fn escape(page: &Page) -> Result<(), String> {
    page.eval("document.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}))").map(drop)
}

/// What the core answers a `settings` post with: vcx-config's `Settings::page`, plus what the session runs in the background.
fn settings() -> Value {
    json!({"type": "settings", "home": "/Users/demo", "account": "Work Claude",
        "provider": "claude", "mode": "bypass",
        "fallbackOrder": [{"id": "claude-work", "name": "Work Claude", "provider": "claude", "enabled": true, "availableAfter": null},
            {"id": "codex-default", "name": "Default Codex", "provider": "codex", "enabled": false, "availableAfter": 4_102_444_800_u64},
            {"id": "qwen", "name": "Qwen", "provider": "qwen", "enabled": true, "availableAfter": null},
            {"id": "agy", "name": "Antigravity", "provider": "agy", "enabled": true, "availableAfter": null}],
        "accounts": [{"id": "claude-work", "name": "Work Claude", "provider": "claude", "enabled": true, "home": "~/.claude-work", "signedIn": "work@example.com", "availableAfter": null},
            {"id": "codex-default", "name": "Default Codex", "provider": "codex", "enabled": false, "home": null, "signedIn": null, "availableAfter": 4_102_444_800_u64}],
        "qwen": {"host": "pc", "url": "http://pc.local:11434/api/chat", "proxy": "", "model": "qwen3.5-9b-abl", "wake": false}})
}

/// Clicks the Settings pill, unless the sheet is open already, then the card of `name` in its side bar.
fn settings_row(page: &Page, name: &str) -> Result<(), String> {
    if page.dump()?["settings"].is_null() {
        page.click("#chips [data-chip=settings]")?;
    }
    page.click(&format!("#settings .card[data-card={name}]"))
}

fn tab(page: &Page, name: &str) -> Result<Value, String> {
    page.click(&format!("#settings .card[data-card={name}]"))?;
    page.settle()?;
    Ok(page.dump()?["settings"].clone())
}

fn opens_the_settings_on_the_session_tab_and_asks_the_core_for_the_rest(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;

    settings_row(page, "Session")?;

    same(&page.wait_post("settings")?, json!({"type": "settings"}), "the settings post")?;
    let shown = page.dump()?["settings"].clone();
    same(&shown["tab"], json!("Session"), "the first tab")?;
    same(&shown["rows"], json!([["Model", "Fable 5.2 - high"], ["Directory", "~/projects/vcx"], ["Mode", "ask"], ["Context", "42K tokens"], ["Repository", "@main"]]), "the running model, then the status bar's other pills")?;
    same(&json!([&shown["pressed"], &shown["fields"]]), json!([[], []]), "nothing to press or type: the tab only tells")
}

fn shows_the_accounts_and_qwen_the_core_sends(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    settings_row(page, "Session")?;
    let waiting = tab(page, "Accounts")?["rows"].clone();

    page.deliver(settings())?;

    let shown = tab(page, "Accounts")?;
    let (accounts, parts) = (shown["rows"].clone(), shown["parts"].clone());
    same(&waiting[0], json!(["Reading the accounts…"]), "the accounts before the core answers")?;
    picture(page, "accounts.png")?;
    same(&parts, json!([["Claude Code"], ["Codex", "Disabled"], ["Qwen · pc.local:11434", "In use"], ["Antigravity"], ["Add"]]), "each account, the Qwen endpoint and Antigravity, bare until a week is read")?;
    same(&names(&accounts), json!(["Add model or connection"]), "closed, a block tells nothing past its band, then the one way in")?;
    same(accounts.as_array().unwrap().last().unwrap(), json!(["Add model or connection", "Claude, Codex or a local URL"]), "the one way in, under everything")?;
    open_block(page, "claude-work")?;
    let login = tab(page, "Accounts")?["rows"].clone();
    open_block(page, "qwen")?;
    let qwen = tab(page, "Accounts")?["rows"].clone();
    same(&json!(login.as_array().map(|rows| rows[..2].to_vec())), json!([["Provider", "Claude"], ["Account", "work@example.com"]]), "a subscription, opened: its provider and who it is signed in as")?;
    same(&json!(qwen.as_array().map(|rows| rows[..4].to_vec())), json!([["Provider", "Qwen"], ["Endpoint", "http://pc.local:11434/api/chat"], ["Proxy", "None"], ["Model", "qwen3.5-9b-abl"]]), "the Qwen endpoint no window has read yet, opened")
}

fn lists_the_connections_he_has_and_opens_the_one_way_in(page: &Page) -> Result<(), String> {
    let mut snapshot = demo()?;
    snapshot["provider"] = json!("qwen");
    snapshot["providerLabel"] = json!("Qwen");
    snapshot["models"] = json!(["qwen4-35b-a3b", "qwen3.5-9b-abl"]);
    snapshot["modelServers"] = json!({"qwen4-35b-a3b": "extensa", "qwen3.5-9b-abl": "ollama"});
    // The window talks to Ollama; extensa answers too but was never added, so it stays out of the sheet.
    snapshot["modelServices"] = json!([
        {"name": "extensa", "url": "http://pc.local:8087/v1/chat/completions", "answering": true, "models": ["qwen4-35b-a3b"]},
        {"name": "ollama", "url": "http://pc.local:11434/api/chat", "answering": true, "models": ["qwen3.5-9b-abl"]},
    ]);
    page.show(&snapshot)?;
    settings_row(page, "Session")?;
    let mut sent = settings();
    sent["qwen"]["servers"] = json!(["http://10.0.0.5:9000"]);
    page.deliver(sent)?;

    let shown = tab(page, "Accounts")?;
    open_block(page, "qwen")?;
    let used = tab(page, "Accounts")?;
    open_block(page, "http://10.0.0.5:9000")?;
    let added = tab(page, "Accounts")?;
    same(&shown["parts"], json!([["Claude Code"], ["Codex", "Disabled"], ["Qwen · ollama", "In use"], ["Qwen · 10.0.0.5:9000", "Not read yet"], ["Antigravity"], ["Add"]]), "the connections he has, then the way in")?;
    same(&names(&shown["rows"]), json!(["Add model or connection"]), "closed, a connection tells nothing past its band")?;
    same(&shown["fields"], json!([]), "nothing to type over until a block is opened")?;
    same(&json!(used["rows"].as_array().map(|rows| rows[4..9].to_vec())), json!([["Name", "Rename"], ["Endpoint", "Set"], ["Proxy", "Set"], ["State", "Enabled", "Disabled"], ["Delete", "Qwen · ollama"]]), "the endpoint in use, opened: an account's rows around its own values, no model to set")?;
    same(&used["fields"], json!(["Qwen · ollama", "http://pc.local:11434/api/chat", "None"]), "the name, the endpoint and the proxy, to type over")?;
    same(&json!(added["rows"].as_array().map(|rows| rows[2..6].to_vec())), json!([["Name", "Rename"], ["Endpoint", "Use this one"], ["State", "Enabled", "Disabled"], ["Delete", "Qwen · 10.0.0.5:9000"]]), "a server he added, opened: the same rows around the move of Qwen to it")?;

    page.eval(OPEN_ADD)?;
    page.settle()?;
    let asked = tab(page, "Accounts")?;
    same(&json!(asked["rows"].as_array().map(|rows| rows[6..].to_vec()).map(|rows| names(&json!(rows)))), json!(["Claude account", "Codex account", "Claude token", "Local model", "Cancel"]), "the kinds of connection, and a way back")?;
    same(&asked["fields"], json!(["Qwen · 10.0.0.5:9000", "What claude setup-token prints", "URL of a service to talk to"]), "under the open block's name: a token is pasted, a local one is a URL")
}

/// Clicks the block of the Accounts tab named `id`, which opens it or closes it again.
fn open_block(page: &Page, id: &str) -> Result<(), String> {
    page.eval(&format!("[...document.querySelectorAll('#settings .panel.on .part')].find(part => part.dataset.block === '{id}').querySelector('.band').click()"))?;
    page.eval("document.getAnimations().forEach(motion => motion.finish())")?;
    page.settle()
}

fn opens_antigravity_like_an_account_to_rename_disable_or_delete_it(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    settings_row(page, "Session")?;
    let mut sent = settings();
    sent["connections"] = json!({"qwen": {"name": "PC Qwen"}, "agy": {"enabled": false}});
    sent["agy"] = json!({"signedIn": "agy@example.com"});
    page.deliver(sent)?;
    let shown = tab(page, "Accounts")?;

    open_block(page, "agy")?;
    let opened = tab(page, "Accounts")?;
    page.type_into("#settings .panel.on .part.editing input", "Work Gemini")?;
    page.click("#settings .panel.on .part.editing .choice")?;
    let renamed = page.wait_post("command")?;
    page.click("#settings .panel.on .part.editing .choices .choice:first-child")?;
    let enabled = page.wait_post("command")?;
    page.eval("document.querySelector('#settings .panel.on .fact.danger').click()")?;
    page.eval("document.querySelector('#settings-ask .drop').click()")?;

    same(&json!([renamed["text"], enabled["text"], page.wait_post("command")?["text"]]), json!(["/account rename agy Work Gemini", "/account enable agy", "/account remove agy"]), "each change sent to the core as an account's")?;
    same(&json!([&shown["parts"][2], &shown["parts"][3]]), json!([["PC Qwen", "In use"], ["Antigravity", "Disabled"]]), "Qwen under the name he gave it, Antigravity as he disabled it")?;
    same(&json!(opened["rows"].as_array().map(|rows| rows[..2].to_vec())), json!([["Provider", "Antigravity"], ["Account", "agy@example.com"]]), "Antigravity told as a subscription: its provider and who it is signed in as")?;
    same(&json!(opened["rows"].as_array().map(|rows| rows[2..6].to_vec())), json!([["Name", "Rename"], ["Default model", "Set"], ["State", "Enabled", "Disabled"], ["Delete", "Antigravity"]]), "the rows of any account")?;
    same(&json!([&opened["fields"], &opened["pressed"]]), json!([["Antigravity", "Provider default"], ["Disabled"]]), "its name to type over and its state")
}

fn offers_qwen_and_antigravity_again_once_he_deleted_them(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    settings_row(page, "Session")?;
    let mut sent = settings();
    sent["connections"] = json!({"qwen": {"removed": true}, "agy": {"removed": true}});
    page.deliver(sent)?;
    let shown = tab(page, "Accounts")?;

    page.eval(OPEN_ADD)?;
    page.settle()?;
    let asked = tab(page, "Accounts")?;
    page.eval("[...document.querySelectorAll('#settings .panel.on .fact')].find(node => node.innerText.startsWith('Antigravity')).click()")?;

    same(&page.wait_post("command")?, json!({"type": "command", "text": "/account add agy"}), "the one brought back")?;
    same(&shown["parts"], json!([["Claude Code"], ["Codex", "Disabled"], ["Add"]]), "no block for a connection he deleted")?;
    same(&names(&asked["rows"]), json!(["Claude account", "Codex account", "Claude token", "Local model", "Qwen", "Antigravity", "Cancel"]), "both among the kinds of connection to add")
}

fn opens_an_account_on_a_click_to_rename_disable_or_delete_it(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    settings_row(page, "Session")?;
    page.deliver(settings())?;
    tab(page, "Accounts")?;

    open_block(page, "claude-work")?;
    let opened = tab(page, "Accounts")?;
    page.eval("document.querySelector('#settings .panel.on .fact.danger').click()")?;
    let question = page.eval("(ask => ask.hidden ? null : [...ask.querySelectorAll('p, button')].map(node => node.textContent))(document.getElementById('settings-ask'))")?;
    page.eval("document.querySelector('#settings-ask .drop').click()")?;
    let command = page.wait_post("command")?;
    page.eval("document.querySelector('#settings .panel.on .band.opens').click()")?;
    page.settle()?;

    same(&json!([&opened["parts"][0], &opened["parts"][1]]), json!([["Claude Code", "Done"], ["Codex", "Disabled"]]), "the block clicked, open, the others as they were")?;
    same(&json!(opened["rows"].as_array().map(|rows| rows[..6].to_vec())), json!([["Provider", "Claude"], ["Account", "work@example.com"], ["Name", "Rename"], ["Default model", "Set"], ["State", "Enabled", "Disabled"], ["Delete", "Work Claude"]]), "open, what it tells, then what he can change of it")?;
    same(&json!([&opened["fields"], &opened["pressed"]]), json!([["Work Claude", "Provider default"], ["Enabled"]]), "its name and default model to type over, and its state")?;
    same(&question, json!(["Delete Work Claude from VCX?", "Keep", "Delete"]), "the question before it is deleted")?;
    same(&command, json!({"type": "command", "text": "/account remove claude-work"}), "the removal sent to the core")?;
    same(&page.dump()?["settings"]["parts"][0], json!(["Claude Code"]), "the block once its band is clicked")
}

fn shows_each_account_its_week_in_place_of_its_state(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    settings_row(page, "Session")?;
    let mut sent = settings();
    sent["accounts"].as_array_mut().unwrap().push(json!({"id": "claude-token", "name": "Claude account 2", "provider": "claude", "enabled": true, "home": null, "signedIn": null, "tokenEnding": "-123", "availableAfter": 4_102_444_800_u64}));
    page.deliver(sent)?;
    let asked = page.wait_post("quota")?;

    page.deliver(json!({"type": "quota", "lines": [{"agent": "Claude · Work Claude", "fiveHour": "12%", "week": "40% - reset Thu 18h00", "account": "claude-work"},
        {"agent": "Claude · Claude account 2", "fiveHour": "–", "week": "–", "account": "claude-token"}, {"agent": "Antigravity · Gemini", "fiveHour": "–", "week": "100% - reset Sun 09h05", "account": "agy"},
        {"agent": "Grok web", "fiveHour": "–", "week": "7 today", "account": ""}]}))?;

    let shown = tab(page, "Accounts")?;
    let hues = page.eval("[...document.querySelectorAll('#settings .panel.on .band .week')].map(week => getComputedStyle(week).color)")?;
    same(&asked, json!({"type": "quota"}), "the quota asked when the sheet opens")?;
    same(&shown["parts"], json!([["Claude Code", "Work Claude", "40% wk"], ["Codex", "Disabled"], ["Claude Code", "Claude account 2"], ["Qwen · pc.local:11434", "In use"], ["Antigravity", "100% wk"], ["Add"]]), "the week on its account, none for an unread one, even resting")?;
    same(&hues, json!(["rgb(95, 115, 17)", "rgb(115, 17, 17)"]), "each week in the usage pill's hue for its share: green toward red")?;
    same(&names(&shown["rows"]), json!(["Add model or connection"]), "no line for when a resting account comes back, no button to move the window")
}

const IN_USE: &str = "[...document.querySelectorAll('#settings .panel.on .part.in-use')].map(part => part.dataset.block)";

fn sets_the_model_a_login_opens_on_from_its_block(page: &Page) -> Result<(), String> {
    let mut snapshot = demo()?;
    snapshot["models"] = json!(["claude-fable-5-2", "claude-opus-5-5"]);
    snapshot["provider"] = json!("claude");
    snapshot["defaultModel"] = json!("claude-fable-5-2");
    page.show(&snapshot)?;
    settings_row(page, "Session")?;
    let mut sent = settings();
    sent["accounts"][0]["model"] = json!("claude-fable-5-2");
    page.deliver(sent)?;
    let closed = tab(page, "Accounts")?["rows"].clone();

    page.eval("document.querySelector('#settings .panel.on .part[data-block=claude-work]').click()")?;
    page.settle()?;
    let opened = page.dump()?["settings"]["rows"].clone();
    let chips = page.eval("[...document.querySelectorAll('#settings .panel.on [aria-label=\"Default model\"] button')].map(node => [node.textContent, node.getAttribute('aria-pressed')])")?;
    page.eval("[...document.querySelectorAll('#settings .panel.on [aria-label=\"Default model\"] button')].find(node => node.textContent === 'Opus 5.5').click()")?;

    same(&json!([&closed, &opened[2]]), json!([[["Add model or connection", "Claude, Codex or a local URL"]], ["Default model", "Fable 5.2"]]), "the model it opens on, told once opened")?;
    same(&chips, json!([["Default: Fable 5.2", "false"], ["Fable 5.2", "true"], ["Opus 5.5", "false"]]), "its provider's models, the one set pressed")?;
    same(&page.wait_post("command")?, json!({"type": "command", "text": "/account model claude-work claude-opus-5-5"}), "the pick sent to the core")
}

fn shows_only_the_quota_of_the_account_this_window_runs_on(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    page.open_popover("tokens", "quota")?;

    page.deliver(json!({"type": "quota", "accountId": "claude-work", "lines": [{"agent": "Claude · Work Claude", "fiveHour": "12%", "week": "40%", "account": "claude-work"},
        {"agent": "Claude · Home Claude", "fiveHour": "3%", "week": "9%", "account": "claude-home"}, {"agent": "Codex · Codex", "fiveHour": "–", "week": "100%", "account": "codex-default"},
        {"agent": "Grok web", "fiveHour": "–", "week": "7 today", "account": ""}]}))?;

    let agents = page.eval("[...document.querySelectorAll('#popover .vcx-table tbody td:first-child')].map(node => node.textContent)")?;
    same(&agents, json!(["Claude · Work Claude", "Grok web"]), "the window's account, then the web prompts")
}

const OPEN_ADD: &str = "[...document.querySelectorAll('#settings .fact')].find(node => node.innerText.includes('Add model or connection')).click()";

fn adds_a_claude_account_from_a_pasted_token_behind_the_sheet(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    settings_row(page, "Session")?;
    let mut sent = settings();
    sent["accountId"] = json!("claude-work");
    sent["accounts"].as_array_mut().unwrap().push(json!({"id": "claude-token", "name": "Claude account 2", "provider": "claude", "enabled": true, "home": null, "signedIn": null, "tokenEnding": "-123", "availableAfter": null}));
    page.deliver(sent)?;
    let rows = tab(page, "Accounts")?["rows"].clone();
    let used = page.eval(IN_USE)?;
    page.eval(OPEN_ADD)?;
    page.settle()?;

    let left = page.eval("(() => { const field = document.querySelector('#settings .entry input.secret'); field.focus(); field.value = ' sk-ant-oat01-abc '; field.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true})); return field.value; })()")?;
    let command = page.wait_post("command")?;
    page.deliver(json!({"type": "login", "text": "Account added. Enable the accounts to use for fallback.", "signingIn": false}))?;

    let shown = tab(page, "Accounts")?;
    open_block(page, "claude-token")?;
    let token = tab(page, "Accounts")?["rows"][1].clone();
    same(&json!([used, &rows, token]), json!([["claude-work"], [["Add model or connection", "Claude, Codex or a local URL"]], ["Account", "Token …-123"]]), "the window's account in a blue border, and the one on a token once opened")?;
    same(&command, json!({"type": "command", "text": "/login claude sk-ant-oat01-abc"}), "the token sent to the core")?;
    same(&left, json!(""), "the field once the token left")?;
    same(&shown["parts"][5], json!(["Account status"]), "what the core answered, in the sheet")?;
    same(&shown["rows"][0], json!(["Account added. Enable the accounts to use for fallback."]), "its words")?;
    same(&composer_value(page)?, json!(""), "the composer")
}

fn says_what_runs_in_the_background_and_on_which_account(page: &Page) -> Result<(), String> {
    let mut snapshot = demo()?;
    snapshot["backgroundTasks"] = json!(2);
    page.show(&snapshot)?;
    settings_row(page, "Session")?;
    page.deliver(settings())?;

    let shown = tab(page, "Background")?;

    same(&shown["parts"], json!([["Agent background tasks", "2 running"]]), "the work that brings in an agent, with its state")?;
    check(shown["rows"][1][0].as_str().is_some_and(|detail| detail.contains("Work Claude's tokens")), "the account the tasks spend")
}

fn leaves_background_tasks_out_of_a_window_that_is_not_claude(page: &Page) -> Result<(), String> {
    let mut snapshot = demo()?;
    snapshot["providerLabel"] = json!("Qwen");
    page.show(&snapshot)?;
    settings_row(page, "Session")?;
    page.deliver(settings())?;

    let shown = tab(page, "Background")?;

    same(&shown["parts"], json!([]), "the jobs of a Qwen window")?;
    check(shown["rows"][1][0].as_str().is_some_and(|line| line.starts_with("Nothing in this window")), "the line that says so")
}

fn lists_the_keyboard_shortcuts_by_group_with_shared_keys_in_two_groups(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    settings_row(page, "Session")?;

    let shown = tab(page, "Keys")?;

    same(&shown["parts"], json!([["Textbox"], ["Chat"], ["Window"]]), "the groups")?;
    same(&json!(shown["rows"].as_array().map(Vec::len)), json!(18), "the shortcuts")?;
    same(&shown["rows"][1], json!(["⇧", "↩", "New line"]), "what Shift-Return does in the composer")?;
    same(&shown["rows"][2], json!(["⇧", "↩", "On an empty textbox, send the waiting prompt now"]), "what it does to the turn")?;
    same(&json!([shown["rows"][8], shown["rows"][14]]), json!([["esc", "Stop the turn"], ["esc", "Close find, a preview or a panel"]]), "what Escape does in each of its two groups")?;
    let names = shown["rows"].as_array().into_iter().flatten().filter_map(|row| row.as_array()?.last()?.as_str()).collect::<Vec<_>>();
    check(!names.iter().any(|name| ["New window", "Open project"].contains(name)), "a removed shortcut is listed")
}

/// The Keys panel open with the row of shortcut `id` picked by one click. The keys pressed next hold no ⌘: the
/// window is never key, and the application drops a ⌘ key no menu takes.
fn picked_row(page: &Page, id: &str) -> Result<String, String> {
    let row = format!("#settings .shortcut[data-id={id}]");
    page.show(&demo()?)?;
    settings_row(page, "Keys")?;
    page.settle()?;
    page.click(&row)?;
    Ok(row)
}

fn row_words(page: &Page, row: &str) -> Result<Value, String> {
    page.eval(&format!("document.querySelector({row:?}).innerText.trim().split('\\n').filter(Boolean)"))
}

fn changes_a_shortcuts_keys_after_a_click_on_its_row_then_on_its_keys(page: &Page) -> Result<(), String> {
    let row = picked_row(page, "find")?;
    let untouched = page.posted("shortcut").is_empty();

    page.click(&format!("{row} .caps"))?;
    page.press(input::Key::Char('j'), NSEventModifierFlags::Control)?;

    check(untouched, "the first click on the row already changed it")?;
    same(&page.wait_post("shortcut")?, json!({"type": "shortcut", "id": "find", "keys": "ctrl+j"}), "the change sent to the core")?;
    same(&row_words(page, &row)?, json!(["⌃", "J", "Find in the chat"]), "the row")
}

fn renames_a_shortcut_after_a_click_on_its_row_then_on_its_name(page: &Page) -> Result<(), String> {
    let row = picked_row(page, "find")?;

    page.click(&format!("{row} .action"))?;
    page.type_into(&format!("{row} input"), "Search")?;
    page.press(input::Key::Return, NSEventModifierFlags::empty())?;

    same(&page.wait_post("shortcut")?, json!({"type": "shortcut", "id": "find", "name": "Search"}), "the change sent to the core")?;
    same(&row_words(page, &row)?, json!(["⌘", "F", "Search"]), "the row")?;
    same(&page.dump()?["settings"]["tab"], json!("Keys"), "the sheet after Return")
}

fn refuses_keys_another_shortcut_has_and_says_whose(page: &Page) -> Result<(), String> {
    let row = picked_row(page, "send")?;

    page.click(&format!("{row} .caps"))?;
    page.press(input::Key::Tab, NSEventModifierFlags::empty())?;
    page.settle()?;

    same(&page.dump()?["settings"]["parts"][0], json!(["Textbox", "Already: Complete a command"]), "why the keys were refused")?;
    check(page.posted("shortcut").is_empty(), "the refused keys were sent to the core")
}

fn shows_a_shortcut_another_window_changed(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    settings_row(page, "Keys")?;

    page.deliver(json!({"type": "shortcuts", "shortcuts": {"send": {"keys": "cmd+enter", "name": "Send it"}}}))?;
    page.settle()?;

    same(&row_words(page, "#settings .shortcut[data-id=send]")?, json!(["⌘", "↩", "Send it"]), "the row")
}

fn runs_a_settings_choice_behind_the_sheet_and_leaves_the_composer_alone(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    page.type_into("#input", DRAFT)?;
    settings_row(page, "Session")?;
    page.deliver(settings())?;
    tab(page, "Accounts")?;
    open_block(page, "claude-work")?;

    page.click("#settings .panel.on .part.editing .choices .choice:last-child")?;

    same(&page.wait_post("command")?, json!({"type": "command", "text": "/account disable claude-work"}), "the command sent to the core")?;
    same(&page.dump()?["settings"]["tab"], json!("Accounts"), "the sheet after the choice")?;
    same(&composer_value(page)?, json!(DRAFT), "the composer's draft")
}

fn opens_the_sheet_from_the_settings_pill_with_the_session_id_and_what_the_session_loaded(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;

    page.click("#chips [data-chip=settings]")?;
    let opened = page.dump()?["settings"].clone();
    page.settle()?;
    let box_shown = page.eval("getComputedStyle(document.querySelector('#chips [data-chip=settings]')).visibility")?;
    let id_in_bar = page.eval("!!document.querySelector('#settings .bar #session-id')")?;
    settings_row(page, "Keys")?;

    same(&opened["tab"], json!("Session"), "the tab the pill opens")?;
    same(&box_shown, json!("visible"), "the pill while the sheet is open")?;
    same(&id_in_bar, json!(true), "Session ID in the sheet's title bar")?;
    same(&page.dump()?["settings"]["tab"], json!("Keys"), "the tab the Keys card opens")?;
    same(&json!(page.dump()?["capabilities"].as_array().map(Vec::len)), json!(6), "the capability cards in the side bar")?;
    escape(page)?;
    page.settle()?;
    same(&page.eval("document.getElementById('settings').hidden")?, json!(true), "the sheet hidden once it closed")
}

fn keeps_the_side_bar_in_place_whatever_the_panel_holds(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    settings_row(page, "Session")?;
    page.deliver(settings())?;
    let place = "(r => [r.top, r.left, r.height])(document.querySelector('#settings .side').getBoundingClientRect())";

    let places: Vec<Value> = ["Session", "Fallback", "Background", "Keys"].iter().map(|name| tab(page, name).and_then(|_| page.eval(place))).collect::<Result<_, _>>()?;

    same(&json!(places.iter().all(|at| *at == places[0])), json!(true), &format!("the side bar's place on each panel {places:?}"))
}

/// Drags the `from`-th item of the fallback list `by` places with pointer events, as a mouse does.
fn drag_fallback(page: &Page, from: usize, by: i64) -> Result<(), String> {
    page.eval(&format!("(() => {{
        const items = [...document.querySelectorAll('#settings .panel.on .rank .item')], item = items[{from}];
        const pitch = items[1].getBoundingClientRect().top - items[0].getBoundingClientRect().top, r = item.getBoundingClientRect();
        const at = (type, y, target) => target.dispatchEvent(new PointerEvent(type, {{ bubbles: true, clientX: r.left + 40, clientY: y, button: 0, pointerId: 1 }}));
        const y = r.top + r.height / 2;
        at('pointerdown', y, item);
        at('pointermove', y + {by} * pitch / 2, window);
        at('pointermove', y + {by} * pitch, window);
        at('pointerup', y + {by} * pitch, window);
        return true;
    }})()"))
    .map(drop)
}

fn reorders_the_fallback_accounts_by_drag_and_saves_the_order(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    settings_row(page, "Session")?;
    let mut sent = settings();
    sent["fallbackOrder"][1]["enabled"] = json!(true);
    sent["fallbackOrder"].as_array_mut().unwrap().push(json!({"id": "claude-home", "name": "Home Claude", "provider": "claude", "enabled": true, "availableAfter": null}));
    sent["fallbackOrder"].as_array_mut().unwrap().push(json!({"id": "claude-old", "name": "Old Claude", "provider": "claude", "enabled": false, "availableAfter": null}));
    page.deliver(sent.clone())?;
    let shown = tab(page, "Fallback")?;
    let order = "[...document.querySelectorAll('#settings .panel.on .rank')].map(list => [...list.querySelectorAll('.item b')].map(name => name.textContent))";
    let before = page.eval(order)?;

    drag_fallback(page, 2, -2)?;

    same(&page.wait_post("command")?, json!({"type": "command", "text": "/fallback claude-home claude-work codex-default qwen agy claude-old"}), "the order sent to the worker, those outside the chain after it")?;
    page.settle()?;
    let after = page.eval(order)?;
    page.deliver(sent)?;
    same(&shown["parts"], json!([["Order", "Drag to reorder"], ["Outside the chain", "Manual change only"]]), "the chain, then what only a manual change reaches")?;
    same(&before, json!([["Work Claude", "Default Codex", "Home Claude"], ["Qwen", "Antigravity", "Old Claude"]]), "his enabled Claude and Codex accounts in the chain, the rest outside it")?;
    same(&after, json!([["Home Claude", "Work Claude", "Default Codex"], ["Qwen", "Antigravity", "Old Claude"]]), "the order once dropped")?;
    same(&page.eval(order)?, json!([["Home Claude", "Work Claude", "Default Codex"], ["Qwen", "Antigravity", "Old Claude"]]), "the dropped order over a read the worker has not written yet")
}

fn shows_each_fallback_account_the_usage_it_rests_on(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    settings_row(page, "Session")?;
    let mut sent = settings();
    sent["fallbackOrder"][0]["availableAfter"] = json!(4_102_444_800_u64);
    for (id, name, after) in [("claude-home", "Home Claude", json!(4_102_444_800_u64)), ("claude-spare", "Spare Claude", json!(null)), ("claude-new", "New Claude", json!(4_102_444_800_u64))] {
        sent["fallbackOrder"].as_array_mut().unwrap().push(json!({"id": id, "name": name, "provider": "claude", "enabled": true, "availableAfter": after}));
    }
    page.deliver(sent)?;
    page.deliver(json!({"type": "quota", "lines": [{"agent": "Claude · Work Claude", "fiveHour": "12%", "week": "100% - reset Thu 18h00", "account": "claude-work"},
        {"agent": "Claude · Home Claude", "fiveHour": "100% - reset 2h50m", "week": "40% - reset Thu 18h00", "account": "claude-home"},
        {"agent": "Claude · Spare Claude", "fiveHour": "100% - reset 2h50m", "week": "30% - reset Thu 18h00", "account": "claude-spare"},
        {"agent": "Claude · New Claude", "fiveHour": "–", "week": "–", "account": "claude-new"}]}))?;

    tab(page, "Fallback")?;

    let items = page.eval("[...document.querySelectorAll('#settings .panel.on .rank .item')].map(item => [...item.querySelectorAll('b, .state, .week')].map(told => told.textContent))")?;
    let pill = page.eval("(week => [getComputedStyle(week).color, week.nextElementSibling.getBoundingClientRect().left - week.getBoundingClientRect().right])(document.querySelector('#settings .panel.on .rank .week'))")?;
    same(&items, json!([["Work Claude", "100% wk"], ["Home Claude", "100% 5h"], ["Spare Claude", "30% wk"], ["New Claude"], ["Default Codex", "Disabled"], ["Qwen"], ["Antigravity"]]),
        "the week, or the 5 hours an account rests on, none for an unread one, no time it comes back")?;
    same(&pill, json!(["rgb(115, 17, 17)", 10]), "the week in the usage pill's hue, against the grip on the right")
}

fn opens_the_settings_with_command_comma_and_closes_them_on_escape(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;

    page.eval("document.dispatchEvent(new KeyboardEvent('keydown', {key: ',', metaKey: true, bubbles: true}))")?;
    let opened = page.dump()?["settings"]["tab"].clone();
    escape(page)?;

    same(&opened, json!("Session"), "the sheet ⌘, opens")?;
    same(&page.dump()?["settings"], Value::Null, "the sheet after Escape")
}

fn keeps_the_sheet_680_by_675_and_each_value_inside_its_block(page: &Page) -> Result<(), String> {
    let mut snapshot = demo()?;
    snapshot["cwd"] = json!("/Users/demo/projects/a-folder-name-long-enough-to-run-past-the-block-it-sits-in/and-deeper-still");
    page.show(&snapshot)?;

    settings_row(page, "Session")?;

    let size = page.eval("(r => [r.width, r.height])(document.getElementById('settings').getBoundingClientRect())")?;
    let inside = page.eval("[...document.querySelectorAll('#settings .panel.on .fact')].every(block => { const b = block.getBoundingClientRect(), v = block.lastElementChild.getBoundingClientRect(); return v.right <= b.right && v.left >= b.left; })")?;
    same(&size, json!([680, 675]), "the sheet's size")?;
    same(&inside, json!(true), "every value inside its block")
}

fn shows_the_sign_in_and_cancels_it(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    page.deliver(json!({"type": "login", "text": "Complete sign-in in your browser.", "signingIn": true}))?;
    let shown = page.dump()?["login"].clone();

    page.click("#login .foot button")?;

    same(&shown, json!({"title": "Account sign-in", "text": "Complete sign-in in your browser.", "button": "Cancel"}), "the sign-in panel")?;
    same(&page.wait_post("command")?, json!({"type": "command", "text": "/login cancel"}), "the cancel")?;
    same(&page.dump()?["login"], Value::Null, "the panel after Cancel")
}

fn dismisses_the_account_status(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    page.deliver(json!({"type": "login", "text": "Account added. Enable the accounts to use for fallback.", "signingIn": false}))?;
    let shown = page.dump()?["login"].clone();

    page.click("#login .foot button")?;

    same(&json!([&shown["title"], &shown["button"]]), json!(["Account status", "Dismiss"]), "the status panel")?;
    same(&page.wait_post("command")?, json!({"type": "command", "text": "/login dismiss"}), "the dismiss")
}

fn shows_research_steps_and_updates_them_in_the_right_sidebar(page: &Page) -> Result<(), String> {
    let task = "```session-tasks\n[{\"id\":\"renew\",\"title\":\"Renew the staging certificate\",\"status\":\"todo\"}]\n```";
    let mut snapshot = json!({"rows": [
        {"id": "question", "kind": "user", "items": [{"id": "user", "type": "userMessage", "content": [{"type": "text", "text": format!("What do we need to do?\n\n{task}")}]}]},
        {"id": "finding", "kind": "assistant", "items": [{"id": "answer", "type": "agentMessage", "text": "The staging certificate expired."}]}
    ]});

    let mut state = page.show(&snapshot)?;
    same(&page.eval("document.querySelector('#session-steps-heading').textContent")?, json!("Tasks"), "the sidebar heading")?;
    same(&page.eval("document.querySelector('#session-steps-empty').textContent")?, json!("No tasks yet"), "the empty sidebar message")?;
    same(&page.eval("document.querySelector('#session-steps-list').hidden")?, json!(true), "the user's prompt leaves the list empty")?;
    page.patch(&mut state, json!({"items": [{"id": "answer", "type": "agentMessage", "text": format!("The staging certificate expired.\n\n{}", task.strip_suffix("```").unwrap())}]}))?;
    same(&page.eval("document.querySelector('#session-steps-list').hidden")?, json!(true), "an unfinished block stays out of the list")?;
    let finding = format!("The staging certificate expired.\n\n{task}");
    page.patch(&mut state, json!({"items": [{"id": "answer", "type": "agentMessage", "text": finding}]}))?;
    page.settle()?;
    let steps = "[...document.querySelectorAll('#session-steps-list button')].map(node => [node.getAttribute('aria-label'), getComputedStyle(node.parentElement).borderTopColor])";
    same(&page.eval(steps)?, json!([["Delete task: Renew the staging certificate (to do)", "rgb(69, 158, 255)"]]), "the actionable finding in blue")?;
    same(&page.eval("document.querySelector('#session-steps').getBoundingClientRect().left >= document.querySelector('#transcript').getBoundingClientRect().right")?, json!(true), "the panel is to the right of the chat")?;
    let answer = "document.querySelector('#rows [data-row=finding] .prose').textContent.trim()";
    same(&page.eval(answer)?, json!("The staging certificate expired."), "the visible answer omits the task block")?;

    let completed = task.replace("Renew the staging certificate", "Staging certificate renewed").replace("todo", "done");
    page.patch(&mut state, json!({"items": [{"id": "update", "type": "agentMessage", "text": completed}],
        "rowUpdates": [{"id": "progress", "kind": "assistant", "itemIDs": ["update"]}], "rowOrder": ["question", "finding", "progress"]}))?;
    page.settle()?;
    let done = json!([["Delete task: Staging certificate renewed (done)", "rgb(61, 209, 89)"]]);
    same(&page.eval(steps)?, done.clone(), "the same task advances to green once")?;
    same(&page.eval(answer)?, json!("The staging certificate expired."), "a task-only update leaves the answer visible")?;

    snapshot["rows"][1]["items"][0]["text"] = json!(finding);
    snapshot["rows"].as_array_mut().unwrap().push(json!({"id": "progress", "kind": "assistant", "items": [{"id": "update", "type": "agentMessage", "text": completed}]}));
    page.reload()?;
    page.show(&snapshot)?;
    same(&page.eval(steps)?, done, "the restored session keeps the task's status")?;
    page.show(&json!({"rows": []}))?;
    same(&page.eval(steps)?, json!([]), "a different session starts with its own steps")
}

fn hides_done_and_lists_open_tasks_first_until_all_are_finished(page: &Page) -> Result<(), String> {
    let task = |status| format!("```session-tasks\n[{{\"id\":\"open\",\"title\":\"Finish the check\",\"status\":\"{status}\"}}]\n```");
    let earlier = "Checked the build.\n\n```session-tasks\n[{\"id\":\"build\",\"title\":\"Check the build\",\"status\":\"done\"}]\n```";
    let snapshot = json!({"rows": [
        {"id": "earlier", "kind": "assistant", "items": [{"id": "build", "type": "agentMessage", "text": earlier}]},
        {"id": "progress", "kind": "assistant", "items": [{"id": "start", "type": "agentMessage", "text": task("todo")}]},
        {"id": "premature", "kind": "assistant", "items": [{"id": "answer", "type": "agentMessage", "text": "The build passed.\n\n✓ Done: Everything is finished.", "endedTurn": true}]}
    ]});
    let mut state = page.show(&snapshot)?;
    let done = "[...document.querySelectorAll('#rows p.answer.done')].map(node => node.textContent)";
    let next = "[...document.querySelectorAll('#rows p.answer.next')].map(node => node.textContent)";
    let task_bands = "[...document.querySelectorAll('#rows p.answer.task')].map(node => node.textContent)";
    let count = "document.getElementById('session-steps-count').textContent";
    let tasks = "[...document.querySelectorAll('#session-steps-list li')].map(node => node.dataset.status)";

    same(&page.eval(done)?, json!([]), "no Done band while a task is open")?;
    same(&page.eval(next)?, json!([]), "no Next band the answer did not write")?;
    same(&page.eval(task_bands)?, json!(["Next taskFinish the check"]), "the next task's band, labelled as a task")?;
    same(&page.eval(count)?, json!("1"), "only the open task is counted")?;
    same(&page.eval(tasks)?, json!(["todo", "done"]), "open tasks appear first")?;
    same(&page.eval("getComputedStyle(document.getElementById('session-steps-list')).scrollbarWidth")?, json!("none"), "the tasks scrollbar is hidden")?;
    same(&page.eval("getComputedStyle(document.querySelector('#session-steps-list li span:last-of-type')).whiteSpace")?, json!("nowrap"), "each task title stays on one line")?;
    check(page.eval("(() => { const list = document.getElementById('session-steps-list'); list.style.maxHeight = '12px'; list.scrollTop = 10; return list.scrollTop > 0; })()")? == true, "the task list still scrolls")?;

    page.patch(&mut state, json!({"items": [{"id": "finished", "type": "agentMessage", "text": format!("{}\n\n✓ Done: The check is finished.", task("done")), "endedTurn": true}],
        "rowUpdates": [{"id": "complete", "kind": "assistant", "itemIDs": ["finished"]}], "rowOrder": ["earlier", "progress", "premature", "complete"]}))?;

    same(&page.eval(done)?, json!(["The check is finished."]), "the last answer's completion line")?;
    same(&page.eval(task_bands)?, json!([]), "no task band once its task is done")?;
    same(&page.eval(count)?, json!("0"), "0 once every task is done")?;
    same(&page.eval(tasks)?, json!(["done", "done"]), "both tasks are complete")
}

fn a_removed_task_leaves_the_panel_and_a_later_update_brings_it_back(page: &Page) -> Result<(), String> {
    let task = |status| format!("```session-tasks\n[{{\"id\":\"ping\",\"title\":\"Ping Mat\",\"status\":\"{status}\"}}]\n```");
    let answer = |id: &str, status| json!({"id": id, "kind": "assistant", "items": [{"id": id, "type": "agentMessage", "text": task(status)}]});
    let statuses = "[...document.querySelectorAll('#session-steps-list li')].map(node => node.dataset.status)";
    let count = "document.getElementById('session-steps-count').textContent";

    page.show(&json!({"rows": [answer("open", "todo"), answer("drop", "removed")]}))?;

    same(&page.eval(statuses)?, json!([]), "the removed task is off the panel")?;
    same(&page.eval(count)?, json!(""), "no task is counted")?;
    same(&page.eval("window.vcxSessionSteps.tasks()")?, json!([]), "vcx --tasks lists none")?;
    page.show(&json!({"rows": [answer("open", "todo"), answer("drop", "removed"), answer("again", "todo")]}))?;
    same(&page.eval(statuses)?, json!(["todo"]), "a later todo brings it back")
}

fn only_the_task_cross_deletes_it_across_reloads_in_that_conversation(page: &Page) -> Result<(), String> {
    let mut snapshot = json!({"recordID": format!("delete-task-test-{}", std::process::id()), "rows": [
        {"id": "answer", "kind": "assistant", "items": [{"id": "message", "type": "agentMessage", "endedTurn": true,
            "text": "The check passed.\n\n✓ Done: The check is finished.\n\n```session-tasks\n[{\"id\":\"check\",\"title\":\"Run the check\",\"status\":\"todo\"}]\n```"}]}
    ]});
    page.show(&snapshot)?;
    let empty = "document.getElementById('session-steps-list').hidden";

    page.click("#session-steps-list li span:last-of-type")?;
    same(&page.eval(empty)?, json!(false), "clicking the task title leaves it in the sidebar")?;

    page.eval("document.querySelector('#session-steps-list button').click()")?;
    same(&page.eval(empty)?, json!(true), "the deleted task leaves the sidebar")?;
    same(&page.eval("document.querySelector('#rows p.answer.done')?.textContent")?,
        json!("The check is finished."), "the answer remains visible")?;
    page.reload()?;
    page.show(&snapshot)?;
    same(&page.eval(empty)?, json!(true), "the deleted task stays gone after reload")?;

    snapshot["recordID"] = json!("another-conversation");
    page.show(&snapshot)?;
    same(&page.eval(empty)?, json!(false), "another conversation keeps its task with the same ID")
}

fn up_arrow_recalls_an_unread_prompt_without_stopping_the_turn(page: &Page) -> Result<(), String> {
    let snapshot = json!({"ready": true, "busy": true, "rows": [
        {"id": "waiting", "kind": "user", "items": [{"id": "prompt", "type": "userMessage", "queued": true,
            "content": [{"type": "text", "text": "Send this after the check"}]}]}
    ]});
    let mut state = page.show(&snapshot)?;
    let up = "document.getElementById('input').dispatchEvent(new KeyboardEvent('keydown', {key: 'ArrowUp', bubbles: true, cancelable: true}))";

    page.eval(up)?;
    same(&page.wait_post("unsend")?, json!({"type": "unsend", "id": "prompt"}), "the queued prompt to withdraw")?;
    page.patch(&mut state, json!({"rowOrder": []}))?;

    same(&composer_value(page)?, json!("Send this after the check"), "the text returned to the composer")?;
    same(&page.eval("document.querySelector('[data-row=waiting]') === null")?, json!(true), "the acknowledged withdrawal leaves the transcript")?;
    same(&json!(page.posted("stop")), json!([]), "there is no request to stop the turn")
}

fn an_open_tasks_question_follows_an_answer_that_asks_nothing_and_never_a_waiting_band(page: &Page) -> Result<(), String> {
    let task = "```session-tasks\n[{\"id\":\"file\",\"title\":\"File the Reel\",\"status\":\"todo\",\"next\":\"I file the Reel and its analysis in reels/ai.md so it shows up in the next search?\"}]\n```";
    let snapshot = json!({"rows": [
        {"id": "waiting", "kind": "assistant", "items": [{"id": "wait", "type": "agentMessage", "endedTurn": true,
            "text": format!("The job runs.\n\n{task}\n\n⟶ Waiting: the job's token counts.")}]},
        {"id": "again", "kind": "user", "items": [{"id": "user", "type": "userMessage", "content": [{"type": "text", "text": "and now?"}]}]},
        {"id": "premature", "kind": "assistant", "items": [{"id": "answer", "type": "agentMessage", "endedTurn": true, "text": "The job finished.\n\n✓ Done: Everything is finished."}]}
    ]});
    page.show(&snapshot)?;
    let bands = "[...document.querySelectorAll('#rows .row')].map(row => [...row.querySelectorAll('p.answer')].map(node => node.className + ': ' + node.textContent))";

    same(&page.eval(bands)?, json!([
        ["answer waiting: the job's token counts."],
        [],
        ["answer task: Next task: File the ReelI file the Reel and its analysis in reels/ai.md so it shows up in the next search?"]
    ]), "the waiting answer keeps its ending alone and the Done said with a task open gives way to the task's question")
}

const TESTS: [(&str, Test); 110] = [
    ("a removed task leaves the panel and a later update brings it back", a_removed_task_leaves_the_panel_and_a_later_update_brings_it_back),
    ("an open task's question follows an answer that asks nothing and never a waiting band", an_open_tasks_question_follows_an_answer_that_asks_nothing_and_never_a_waiting_band),
    ("shows research steps and updates them in the right sidebar", shows_research_steps_and_updates_them_in_the_right_sidebar),
    ("only the task cross deletes it across reloads in that conversation", only_the_task_cross_deletes_it_across_reloads_in_that_conversation),
    ("up arrow recalls an unread prompt without stopping the turn", up_arrow_recalls_an_unread_prompt_without_stopping_the_turn),
    ("hides Done and lists open tasks first until all are finished", hides_done_and_lists_open_tasks_first_until_all_are_finished),
    ("asks the core to choose a directory from its chip", asks_the_core_to_choose_a_directory_from_its_chip),
    ("refreshes the usage and opens the quota from the usage chip", refreshes_the_usage_and_opens_the_quota_from_the_usage_chip),
    ("shows every quota line whole in a rounded popover", shows_every_quota_line_whole_in_a_rounded_popover),
    ("runs repo from the repository chip", runs_repo_from_the_repository_chip),
    ("opens the pull request from its chip", opens_the_pull_request_from_its_chip),
    ("shows the whole update while the pointer is on its chip", shows_the_whole_update_while_the_pointer_is_on_its_chip),
    ("shows ready and the status bar of a connected session", shows_ready_and_the_status_bar_of_a_connected_session),
    ("wraps the status bar when the window is narrow", wraps_the_status_bar_when_the_window_is_narrow),
    ("shows linked sessions by name right of ready and their last lines on hover", shows_linked_sessions_by_name_right_of_ready_and_their_last_lines_on_hover),
    ("opens a linked session chat in a popup on click and shuts it on escape", opens_a_linked_sessions_chat_in_a_popup_on_click_and_shuts_it_on_escape),
    ("counts the window and its linked sessions and lists their subagents on hover", counts_the_window_and_its_linked_sessions_and_lists_their_subagents_on_hover),
    ("moves a chip up to the first row it fits and separates only chips of a row", moves_a_chip_up_to_the_first_row_it_fits_and_separates_only_chips_of_a_row),
    ("hides the mode in bypass and the branch outside a repository", hides_the_mode_in_bypass_and_the_branch_outside_a_repository),
    ("updating tokens keeps the status bar height", updating_tokens_keeps_the_status_bar_height),
    ("keeps pills the same height with long labels and progress", keeps_pills_the_same_height_with_long_labels_and_progress),
    ("shows no tooltip on the chips or the sidebar", shows_no_tooltip_on_the_chips_or_the_sidebar),
    ("moves the weekly reset to the usage tooltip", moves_the_weekly_reset_to_the_usage_tooltip),
    ("shows weekly usage without a loading pill", shows_weekly_usage_without_a_loading_pill),
    ("names the window after its folder and tells the core", names_the_window_after_its_folder_and_tells_the_core),
    ("shows thinking, the running command, its count and the elapsed time", shows_thinking_the_running_command_its_count_and_the_elapsed_time),
    ("keeps the command through a message sent mid-turn until the answer", keeps_the_command_through_a_message_sent_mid_turn_until_the_answer),
    ("shows the current thought and folds them into their count once answered", shows_the_current_thought_and_folds_them_into_their_count_once_answered),
    ("answers a question sent mid-turn while the work goes on", answers_a_question_sent_mid_turn_while_the_work_goes_on),
    ("keeps only the commands in a finished turn's actions", keeps_only_the_commands_in_a_finished_turns_actions),
    ("shows the newest command's title in grey beside thinking", shows_the_newest_commands_title_in_grey_beside_thinking),
    ("keeps thinking and the elapsed time whole before a long command", keeps_thinking_and_the_elapsed_time_whole_before_a_long_command),
    ("says not connected and why", says_not_connected_and_why),
    ("shows a pending action while background tasks run", shows_a_pending_action_while_background_tasks_run),
    ("asks for permission and answers allow through a real click", asks_for_permission_and_answers_allow_through_a_real_click),
    ("declines and cancels through the answer action", declines_and_cancels_through_the_answer_action),
    ("cannot allow an empty file change", cannot_allow_an_empty_file_change),
    ("leaves a question to the question card", leaves_a_question_to_the_question_card),
    ("rows each model of a debate with its effort, tokens and usage", rows_each_model_of_a_debate_with_its_effort_tokens_and_usage),
    ("opens the pickers from the first row of a debate", opens_the_pickers_from_the_first_row_of_a_debate),
    ("names every model's id by one rule", names_every_models_id_by_one_rule),
    ("knows each provider as the app does", knows_each_provider_as_the_app_does),
    ("refuses a provider that leaves a piece out", refuses_a_provider_that_leaves_a_piece_out),
    ("opens a model picker from the model chip with the one in use marked", opens_a_model_picker_from_the_model_chip_with_the_one_in_use_marked),
    ("lists each kind's newest model only and keeps an older one in use", lists_each_kinds_newest_model_only_and_keeps_an_older_one_in_use),
    ("changes the model with a click keeping an effort it has", changes_the_model_with_a_click_keeping_an_effort_it_has),
    ("shows the picked model in its chip before the worker answers", shows_the_picked_model_in_its_chip_before_the_worker_answers),
    ("takes a model's default effort when it lacks the one in use", takes_a_models_default_effort_when_it_lacks_the_one_in_use),
    ("changes the effort with a click", changes_the_effort_with_a_click),
    ("lists another provider's models and switches only once one is picked", lists_another_providers_models_and_switches_only_once_one_is_picked),
    ("offers the switch to a provider whose models no session has listed", offers_the_switch_to_a_provider_whose_models_no_session_has_listed),
    ("puts the perms command in the composer from the mode chip", puts_the_perms_command_in_the_composer_from_the_mode_chip),
    ("puts the draft back on Escape after the mode chip wrote its command", puts_the_draft_back_on_escape_after_the_mode_chip_wrote_its_command),
    ("puts the draft back once the command the mode chip opened ran", puts_the_draft_back_once_the_command_the_mode_chip_opened_ran),
    ("asks the core for the quota and draws it", asks_the_core_for_the_quota_and_draws_it),
    ("shows each account its week in place of its state", shows_each_account_its_week_in_place_of_its_state),
    ("opens an account on a click to rename, disable or delete it", opens_an_account_on_a_click_to_rename_disable_or_delete_it),
    ("opens Antigravity like an account to rename, disable or delete it", opens_antigravity_like_an_account_to_rename_disable_or_delete_it),
    ("offers Qwen and Antigravity again once he deleted them", offers_qwen_and_antigravity_again_once_he_deleted_them),
    ("keeps the loading bar on the composer while thinking and ready", keeps_the_loading_bar_on_the_composer_while_thinking_and_ready),
    ("cuts the name of the work before its time left", keeps_the_percent_and_time_left_whole_in_a_narrow_window),
    ("closes the loading bar when the progress file goes", closes_the_loading_bar_when_the_progress_file_goes),
    ("draws how full the memory and the disk are under the models", draws_how_full_the_memory_and_the_disk_are_under_the_models),
    ("packs the projects in the fewest columns and only grows sideways", packs_the_projects_in_the_fewest_columns_and_only_grows_sideways),
    ("keeps the rows in sight in the first column and fades the others", keeps_the_rows_in_sight_in_the_first_column_and_fades_the_others),
    ("spreads the sessions of every desktop in columns until one is chosen", spreads_the_sessions_of_every_desktop_in_columns_until_one_is_chosen),
    ("draws a session's loading bar along its card's lower border", draws_a_sessions_loading_bar_along_its_cards_lower_border),
    ("lists every window's task by project and brings one up", lists_every_windows_task_by_project_and_brings_one_up),
    ("lets the click that brings the window forward act on the side panel only", lets_the_click_that_brings_the_window_forward_act_on_the_side_panel_only),
    ("keeps its own card marked when a click brings another window up", keeps_its_own_card_marked_when_a_click_brings_another_window_up),
    ("names each sub-project between the cards of its project", names_each_sub_project_between_the_cards_of_its_project),
    ("never says there is no session", never_says_there_is_no_session),
    ("scrolls the task bar under the wheel from the page", scrolls_the_task_bar_under_the_wheel_from_the_page),
    ("keeps the task bar scrolled where it was when a card brings up its window", keeps_the_task_bar_scrolled_where_it_was_when_a_card_brings_up_its_window),
    ("changes the task list of a hidden window without motion", changes_the_task_list_of_a_hidden_window_without_motion),
    ("repaints the task cards in place when only a state changes", repaints_the_task_cards_in_place_when_only_a_state_changes),
    ("centers distinct errors over the chat until dismissed", centers_distinct_errors_over_the_chat_until_dismissed),
    ("tells the link and the last problem apart", tells_the_link_and_the_last_problem_apart),
    ("shows no card for a reconnect that ends within its grace", shows_no_card_for_a_reconnect_that_ends_within_its_grace),
    ("counts what the session loaded on its cards", counts_what_the_session_loaded_on_its_cards),
    ("opens a capability list and narrows it to what is typed", opens_a_capability_list_and_narrows_it_to_what_is_typed),
    ("leaves the provider's skills out of the commands", leaves_the_providers_skills_out_of_the_commands),
    ("opens an MD file from its list", opens_an_md_file_from_its_list),
    ("names a recalled line after its ERRORS section", names_a_recalled_line_after_its_errors_section),
    ("copies the session ID through the core", copies_the_session_id_through_the_core),
    ("opens the settings on the session tab and asks the core for the rest", opens_the_settings_on_the_session_tab_and_asks_the_core_for_the_rest),
    ("opens the sheet from the settings pill with the session ID and what the session loaded", opens_the_sheet_from_the_settings_pill_with_the_session_id_and_what_the_session_loaded),
    ("keeps the side bar in place whatever the panel holds", keeps_the_side_bar_in_place_whatever_the_panel_holds),
    ("reorders the fallback accounts by drag and saves the order", reorders_the_fallback_accounts_by_drag_and_saves_the_order),
    ("shows each fallback account the usage it rests on", shows_each_fallback_account_the_usage_it_rests_on),
    ("shows the accounts and Qwen the core sends", shows_the_accounts_and_qwen_the_core_sends),
    ("lists the connections he has and opens the one way in", lists_the_connections_he_has_and_opens_the_one_way_in),
    ("says what runs in the background and on which account", says_what_runs_in_the_background_and_on_which_account),
    ("leaves background tasks out of a window that is not Claude", leaves_background_tasks_out_of_a_window_that_is_not_claude),
    ("lists the keyboard shortcuts by group, shared keys in two groups", lists_the_keyboard_shortcuts_by_group_with_shared_keys_in_two_groups),
    ("changes a shortcut's keys after a click on its row, then on its keys", changes_a_shortcuts_keys_after_a_click_on_its_row_then_on_its_keys),
    ("renames a shortcut after a click on its row, then on its name", renames_a_shortcut_after_a_click_on_its_row_then_on_its_name),
    ("refuses keys another shortcut has and says whose", refuses_keys_another_shortcut_has_and_says_whose),
    ("shows a shortcut another window changed", shows_a_shortcut_another_window_changed),
    ("runs a settings choice behind the sheet and leaves the composer alone", runs_a_settings_choice_behind_the_sheet_and_leaves_the_composer_alone),
    ("adds a Claude account from a pasted token behind the sheet", adds_a_claude_account_from_a_pasted_token_behind_the_sheet),
    ("sets the model a login opens on from its block", sets_the_model_a_login_opens_on_from_its_block),
    ("shows only the quota of the account this window runs on", shows_only_the_quota_of_the_account_this_window_runs_on),
    ("opens the settings with command comma and closes them on Escape", opens_the_settings_with_command_comma_and_closes_them_on_escape),
    ("keeps the sheet 680 by 675 and each value inside its block", keeps_the_sheet_680_by_675_and_each_value_inside_its_block),
    ("shows the sign-in and cancels it", shows_the_sign_in_and_cancels_it),
    ("dismisses the account status", dismisses_the_account_status),
    ("lists the project todos under the tasks, adds one from its plus and stays shown outside a project", lists_the_project_todos_under_the_tasks_adds_one_from_its_plus_and_stays_shown_outside_a_project),
    ("lists every connected model under the sessions with its usage", lists_every_connected_model_under_the_sessions_with_its_usage),
    ("widens a cut todo leftwards under the pointer until it shows whole", widens_a_cut_todo_leftwards_under_the_pointer_until_it_shows_whole),
];

fn lists_the_project_todos_under_the_tasks_adds_one_from_its_plus_and_stays_shown_outside_a_project(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    let asked = page.wait_post("todos")?;
    check(asked["cwd"].as_str().is_some_and(|cwd| !cwd.is_empty()), format!("the first read names the window's folder: {asked}"))?;
    same(&page.eval("window.vcxTodos.dump().hidden")?, json!(false), "the panel before the core names a project")?;

    page.deliver(json!({"type": "todos", "project": "VCX", "items": [
        {"id": "a", "text": "Migrate VCX to Rust"},
        {"id": "b", "text": "VCX: todo button"}]}))?;
    let shown = page.eval("window.vcxTodos.dump()")?;
    same(&shown["hidden"], json!(false), "the panel once the core names a project")?;
    same(&shown["count"], json!("2"), "the count")?;
    same(&shown["items"], json!(["Migrate VCX to Rust", "VCX: todo button"]), "the rows, their text alone")?;
    same(&page.eval("document.getElementById('todos-list').innerText.includes('2000')")?, json!(false), "no date on a row")?;
    let halves = page.eval("(() => { const tasks = document.getElementById('session-steps').getBoundingClientRect(), todos = document.getElementById('todos').getBoundingClientRect(); return [Math.abs(tasks.height - todos.height) < 1, todos.top > tasks.bottom, tasks.left === todos.left]; })()")?;
    same(&halves, json!([true, true, true]), "Tasks over Todos, each half of the column")?;

    page.click("#todos-add")?;
    same(&page.eval("window.vcxTodos.dump().typing")?, json!(true), "the field after the plus")?;
    page.type_into("#todos-new input", "Show the todo count")?;
    page.eval("document.getElementById('todos-new').requestSubmit()")?;
    let added = page.wait_post("todoAdd")?;
    same(&added["text"], json!("Show the todo count"), "the todo sent to the core")?;

    page.deliver(json!({"type": "todos", "project": "VCX", "items": [{"id": "c", "text": "VCX: Show the todo count"}]}))?;
    let after = page.eval("window.vcxTodos.dump()")?;
    same(&after["typing"], json!(false), "the field once the todo is in")?;
    same(&after["count"], json!("1"), "the count once the list comes back")?;

    page.deliver(json!({"type": "todos", "project": null, "items": []}))?;
    let outside = page.eval("window.vcxTodos.dump()")?;
    same(&outside["hidden"], json!(false), "the panel outside his projects")?;
    same(&outside["none"], json!("This window is in no project"), "what it says there")?;
    same(&page.eval("document.getElementById('todos-add').hidden")?, json!(true), "no plus outside a project")
}

fn lists_every_connected_model_under_the_sessions_with_its_usage(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    page.deliver(json!({"type": "settings", "accountId": "claude-work", "accounts": [
        {"id": "claude-home", "name": "Sam's Claude", "provider": "claude", "enabled": true},
        {"id": "claude-work", "name": "Marius' Claude", "provider": "claude", "enabled": true, "signedIn": "me@work.example", "plan": "Ultra"},
        {"id": "codex-default", "name": "Codex", "provider": "codex", "enabled": false}],
        "qwen": {"url": "http://pc:8080/v1/chat/completions", "model": "qwen4"}, "kimi": {}, "deepseek": {}, "connections": {}}))?;
    page.deliver(json!({"type": "quota", "lines": [{"agent": "Claude · Work Claude", "fiveHour": "12%", "week": "40% - reset Thu 18h00", "account": "claude-work"},
        {"agent": "Antigravity · Gemini", "fiveHour": "–", "week": "88% - reset Sun 09h05", "account": "agy"},
        {"agent": "Kimi web", "fiveHour": "–", "week": "40 today", "account": ""}, {"agent": "Grok web", "fiveHour": "–", "week": "7 today", "account": ""},
        {"agent": "Muse web", "fiveHour": "–", "week": "2 today", "account": ""}, {"agent": "Meta AI web", "fiveHour": "–", "week": "0 today", "account": ""}]}))?;

    let rows = page.eval("window.vcxChrome.dump().models")?;

    same(&rows, json!(["claude · Marius · 5h · 12%", "claude · Sam · Not signed in", "codex · Codex · Disabled", "qwen · Qwen4 · Local", "agy · Antigravity · 88%", "kimi · Kimi · today · 40", "deepseek · DeepSeek", "grok · Grok · today · 7", "muse · Muse · today · 2", "metaai · Meta AI · today · 0"]), "a row per connection, its logo, then whose login it is where one provider has several, else its harness, else its model, the window's own first, a plan with no 5 hours on its week, the web models last")?;
    same(&page.eval("[...document.querySelectorAll('#models-list li')].filter(row => row.title).length")?, json!(0), "no native tooltip")?;
    same(&page.eval("document.querySelectorAll('#models-list .hover').length")?, json!(0), "nothing the pointer would swap in")?;
    same(&page.eval("[...document.querySelectorAll('#models-list li')].map(row => row.hasAttribute('data-used') && getComputedStyle(row, '::after').borderTopStyle)")?, json!(["solid", false, false, false, false, false, false, false, false, false]), "the window's own model first, a line under it alone")?;
    same(&page.eval("document.getElementById('models').getAnimations().length")?, json!(0), "the fold read with no slide left to play once the window shows")?;
    // A page never shown draws no frames, so the fold's transition is cut to read where it ends.
    let folded = "(() => { document.getElementById('models').style.transition = 'none'; const sessions = document.getElementById('session').getBoundingClientRect(), models = document.getElementById('models').getBoundingClientRect(), rows = document.querySelectorAll('#models-list li'), list = document.getElementById('models-list').getBoundingClientRect(); return rows[2].getBoundingClientRect().bottom <= list.bottom && rows[3].getBoundingClientRect().top >= list.bottom && models.height < innerHeight * 0.4 && models.top > sessions.bottom && sessions.left === models.left; })()";
    page.wait("Sessions over Models, Models folded to its first three rows", |page| page.eval(folded).is_ok_and(|held| held == json!(true)))?;
    let moved = |x: i32| page.eval(&format!("(() => {{ const panel = document.getElementById('models'); panel.dispatchEvent(new PointerEvent('pointermove', {{ bubbles: true, movementX: {x} }})); return panel.hasAttribute('data-open'); }})()"));
    same(&moved(0)?, json!(false), "a hover the pointer never moved into leaves it folded")?;
    same(&moved(3)?, json!(true), "the pointer moving over it opens it")?;
    same(&page.eval("window.dispatchEvent(new Event('blur')), document.getElementById('models').hasAttribute('data-open')")?, json!(false), "the window left, it folds again")?;
    picture(page, "models.png")
}

/// Saves the page as `name` in the folder `VCX_CHROME_PICTURES` names, for a look at it by eye; nothing without it.
fn picture(page: &Page, name: &str) -> Result<(), String> {
    let Some(folder) = std::env::var_os("VCX_CHROME_PICTURES") else { return Ok(()) };
    let taken = Arc::new(Mutex::new(None));
    let into = taken.clone();
    vcx_shell::snapshot::take(&page.webview, move |png| *into.lock().unwrap() = Some(png));
    page.wait("the picture", |_| taken.lock().unwrap().is_some())?;
    let png = taken.lock().unwrap().take().unwrap_or_else(|| Err("no picture".into()))?;
    std::fs::write(PathBuf::from(folder).join(name), png).map_err(|error| error.to_string())
}

fn widens_a_cut_todo_leftwards_under_the_pointer_until_it_shows_whole(page: &Page) -> Result<(), String> {
    let long = "Prices per package on the rules page, and each imported student's lessons left with the previous school";
    page.show(&demo()?)?;
    page.deliver(json!({"type": "todos", "project": "ABC", "items": [{"id": 5, "text": long}, {"id": 8, "text": "Short"}]}))?;
    let hover = |index: usize| page.eval(&format!("document.querySelectorAll('#todos-list li')[{index}].dispatchEvent(new PointerEvent('pointerover', {{ bubbles: true }}))"));

    hover(1)?;
    same(&page.eval("window.vcxTodos.dump().peek")?, json!(null), "nothing over a row that shows whole")?;
    hover(0)?;
    page.settle()?;
    same(&page.eval("(() => { const peek = window.vcxTodos.dump().peek, row = document.querySelector('#todos-list li').getBoundingClientRect(); return !!peek && peek.box.width > row.width * 2; })()")?, json!(true), "the copy widened past the row")?;
    let open = page.eval("(() => { const peek = document.getElementById('todos-peek'), row = document.querySelector('#todos-list li').getBoundingClientRect(), box = peek.getBoundingClientRect(); return [peek.textContent, Math.round(box.right) === Math.round(row.right), Math.round(box.top) === Math.round(row.top), box.left < document.getElementById('todos').getBoundingClientRect().left, peek.scrollWidth <= peek.clientWidth]; })()")?;
    same(&open, json!([long, true, true, true, true]), "the row's copy: its whole text, from the row's right edge out past the panel's left")?;

    hover(1)?;
    page.until("window.vcxTodos.dump().peek", json!(null))?;
    hover(0)?;
    page.eval("document.getElementById('todos-list').dispatchEvent(new PointerEvent('pointerleave'))")?;
    page.until("window.vcxTodos.dump().peek", json!(null))
}

fn shows_linked_sessions_by_name_right_of_ready_and_their_last_lines_on_hover(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    page.deliver(json!({"type": "linkedSessions", "sessions": [
        {"id": "A1", "name": "Style invalidation", "state": "working", "lines": [{"kind": "tool", "text": "cargo test -p webstone-style"}, {"kind": "assistant", "text": "3 of 41 tests fail"}]},
        {"id": "B2", "name": "Speed build", "state": "ready", "lines": []},
    ]}))?;
    page.settle()?;

    let row = page.eval("(() => { const s = document.getElementById('status-text').getBoundingClientRect(), l = document.getElementById('status-linked').getBoundingClientRect(), bar = document.getElementById('status').getBoundingClientRect(); return [Math.abs(s.top - l.top) < 4, Math.round(l.right) === Math.round(bar.right)]; })()")?;
    same(&row, json!([true, true]), "the names on the status line, at its right end")?;
    same(&page.dump()?["linked"], json!({"names": ["Style invalidation", "Speed build"], "peek": null, "chat": null}), "only the names at rest")?;
    page.until("window.vcxChrome.dump().status", json!("Ready · 1 linked working"))?;
    same(&page.dump()?["tone"], json!("linked"), "a ready host purple while a linked session works")?;

    page.eval("document.querySelector('.linked-chip').dispatchEvent(new PointerEvent('pointerenter'))")?;
    same(&page.dump()?["linked"]["peek"], json!("Style invalidation\nWorking\ncargo test -p webstone-style\n3 of 41 tests fail"), "its last lines on hover")?;
    page.eval("document.querySelector('.linked-chip').dispatchEvent(new PointerEvent('pointerleave'))")?;
    same(&page.dump()?["linked"]["peek"], Value::Null, "nothing once the pointer leaves")?;

    page.deliver(json!({"type": "linkedSessions", "sessions": [{"id": "A1", "name": "Style invalidation", "state": "waiting", "lines": []}]}))?;
    page.until("window.vcxChrome.dump().status", json!("Ready · 1 linked waiting on you"))?;
    same(&page.dump()?["tone"], json!("waiting"), "the waiting colour while a linked session asks")?;

    page.deliver(json!({"type": "linkedSessions", "sessions": []}))?;
    same(&page.dump()?["linked"]["names"], json!([]), "no names once the sessions end")?;
    page.until("window.vcxChrome.dump().status", json!("Ready"))?;
    same(&page.dump()?["tone"], json!("ready"), "green again once none is left")
}

fn opens_a_linked_sessions_chat_in_a_popup_on_click_and_shuts_it_on_escape(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    page.deliver(json!({"type": "linkedSessions", "sessions": [{"id": "A1", "name": "Style invalidation", "state": "working", "lines": []}]}))?;
    page.settle()?;

    page.click(".linked-chip")?;
    let asked = page.wait_post("linkedChat")?;
    same(&asked, json!({"type": "linkedChat", "session": "A1", "open": true}), "the chat asked of the core")?;
    let mut view = view::full(&SessionState::from_snapshot(demo()?.as_object().ok_or("a snapshot is an object")?));
    view["type"] = json!("full");
    page.deliver(json!({"type": "linkedChat", "session": "A1", "view": view}))?;
    page.settle()?;
    let chat = page.dump()?["linked"]["chat"].clone();
    same(&chat["title"], json!("Style invalidation"), "the popup title")?;
    check(chat["rows"].as_array().is_some_and(|rows| rows.len() >= 2), format!("the session rows in the popup: {chat}"))?;
    if let Some(folder) = std::env::var_os("VCX_CHROME_PICTURES") {
        let taken = Arc::new(Mutex::new(None));
        let into = taken.clone();
        vcx_shell::snapshot::take(&page.webview, move |png| *into.lock().unwrap() = Some(png));
        page.wait("the picture", |_| taken.lock().unwrap().is_some())?;
        let png = taken.lock().unwrap().take().unwrap_or_else(|| Err("no picture".into()))?;
        std::fs::write(PathBuf::from(folder).join("linked-chat.png"), png).map_err(|error| error.to_string())?;
    }

    page.type_into("#linked-chat textarea", "Run the pixel checks")?;
    page.press(input::Key::Return, NSEventModifierFlags::empty())?;
    let sent = page.wait_post("linkedSend")?;
    same(&sent, json!({"type": "linkedSend", "session": "A1", "text": "Run the pixel checks"}), "the message sent to the linked session")?;
    same(&page.eval("document.querySelector('#linked-chat textarea').value")?, json!(""), "the field once sent")?;

    page.press(input::Key::Escape, NSEventModifierFlags::empty())?;
    page.until("window.vcxChrome.dump().linked.chat", Value::Null)?;
    same(page.posted("linkedChat").last().unwrap_or(&Value::Null), json!({"type": "linkedChat", "session": "A1", "open": false}), "the chat let go of")
}

fn counts_the_window_and_its_linked_sessions_and_lists_their_subagents_on_hover(page: &Page) -> Result<(), String> {
    page.show(&demo()?)?;
    page.deliver(json!({"type": "agentCounts", "counts": {"claude": 2}, "agents": [
        {"name": "Port WebKit", "provider": "claude", "subagents": []},
        {"name": "Animation pixel gaps", "provider": "claude", "subagents": ["Display link driving frames", "Transitions that never start"]},
    ]}))?;
    page.settle()?;

    same(chip(&page.dump()?, "agents"), json!("2 Claude"), "the sessions counted, not their sub-agents")?;
    page.eval("document.querySelector('[data-chip=agents]').dispatchEvent(new PointerEvent('pointerenter'))")?;
    let list = page.eval("(() => { const list = document.getElementById('agents-list'); return list.classList.contains('on') ? list.innerText.trim() : null; })()")?;
    same(&list, json!("Port WebKit\nNo sub-agents\nAnimation pixel gaps\nDisplay link driving frames\nTransitions that never start"), "each session and its sub-agents on hover")?;
    page.eval("document.querySelector('[data-chip=agents]').dispatchEvent(new PointerEvent('pointerleave'))")?;
    same(&page.eval("document.getElementById('agents-list').classList.contains('on')")?, json!(false), "nothing once the pointer leaves")
}

fn main() -> ExitCode {
    MainThreadMarker::new().expect("the chrome test runs on the main thread");
    let event_loop = EventLoopBuilder::new().build();
    let page = Page::open(&event_loop);
    let filter: Vec<String> = std::env::args().skip(1).filter(|argument| !argument.starts_with('-')).collect();
    let mut failed = 0;
    for (name, test) in TESTS {
        if !filter.is_empty() && !filter.iter().any(|wanted| name.contains(wanted.as_str())) {
            continue;
        }
        let outcome = page.reload().and_then(|()| test(&page));
        match outcome {
            Ok(()) => println!("test {name} ... ok"),
            Err(problem) => {
                failed += 1;
                println!("test {name} ... FAILED: {problem}");
            }
        }
    }
    if failed > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}
