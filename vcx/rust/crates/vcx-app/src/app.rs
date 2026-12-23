//! Many session windows in one process: one tao event loop, one pane per window, each pane with its own session and
//! worker link on plain threads. The window list, Fleet presence and the control socket live here too.

mod closing;
pub(crate) mod handoff;
pub(crate) mod linked;
mod notes;
mod opening;
mod report;
mod resting;
mod restoring;
mod saving;
mod ticking;

use crate::{awake, banner, dock, focus, folder, freeze, hold, local, login, machine, menus, placement, relaunch, requests, scroll, tasks, terminate};
use crate::control::{self, Request};
use crate::menus::MenuAction;
use crate::settings::{self, Settings};
use crate::windows::{Frame, Saved};
use crate::worker::{self, Reaper};
use report::Report;
use serde_json::{Value, json};
use std::thread;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::convert::Infallible;
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tao::window::{Window, WindowId};
use vcx_config::Homes;
use vcx_proto::AttachRequest;
use vcx_shell::pane::{Note, Pane, PaneEvent};
use vcx_shell::session::Message;
use vcx_shell::summary::Summary;

pub const ALREADY_RUNNING: &str = "Another VCX Rust app holds this state folder.";
/// The page's find bar (`template/find.js`), closed when open, opened otherwise.
const TOGGLE_FIND: &str = "window.vcxFind && (document.getElementById('find').hidden ? vcxFind.open() : vcxFind.close())";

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
    /// The machine block of window `key`, read off the main thread.
    Machine(u64, Value),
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
    /// The updating chip the page has, shown only while something keeps it on the old build.
    update_shown: Value,
    /// Since when its page said a command runs in its run panel, which keeps it on this build.
    running_since: Option<Instant>,
    /// The desktop last read for the window, so a move to another desktop, which sends no event, is saved.
    desktop: Option<usize>,
    /// Where the transcript was scrolled before an update, put back once the rows are drawn.
    scroll: Option<Value>,
    /// The worker's state folder, where its conversation record is; the app's own until the worker says.
    state_directory: Option<PathBuf>,
    /// Since when another of the app's windows covers it whole (`resting`).
    covered_since: Option<Instant>,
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
    /// The old app's window this one is handed over from, which it opens right under.
    below: Option<isize>,
}

pub(crate) struct Queued {
    pub session_id: String,
    pub text: String,
    pub at: Instant,
}

pub(crate) struct App {
    pub homes: Homes,
    settings: Settings,
    pub(crate) windowless: bool,
    /// Set by a check that must see a redraw no tick made (`requests::hold_ticks`).
    pub(crate) ticks_held: bool,
    pub(crate) proxy: EventLoopProxy<AppEvent>,
    reaper: Reaper,
    pub windows: BTreeMap<u64, Win>,
    keys: HashMap<WindowId, u64>,
    next: u64,
    focused: Option<u64>,
    /// Reopened windows to put back on their desktop once all are open.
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
    /// What filled the disk, and when a scan was last asked for.
    growth: Arc<machine::growth::Growth>,
    growth_asked: Option<Instant>,
    /// Keeps the Mac awake for the sessions at work; none in a check.
    awake: Option<awake::Awake>,
    /// Holds the sessions he is not driving while the Mac is saturated; none in a check.
    hold: Option<hold::Hold>,
    waits: banner::Waits,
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
    /// The cards last drawn, kept a moment through a handover (`tasks::hold`).
    task_seen: tasks::Seen,
    /// A new build is installed and starts beside this app at the next tick.
    update_ready: bool,
    /// The new build this app hands its windows to.
    successor: Option<handoff::Successor>,
    /// The app this one takes the windows over from, until it is gone.
    predecessor: Option<i32>,
    /// The sockets this successor answers its predecessor on, removed once it is the primary.
    handoff_sockets: Vec<PathBuf>,
    /// The way to the pinned Dock tile once that app is gone.
    dock: Option<dock::Claim>,
    /// Sessions shown by this build whose older saved window must not override a close during the handoff.
    handoff_windows: HashSet<String>,
    /// Windows handed over, waiting to be drawn.
    arrivals: HashMap<u64, handoff::Arrival>,
    /// The window that arrived last from the old app, whether it came as its key window, and when.
    focus_target: Option<(u64, bool, std::time::Instant)>,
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
        banner::start();
    }
    let proxy = event_loop.create_proxy();
    let to_menu = proxy.clone();
    menus::install(mtm, move |action| drop(to_menu.send_event(AppEvent::Menu(action))));
    menus::bind(mtm, &options.homes.shared_settings().load().map(|settings| settings.shortcuts()).unwrap_or_default());
    let to_loop = proxy.clone();
    // A successor answers the old app alone until it is gone (`handoff`).
    let handoff_sockets = predecessor.map_or_else(Vec::new, |pid| handoff::sockets_asked_by(&options.homes, pid, relaunch::successor_socket()));
    let sockets = if handoff_sockets.is_empty() { vec![options.homes.control()] } else { handoff_sockets.clone() };
    for socket in &sockets {
        let to_loop = to_loop.clone();
        control::serve(socket, move |request| drop(to_loop.send_event(AppEvent::Control(request))))?;
    }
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
    let hold = (!options.windowless).then(|| hold::Hold::start(&options.homes.worker_state()));
    let growth = Arc::new(machine::growth::Growth::kept_in(options.homes.state.join("disk-sizes.json")));
    let mut app = App {
        homes: options.homes,
        settings,
        windowless: options.windowless,
        ticks_held: false,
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
        growth,
        growth_asked: None,
        awake: (!options.windowless).then(awake::Awake::start),
        hold,
        waits: banner::Waits::default(),
        lock,
        ending: BTreeMap::new(),
        closes: Vec::new(),
        detached: Vec::new(),
        linked: BTreeMap::new(),
        task_places,
        task_seen: tasks::Seen::new(),
        update_ready: false,
        successor: None,
        predecessor,
        handoff_sockets,
        dock: None,
        handoff_windows: HashSet::new(),
        arrivals: HashMap::new(),
        focus_target: None,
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
            None if self.predecessor.is_none() && self.windows.is_empty() && !self.windowless => {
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

    fn on(&mut self, event: AppEvent, target: &EventLoopWindowTarget<AppEvent>) -> Option<i32> {
        match event {
            AppEvent::Pane(key, event) => self.pane_event(key, event, target),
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
                self.report_due(number);
                None
            }
            AppEvent::Tasks => self.tick(target),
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
                self.page_anchored(key, &answer);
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
            AppEvent::Login(message) => {
                self.show_login(message);
                None
            }
            AppEvent::Quota(message) => {
                self.quota_arrived(message);
                None
            }
            AppEvent::Machine(key, message) => {
                if let Some(win) = self.windows.get(&key) {
                    win.pane.to_page(&message);
                }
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

    /// The File menu.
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

    fn window_event(&mut self, id: WindowId, event: WindowEvent) -> Option<i32> {
        let key = *self.keys.get(&id)?;
        match event {
            WindowEvent::CloseRequested => return self.detach_window(key),
            WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                self.rest_covered();
                self.schedule_save();
            }
            WindowEvent::Focused(true) => {
                self.wake(key);
                self.focused = Some(key);
                self.schedule_publish();
            }
            _ => {}
        }
        None
    }

    /// Loads the page edit waiting for window `key`, whose scroll has just been read.
    fn page_anchored(&mut self, key: u64, answer: &str) {
        let Some(win) = self.windows.get_mut(&key).filter(|win| win.pane.page_due()) else { return };
        win.scroll = scroll::anchor(answer).or(win.scroll.take());
        for note in win.pane.load_due_page() {
            self.noted(key, note);
        }
    }

    fn pane_event(&mut self, key: u64, event: PaneEvent, target: &EventLoopWindowTarget<AppEvent>) -> Option<i32> {
        if self.ending.contains_key(&key) {
            let notes = self.ending.get_mut(&key).map(|win| win.pane.on(event)).unwrap_or_default();
            return notes.into_iter().find_map(|note| match note {
                Note::Ended(problem) => Some(problem),
                _ => None,
            }).and_then(|problem| self.ended(key, problem));
        }
        if self.linked.contains_key(&key) {
            self.linked_event(key, event);
            return None;
        }
        let notes = self.windows.get_mut(&key).map(|win| win.pane.on(event)).unwrap_or_default();
        let mut exit = None;
        for note in notes {
            match note {
                Note::Local(text) => exit = exit.or(local::run(self, key, &text)),
                Note::Reopen { session, cwd } => self.reopen(target, key, &session, &cwd),
                Note::Peer(session) => drop(self.bring_running(target, &session)),
                Note::Focus(id, _) if self.detached.iter().any(|entry| entry.session_id.eq_ignore_ascii_case(&id)) => self.attach(target, &id),
                note => self.noted(key, note),
            }
        }
        exit
    }
}
