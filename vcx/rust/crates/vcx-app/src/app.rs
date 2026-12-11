//! Many session windows in one process: one tao event loop, one pane per window, each pane with its own session and
//! worker link on plain threads. The window list, Fleet presence and the control socket live here too.

pub(crate) mod handoff;
pub(crate) mod linked;

use crate::control::{self, Request};
use crate::settings::{self, Settings};
use crate::windows::{self, Frame, Saved};
use crate::worker::{self, Reaper};
use crate::menus::MenuAction;
use crate::{confirm, desktops, dock, fleet, focus, folder, freeze, local, login, menus, metrics, placement, progress, quota, relaunch, requests, scroll, sheet, takeover, tasks, terminate, update};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::convert::Infallible;
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tao::window::{Window, WindowBuilder, WindowId};
use vcx_config::Homes;
use vcx_proto::AttachRequest;
use vcx_shell::pane::{self, Note, Pane, PaneEvent};
use vcx_shell::session::{Message, Source};
use vcx_shell::summary::Summary;

/// Moves and resizes come in bursts: the window list is written once they stop.
const SAVE_DELAY: Duration = Duration::from_millis(500);
/// Fleet reads presence a few times a second at most (the Swift app throttles it the same way).
const PRESENCE_DELAY: Duration = Duration::from_millis(250);
/// How often a window on screen reads its usage and repository again (Swift `startRefresh`).
const REFRESH_EVERY: Duration = Duration::from_secs(60);
pub const ALREADY_RUNNING: &str = "Another VCX Rust app holds this state folder.";
const TITLE_SUFFIX: &str = " · Vibe Code X";
/// Swift `main.swift`: 780 for the transcript and the composer, 200 for the task bar, which always shows.
const MIN_WINDOW_SIZE: (f64, f64) = (980.0, 560.0);
/// A windowless window's size, never on screen: the Swift place needs a screen.
const WINDOWLESS_SIZE: (f64, f64) = (1100.0, 760.0);
const EXIT_FAILED: i32 = 1;
/// No shortcut's id, keys or name is longer.
const SHORTCUT_TEXT_MAX_BYTES: usize = 120;
const CANNOT_CLOSE: &str = "Cannot close before saving the draft: ";
/// A page still loading never answers a script: a report gives up on it after this long and says so.
const PAGE_READ_WAIT: Duration = Duration::from_secs(2);
/// The page's find bar (`template/find.js`), opened or closed as Swift `toggleFind` does.
const TOGGLE_FIND: &str = "window.vcxFind && (document.getElementById('find').hidden ? vcxFind.open() : vcxFind.close())";

/// What a page shows, read for a report: enough to tell what it drew, without the whole document.
const PAGE_REPORT: &str = r#"(() => JSON.stringify({
  visibility: document.visibilityState,
  location: location.href,
  ready: document.readyState,
  loaded: Math.round(performance.timeOrigin),
  status: document.getElementById('status-text')?.textContent ?? null,
  notice: document.getElementById('notice')?.hidden === false ? document.getElementById('notice').textContent : null,
  rows: [...document.querySelectorAll('[data-row]')].map(row => ({ kind: row.dataset.kind, text: row.innerText })),
  tasks: [...document.querySelectorAll('#tasks .card:not([data-ghost])')].map(card => ({ text: card.textContent, state: card.dataset.state, current: card.hasAttribute('aria-current') })),
}))()"#;

pub struct Options {
    pub homes: Homes,
    /// Windows that are never shown, no Dock icon, no activation: checks and tests.
    pub windowless: bool,
    pub open: Option<Open>,
}

pub use vcx_cli::Open;

pub enum AppEvent {
    Pane(u64, PaneEvent),
    Control(Request),
    Dumped(u64, String),
    Save,
    Publish,
    ReportDue(u64),
    /// Time to read the task files again.
    Tasks,
    /// The folder picked in window `key`'s panel.
    Chosen(u64, PathBuf),
    /// The sign-in panel's new text.
    Login(Value),
    /// The quota popover's lines, read off the main thread.
    Quota(Value),
    /// Whether window `key`'s page had a picture to preview.
    Previewed(u64, bool),
    /// A File menu item chosen.
    Menu(MenuAction),
    /// The folder picked in the Open Project panel.
    OpenProject(PathBuf),
    /// He chose Close on window `key` while its agent was at work.
    CloseConfirmed(u64),
    /// Fleet or Watcher asked for the window of this session.
    Focus(String),
    /// A quit from the Dock, at logout or by Apple event.
    Terminate,
    /// The close of this session, cut short by a crash, is finished.
    CloseFinished(String),
    /// The main thread's beat, for the freeze watchdog.
    Beat,
    /// Where a window about to move to the new build is scrolled, as the web view encodes it.
    HandAnchor(u64, String),
    /// The new build's answer to a window handed over; none when it did not answer.
    HandedOver(u64, Box<Saved>, Option<Value>),
    /// Where a window's page was scrolled, read just before it loads the page edit waiting for it.
    PageAnchor(u64, String),
    /// A window's page is back where it was scrolled before the update.
    Scrolled(u64),
}

pub(crate) struct Win {
    pub window: Window,
    pub pane: Pane,
    pub session_id: String,
    pub socket: PathBuf,
    pub cwd: String,
    pub record_id: Option<String>,
    pub summary: Option<Summary>,
    /// Page messages carrying a worker revision, by serial, with when the revision arrived.
    arrived: BTreeMap<u64, Instant>,
    /// Logical height of the title bar, read while tao still measures the content (see `frame`).
    pub titlebar: f64,
    /// The task bar message the page has, so an unchanged list is not sent again.
    tasks_shown: Value,
    /// The progress line the page has, and the file sizes read for its rate.
    progress_shown: Value,
    progress_samples: Vec<(f64, f64)>,
    /// The desktop last read for the window, so a move to another desktop, which sends no event, is saved.
    desktop: Option<usize>,
    /// Where the transcript was scrolled before an update, put back once the rows are drawn.
    scroll: Option<Value>,
    /// The worker's state folder, where its conversation record is; the app's own unless taken from the Swift app.
    state_directory: Option<PathBuf>,
    /// A draft taken from a Swift window file that the worker has not got yet, with its generation.
    pub carry: Option<(Value, i64)>,
}

struct Spec {
    socket: PathBuf,
    request: AttachRequest,
    frame: Option<Frame>,
    record_id: Option<String>,
    focus: bool,
    desktop: Option<usize>,
    scroll: Option<Value>,
    state_directory: Option<PathBuf>,
    carry: Option<(Value, i64)>,
    /// The frame a Swift window had, in AppKit's terms, put on the new window as it is.
    swift_frame: Option<[f64; 4]>,
    /// The old app's window this one is handed over from, which it opens right under.
    below: Option<isize>,
}

struct Reopen {
    spec: Spec,
    start_worker: bool,
}

/// What a launch reopens: each saved window, on its live worker or, the worker gone, cold from its saved conversation
/// on a new one; then each running session no frontend holds that the list lost.
fn plan(saved: &[Saved], running: &[worker::Running]) -> Vec<Reopen> {
    let mut reopened = Vec::new();
    for entry in saved.iter().filter(|entry| !entry.closing && entry.detached.is_none()) {
        let live = running.iter().any(|session| session.session_id == entry.session_id);
        let resume = entry.record_id.as_ref().map(|record| format!("native:{record}"));
        if !live && resume.is_none() {
            eprintln!("vcx-rust: the session of {} ended with its worker and left nothing to reopen.", entry.cwd);
            continue;
        }
        let request = AttachRequest { session_id: entry.session_id.clone(), cwd: entry.cwd.clone(), prompt: String::new(), resume: if live { None } else { resume }, existing_only: live };
        reopened.push(Reopen { spec: Spec { socket: entry.socket.clone(), request, frame: entry.frame, record_id: entry.record_id.clone(), focus: false, desktop: entry.desktop, scroll: entry.scroll.clone(), state_directory: entry.state_directory.clone(), carry: None, swift_frame: None, below: None }, start_worker: !live });
    }
    for session in running.iter().filter(|session| !session.attached && !saved.iter().any(|entry| entry.session_id == session.session_id)) {
        let request = AttachRequest { session_id: session.session_id.clone(), cwd: "/".into(), existing_only: true, ..AttachRequest::default() };
        reopened.push(Reopen { spec: Spec { socket: session.socket.clone(), request, frame: None, record_id: None, focus: false, desktop: None, scroll: None, state_directory: None, carry: None, swift_frame: None, below: None }, start_worker: false });
    }
    reopened
}

fn on_screen(window: &Window) -> bool {
    use objc2_app_kit::{NSWindow, NSWindowOcclusionState};
    use tao::platform::macos::WindowExtMacOS;
    // SAFETY: tao hands the NSWindow it owns for as long as `window` lives, which outlasts this call.
    let Some(ns_window) = (unsafe { (window.ns_window() as *const NSWindow).as_ref() }) else { return false };
    window.is_visible() && ns_window.occlusionState().contains(NSWindowOcclusionState::Visible)
}

/// Only a socket that is not there, or that nothing listens on, means its worker is gone: a worker slow to answer its
/// hello (mid-turn) still holds the session, and one being started listens in a moment.
fn gone(socket: &Path) -> bool {
    match std::os::unix::net::UnixStream::connect(socket) {
        Ok(_) => false,
        Err(error) => matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused) && !worker::launching(socket),
    }
}

pub(crate) struct Queued {
    pub session_id: String,
    pub text: String,
    pub at: Instant,
}

struct Report {
    number: u64,
    answer: Sender<Value>,
    waiting: HashSet<u64>,
    pages: HashMap<u64, Value>,
}

pub(crate) struct App {
    pub homes: Homes,
    settings: Settings,
    pub(crate) windowless: bool,
    pub(crate) proxy: EventLoopProxy<AppEvent>,
    reaper: Reaper,
    pub windows: BTreeMap<u64, Win>,
    keys: HashMap<WindowId, u64>,
    next: u64,
    focused: Option<u64>,
    /// Reopened windows to put back on their desktop once all are open (Swift `restoreDesktops`).
    restore_desktops: HashMap<u64, usize>,
    /// From a worker revision's arrival to the page saying it drew it, for every patch of every window.
    delays: Vec<Duration>,
    pub queue: Vec<Queued>,
    /// Windows that asked to close themselves, by session id, with when they asked.
    pub closing: Vec<(String, Instant)>,
    report: Option<Report>,
    reports: u64,
    save_due: bool,
    publish_due: bool,
    started_at: u64,
    first: Option<Open>,
    notice: Option<String>,
    pub(crate) login: Option<login::Running>,
    login_message: Value,
    /// The last quota read and when it was made.
    quota: Option<(Instant, Value)>,
    /// The windows waiting for the quota read under way.
    quota_waiting: Option<Vec<u64>>,
    refreshed_at: Instant,
    /// The updating chip every window shows.
    update_shown: Value,
    lock: File,
    /// Windows whose session is ending, out of sight until the worker says it ended.
    ending: BTreeMap<u64, Win>,
    /// Closes a crash cut short, finished at launch: saved until their worker confirms them.
    closes: Vec<Saved>,
    /// Sessions whose window he closed: their worker runs on, the task bar lists them and a click brings them back.
    detached: Vec<Saved>,
    pub(crate) linked: BTreeMap<u64, linked::Linked>,
    /// The task bar's card places (`tasks::arrange`).
    task_places: Vec<tasks::Place>,
    /// A new build is installed and starts beside this app at the next tick.
    update_ready: bool,
    /// The new build this app hands its windows to.
    successor: Option<handoff::Successor>,
    /// The app this one takes the windows over from, until it is gone.
    predecessor: Option<i32>,
    /// The way to the pinned Dock tile once that app is gone.
    dock: Option<dock::Claim>,
    /// Sessions shown by this build whose older saved window must not override a close during the handoff.
    handoff_windows: HashSet<String>,
    /// Windows handed over, waiting to be drawn.
    arrivals: HashMap<u64, handoff::Arrival>,
}

pub fn run(options: Options) -> Result<Infallible, String> {
    worker::keep_build_lock_out();
    let lock = lock(&options.homes)?;
    let predecessor = relaunch::predecessor();
    let (settings, notice) = settings::read(&options.homes.settings());
    let settings = settings.or_installed_page(&options.homes.page());
    let mut event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    if options.windowless {
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }
    // A successor starts while he works elsewhere: it must not take the focus.
    if options.windowless || predecessor.is_some() {
        event_loop.set_activate_ignoring_other_apps(false);
    }
    // The Edit menu is what carries ⌘C, ⌘V, ⌘X, ⌘A and ⌘Z to the web view.
    let mtm = objc2_foundation::MainThreadMarker::new().ok_or("VCX Rust runs on the main thread.")?;
    vcx_shell::menu::install(mtm);
    if !options.windowless {
        placement::show_icon(mtm);
    }
    let proxy = event_loop.create_proxy();
    let to_menu = proxy.clone();
    menus::install(mtm, move |action| drop(to_menu.send_event(AppEvent::Menu(action))));
    menus::bind(mtm, &options.homes.shared_settings().load().map(|settings| settings.shortcuts()).unwrap_or_default());
    let to_loop = proxy.clone();
    // A successor answers the old app alone until it is gone (`handoff`).
    let socket = if predecessor.is_some() { handoff::socket(&options.homes) } else { options.homes.control() };
    control::serve(&socket, move |request| drop(to_loop.send_event(AppEvent::Control(request))))?;
    relaunch::listen();
    let to_focus = proxy.clone();
    focus::listen(move |id| drop(to_focus.send_event(AppEvent::Focus(id))));
    let to_quit = proxy.clone();
    terminate::listen(mtm, move || drop(to_quit.send_event(AppEvent::Terminate)));
    freeze::start(&options.homes.state);
    let to_beat = proxy.clone();
    thread::spawn(move || {
        while to_beat.send_event(AppEvent::Beat).is_ok() {
            thread::sleep(freeze::BEAT);
        }
    });
    let pid = std::process::id();
    let started_at = vcx_config::process::start_time(pid as i32).unwrap_or_default();
    let task_places = tasks::read_places(&options.homes.task_places());
    let mut app = App {
        homes: options.homes,
        settings,
        windowless: options.windowless,
        proxy,
        reaper: Reaper::start(),
        windows: BTreeMap::new(),
        keys: HashMap::new(),
        next: 0,
        focused: None,
        restore_desktops: HashMap::new(),
        delays: Vec::new(),
        queue: Vec::new(),
        closing: Vec::new(),
        report: None,
        reports: 0,
        save_due: false,
        publish_due: false,
        started_at,
        first: options.open,
        notice,
        login: None,
        login_message: Value::Null,
        quota: None,
        quota_waiting: None,
        refreshed_at: Instant::now(),
        update_shown: Value::Null,
        lock,
        ending: BTreeMap::new(),
        closes: Vec::new(),
        detached: Vec::new(),
        linked: BTreeMap::new(),
        task_places,
        update_ready: false,
        successor: None,
        predecessor,
        dock: None,
        handoff_windows: HashSet::new(),
        arrivals: HashMap::new(),
    };
    event_loop.run(move |event, target, flow| {
        *flow = ControlFlow::Wait;
        let exit = match event {
            Event::NewEvents(StartCause::Init) => app.start(target),
            Event::UserEvent(event) => app.on(event, target),
            Event::WindowEvent { window_id, event, .. } => app.window_event(window_id, event),
            _ => None,
        };
        if let Some(code) = exit {
            *flow = ControlFlow::ExitWithCode(code);
        }
    })
}

/// One app per state folder: the lock is held for the life of the process and dropped by the kernel with it.
fn lock(homes: &Homes) -> Result<File, String> {
    vcx_config::private_folder(&homes.state)?;
    // A relaunch's lock is the same open file, already held: taking it again succeeds at once.
    if let Some(file) = relaunch::inherited_lock(&homes.lock()) {
        // SAFETY: the descriptor is open for as long as `file` lives; LOCK_NB never blocks.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Ok(file);
        }
    }
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(homes.lock()).map_err(|error| format!("Cannot lock {}: {error}.", homes.lock().display()))?;
    // SAFETY: the descriptor is open for as long as `file` lives; LOCK_NB never blocks.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(ALREADY_RUNNING.into());
    }
    Ok(file)
}

impl App {
    fn start(&mut self, target: &EventLoopWindowTarget<AppEvent>) -> Option<i32> {
        // A successor opens only the windows handed to it until the old app is gone.
        let first = if self.predecessor.is_some() { None } else { self.restore(target); self.first.take() };
        match first {
            Some(open) if open.resume.as_deref().and_then(|session| self.show(target, session)).is_some() => {}
            Some(open) => drop(self.new_session(target, open)),
            // A launch while Swift windows wait to be taken over (the switch starts the app before it asks) opens none.
            None if self.predecessor.is_none() && self.windows.is_empty() && !self.windowless && !takeover::waiting(&takeover::default_folder(&vcx_config::homes::home_directory())) => {
                let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
                drop(self.new_session(target, Open { cwd: home, focus: true, ..Open::default() }));
            }
            None => {}
        }
        self.save_now();
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            while proxy.send_event(AppEvent::Tasks).is_ok() {
                thread::sleep(tasks::TICK);
            }
        });
        None
    }

    /// Reopens the windows of the last run, and any session its workers still hold that no frontend shows.
    fn restore(&mut self, target: &EventLoopWindowTarget<AppEvent>) {
        let shown = std::mem::take(&mut self.handoff_windows);
        let saved: Vec<Saved> = windows::read(&self.homes.windows()).into_iter().filter(|entry| !shown.contains(&entry.session_id)).collect();
        let running: Vec<_> = worker::running(&self.homes).into_iter().filter(|session| !shown.contains(&session.session_id)).collect();
        self.finish_closes(saved.iter().filter(|entry| entry.closing), &running);
        // A detached session comes back on a click only, while its worker runs or its record can resume it.
        let live = |entry: &Saved| running.iter().any(|session| session.session_id == entry.session_id);
        for entry in saved.iter().filter(|entry| entry.detached.is_some() && !entry.closing) {
            if entry.linked_to.is_some() && (entry.opening_prompt.is_some() || !gone(&entry.socket)) {
                self.restore_linked(entry.clone());
            } else if live(entry) || entry.record_id.is_some() {
                self.detached.push(entry.clone());
            }
        }
        let first = self.next;
        for mut reopen in plan(&saved, &running) {
            // A window taken from the Swift app keeps its worker's socket, which `running` does not list: still listening,
            // it is live; gone, the cold reopen runs on a socket of the app's own, in the state folder its record is in.
            if reopen.start_worker && !reopen.spec.socket.starts_with(self.homes.runtime()) {
                if !gone(&reopen.spec.socket) {
                    reopen.start_worker = false;
                    reopen.spec.request.resume = None;
                    reopen.spec.request.existing_only = true;
                } else {
                    reopen.spec.socket = worker::socket_for(&self.homes, &reopen.spec.request.session_id);
                }
            }
            if reopen.start_worker {
                self.start_worker(&reopen.spec.socket, &reopen.spec.request.cwd, reopen.spec.state_directory.as_deref());
            }
            self.open_window(target, reopen.spec);
        }
        if !self.windowless {
            let reopened: Vec<&tao::window::Window> = (first..self.next).filter_map(|key| self.windows.get(&key)).map(|win| &win.window).collect();
            placement::stack(&reopened);
        }
        self.return_to_desktops();
    }

    /// Ends the sessions whose close a crash cut short, on their worker if it still runs; one gone has nothing to end.
    fn finish_closes<'a>(&mut self, closing: impl Iterator<Item = &'a Saved>, running: &[worker::Running]) {
        for entry in closing {
            if !running.iter().any(|session| session.session_id == entry.session_id) && gone(&entry.socket) {
                continue;
            }
            self.closes.push(entry.clone());
            let (entry, proxy) = (entry.clone(), self.proxy.clone());
            thread::spawn(move || match worker::end(&entry.socket, &entry.session_id, &entry.cwd) {
                Ok(()) => drop(proxy.send_event(AppEvent::CloseFinished(entry.session_id))),
                Err(problem) => eprintln!("vcx-rust: the close of {} left by the last run did not finish: {problem}", entry.cwd),
            });
        }
    }

    /// Every window just reopened goes back to the desktop it was saved on; one whose desktop is gone stays in front.
    /// The move is asynchronous and a save may read the desktop in front meanwhile: the window's last read desktop
    /// stays unknown, so the next tick reads where it landed and saves it.
    pub(crate) fn return_to_desktops(&mut self) {
        for (key, desktop) in std::mem::take(&mut self.restore_desktops) {
            if let Some(win) = self.windows.get(&key) {
                desktops::put_back(&desktops::System, desktops::window_number(&win.window), desktop);
            }
        }
    }

    fn desktop_of(&self, win: &Win) -> Option<usize> {
        if self.windowless {
            return None;
        }
        desktops::index(&desktops::System, desktops::window_number(&win.window))
    }

    /// A window moved to another desktop sends no event: each tick reads where every window is and saves a change.
    fn follow_desktops(&mut self) {
        if self.windowless {
            return;
        }
        let mut moved = false;
        let keys: Vec<u64> = self.windows.keys().copied().collect();
        for key in keys {
            let desktop = self.windows.get(&key).and_then(|win| self.desktop_of(win));
            if let Some(win) = self.windows.get_mut(&key).filter(|win| desktop.is_some() && win.desktop != desktop) {
                win.desktop = desktop;
                moved = true;
            }
        }
        if moved {
            self.schedule_save();
        }
    }

    /// Reopens a window the Swift app left (`takeover`): on its live worker and session, or, that worker gone, cold
    /// from its saved conversation in a new session of the app's own, whose worker runs in the Swift worker's state
    /// folder, where the record is. The session id it runs as; none when skipped or when its window cannot open.
    pub(crate) fn adopt(&mut self, target: &EventLoopWindowTarget<AppEvent>, entry: takeover::Entry) -> Option<String> {
        if self.windows.values().any(|win| win.session_id == entry.session_id) {
            return Some(entry.session_id);
        }
        let (state_directory, carry) = (entry.state_directory, entry.draft);
        if !gone(&entry.socket) {
            let request = AttachRequest { session_id: entry.session_id.clone(), cwd: entry.cwd, prompt: String::new(), resume: None, existing_only: true };
            self.open_window(target, Spec { socket: entry.socket, request, frame: None, record_id: entry.record_id, focus: false, desktop: entry.desktop, scroll: None, state_directory, carry, swift_frame: entry.frame, below: None })?;
            return Some(entry.session_id);
        }
        let resume = entry.record_id.as_ref().map(|record| format!("native:{record}"))?;
        let session_id = uuid::Uuid::new_v4().to_string().to_uppercase();
        let socket = worker::socket_for(&self.homes, &session_id);
        self.start_worker(&socket, &entry.cwd, state_directory.as_deref());
        let request = AttachRequest { session_id: session_id.clone(), cwd: entry.cwd, prompt: String::new(), resume: Some(resume), existing_only: false };
        self.open_window(target, Spec { socket, request, frame: None, record_id: entry.record_id, focus: false, desktop: entry.desktop, scroll: None, state_directory, carry, swift_frame: entry.frame, below: None })?;
        Some(session_id)
    }

    /// Gives windows back at a failed switch: a session on a Swift worker is left to the frontend that takes it next,
    /// one the app started for it ends here. The sessions given back.
    pub(crate) fn release(&mut self, sessions: &[&str]) -> Vec<String> {
        let runtime = self.homes.runtime();
        let chosen: Vec<(u64, String, bool)> = self.windows.iter().filter(|(_, win)| sessions.contains(&win.session_id.as_str())).map(|(&key, win)| (key, win.session_id.clone(), win.socket.starts_with(&runtime))).collect();
        for (key, _, own) in &chosen {
            if *own {
                self.close_window(*key);
            } else {
                self.drop_window(*key);
            }
        }
        chosen.into_iter().map(|(_, session_id, _)| session_id).collect()
    }

    pub(crate) fn new_session(&mut self, target: &EventLoopWindowTarget<AppEvent>, open: Open) -> String {
        let session_id = uuid::Uuid::new_v4().to_string().to_uppercase();
        let socket = worker::socket_for(&self.homes, &session_id);
        self.start_worker(&socket, &open.cwd, None);
        let request = AttachRequest { session_id: session_id.clone(), cwd: open.cwd, prompt: open.prompt, resume: open.resume, existing_only: false };
        self.open_window(target, Spec { socket, request, frame: None, record_id: None, focus: open.focus, desktop: None, scroll: None, state_directory: None, carry: None, swift_frame: None, below: None });
        self.schedule_save();
        session_id
    }

    /// Starts the worker of `socket` in `state`, the app's own state folder when none. The worker the settings file
    /// names is read again each time: the switch names the Rust worker while the app runs, and moves the default, the
    /// Swift app's binary, to the Trash.
    fn start_worker(&mut self, socket: &Path, cwd: &str, state: Option<&Path>) {
        let (fresh, _) = settings::read(&self.homes.settings());
        (self.settings.worker, self.settings.worker_arguments) = (fresh.worker, fresh.worker_arguments);
        let state = state.map_or_else(|| self.homes.worker_state(), Path::to_owned);
        match worker::ensure(&self.settings, &self.homes, socket, cwd, &state) {
            Ok(Some(child)) => self.reaper.watch(child),
            Ok(None) => {}
            // The link keeps trying the socket and the window says it is not connected.
            Err(problem) => eprintln!("vcx-rust: {problem}"),
        }
    }

    /// The window's key, none when it cannot open.
    fn open_window(&mut self, target: &EventLoopWindowTarget<AppEvent>, spec: Spec) -> Option<u64> {
        let swift_size = spec.swift_frame.map(|[_, _, width, height]| (width, height));
        let (width, height) = spec.frame.map(|frame| (frame.width, frame.height)).or(swift_size).or(self.settings.window_size).unwrap_or(WINDOWLESS_SIZE);
        // Built hidden: `placement::show` puts it at its place and order before it is ever on screen.
        let builder = WindowBuilder::new().with_title(title(&spec.request.cwd)).with_inner_size(LogicalSize::new(width, height)).with_min_inner_size(LogicalSize::new(MIN_WINDOW_SIZE.0, MIN_WINDOW_SIZE.1)).with_visible(false).with_focused(spec.focus && !self.windowless);
        let window = match builder.build(target) {
            Ok(window) => window,
            Err(error) => {
                eprintln!("vcx-rust: cannot open a window: {error}");
                return None;
            }
        };
        let scale = window.scale_factor();
        let titlebar = window.outer_size().to_logical::<f64>(scale).height - window.inner_size().to_logical::<f64>(scale).height;
        // The builder's position is the content's corner, the saved one the frame's: set it the way it is read.
        if let Some(frame) = spec.frame {
            window.set_outer_position(LogicalPosition::new(frame.x, frame.y));
        }
        if let Some(frame) = spec.swift_frame {
            placement::set_frame(&window, frame);
        }
        placement::dress(&window);
        if let (false, Some(mtm)) = (self.windowless, objc2_foundation::MainThreadMarker::new()) {
            match spec.below {
                Some(number) => placement::show_below(&window, number),
                None => placement::show(&window, mtm, spec.frame.is_none() && spec.swift_frame.is_none() && self.settings.window_size.is_none(), spec.focus),
            }
        }
        let key = self.next;
        self.next += 1;
        if let (Some(desktop), false) = (spec.desktop, self.windowless) {
            self.restore_desktops.insert(key, desktop);
        }
        let proxy = self.proxy.clone();
        let emit: pane::Emit = Arc::new(move |event| drop(proxy.send_event(AppEvent::Pane(key, event))));
        let options = pane::Options { template: self.settings.template.clone(), chart_pages: Some(self.homes.chart_pages()), wait_for_answer: false, quiet: self.windowless, titlebar };
        let (session_id, cwd) = (spec.request.session_id.clone(), spec.request.cwd.clone());
        let mut pane = match Pane::new(&window, Source::Worker { socket: spec.socket.clone(), request: spec.request }, &options, emit) {
            Ok(pane) => pane,
            Err(problem) => {
                eprintln!("vcx-rust: cannot draw the window: {problem}");
                return None;
            }
        };
        placement::grip(&window, titlebar);
        if let Some(notice) = &self.notice {
            pane.note(notice.clone());
        }
        pane.hold_pages();
        if self.predecessor.is_some() {
            self.handoff_windows.insert(session_id.clone());
        }
        self.keys.insert(window.id(), key);
        self.windows.insert(key, Win { window, pane, session_id, socket: spec.socket, cwd, record_id: spec.record_id, summary: None, arrived: BTreeMap::new(), titlebar, tasks_shown: Value::Null, progress_shown: Value::Null, progress_samples: Vec::new(), desktop: None, scroll: spec.scroll, state_directory: spec.state_directory, carry: spec.carry });
        self.schedule_publish();
        Some(key)
    }

    fn on(&mut self, event: AppEvent, target: &EventLoopWindowTarget<AppEvent>) -> Option<i32> {
        match event {
            AppEvent::Pane(key, event) if self.ending.contains_key(&key) => {
                let notes = self.ending.get_mut(&key).map(|win| win.pane.on(event)).unwrap_or_default();
                notes.into_iter().find_map(|note| match note {
                    Note::Ended(problem) => Some(problem),
                    _ => None,
                }).and_then(|problem| self.ended(key, problem))
            }
            AppEvent::Pane(key, event) if self.linked.contains_key(&key) => {
                self.linked_event(key, event);
                None
            }
            AppEvent::Pane(key, event) => {
                let notes = self.windows.get_mut(&key).map(|win| win.pane.on(event)).unwrap_or_default();
                let mut exit = None;
                for note in notes {
                    match note {
                        Note::Local(text) => exit = exit.or(local::run(self, target, key, &text)),
                        Note::Reopen { session, cwd } => self.reopen(target, key, &session, &cwd),
                        Note::Focus(id, _) if self.detached.iter().any(|entry| entry.session_id.eq_ignore_ascii_case(&id)) => self.attach(target, &id),
                        note => self.noted(key, note),
                    }
                }
                exit
            }
            AppEvent::Control(request) => requests::handle(self, target, request),
            AppEvent::Dumped(key, page) => {
                self.dumped(key, &page);
                None
            }
            AppEvent::Save => {
                self.save_due = false;
                self.save_now();
                None
            }
            AppEvent::Publish => {
                self.publish_due = false;
                self.publish_now();
                None
            }
            AppEvent::ReportDue(number) => {
                if let Some(report) = self.report.as_mut().filter(|report| report.number == number) {
                    report.waiting.clear();
                }
                self.finish_report();
                None
            }
            AppEvent::Tasks => {
                self.show_tasks();
                self.show_progress();
                self.show_update();
                self.refresh_on_screen();
                self.follow_desktops();
                self.load_due_pages();
                self.update_ready |= relaunch::requested();
                if self.predecessor.is_some_and(|pid| !relaunch::alive(pid)) {
                    self.become_primary(target);
                }
                if self.dock.as_mut().is_some_and(dock::Claim::advance) {
                    self.dock = None;
                }
                self.show_arrivals();
                if self.update_ready && self.successor.is_none() && self.predecessor.is_none() {
                    self.update_ready = false;
                    self.start_handoff();
                }
                self.hand_over_next(target)
            }
            AppEvent::Menu(action) => self.menu(target, action),
            AppEvent::Focus(id) => {
                self.bring(&id, None);
                None
            }
            AppEvent::OpenProject(path) => {
                drop(self.new_session(target, Open { cwd: path.to_string_lossy().into_owned(), focus: true, ..Open::default() }));
                None
            }
            AppEvent::CloseConfirmed(key) => self.close_window(key),
            AppEvent::Terminate => self.quit_from_outside(),
            AppEvent::Beat => {
                let active = !self.windowless && objc2_foundation::MainThreadMarker::new().is_some_and(|mtm| objc2_app_kit::NSApplication::sharedApplication(mtm).isActive());
                freeze::beat(active);
                None
            }
            AppEvent::HandAnchor(key, answer) => {
                self.hand_anchor(key, &answer);
                None
            }
            AppEvent::HandedOver(key, saved, answer) => {
                self.handed_over(key, *saved, answer);
                None
            }
            AppEvent::PageAnchor(key, answer) => {
                let Some(win) = self.windows.get_mut(&key).filter(|win| win.pane.page_due()) else { return None };
                win.scroll = scroll::anchor(&answer).or(win.scroll.take());
                for note in win.pane.load_due_page() {
                    self.noted(key, note);
                }
                None
            }
            AppEvent::Scrolled(key) => {
                if let Some(win) = self.windows.get_mut(&key) {
                    win.scroll = None;
                }
                if self.arrivals.contains_key(&key) {
                    self.arrival_drawn(key);
                }
                None
            }
            AppEvent::CloseFinished(id) => {
                self.closes.retain(|entry| entry.session_id != id);
                self.save_now();
                None
            }
            AppEvent::Previewed(key, false) => {
                if let Some(win) = self.windows.get_mut(&key) {
                    win.pane.note(local::NO_PICTURE.into());
                }
                None
            }
            AppEvent::Previewed(_, true) => None,
            AppEvent::Login(message) => {
                self.show_login(message);
                None
            }
            AppEvent::Quota(message) => {
                for key in self.quota_waiting.take().unwrap_or_default() {
                    if let Some(win) = self.windows.get(&key) {
                        win.pane.to_page(&quota::for_window(&message, win.summary.as_ref().and_then(|summary| summary.account.as_ref())));
                    }
                }
                self.quota = Some((Instant::now(), message));
                None
            }
            AppEvent::Chosen(key, path) => {
                if let Some(win) = self.windows.get(&key) {
                    win.pane.tell(Message::Act { action: "command", params: json!({"text": folder::command(&path)}) });
                }
                None
            }
        }
    }

    fn noted(&mut self, key: u64, note: Note) {
        match note {
            Note::Rendered(serial) => {
                if self.arrivals.contains_key(&key) {
                    self.arrival_drawn(key);
                }
                return self.noted_render(key, serial);
            }
            Note::Closed(_) if self.taken_by_successor(key) => return,
            Note::Focus(id, _) if self.focus_elsewhere(&id) => return,
            _ => {}
        }
        let Some(win) = self.windows.get_mut(&key) else { return };
        match note {
            Note::Arrived { serial, at } => drop(win.arrived.insert(serial, at)),
            Note::Rendered(_) => {}
            Note::Summary(summary) => self.summarized(key, summary),
            Note::Closed(reason) => {
                eprintln!("vcx-rust: {reason}");
                self.drop_window(key);
            }
            // The page has just been given the whole state: it gets the task bar and the progress line again.
            Note::Shown(_) => {
                win.tasks_shown = Value::Null;
                win.progress_shown = Value::Null;
                let host = win.session_id.clone();
                if local::shown(&self.login_message) {
                    win.pane.to_page(&self.login_message);
                }
                if let Ok(settings) = self.homes.shared_settings().load() {
                    win.pane.to_page(&shortcuts_message(&settings.shortcuts()));
                }
                self.show_tasks();
                self.show_progress();
                self.sync_linked(&host);
                if let Some(win) = self.windows.get(&key).filter(|_| self.update_shown["words"].as_str().is_some_and(|words| !words.is_empty())) {
                    win.pane.to_page(&self.update_shown);
                }
            }
            Note::Title(text) => win.window.set_title(&text),
            Note::Focus(id, scroll) => self.bring(&id, Some(scroll)),
            // A check never opens a panel.
            Note::ChooseDirectory if self.windowless => {}
            Note::ChooseDirectory => {
                let proxy = self.proxy.clone();
                folder::choose(&win.cwd, move |path| drop(proxy.send_event(AppEvent::Chosen(key, path))));
            }
            Note::Settings => match self.homes.shared_settings().load() {
                Ok(settings) => {
                    let (home, now) = (std::env::var("HOME").unwrap_or_else(|_| "/".into()), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64()));
                    win.pane.to_page(&sheet::message(&settings, win.summary.as_ref().and_then(|summary| summary.account.as_ref()), &home, now));
                }
                Err(problem) => win.pane.note(problem),
            },
            // One page checked the change; it is kept as told, short of anything that is no shortcut's id, keys or name.
            Note::Shortcut { id, keys, name } => {
                let fits = |text: &str| text.len() <= SHORTCUT_TEXT_MAX_BYTES;
                if !id.bytes().all(|byte| byte.is_ascii_alphanumeric()) || ![Some(&id), keys.as_ref(), name.as_ref()].into_iter().flatten().all(|text| fits(text)) {
                    return;
                }
                match self.homes.shared_settings().update(|settings| settings.set_shortcut(&id, keys.as_deref(), name.as_deref())) {
                    Ok(settings) => {
                        let shortcuts = settings.shortcuts();
                        if let Some(mtm) = objc2_foundation::MainThreadMarker::new() {
                            menus::bind(mtm, &shortcuts);
                        }
                        let message = shortcuts_message(&shortcuts);
                        self.windows.values().for_each(|win| win.pane.to_page(&message));
                    }
                    Err(problem) => win.pane.note(problem),
                }
            }
            // A check reads none of his accounts: the popover stays empty.
            Note::Quota if self.windowless => win.pane.to_page(&quota::message(&[])),
            Note::Quota => {
                let account = win.summary.as_ref().and_then(|summary| summary.account.as_ref());
                // A stale read shows until the new one arrives, as the Swift popover shows its cache; with none yet, what
                // reads at once (the sessions' shared reads, the last Antigravity read) does.
                match &self.quota {
                    Some((at, message)) => {
                        win.pane.to_page(&quota::for_window(message, account));
                        if at.elapsed() < quota::CACHE_LIFE {
                            return;
                        }
                    }
                    None => {
                        let (settings, state) = (self.homes.shared_settings().load().unwrap_or_default(), self.homes.worker_state());
                        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
                        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64());
                        win.pane.to_page(&quota::for_window(&quota::message(&quota::quick(&settings, &home, &state, now)), account));
                    }
                }
                if let Some(waiting) = &mut self.quota_waiting {
                    return waiting.push(key);
                }
                self.quota_waiting = Some(vec![key]);
                let (settings, proxy, state) = (self.homes.shared_settings().load().unwrap_or_default(), self.proxy.clone(), self.homes.worker_state());
                thread::spawn(move || {
                    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
                    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64());
                    drop(proxy.send_event(AppEvent::Quota(quota::message(&quota::read(&settings, &home, &state, now)))));
                });
            }
            Note::LinkedAnswer { session, params } => {
                let host = win.session_id.clone();
                self.answer_linked(&host, &session, params);
            }
            Note::Settled(_) | Note::Sent | Note::Edited | Note::Reloading | Note::Local(_) | Note::Reopen { .. } | Note::Ended(_) => {}
        }
    }

    pub(crate) fn show_login(&mut self, message: Value) {
        for win in self.windows.values() {
            win.pane.to_page(&message);
        }
        self.login_message = message;
    }

    /// Closes window `key`, asking first while its agent or a background task still runs (Swift `windowShouldClose`).
    fn ask_close(&mut self, key: u64) -> Option<i32> {
        let win = self.windows.get(&key)?;
        let work = win.summary.as_ref().and_then(|summary| confirm::running_work(summary.busy, summary.background_tasks as usize));
        let Some(work) = work.filter(|_| !self.windowless) else { return self.close_window(key) };
        let folder = std::path::Path::new(&win.cwd).file_name().map_or_else(|| win.cwd.clone(), |name| name.to_string_lossy().into_owned());
        let proxy = self.proxy.clone();
        confirm::ask(&win.window, &confirm::close_title(&folder), &work, confirm::CLOSE_BUTTON, move |close| {
            if close {
                drop(proxy.send_event(AppEvent::CloseConfirmed(key)));
            }
        });
        None
    }

    /// A quit from outside (Dock, logout) closes the app only: every session runs on and its window comes back at the
    /// next launch.
    fn quit_from_outside(&mut self) -> Option<i32> {
        let code = self.leave(true);
        if let Some(mtm) = objc2_foundation::MainThreadMarker::new() {
            terminate::answer(mtm, true);
        }
        Some(code)
    }

    /// The File menu (Swift `newWindow`, `openProject`, and `performClose:` on the front window).
    fn menu(&mut self, target: &EventLoopWindowTarget<AppEvent>, action: MenuAction) -> Option<i32> {
        let front = self.focused.filter(|key| self.windows.contains_key(key));
        let cwd = front.map_or_else(|| std::env::var("HOME").unwrap_or_else(|_| "/".into()), |key| self.windows[&key].cwd.clone());
        match action {
            MenuAction::NewWindow => drop(self.new_session(target, Open { cwd, focus: true, ..Open::default() })),
            // A check never opens a panel.
            MenuAction::OpenProject if self.windowless => {}
            MenuAction::OpenProject => {
                let proxy = self.proxy.clone();
                folder::choose(&cwd, move |path| drop(proxy.send_event(AppEvent::OpenProject(path))));
            }
            MenuAction::DetachWindow => return front.and_then(|key| self.detach_window(key)),
            MenuAction::CloseWindow => return front.and_then(|key| self.ask_close(key)),
            MenuAction::CloseNow => return front.and_then(|key| self.close_window(key)),
            MenuAction::Find => {
                if let Some(win) = front.or_else(|| self.windows.keys().next().copied()).and_then(|key| self.windows.get(&key)) {
                    win.pane.read(TOGGLE_FIND, |_| {});
                }
            }
        }
        None
    }

    /// Closes the window and leaves its session running on its worker, listed in the task bar until a click brings it
    /// back. The app leaves once its last window is gone, every session still running.
    pub(crate) fn detach_window(&mut self, key: u64) -> Option<i32> {
        let task = self.windows.get(&key)?.summary.as_ref().map(tasks::name);
        let mut entry = self.saved(&self.windows[&key], false);
        entry.detached = Some(task.unwrap_or_else(|| title(&entry.cwd)));
        self.detached.retain(|kept| kept.session_id != entry.session_id);
        self.detached.push(entry);
        self.drop_window(key);
        self.save_now();
        self.publish_now();
        self.show_tasks();
        (self.windows.is_empty() && self.ending.is_empty() && self.predecessor.is_none() && !self.windowless).then(|| self.leave(false))
    }

    /// Opens a window on a detached session again, on its running worker, or resuming its record if the worker is gone.
    fn attach(&mut self, target: &EventLoopWindowTarget<AppEvent>, session_id: &str) {
        let Some(index) = self.detached.iter().position(|entry| entry.session_id.eq_ignore_ascii_case(session_id)) else { return };
        let mut entry = self.detached.remove(index);
        entry.detached = None;
        let running = worker::running(&self.homes);
        let Some(mut reopen) = plan(std::slice::from_ref(&entry), &running).pop() else {
            self.save_now();
            return self.show_tasks();
        };
        if reopen.start_worker {
            self.start_worker(&reopen.spec.socket, &reopen.spec.request.cwd, reopen.spec.state_directory.as_deref());
        }
        reopen.spec.focus = true;
        self.open_window(target, reopen.spec);
        self.save_now();
        self.show_tasks();
    }

    /// The app ends and every session runs on: `keep` keeps the windows to reopen at the next launch, otherwise only
    /// the detached sessions stay listed.
    pub(crate) fn leave(&mut self, keep: bool) -> i32 {
        if keep {
            self.save_now();
        }
        for win in self.windows.values_mut() {
            win.pane.release();
        }
        self.windows.clear();
        if !keep {
            self.save_now();
        }
        let _ = fleet::publish(&self.homes.fleet(), std::process::id(), None);
        let _ = std::fs::remove_file(self.homes.control());
        0
    }

    /// Ends the window's session: the window goes at once, and comes back if the worker cannot save the session
    /// (Swift `beginClose`).
    pub(crate) fn close_window(&mut self, key: u64) -> Option<i32> {
        let win = self.windows.remove(&key)?;
        win.window.set_visible(false);
        win.pane.end();
        self.ending.insert(key, win);
        self.forget(key);
        None
    }

    /// The worker's answer to a close: the app's exit code once its last window closed.
    fn ended(&mut self, key: u64, problem: Option<String>) -> Option<i32> {
        let mut win = self.ending.remove(&key)?;
        let Some(problem) = problem else {
            self.keys.remove(&win.window.id());
            win.pane.release();
            self.detach_links_to(&win.session_id);
            self.save_now();
            return (self.windows.is_empty() && self.ending.is_empty() && self.predecessor.is_none() && !self.windowless).then(|| self.leave(false));
        };
        win.pane.note(format!("{CANNOT_CLOSE}{problem}"));
        if !self.windowless {
            win.window.set_visible(true);
            win.window.set_focus();
        }
        self.windows.insert(key, win);
        self.save_now();
        self.publish_now();
        None
    }

    fn summarized(&mut self, key: u64, summary: Summary) {
        let Some(win) = self.windows.get_mut(&key) else { return };
        let attaching = win.summary.is_none();
        let moved = !summary.cwd.is_empty() && summary.cwd != win.cwd;
        if moved {
            win.cwd = summary.cwd.clone();
            win.window.set_title(&title(&win.cwd));
        }
        let recorded = summary.record_id.is_some() && summary.record_id != win.record_id;
        if recorded {
            win.record_id = summary.record_id.clone();
        }
        let folder = summary.state_directory.as_ref().map(PathBuf::from);
        let filed = folder.is_some() && folder != win.state_directory;
        if filed {
            win.state_directory = folder;
        }
        // The window file's newer draft goes to the worker at the attach; it is carried once the worker holds it.
        if let Some((draft, generation)) = win.carry.clone() {
            if summary.draft_generation >= generation {
                win.carry = None;
            } else if attaching {
                win.pane.tell(Message::Act { action: "checkpoint", params: json!({"draft": draft, "generation": generation}) });
            }
        }
        let ended = summary.ended;
        let state_changed = win.summary.as_ref().map(|old| old.state) != Some(summary.state);
        let agents_changed = win.summary.as_ref().and_then(Summary::agents) != summary.agents();
        win.summary = Some(summary);
        let host = agents_changed.then(|| win.session_id.clone());
        if ended {
            let _ = self.close_window(key);
            return;
        }
        // The task bar's colour follows the state at once, not at the next task-file tick.
        if state_changed {
            self.show_tasks();
        }
        if let Some(host) = host {
            self.show_agent_counts(&host);
        }
        // Rare and needed to reopen the conversation after a crash: written at once, not after the save delay.
        if moved || recorded || filed {
            self.save_now();
        }
        self.schedule_publish();
        requests::deliver_queue(self);
        requests::close_when_idle(self);
    }

    fn window_event(&mut self, id: WindowId, event: WindowEvent) -> Option<i32> {
        let key = *self.keys.get(&id)?;
        match event {
            WindowEvent::CloseRequested => return self.detach_window(key),
            WindowEvent::Moved(_) | WindowEvent::Resized(_) => self.schedule_save(),
            WindowEvent::Focused(true) => {
                self.focused = Some(key);
                self.schedule_publish();
            }
            _ => {}
        }
        None
    }

    /// Every minute, the windows he can see read their usage and repository again; a hidden or covered one waits.
    fn refresh_on_screen(&mut self) {
        if self.windowless || self.refreshed_at.elapsed() < REFRESH_EVERY {
            return;
        }
        self.refreshed_at = Instant::now();
        for win in self.windows.values().filter(|win| on_screen(&win.window)) {
            win.pane.tell(Message::Act { action: "refreshUsage", params: json!({"force": false}) });
            win.pane.tell(Message::Act { action: "refreshRepository", params: json!({}) });
        }
    }

    /// Reads what each window's agent waits on ($VCX_PROGRESS_FILE) and gives the page the line that changed.
    fn show_progress(&mut self) {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64());
        for win in self.windows.values_mut() {
            let file = win.summary.as_ref().and_then(|summary| summary.progress_file.clone());
            let read = file.and_then(|file| progress::read(std::path::Path::new(&file), now, &mut win.progress_samples));
            if read.is_none() {
                win.progress_samples.clear();
            }
            let message = progress::message(read.as_ref());
            if message != win.progress_shown {
                win.pane.to_page(&message);
                win.progress_shown = message;
            }
        }
    }

    /// The build `auto-update.sh` has under way, in every window's updating chip (Swift `UpdateBuild`).
    fn show_update(&mut self) {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64());
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
        let build = update::read(&update::folder(&home), now);
        let message = if build.is_none() && (self.update_ready || self.successor.is_some()) { update::ready() } else { update::message(build.as_ref(), now) };
        if message != self.update_shown {
            for win in self.windows.values() {
                win.pane.to_page(&message);
            }
            self.update_shown = message;
        }
    }

    /// Reads every window's task file and gives each page the list that changed for it, each window under the one name
    /// Fleet and `--sessions` give it too.
    fn show_tasks(&mut self) {
        let own: Vec<tasks::Entry> = self.windows.values().filter_map(|win| {
            let summary = win.summary.as_ref()?;
            let (group, sub, loose) = tasks::placement(&win.cwd);
            Some(tasks::Entry { id: win.session_id.clone(), group, sub, task: tasks::name(summary), state: summary.state, loose })
        }).chain(self.detached.iter().map(|entry| {
            let (group, sub, loose) = tasks::placement(&entry.cwd);
            tasks::Entry { id: entry.session_id.clone(), group, sub, task: entry.detached.clone().unwrap_or_default(), state: tasks::DETACHED, loose }
        })).collect();
        let peers = self.peer_tasks();
        let desks = self.desks(&peers);
        let held = self.task_places.clone();
        let entries = tasks::arrange(tasks::refile(tasks::merge(own, peers.into_iter().map(|(entry, _)| entry).collect(), self.successor.is_none() && self.predecessor.is_some())), &mut self.task_places);
        if self.task_places != held && let Err(problem) = tasks::write_places(&self.homes.task_places(), &self.task_places) {
            eprintln!("vcx-rust: {problem}");
        }
        let desk_of = |id: &str| desks.get(id).map_or(&[][..], Vec::as_slice);
        for win in self.windows.values_mut() {
            let desk = desk_of(&win.session_id);
            let shown: Vec<tasks::Entry> = entries.iter().filter(|entry| tasks::same_desk(desk_of(&entry.id), desk)).cloned().collect();
            let message = tasks::message(&shown, &win.session_id);
            if message != win.tasks_shown {
                win.pane.to_page(&message);
                win.tasks_shown = message;
            }
        }
    }

    /// Each card's desktops (macOS Spaces): its window's, the one a detached session was closed on, the other app's
    /// window's. A card left out is listed on every desktop.
    fn desks(&self, peers: &[(tasks::Entry, Option<isize>)]) -> HashMap<String, Vec<u64>> {
        use desktops::Spaces;
        if self.windowless {
            return HashMap::new();
        }
        let system = desktops::System;
        let all = if self.detached.is_empty() { Vec::new() } else { system.desktops() };
        let own = self.windows.values().map(|win| (win.session_id.clone(), system.of(desktops::window_number(&win.window))));
        let detached = self.detached.iter().filter_map(|entry| Some((entry.session_id.clone(), vec![*all.get(entry.desktop?)?])));
        let peers = peers.iter().filter_map(|(entry, window)| Some((entry.id.clone(), system.of((*window)?))));
        own.chain(detached).chain(peers).collect()
    }

    /// Brings up the window of `session_id`, as a click on its task card asks; a windowless app only marks it focused.
    /// `scroll`: how far the clicked task bar is scrolled, so the bar does not jump when the other window comes up.
    fn bring(&mut self, session_id: &str, scroll: Option<f64>) {
        let Some((&key, win)) = self.windows.iter().find(|(_, win)| win.session_id.eq_ignore_ascii_case(session_id)) else { return };
        if let Some(top) = scroll {
            win.pane.to_page(&json!({"type": "tasksScroll", "top": top}));
        }
        if !self.windowless {
            win.window.set_minimized(false);
            win.window.set_visible(true);
            win.window.set_focus();
        }
        self.focused = Some(key);
        self.schedule_publish();
    }

    /// A chart's `vcx.open`: the window already showing `session`, else the terminal running it, else a new window
    /// resuming it in `cwd`, so a second click finds the window the first one opened.
    fn reopen(&mut self, target: &EventLoopWindowTarget<AppEvent>, from: u64, session: &str, cwd: &str) {
        if self.show(target, session).is_some() || self.windowless || vcx_shell::bridge::focus_terminal_session(session) {
            return;
        }
        if !Path::new(cwd).is_dir() {
            if let Some(win) = self.windows.get_mut(&from) {
                win.pane.note("Directory does not exist.".into());
            }
            return;
        }
        drop(self.new_session(target, Open { cwd: cwd.to_owned(), resume: Some(session.to_owned()), focus: true, ..Open::default() }));
    }

    /// Brings up the window already showing `session`, or attaches the detached one, and names it. A `native:<record>`
    /// also finds the window holding the record's thread: a Watcher follow-up names a record of its own, and a second
    /// window on that thread only says it is open elsewhere.
    pub(crate) fn show(&mut self, target: &EventLoopWindowTarget<AppEvent>, session: &str) -> Option<String> {
        let mut states = vec![self.homes.worker_state()];
        states.extend(self.windows.values().filter_map(|win| win.summary.as_ref()?.state_directory.as_deref().map(PathBuf::from)));
        let held = record_thread(session, &states);
        let shown = self.windows.values().find(|win| {
            let summary = win.summary.as_ref();
            let thread = summary.and_then(|summary| summary.thread_id.as_deref());
            shows_session(session, &win.session_id, thread, [win.record_id.as_deref(), summary.and_then(|summary| summary.record_id.as_deref())]) || (held.is_some() && thread == held.as_deref())
        });
        if let Some(id) = shown.map(|win| win.session_id.clone()) {
            self.bring(&id, None);
            return Some(id);
        }
        let id = self.detached.iter().find(|entry| shows_session(session, &entry.session_id, None, [entry.record_id.as_deref(), None])).map(|entry| entry.session_id.clone())?;
        self.attach(target, &id);
        Some(id)
    }

    /// Takes a window away, its session left to the frontend that took it.
    pub(crate) fn drop_window(&mut self, key: u64) {
        let Some(mut win) = self.windows.remove(&key) else { return };
        self.keys.remove(&win.window.id());
        win.pane.release();
        self.forget(key);
    }

    /// A window gone from the list, the report, Fleet, the saved windows and the other windows' task bars.
    fn forget(&mut self, key: u64) {
        if let Some(report) = &mut self.report {
            report.waiting.remove(&key);
        }
        self.finish_report();
        self.save_now();
        self.publish_now();
        self.show_tasks();
    }

    /// Ends every session, waiting a little for each worker to save it, then lets the process end.
    pub(crate) fn quit(&mut self) -> i32 {
        for win in self.windows.values() {
            win.pane.tell(Message::Act { action: "close", params: json!({}) });
        }
        // A session already ending is waited for as long as one asked to end here.
        for win in self.windows.values_mut().chain(self.ending.values_mut()) {
            win.pane.close();
        }
        self.windows.clear();
        self.ending.clear();
        let saved = windows::write(&self.homes.windows(), &[]);
        let _ = fleet::publish(&self.homes.fleet(), std::process::id(), None);
        let _ = std::fs::remove_file(self.homes.control());
        match saved {
            Ok(()) => 0,
            Err(problem) => {
                eprintln!("vcx-rust: {problem}");
                EXIT_FAILED
            }
        }
    }

    pub(crate) fn schedule_save(&mut self) {
        if !self.save_due {
            self.save_due = true;
            self.after(SAVE_DELAY, AppEvent::Save);
        }
    }

    fn schedule_publish(&mut self) {
        if !self.publish_due {
            self.publish_due = true;
            self.after(PRESENCE_DELAY, AppEvent::Publish);
        }
    }

    fn after(&self, delay: Duration, event: AppEvent) {
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            thread::sleep(delay);
            let _ = proxy.send_event(event);
        });
    }

    /// A page edit reaches each window on its own once its agent's turn is over and he is not typing in it, so no
    /// window goes blank while it works or under his hands; one out of sight (another desk, covered, minimised) takes
    /// it at once, mid-turn too, since no one sees it blank. Its scroll is read first and put back once drawn.
    fn load_due_pages(&self) {
        for (&key, win) in &self.windows {
            let settled = win.summary.as_ref().is_some_and(|summary| summary.idle && !summary.deciding);
            let away = !self.windowless && !on_screen(&win.window);
            if win.pane.page_due() && (away || settled && !win.window.is_focused()) {
                let proxy = self.proxy.clone();
                win.pane.read(scroll::READ, move |answer| drop(proxy.send_event(AppEvent::PageAnchor(key, answer))));
            }
        }
    }

    pub(crate) fn save_now(&self) {
        // The old app writes the list until the successor takes over from it.
        if self.predecessor.is_some() {
            return;
        }
        let mut wins: Vec<&Win> = self.windows.values().collect();
        // Front to back, so the next launch stacks them again as they were (Swift `orderedWindows`).
        if let (false, Some(mtm)) = (self.windowless, objc2_foundation::MainThreadMarker::new()) {
            let order = placement::front_to_back(mtm);
            wins.sort_by_key(|win| placement::rank(&order, desktops::window_number(&win.window)));
        }
        let closing = self.ending.values().map(|win| (win, true));
        let mut saved: Vec<Saved> = wins.into_iter().map(|win| (win, false)).chain(closing).map(|(win, closing)| self.saved(win, closing)).collect();
        saved.extend(self.closes.iter().cloned());
        saved.extend(self.detached.iter().cloned());
        saved.extend(self.linked.values().map(|link| link.entry.clone()));
        saved.extend(self.successor.iter().flat_map(|successor| successor.handed.iter().cloned()));
        if let Err(problem) = windows::write(&self.homes.windows(), &saved) {
            eprintln!("vcx-rust: {problem}");
        }
    }

    fn noted_render(&mut self, key: u64, serial: u64) {
        let Some(win) = self.windows.get_mut(&key) else { return };
        // Tried after each render until the anchor's row is drawn with room enough below it to sit as it did.
        if let Some(anchor) = &win.scroll {
            let proxy = self.proxy.clone();
            win.pane.read(&scroll::restore(anchor), move |done| {
                if done == "true" {
                    let _ = proxy.send_event(AppEvent::Scrolled(key));
                }
            });
        }
        let drawn = Instant::now();
        let later = win.arrived.split_off(&(serial + 1));
        self.delays.extend(std::mem::replace(&mut win.arrived, later).into_values().map(|at| drawn - at));
    }

    fn saved(&self, win: &Win, closing: bool) -> Saved {
        Saved { session_id: win.session_id.clone(), socket: win.socket.clone(), cwd: win.cwd.clone(), frame: Some(frame(win)), record_id: win.record_id.clone(), state_directory: win.state_directory.clone(), desktop: self.desktop_of(win), closing, scroll: None, detached: None, linked_to: None, opening_prompt: None }
    }

    fn publish_now(&self) {
        let focused = self.focused.and_then(|key| self.windows.get(&key)).map(|win| win.session_id.as_str());
        let listed: Vec<fleet::Window> = self.windows.values().map(|win| fleet::Window { session_id: &win.session_id, cwd: &win.cwd, summary: win.summary.as_ref(), window_number: Some(desktops::window_number(&win.window) as i64).filter(|number| *number > 0) }).collect();
        let pid = std::process::id();
        if let Err(problem) = fleet::publish(&self.homes.fleet(), pid, fleet::record(pid, self.started_at, &listed, focused)) {
            eprintln!("vcx-rust: {problem}");
        }
    }

    pub(crate) fn begin_report(&mut self, answer: Sender<Value>) {
        if self.report.is_some() {
            return drop(answer.send(json!({"error": "A report is already being read."})));
        }
        self.reports += 1;
        self.report = Some(Report { number: self.reports, answer, waiting: self.windows.keys().copied().collect(), pages: HashMap::new() });
        self.after(PAGE_READ_WAIT, AppEvent::ReportDue(self.reports));
        for (&key, win) in &self.windows {
            let proxy = self.proxy.clone();
            win.pane.read(PAGE_REPORT, move |page| drop(proxy.send_event(AppEvent::Dumped(key, page))));
        }
        self.finish_report();
    }

    fn dumped(&mut self, key: u64, page: &str) {
        let Some(report) = &mut self.report else { return };
        if report.waiting.remove(&key) {
            report.pages.insert(key, vcx_shell::check::unwrap(page).unwrap_or_else(|problem| json!({"error": problem})));
        }
        self.finish_report();
    }

    fn finish_report(&mut self) {
        if self.report.as_ref().is_none_or(|report| !report.waiting.is_empty()) {
            return;
        }
        let Some(mut report) = self.report.take() else { return };
        let windows: Vec<Value> = self.windows.iter().map(|(key, win)| describe(win, report.pages.remove(key))).collect();
        let pid = std::process::id();
        let _ = report.answer.send(json!({"pid": pid, "windows": windows, "metrics": metrics::report(pid as i32), "delays": metrics::spread(&self.delays), "menus": objc2_foundation::MainThreadMarker::new().map(menus::outline)}));
    }
}

/// The shortcuts he changed, for every page's `keys.js`.
fn shortcuts_message(shortcuts: &Value) -> Value {
    json!({"type": "shortcuts", "shortcuts": shortcuts})
}

fn describe(win: &Win, page: Option<Value>) -> Value {
    let frame = frame(win);
    let summary = win.summary.clone().unwrap_or_default();
    json!({
        "sessionId": win.session_id, "socket": win.socket, "cwd": win.cwd, "recordID": win.record_id,
        "frame": [frame.x, frame.y, frame.width, frame.height], "visible": win.window.is_visible(), "onScreen": on_screen(&win.window), "desktop": win.desktop,
        // A snapshot came from the worker: the switch counts a window taken over only then, and once its draft is carried.
        "attached": win.summary.is_some(), "carried": win.carry.is_none(), "draftGeneration": summary.draft_generation,
        "state": summary.state, "idle": summary.idle, "taskFile": summary.task_file, "progressFile": summary.progress_file, "prompt": summary.prompt, "threadId": summary.thread_id,
        "name": crate::tasks::name(&summary), "pageDue": win.pane.page_due(),
        "page": page.unwrap_or(Value::Null),
    })
}

/// The window's frame corner and content size. wry gives the window a content view of its own, so tao's inner size
/// keeps the size the window was made with: the content is the frame less the title bar.
fn frame(win: &Win) -> Frame {
    let scale = win.window.scale_factor();
    let position: LogicalPosition<f64> = win.window.outer_position().map(|position| position.to_logical(scale)).unwrap_or(LogicalPosition::new(0.0, 0.0));
    let outer: LogicalSize<f64> = win.window.outer_size().to_logical(scale);
    Frame { x: position.x, y: position.y, width: outer.width, height: outer.height - win.titlebar }
}

fn title(cwd: &str) -> String {
    let folder = std::path::Path::new(cwd).file_name().map_or_else(|| cwd.to_owned(), |name| name.to_string_lossy().into_owned());
    folder + TITLE_SUFFIX
}

/// Whether a window shows `session`: its own window id, its thread (`claude:<id>` or the bare id) or its saved record
/// (`native:<record>`).
fn shows_session(session: &str, window: &str, thread: Option<&str>, records: [Option<&str>; 2]) -> bool {
    let record = session.strip_prefix("native:");
    window.eq_ignore_ascii_case(session) || thread.is_some_and(|thread| thread == session || thread.split_once(':').is_some_and(|(_, id)| id == session)) || (record.is_some() && records.contains(&record))
}

/// The thread the saved record of `native:<record>` holds, read from its snapshot in a worker state folder of `states`.
fn record_thread(session: &str, states: &[PathBuf]) -> Option<String> {
    let record = session.strip_prefix("native:").filter(|record| !record.is_empty() && record.chars().all(|c| c.is_ascii_hexdigit() || c == '-'))?;
    let folders = states.iter().flat_map(|state| std::fs::read_dir(state.join("native")).into_iter().flatten().flatten());
    folders.filter_map(|folder| std::fs::read(folder.path().join(format!("{record}.json"))).ok()).find_map(|data| serde_json::from_slice::<Value>(&data).ok()?["threadId"].as_str().map(str::to_owned))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_window_of_a_session_by_window_thread_or_record() {
        let window = |session| shows_session(session, "AB12", Some("claude:c-1"), [None, Some("R9")]);

        let found = ["ab12", "c-1", "claude:c-1", "native:R9", "R9", "c-2", "native:R8"].map(window);

        assert_eq!(found, [true, true, true, true, false, false, false]);
    }

    #[test]
    fn reads_the_thread_a_native_record_holds_from_any_state_folder() {
        let state = std::env::temp_dir().join(format!("vcx-record-thread-{}", std::process::id()));
        let folder = state.join("native").join("abc");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("0CB1-D55B.json"), r#"{"threadId":"claude:c-1","rows":[]}"#).unwrap();
        let states = [PathBuf::from("/nowhere"), state.clone()];

        let found = ["native:0CB1-D55B", "native:FFFF", "0CB1-D55B", "native:../abc/0CB1-D55B"].map(|session| record_thread(session, &states));

        std::fs::remove_dir_all(&state).unwrap();
        assert_eq!(found, [Some("claude:c-1".into()), None, None, None]);
    }
    use worker::Running;

    fn saved(id: &str, record: Option<&str>) -> Saved {
        Saved { session_id: id.into(), socket: format!("/r/{id}.sock").into(), cwd: format!("/work/{id}"), frame: None, record_id: record.map(str::to_owned), state_directory: None, desktop: None, closing: false, scroll: None, detached: None, linked_to: None, opening_prompt: None }
    }

    fn running(id: &str, attached: bool) -> Running {
        Running { socket: format!("/r/{id}.sock").into(), session_id: id.into(), attached }
    }

    #[test]
    fn takes_a_worker_slow_to_answer_or_being_started_for_alive_and_a_socket_nothing_listens_on_for_gone() {
        let folder = PathBuf::from(format!("/tmp/vcx-app-gone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir(&folder).unwrap();
        let (slow, left, starting, missing) = (folder.join("slow.sock"), folder.join("left.sock"), folder.join("starting.sock"), folder.join("missing.sock"));
        // Bound and never accepted: a worker that does not answer its hello.
        let _slow = std::os::unix::net::UnixListener::bind(&slow).unwrap();
        drop(std::os::unix::net::UnixListener::bind(&left).unwrap());
        drop(std::os::unix::net::UnixListener::bind(&starting).unwrap());
        let lock = File::create(format!("{}.launch.lock", starting.display())).unwrap();
        // SAFETY: the descriptor is open for as long as `lock` lives.
        assert_eq!(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0);

        let seen = (gone(&slow), gone(&left), gone(&starting), gone(&missing));

        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(seen, (false, true, false, true));
    }

    #[test]
    fn reattaches_live_sessions_and_reopens_dead_ones_cold_from_their_record() {
        let list = [saved("LIVE", Some("R1")), saved("DEAD", Some("R2")), saved("LOST", None)];

        let plan = plan(&list, &[running("LIVE", false), running("UNLISTED", false), running("ELSEWHERE", true)]);

        let shown: Vec<(&str, Option<&str>, bool, bool)> = plan.iter().map(|reopen| (reopen.spec.request.session_id.as_str(), reopen.spec.request.resume.as_deref(), reopen.spec.request.existing_only, reopen.start_worker)).collect();
        assert_eq!(shown, [("LIVE", None, true, false), ("DEAD", Some("native:R2"), false, true), ("UNLISTED", None, true, false)]);
        assert_eq!(plan[1].spec.request.cwd, "/work/DEAD");
    }

    #[test]
    fn reopens_neither_a_window_whose_close_was_cut_short_nor_its_running_session() {
        let list = [Saved { closing: true, ..saved("CLOSING", Some("R1")) }, saved("OPEN", None)];

        let plan = plan(&list, &[running("CLOSING", false), running("OPEN", false)]);

        let shown: Vec<&str> = plan.iter().map(|reopen| reopen.spec.request.session_id.as_str()).collect();
        assert_eq!(shown, ["OPEN"]);
    }

    #[test]
    fn reopens_a_saved_window_toward_the_desktop_it_was_saved_on() {
        let list = [Saved { desktop: Some(3), ..saved("LIVE", Some("R1")) }, saved("DEAD", Some("R2"))];

        let plan = plan(&list, &[running("LIVE", false)]);

        assert_eq!(plan.iter().map(|reopen| reopen.spec.desktop).collect::<Vec<_>>(), [Some(3), None]);
    }
}
