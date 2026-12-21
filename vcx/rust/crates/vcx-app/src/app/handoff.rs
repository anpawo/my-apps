//! A new build taking the windows over one at a time (`relaunch`). The app it replaces hands a window over at once,
//! mid-turn too (18/12: the agent runs in its worker, which a window only attaches to), unless he is typing in it
//! (`TYPING_PAUSE`), a message or close waits on it, or a command runs in its run panel, a child of this app: the
//! successor opens it at the same place, right under the old one, on the same session, its scroll, draft and popups
//! as they were, and answers once it has drawn it; only then does the old window go, so the picture he sees never
//! changes. The old app quits once it holds no window, and the successor then
//! answers the control socket. Meanwhile the old app passes on what it cannot answer, and each task bar lists both.
//! A build installed before the old app is gone starts beside the successor in turn, a chain whose newest build takes
//! every new window, so a window opened mid-update never waits on windows it has nothing to do with (18/12).

use super::{App, AppEvent, Spec, Win};
use crate::windows::{self, Saved};
use crate::desktops::{self, Spaces};
use crate::{control, dock, focus, idle, placement, progress, relaunch, scroll, tasks};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopWindowTarget;
use vcx_proto::AttachRequest;

/// How long the successor waits for a window handed to it to draw and reach its desktop before it shows it as it is.
const ARRIVAL_WAIT: Duration = Duration::from_secs(10);
/// How long after a window arrives the app still gives it the focus it finds no window holding.
const FOCUS_KEEP_WAIT: Duration = Duration::from_secs(15);
/// How long a report waits for the windows still in the old app before it answers with the successor's alone.
const OWN_REPORT_WAIT: Duration = Duration::from_secs(60);
/// How long he must have left keyboard and mouse alone before the window he is in moves: a key pressed during the
/// move would land in the old window as it goes.
const TYPING_PAUSE: Duration = Duration::from_secs(3);
/// How long a window whose run panel runs a command waits before its page is asked again.
const RUNNING_RETRY: Duration = Duration::from_secs(5);
/// The socket a successor answers its predecessor on, one per predecessor so a chain of builds never shares one.
const SOCKET_PREFIX: &str = "successor-";
/// The one name a build older than 18/12 asks its successor on: an install over it must still answer there, or no
/// window ever moves (18/12: eleven windows stayed nine hours on the old build, each handover unanswered).
const LEGACY_SOCKET_NAME: &str = "successor.sock";
/// The states a task card can show, as `Summary::state` words them.
const STATES: [&str; 7] = ["waiting", "failed", "working", "pending", "fresh", "ready", tasks::LINKED];

/// In the app being replaced: the new build running beside it and the window on its way there.
pub(crate) struct Successor {
    child: Child,
    socket: PathBuf,
    handing: Option<u64>,
    /// The window being handed is the key one: the successor gets the focus with it.
    handing_focused: bool,
    /// The worker gave the window being handed to the successor: it is there, whatever the answer says.
    taken: bool,
    /// Windows already moved, kept in the window list until the successor writes it.
    pub(crate) handed: Vec<Saved>,
}

/// In the successor: a window handed over, shown once drawn and on its desktop, and the old app then told.
pub(crate) struct Arrival {
    answer: Sender<Value>,
    below: isize,
    /// Minimized in the old app: minimized here too, never shown.
    minimized: bool,
    /// The key window in the old app: key here once shown.
    focused: bool,
    since: Instant,
    drawn: bool,
}

impl App {
    /// Each tick while windows arrive: the app active with no key window (the activation came before the window he
    /// reads, or the old app had none key) makes the window that came focused key, else the last one that came, which
    /// the old app hands last since it waits for him to pause (18/12: VCX in front with no window taking his keys).
    pub(super) fn keep_focus(&mut self) {
        let Some((key, _, since)) = self.focus_target else { return };
        if since.elapsed() > FOCUS_KEEP_WAIT {
            self.focus_target = None;
            return;
        }
        if self.windowless || !placement::app_active() || self.windows.values().any(|win| placement::is_key(&win.window)) {
            return;
        }
        if let Some(win) = self.windows.get(&key) {
            placement::make_key(&win.window);
        }
        self.focus_target = None;
    }
}

/// The socket the successor of the app `predecessor` answers on.
pub(crate) fn socket(homes: &vcx_config::Homes, predecessor: u32) -> PathBuf {
    homes.state.join(format!("{SOCKET_PREFIX}{predecessor}.sock"))
}

/// Where the predecessor `pid` asks its successor: the socket it named, else both names an older build may ask (the
/// legacy one before 18/12, the per-pid one of ee8536d, which named none). A legacy socket another build still answers
/// on stays its own: taken over, the older build would hand its windows and its primacy here past the one between.
pub(crate) fn sockets_asked_by(homes: &vcx_config::Homes, pid: i32, named: Option<PathBuf>) -> Vec<PathBuf> {
    if let Some(named) = named {
        return vec![named];
    }
    let legacy = homes.state.join(LEGACY_SOCKET_NAME);
    let answered = std::os::unix::net::UnixStream::connect(&legacy).is_ok();
    std::iter::once(socket(homes, u32::try_from(pid).unwrap_or_default())).chain((!answered).then_some(legacy)).collect()
}

impl App {
    /// A new build is installed: it starts beside this app, which stays on its build when it cannot.
    pub(super) fn start_handoff(&mut self) {
        let socket = socket(&self.homes, std::process::id());
        match relaunch::spawn_successor(self.windowless, &self.lock, &socket) {
            Ok(child) => self.successor = Some(Successor { child, socket, handing: None, handing_focused: false, taken: false, handed: Vec::new() }),
            Err(problem) => {
                eprintln!("vcx-rust: {problem}");
                for win in self.windows.values_mut() {
                    win.pane.note(format!("Automatic update paused: {problem}"));
                }
            }
        }
    }

    /// Each tick: hands the next idle window over, or quits once none is left (the exit code). A successor that died
    /// gives back the windows it had: their sessions are still on their workers.
    pub(super) fn hand_over_next(&mut self, target: &EventLoopWindowTarget<AppEvent>) -> Option<i32> {
        let successor = self.successor.as_mut()?;
        if let Ok(Some(status)) = successor.child.try_wait() {
            let handed = std::mem::take(&mut successor.handed);
            self.successor = None;
            eprintln!("vcx-rust: the new build quit ({status}); its windows come back here.");
            for saved in handed {
                if saved.linked_to.is_some() {
                    self.restore_linked(saved);
                } else {
                    self.open_window(target, reopened(saved, None));
                }
            }
            self.save_now();
            return None;
        }
        if successor.handing.is_some() {
            return None;
        }
        // A successor still taking windows from its own predecessor stays until that one is gone, then quits as primary.
        if self.windows.is_empty() && self.ending.is_empty() && self.predecessor.is_none() {
            let socket = successor.socket.clone();
            self.publish_now();
            // The successor also sees this app gone at its next tick, should it not answer now.
            let _ = vcx_cli::control::ask(&socket, &json!({"primary": {}}));
            return Some(0);
        }
        // A window still arriving from the predecessor waits until it answered that one, or both apps would keep it.
        let key = self.windows.iter().find(|(key, win)| !self.arrivals.contains_key(key) && self.may_hand_over(win)).map(|(&key, _)| key)?;
        let focused = self.windows[&key].window.is_focused();
        let successor = self.successor.as_mut()?;
        (successor.handing, successor.handing_focused, successor.taken) = (Some(key), focused, false);
        let proxy = self.proxy.clone();
        self.windows[&key].pane.read(scroll::READ, move |answer| drop(proxy.send_event(AppEvent::HandAnchor(key, answer))));
        None
    }

    /// Any window attached to its session, mid-turn or asking a question too (the worker keeps both, and the new page
    /// draws them again), unless held, he is typing in it, or it is hidden with the app (the successor's would show).
    fn may_hand_over(&self, win: &Win) -> bool {
        let shown = self.windowless || win.window.is_visible() || win.window.is_minimized();
        let typing = win.window.is_focused() && idle::since_last_input() < TYPING_PAUSE;
        let asked_again = win.running_since.is_none_or(|since| since.elapsed() >= RUNNING_RETRY);
        win.summary.is_some() && !self.waited_on(win) && asked_again && !typing && shown
    }

    /// What keeps a window on this build for longer than a moment: a message or close waiting on its turn, or a
    /// command running in its run panel.
    pub(super) fn held(&self, win: &Win) -> bool {
        self.waited_on(win) || win.running_since.is_some()
    }

    fn waited_on(&self, win: &Win) -> bool {
        self.queue.iter().any(|queued| queued.session_id == win.session_id) || self.closing.iter().any(|(id, _)| *id == win.session_id)
    }

    /// The window's scroll is read: the successor is asked to open it.
    pub(super) fn hand_anchor(&mut self, key: u64, answer: &str) {
        let running = scroll::running(answer);
        if let Some(win) = self.windows.get_mut(&key) {
            win.running_since = running.then(Instant::now);
        }
        if running {
            if let Some(successor) = self.successor.as_mut() {
                successor.handing = None;
            }
            return;
        }
        let (Some(successor), Some(win)) = (&self.successor, self.windows.get(&key)) else { return };
        let mut saved = self.saved(win, false);
        saved.scroll = scroll::anchor(answer);
        let focused = successor.handing_focused;
        let body = json!({"handOver": {"window": windows::value(&saved), "below": desktops::window_number(&win.window), "minimized": win.window.is_minimized(), "focused": focused}});
        let (socket, proxy) = (successor.socket.clone(), self.proxy.clone());
        thread::spawn(move || {
            let answer = vcx_cli::control::ask(&socket, &body);
            drop(proxy.send_event(AppEvent::HandedOver(key, Box::new(saved), answer)));
        });
    }

    /// The successor answered: a window it drew, or whose session the worker gave it, goes from here.
    pub(super) fn handed_over(&mut self, key: u64, saved: Saved, answer: Option<Value>) {
        let Some(successor) = self.successor.as_mut() else { return };
        successor.handing = None;
        let moved = answer.as_ref().is_some_and(|answer| answer["drawn"] == true) || std::mem::take(&mut successor.taken);
        if !moved {
            let problem = answer.as_ref().and_then(|answer| answer["error"].as_str().map(str::to_owned)).unwrap_or_else(|| "the new build does not answer yet".into());
            eprintln!("vcx-rust: a window stays on this build for now: {problem}");
            return;
        }
        if std::mem::take(&mut successor.handing_focused) {
            placement::hand_focus_to(successor.child.id() as i32);
        }
        successor.handed.push(saved);
        if let Some(mut win) = self.windows.remove(&key) {
            self.keys.remove(&win.window.id());
            win.pane.release();
        }
        self.forget(key);
    }

    /// The worker took the session of a window: true when it went to the successor, which this window waits on.
    pub(super) fn taken_by_successor(&mut self, key: u64) -> bool {
        let Some(successor) = self.successor.as_mut().filter(|successor| successor.handing == Some(key)) else { return false };
        successor.taken = true;
        true
    }

    /// In the successor: opens the window handed over under the old one, and answers once it is drawn.
    pub(crate) fn arrive(&mut self, target: &EventLoopWindowTarget<AppEvent>, hand: &Value, answer: Sender<Value>) {
        let (Some(saved), Some(below)) = (windows::entry(&hand["window"]), hand["below"].as_i64().and_then(|number| isize::try_from(number).ok())) else {
            let _ = answer.send(json!({"error": "A handOver names the window and the window it goes under."}));
            return;
        };
        let Some(key) = self.open_window(target, reopened(saved, Some(below))) else {
            let _ = answer.send(json!({"error": "The new build cannot open the window."}));
            return;
        };
        let host = self.windows[&key].session_id.clone();
        self.adopt_linked(&host);
        let minimized = hand["minimized"] == true;
        let focused = hand["focused"] == true && !minimized;
        if minimized && !self.windowless {
            // Transparent while the Dock takes it, so the minimize shows nothing.
            self.windows[&key].window.set_minimized(true);
        }
        self.return_to_desktops();
        self.arrivals.insert(key, Arrival { answer, below, minimized, focused, since: Instant::now(), drawn: false });
    }

    /// The page drew: an arriving window with its session, scrolled back where it was, is ready to show.
    pub(super) fn arrival_drawn(&mut self, key: u64) {
        let attached = self.windows.get(&key).is_some_and(|win| win.summary.is_some() && win.scroll.is_none());
        if let Some(arrival) = self.arrivals.get_mut(&key).filter(|_| attached) {
            arrival.drawn = true;
        }
        self.show_arrivals();
    }

    /// Shows each arriving window drawn and on the old window's desktop, or waited on long enough, and tells the old app.
    pub(super) fn show_arrivals(&mut self) {
        let ready: Vec<u64> = self.arrivals.iter().filter(|(key, arrival)| {
            let placed = self.windowless || arrival.minimized || self.windows.get(key).is_some_and(|win| desktops::System.of(desktops::window_number(&win.window)) == desktops::System.of(arrival.below));
            (arrival.drawn && placed) || arrival.since.elapsed() > ARRIVAL_WAIT
        }).map(|(&key, _)| key).collect();
        for key in ready {
            let Some(arrival) = self.arrivals.remove(&key) else { continue };
            let Some(win) = self.windows.get(&key) else { continue };
            if !self.windowless {
                placement::reveal_below(&win.window, arrival.below, arrival.minimized);
                if arrival.focused {
                    placement::stack(&[&win.window]);
                }
                if arrival.focused || self.focus_target.is_none_or(|(_, focused, _)| !focused) {
                    self.focus_target = Some((key, arrival.focused, Instant::now()));
                }
            }
            let _ = arrival.answer.send(json!({"drawn": true, "sessionId": win.session_id}));
        }
    }

    /// In the successor, once the old app is gone or says it is done: the control socket and the window list are
    /// this app's, and any window the old app's list holds that never came over opens here.
    pub(crate) fn become_primary(&mut self, target: &EventLoopWindowTarget<AppEvent>) {
        let Some(old) = self.predecessor.take() else { return };
        if !self.windowless {
            self.dock = dock::Claim::after(old);
        }
        let to_loop = self.proxy.clone();
        if let Err(problem) = control::serve(&self.homes.control(), move |request| drop(to_loop.send_event(AppEvent::Control(request)))) {
            eprintln!("vcx-rust: {problem}");
        }
        for served in std::mem::take(&mut self.handoff_sockets) {
            let _ = std::fs::remove_file(served);
        }
        self.restore(target);
        self.save_now();
        self.publish_now();
    }

    /// The other apps of an update under way, the whole chain of builds, read from the Fleet records of live apps
    /// (a record whose start time differs is a dead app's, its pid reused), each with whether it is older than this one.
    fn peers(&self) -> Vec<(Value, bool)> {
        if self.successor.is_none() && self.predecessor.is_none() {
            return Vec::new();
        }
        let own = std::process::id();
        let Ok(entries) = std::fs::read_dir(self.homes.fleet()) else { return Vec::new() };
        entries.flatten().filter_map(|entry| {
            let pid: i32 = entry.path().file_stem()?.to_str()?.parse().ok()?;
            let started = vcx_config::process::start_time(pid).filter(|_| u32::try_from(pid).ok() != Some(own) && relaunch::alive(pid))?;
            let record: Value = serde_json::from_str(&std::fs::read_to_string(entry.path()).ok()?).ok()?;
            (record["startedAt"].as_u64() == Some(started)).then_some((record, started < self.started_at))
        }).collect()
    }

    /// The other apps' task cards, each with its window's number and whether its app is older than this one.
    pub(super) fn peer_tasks(&self) -> Vec<(tasks::Entry, Option<isize>, bool)> {
        self.peers().into_iter().flat_map(|(record, older)| self.cards(&record).into_iter().map(move |(entry, window)| (entry, window, older))).collect()
    }

    fn cards(&self, record: &Value) -> Vec<(tasks::Entry, Option<isize>)> {
        record["sessions"].as_array().into_iter().flatten().filter(|session| !self.windows.values().any(|win| win.summary.is_some() && session["sessionId"] == win.session_id.as_str())).filter_map(|session| {
            let state = STATES.into_iter().find(|state| session["state"] == *state)?;
            let (group, sub, loose) = tasks::placement(session["cwd"].as_str()?);
            let window = session["windowId"].as_i64().and_then(|number| isize::try_from(number).ok());
            let progress = session["progressFile"].as_str().and_then(|file| progress::read(Path::new(file), progress::now(), &mut Vec::new())).map(|progress| progress.fraction);
            Some((tasks::Entry { id: session["sessionId"].as_str()?.to_owned(), group, sub, task: session["name"].as_str().unwrap_or_default().to_owned(), state, loose, progress }, window))
        }).collect()
    }

    /// A task card of a window in the other app brings that one up.
    pub(super) fn focus_elsewhere(&self, session_id: &str) -> bool {
        if (self.successor.is_none() && self.predecessor.is_none()) || self.windows.values().any(|win| win.session_id.eq_ignore_ascii_case(session_id)) {
            return false;
        }
        focus::post(session_id);
        true
    }

    /// Where requests this app cannot answer go during an update: the successor.
    pub(crate) fn successor_socket(&self) -> Option<PathBuf> {
        self.successor.as_ref().map(|successor| successor.socket.clone())
    }

    /// A report lists this app's windows and the successor's.
    pub(crate) fn report_both(&mut self, answer: Sender<Value>, socket: PathBuf) {
        let (own, answered) = mpsc::channel();
        self.begin_report(own);
        thread::spawn(move || {
            let theirs = vcx_cli::control::ask(&socket, &json!({"report": {}}));
            let Ok(mut report) = answered.recv_timeout(OWN_REPORT_WAIT) else {
                drop(answer.send(theirs.unwrap_or_else(|| json!({"error": "The app did not answer in time."}))));
                return;
            };
            let listed: Vec<Value> = report["windows"].as_array().cloned().unwrap_or_default();
            let moved = theirs.as_ref().and_then(|theirs| theirs["windows"].as_array()).into_iter().flatten().filter(|window| !listed.iter().any(|own| own["sessionId"] == window["sessionId"])).cloned();
            report["windows"] = json!(listed.iter().cloned().chain(moved).collect::<Vec<_>>());
            drop(answer.send(report));
        });
    }

    /// Ends this app's sessions and the successor's.
    pub(crate) fn quit_both(&mut self, socket: &std::path::Path) -> i32 {
        let _ = vcx_cli::control::ask(socket, &json!({"quit": {}}));
        self.quit()
    }
}

/// A window to open again on its live session, under the old app's window `below` when it is handed over.
fn reopened(saved: Saved, below: Option<isize>) -> Spec {
    let request = AttachRequest { session_id: saved.session_id, cwd: saved.cwd, prompt: String::new(), resume: None, existing_only: true };
    Spec { socket: saved.socket, request, frame: saved.frame, record_id: saved.record_id, focus: false, desktop: saved.desktop, scroll: saved.scroll, state_directory: saved.state_directory, below }
}

/// Forwards `body` to the successor and its answer to `answer`.
pub(crate) fn forward(socket: PathBuf, body: Value, answer: Sender<Value>) {
    thread::spawn(move || drop(answer.send(vcx_cli::control::ask(&socket, &body).unwrap_or_else(|| json!({"error": "The new build did not answer."})))));
}

/// Asks the successor for the model change of every window this app just made on its `own`, and answers for both.
pub(crate) fn set_models_there_too(own: Result<Value, String>, socket: PathBuf, body: Value, answer: Sender<Value>) {
    thread::spawn(move || drop(answer.send(both_set(own, vcx_cli::control::ask(&socket, &body)))));
}

/// One build may hold no window of that provider: the other's answer then stands alone.
fn both_set(own: Result<Value, String>, theirs: Option<Value>) -> Value {
    let Some(theirs) = theirs else {
        return json!({"error": "The new build did not answer: the windows already moved to it keep their model."});
    };
    let Ok(own) = own else { return theirs };
    if theirs.get("error").is_some() {
        return own;
    }
    let joined = |key: &str| -> Vec<Value> { [&own, &theirs].into_iter().filter_map(|answer| answer[key].as_array()).flatten().cloned().collect() };
    json!({"set": joined("set"), "skipped": joined("skipped")})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_a_model_change_for_the_windows_of_both_builds() {
        let own = || Ok(json!({"set": ["A"], "skipped": ["B"]}));
        let none = json!({"error": "No open window runs claude."});

        let joined = both_set(own(), Some(json!({"set": ["C"], "skipped": []})));
        let only_own = both_set(own(), Some(none.clone()));
        let only_theirs = both_set(Err("No open window runs claude.".into()), Some(json!({"set": ["C"], "skipped": []})));

        assert_eq!(joined, json!({"set": ["A", "C"], "skipped": ["B"]}));
        assert_eq!((only_own, only_theirs), (own().unwrap(), json!({"set": ["C"], "skipped": []})));
        assert_eq!(both_set(Err("No open window runs claude.".into()), Some(none.clone())), none);
        assert!(both_set(own(), None).get("error").is_some());
    }

    #[test]
    fn answers_every_name_an_older_build_may_ask_when_the_predecessor_names_no_socket() {
        let homes = vcx_config::Homes::under(Path::new("/private/tmp/handoff"));
        let named = homes.state.join("successor-7-named.sock");

        let unnamed = sockets_asked_by(&homes, 7, None);
        let told = sockets_asked_by(&homes, 7, Some(named.clone()));

        assert_eq!(unnamed, [socket(&homes, 7), homes.state.join("successor.sock")]);
        assert_eq!(told, [named]);
    }

    #[test]
    fn leaves_the_legacy_socket_to_the_build_still_answering_on_it() {
        let root = std::env::temp_dir().join(format!("vcx-handoff-legacy-{}", std::process::id()));
        let homes = vcx_config::Homes::under(&root);
        std::fs::create_dir_all(&homes.state).unwrap();
        let legacy = homes.state.join("successor.sock");
        let _ = std::fs::remove_file(&legacy);
        let _held = std::os::unix::net::UnixListener::bind(&legacy).unwrap();

        let unnamed = sockets_asked_by(&homes, 7, None);

        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(unnamed, [socket(&homes, 7)]);
    }
}
