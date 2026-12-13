//! One window's page and session: the web view drawing the template, the session feeding it, template edits applied
//! live with the last good template kept. The owner (one window in `vcx-shell`, many in `vcx-app`) hears back notes.

use crate::bridge::{self, FromPage};
use crate::chart;
use crate::composer;
use crate::front;
use crate::outbox;
use crate::progress::{self, Progress};
use crate::run;
use crate::session::{self, Message, Output, Source};
use crate::summary::Summary;
use crate::todos;
use crate::template::{self, Change, Store};
use serde_json::{Value, json};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use tao::window::Window;
use vcx_model::view::CONTRACT_VERSION;
use wry::{BackgroundThrottlingPolicy, DragDropEvent, WebView, WebViewBuilder, WebViewBuilderExtDarwin};

/// A cold WebKit process can take longer to create the document than the template gets to start.
const WEBKIT_WAIT: Duration = Duration::from_secs(6);
const READY_WAIT: Duration = Duration::from_secs(3);
const MAX_STARTUP_ERRORS: usize = 12;
/// What VCX runs itself, never the worker, which refuses them.
const FRONTEND_COMMANDS: [&str; 9] = ["/window", "/settings", "/login", "/attach", "/preview", "/quit", "/exit", "/details", "/focus"];

/// Hands an event to the event loop, addressed to the pane it came from.
pub type Emit = Arc<dyn Fn(PaneEvent) + Send + Sync>;

pub enum PaneEvent {
    FromPage(u64, String),
    Dropped(Vec<String>),
    Session(Output),
    TemplateEdited,
    ReadyDeadline(u64),
    /// A script for the page from another thread: a chart feed's data.
    Script(String),
    /// Time to read the progress file again.
    ProgressTick,
    /// WebKit killed the page's process (memory, or its GPU process hung): the window shows white until it loads again.
    PageCrashed,
}

/// What the owner hears of a pane.
#[derive(Debug, PartialEq)]
pub enum Note {
    /// From page message `serial` on, the session can take a message.
    Shown(u64),
    Rendered(u64),
    Settled(u64),
    Arrived { serial: u64, at: Instant },
    Summary(Summary),
    Sent,
    /// The page took a template edit.
    Edited,
    /// The page is loading again: what it drew before no longer counts.
    Reloading,
    /// The page names the window: the window's title.
    Title(String),
    /// A click on another session's task card: bring that window up, its task bar scrolled as far as the clicked one.
    Focus(String, f64),
    /// A chart's `vcx.open`: bring that session's window up, or resume it in a new one in that folder.
    Reopen { session: String, cwd: String },
    /// The folder chip: ask for the session's new folder.
    ChooseDirectory,
    /// The Settings sheet opened: it asks for his accounts and what the session runs on.
    Settings,
    /// The Keys panel changed a shortcut: the app keeps it and tells every window.
    Shortcut { id: String, keys: Option<String>, name: Option<String> },
    /// The quota popover opened: it asks for every agent's quota.
    Quota,
    /// A command the app runs, as typed: `/login claude`, `/window ~/projects`.
    Local(String),
    LinkedAnswer { session: String, params: Value },
    Closed(String),
    /// The session `end` asked for ended: none; or why the worker kept it.
    Ended(Option<String>),
}

pub struct Options {
    pub template: Option<PathBuf>,
    pub chart_pages: Option<PathBuf>,
    pub wait_for_answer: bool,
    /// A check opens no link the page asks for.
    pub quiet: bool,
    /// The height of a title bar the page runs under, which it keeps clear (`--titlebar`); 0 for a page below it.
    pub titlebar: f64,
}

pub struct Pane {
    webview: WebView,
    store: Arc<Store>,
    session: Option<session::Handle>,
    emit: Emit,
    /// Counts page loads, so a ready deadline knows which load it was set for.
    load: u64,
    startup: Startup,
    ready: bool,
    /// Counts style swaps: each one needs an address the web view has not fetched yet.
    styles: u64,
    notices: Vec<Value>,
    quiet: bool,
    feeds: chart::Feeds,
    progress: Progress,
    progress_file: Option<PathBuf>,
    /// The progress message the page has, so an unchanged read is not sent again.
    progress_shown: Value,
    /// The session's working folder: where an `@` word looks and what a dropped file is named from.
    cwd: PathBuf,
    /// A page edit waits for the owner's `load_due_page` instead of reloading the page at once.
    hold_pages: bool,
    page_due: bool,
    /// The progress ticker runs while this lives.
    _alive: Arc<()>,
    _watcher: Option<notify::RecommendedWatcher>,
    _front: front::Watch,
}

impl Pane {
    pub fn new(window: &Window, source: Source, options: &Options, emit: Emit) -> Result<Self, String> {
        let (mut store, problem) = Store::open(options.template.as_deref());
        store.chart_pages = options.chart_pages.clone();
        let store = Arc::new(store);
        let webview = web_view(window, &store, &emit, options.titlebar)?;
        let to_pane = emit.clone();
        let session = session::spawn(source, options.wait_for_answer, move |output| to_pane(PaneEvent::Session(output)))?;
        let watcher = match &options.template {
            // A folder that is not there shows the built-in template and its notice, without a watch.
            Some(folder) if folder.is_dir() => {
                let edited = emit.clone();
                Some(template::watch(folder, move || edited(PaneEvent::TemplateEdited)).map_err(|error| error.to_string())?)
            }
            _ => None,
        };
        let to_page = emit.clone();
        let feeds = chart::Feeds::new(Arc::new(move |script| to_page(PaneEvent::Script(script))));
        let alive = Arc::new(());
        tick_progress(Arc::downgrade(&alive), emit.clone());
        let front = front::watch(&webview, &bridge::deliver(&json!({"type": "windowKey"})));
        let mut pane = Self {
            webview, store, session: Some(session), emit, load: 0, startup: Startup::new(), ready: false, styles: 0, notices: Vec::new(), quiet: options.quiet, feeds,
            progress: Progress::default(), progress_file: None, progress_shown: Value::Null, cwd: PathBuf::new(), hold_pages: false, page_due: false, _alive: alive, _watcher: watcher, _front: front,
        };
        if let Some(problem) = problem {
            pane.template_problem("Could not load the template", format!("{problem} Showing the built-in template."));
        }
        pane.after_ready_wait(READY_WAIT);
        Ok(pane)
    }

    pub fn webview(&self) -> &WebView {
        &self.webview
    }

    pub fn template_name(&self) -> String {
        self.store.current().name.clone()
    }

    pub fn loads(&self) -> u64 {
        self.load
    }

    /// From now on a page edit waits until `load_due_page`, so the owner picks when the page goes blank to load again.
    pub fn hold_pages(&mut self) {
        self.hold_pages = true;
    }

    pub fn page_due(&self) -> bool {
        self.page_due
    }

    pub fn load_due_page(&mut self) -> Vec<Note> {
        self.page_due = false;
        if !self.store.promote() {
            return Vec::new();
        }
        let mut notes = self.reload();
        notes.push(Note::Edited);
        notes
    }

    pub fn on(&mut self, event: PaneEvent) -> Vec<Note> {
        match event {
            PaneEvent::Dropped(paths) => self.from_page(FromPage::Composer(json!({"type": "dropped", "paths": paths}))),
            PaneEvent::FromPage(load, body) => {
                if self.feeds.handle(&body) { return Vec::new(); }
                match bridge::parse(&body) {
                    // A late ready from the timed-out page must never confirm its replacement.
                    Some(FromPage::Ready { .. } | FromPage::DocumentStarted | FromPage::StartupError(_) | FromPage::RetryTemplate) if load != self.load => Vec::new(),
                    Some(message) => self.from_page(message),
                    None => Vec::new(),
                }
            }
            PaneEvent::Session(output) => self.from_session(output),
            PaneEvent::TemplateEdited => self.template_edited(),
            PaneEvent::ReadyDeadline(load) if load == self.load && !self.ready => self.check_startup(),
            PaneEvent::ReadyDeadline(_) => Vec::new(),
            PaneEvent::Script(script) => {
                self.evaluate(&script);
                Vec::new()
            }
            PaneEvent::ProgressTick => {
                self.read_progress();
                Vec::new()
            }
            PaneEvent::PageCrashed => {
                eprintln!("vcx: the page's web process ended; loading it again.");
                self.reload()
            }
        }
    }

    // Every `progress::TICK`; the page hears only a change.
    fn read_progress(&mut self) {
        let Some(path) = &self.progress_file else { return };
        let message = self.progress.read(path, SystemTime::now());
        if self.ready && message != self.progress_shown {
            self.to_page(&message);
            self.progress_shown = message;
        }
    }

    fn from_session(&mut self, output: Output) -> Vec<Note> {
        match output {
            Output::Page(message) => {
                self.to_page(&message);
                Vec::new()
            }
            Output::Open(serial) => vec![Note::Shown(serial)],
            Output::Settled(serial) => vec![Note::Settled(serial)],
            Output::Arrived { serial, at } => vec![Note::Arrived { serial, at }],
            Output::Summary(summary) => {
                self.cwd = PathBuf::from(&summary.cwd);
                if let Some(file) = &summary.progress_file {
                    self.progress_file = Some(PathBuf::from(file));
                }
                vec![Note::Summary(summary)]
            }
            Output::Closed(reason) => vec![Note::Closed(reason)],
            Output::Linked(_) => Vec::new(),
            Output::Ended(problem) => vec![Note::Ended(problem)],
        }
    }

    fn from_page(&mut self, message: FromPage) -> Vec<Note> {
        match message {
            FromPage::DocumentStarted => {
                self.startup.document.get_or_insert_with(Instant::now);
                Vec::new()
            }
            FromPage::Ready { contract } if contract == u64::from(CONTRACT_VERSION) => {
                self.page_ready();
                Vec::new()
            }
            FromPage::Ready { contract } => self.fall_back("Incompatible template", &format!("“{}” uses contract {contract}. VCX requires {CONTRACT_VERSION}.", self.template_name())),
            FromPage::StartupError(text) => {
                let errors = &mut self.startup.errors;
                if !self.ready && errors.len() < MAX_STARTUP_ERRORS && !errors.contains(&text) {
                    errors.push(text);
                }
                Vec::new()
            }
            FromPage::RetryTemplate if !self.ready || self.store.folder().is_none() => Vec::new(),
            FromPage::RetryTemplate => {
                let Err(problem) = self.store.retry() else { return self.load_due_page() };
                self.template_problem("Could not reload the template", problem);
                Vec::new()
            }
            FromPage::Send { text, images, draft, generation, .. } if images.is_empty() && is_frontend(&text) => {
                if let (Some(draft), Some(generation)) = (draft, generation) {
                    self.tell(Message::Act { action: "checkpoint", params: json!({"draft": draft, "generation": generation}) });
                }
                vec![Note::Local(text)]
            }
            FromPage::Send { text, images, draft, generation } => {
                let mut params = json!({"text": text, "images": images});
                if let (Some(draft), Some(generation)) = (draft, generation) {
                    params["draft"] = draft;
                    params["generation"] = json!(generation);
                }
                self.tell(Message::Act { action: "send", params });
                vec![Note::Sent]
            }
            FromPage::Stop { source } => {
                self.tell(Message::Act { action: "stop", params: source.map_or_else(|| json!({}), |source| json!({"source": source})) });
                Vec::new()
            }
            FromPage::Rendered { serial } => vec![Note::Rendered(serial)],
            FromPage::Restyled { .. } => vec![Note::Edited],
            FromPage::Open { href } => {
                self.open(&href);
                Vec::new()
            }
            FromPage::Answer { session: Some(session), params } => vec![Note::LinkedAnswer { session, params }],
            FromPage::Answer { session: None, params } => {
                self.tell(Message::Act { action: "answer", params });
                Vec::new()
            }
            // A check never writes Marius's pasteboard.
            FromPage::Copy { text } => {
                if !self.quiet {
                    bridge::copy(&text);
                }
                Vec::new()
            }
            FromPage::CopyImage { path } => {
                if !self.quiet {
                    bridge::copy_image(&path);
                }
                Vec::new()
            }
            FromPage::Composer(message) => {
                match message["type"].as_str() {
                    Some("draft") => self.tell(Message::Act { action: "checkpoint", params: json!({"draft": message["draft"], "generation": message["generation"]}) }),
                    Some("sendNow") => self.tell(Message::Act { action: "sendNow", params: json!({}) }),
                    Some("unsend") => self.tell(Message::Act { action: "unsend", params: json!({"id": message["id"]}) }),
                    Some("run" | "runInput" | "runStop") => {
                        let emit = self.emit.clone();
                        run::handle(&message, &self.cwd, Arc::new(move |reply| emit(PaneEvent::Script(bridge::deliver(&reply)))));
                    }
                    // A check never sends a message for Marius.
                    Some("draftState" | "draftResolve" | "draftSend") if self.quiet => {}
                    Some("draftState" | "draftResolve" | "draftSend") => {
                        let emit = self.emit.clone();
                        outbox::handle(message, composer::state_folder(), Arc::new(move |reply| emit(PaneEvent::Script(bridge::deliver(&reply)))));
                    }
                    // `files`, `image` and `dropped` read or write the disk: off the main thread, back as a script.
                    _ => {
                        let (emit, cwd) = (self.emit.clone(), self.cwd.clone());
                        thread::spawn(move || {
                            if let Some(reply) = composer::answer(&message, &cwd, &composer::attachments_folder()) {
                                emit(PaneEvent::Script(bridge::deliver(&reply)));
                            }
                        });
                    }
                }
                Vec::new()
            }
            // A check reads none of his todos and adds none.
            FromPage::Todos(_) if self.quiet => Vec::new(),
            FromPage::Todos(message) => {
                let emit = self.emit.clone();
                todos::handle(message, self.cwd.clone(), Arc::new(move |reply| emit(PaneEvent::Script(bridge::deliver(&reply)))));
                Vec::new()
            }
            FromPage::Command { text } if is_frontend(&text) => vec![Note::Local(text)],
            FromPage::Command { text } => {
                self.tell(Message::Act { action: "command", params: json!({"text": text}) });
                Vec::new()
            }
            FromPage::SearchSaved { query } => {
                self.tell(Message::Act { action: "searchSaved", params: json!({"query": query}) });
                Vec::new()
            }
            FromPage::Refresh { action } => {
                self.tell(Message::Act { action, params: json!({}) });
                Vec::new()
            }
            // The window's own business, wired by Rust app: its title, another window, the quota sheet, the folder panel.
            FromPage::Title { text } => vec![Note::Title(text)],
            FromPage::Focus { id, scroll } => vec![Note::Focus(id, scroll)],
            // A check never brings up another window.
            FromPage::FocusPeer { pid, started_at } => {
                if !self.quiet {
                    bridge::focus_peer(pid, started_at);
                }
                Vec::new()
            }
            FromPage::Reopen { .. } if self.quiet => Vec::new(),
            FromPage::Reopen { session, cwd } => vec![Note::Reopen { session, cwd }],
            FromPage::ChooseDirectory => vec![Note::ChooseDirectory],
            FromPage::Quota => vec![Note::Quota],
            FromPage::Settings => vec![Note::Settings],
            FromPage::Shortcut { id, keys, name } => vec![Note::Shortcut { id, keys, name }],
        }
    }

    fn page_ready(&mut self) {
        self.ready = true;
        self.store.confirm();
        self.startup.errors.clear();
        for notice in std::mem::take(&mut self.notices) {
            self.to_page(&notice);
        }
        self.tell(Message::PageReady);
    }

    pub fn tell(&self, message: Message) {
        if let Some(session) = &self.session {
            session.send(message);
        }
    }

    fn evaluate(&self, script: &str) {
        if let Err(error) = self.webview.evaluate_script(script) {
            eprintln!("vcx: the page refused a script: {error}");
        }
    }

    pub fn to_page(&self, message: &Value) {
        self.evaluate(&bridge::deliver(message));
    }

    /// Shows a notice now, or once the page is ready.
    pub fn note(&mut self, text: String) {
        self.notice(json!({"type": "notice", "text": text}));
    }

    fn notice(&mut self, message: Value) {
        if self.ready {
            self.to_page(&message);
        } else {
            self.notices.push(message);
        }
    }

    fn template_problem(&mut self, title: &str, detail: String) {
        self.notice(json!({
            "type": "notice", "text": title, "detail": detail, "folder": self.store.folder(),
            "errors": self.startup.errors, "retryTemplate": self.store.folder().is_some()
        }));
    }

    /// Runs `script` in the page and hands its result, as the web view encodes it, to `then`.
    pub fn read(&self, script: &str, then: impl Fn(String) + Send + 'static) {
        if let Err(error) = self.webview.evaluate_script_with_callback(script, then) {
            eprintln!("vcx: the page could not be read: {error}");
        }
    }

    fn template_edited(&mut self) -> Vec<Note> {
        let change = self.store.reload();
        if let Ok(change) = &change {
            self.page_due = *change == Change::Page;
        }
        match change {
            Ok(Change::None) => Vec::new(),
            Ok(Change::Page) if self.hold_pages => Vec::new(),
            Ok(Change::Page) => self.load_due_page(),
            Ok(Change::Styles) => {
                self.styles += 1;
                self.evaluate(&format!("window.vcx&&vcx.restyle({})", self.styles));
                Vec::new()
            }
            Err(problem) => {
                self.template_problem("Could not apply the template edit", format!("{problem} Kept the current page."));
                Vec::new()
            }
        }
    }

    fn reload(&mut self) -> Vec<Note> {
        self.ready = false;
        self.progress_shown = Value::Null;
        self.feeds.stop_all();
        self.tell(Message::PageGone);
        self.load += 1;
        self.startup = Startup::new();
        if let Err(error) = self.webview.load_url(&format!("{}?load={}", template::HOME, self.load)) {
            eprintln!("vcx: the page could not be reloaded: {error}");
        }
        self.after_ready_wait(READY_WAIT);
        vec![Note::Reloading]
    }

    fn check_startup(&mut self) -> Vec<Note> {
        let remaining = self.startup.remaining(Instant::now());
        if !remaining.is_zero() {
            self.after_ready_wait(remaining);
            return Vec::new();
        }
        let name = self.template_name();
        if self.startup.document.is_none() {
            return self.fall_back(&format!("WebKit did not open “{name}” within {} s", WEBKIT_WAIT.as_secs()), "The page did not reach its startup script.");
        }
        self.fall_back(&format!("“{name}” did not start within {} s", READY_WAIT.as_secs()), "The page opened but did not report that it was ready in time.")
    }

    fn after_ready_wait(&self, wait: Duration) {
        let (emit, load) = (self.emit.clone(), self.load);
        thread::spawn(move || {
            thread::sleep(wait);
            emit(PaneEvent::ReadyDeadline(load));
        });
    }

    fn fall_back(&mut self, title: &str, reason: &str) -> Vec<Note> {
        if !self.store.revert() {
            eprintln!("vcx: {title}. {reason} There is no earlier template to return to.");
            return Vec::new();
        }
        self.template_problem(title, format!("{reason} VCX restored the last working page."));
        self.reload()
    }

    fn open(&self, href: &str) {
        if self.quiet {
            return;
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if let Some(target) = bridge::target(href, home.as_deref()) {
            bridge::open(&target);
        }
    }

    /// Asks the worker to end the session; `Note::Ended` tells how it went.
    pub fn end(&self) {
        self.tell(Message::End);
    }

    pub fn take_session(&mut self) -> Option<session::Handle> {
        let handle = self.session.take()?;
        handle.send(Message::PageGone);
        Some(handle)
    }

    /// Gives the session back to its worker without waiting for it.
    pub fn release(&mut self) {
        if let Some(session) = self.session.take() {
            session.release();
        }
    }

    /// Gives the session back to its worker.
    pub fn close(&mut self) {
        if let Some(session) = self.session.take() {
            session.close();
        }
    }
}

struct Startup {
    requested: Instant,
    document: Option<Instant>,
    errors: Vec<String>,
}

impl Startup {
    fn new() -> Self {
        Self { requested: Instant::now(), document: None, errors: Vec::new() }
    }

    fn remaining(&self, now: Instant) -> Duration {
        let deadline = self.document.map_or(self.requested + WEBKIT_WAIT, |start| start + READY_WAIT);
        deadline.saturating_duration_since(now)
    }
}

fn tick_progress(alive: Weak<()>, emit: Emit) {
    thread::spawn(move || {
        while alive.upgrade().is_some() {
            emit(PaneEvent::ProgressTick);
            thread::sleep(progress::TICK);
        }
    });
}

fn web_view(window: &Window, store: &Arc<Store>, emit: &Emit, titlebar: f64) -> Result<WebView, String> {
    let files = store.clone();
    let from_page = emit.clone();
    let dropped = emit.clone();
    let crashed = emit.clone();
    // Files dragged over the window are the composer's: WebKit would put their URL in the text or open them.
    let carrying_files = Cell::new(false);
    let webview = WebViewBuilder::new()
        .with_custom_protocol(template::SCHEME.into(), move |_, request| files.respond(request.uri().host(), request.uri().path()))
        .with_ipc_handler(move |request| {
            if bridge::is_template(&request.uri().to_string()) {
                let load = request.uri().query().and_then(|query| query.strip_prefix("load=")?.parse().ok()).unwrap_or_default();
                from_page(PaneEvent::FromPage(load, request.into_body()));
            }
        })
        .with_drag_drop_handler(move |event| match event {
            DragDropEvent::Enter { paths, .. } => {
                carrying_files.set(!paths.is_empty());
                carrying_files.get()
            }
            DragDropEvent::Over { .. } => carrying_files.get(),
            DragDropEvent::Drop { paths, .. } if carrying_files.replace(false) => {
                let paths: Vec<String> = paths.iter().map(|path| path.to_string_lossy().into_owned()).collect();
                dropped(PaneEvent::Dropped(paths));
                true
            }
            _ => carrying_files.replace(false),
        })
        .with_navigation_handler(|url| bridge::may_load(&url))
        // A task card answers the click that brings its window forward (`front`).
        .with_accept_first_mouse(true)
        // A window that is covered or on another desktop keeps following its session at full speed.
        .with_background_throttling(BackgroundThrottlingPolicy::Disabled)
        .with_on_web_content_process_terminate_handler(move || crashed(PaneEvent::PageCrashed))
        .with_initialization_script(include_str!("startup.js"))
        .with_initialization_script(format!("document.addEventListener('DOMContentLoaded', () => document.documentElement.style.setProperty('--titlebar', '{titlebar}px'))"))
        .with_url(template::HOME)
        // wry's default activates the app at every build: each window a new build took over during an update pulled
        // the focus from the window he typed in (11/12). Whether a window comes forward is the caller's to decide.
        .with_focused(false)
        .build(window)
        .map_err(|error| error.to_string())?;
    // Unfocused, wry leaves the window's keys to the window: the page takes them, as before, without activating.
    webview.focus().map_err(|error| error.to_string())?;
    Ok(webview)
}

/// The verb as the worker reads it: the first word, lower-cased, a plugin's `name:` prefix dropped.
pub fn is_frontend(text: &str) -> bool {
    let token = text.split_whitespace().next().unwrap_or_default().to_lowercase();
    let verb = format!("/{}", token.rsplit(':').next().unwrap_or_default().trim_matches('/'));
    text.starts_with('/') && FRONTEND_COMMANDS.contains(&verb.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_webkit_launch_leaves_the_template_its_full_startup_time() {
        const OBSERVED_LAUNCH: Duration = Duration::from_millis(3327);
        let mut startup = Startup::new();
        let opened = startup.requested + OBSERVED_LAUNCH;

        let waiting = startup.remaining(startup.requested + READY_WAIT);
        let expired = startup.remaining(startup.requested + WEBKIT_WAIT);
        startup.document = Some(opened);

        assert!(!waiting.is_zero());
        assert!(expired.is_zero());
        assert_eq!(startup.remaining(opened), READY_WAIT);
        assert!(startup.remaining(opened + READY_WAIT).is_zero());
    }

    #[test]
    fn keeps_the_app_commands_from_the_worker() {
        let texts = ["/login claude", "/WINDOW ~/p", "/quit", "/vcx:exit", "/details", "/model claude", "/loginx", "login claude", "/compact"];

        let frontend: Vec<bool> = texts.iter().map(|text| is_frontend(text)).collect();

        assert_eq!(frontend, [true, true, true, true, true, false, false, false, false]);
    }
}
