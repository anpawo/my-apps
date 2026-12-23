//! Windows on a session: a new one, a saved or detached one opened again, or the one already showing it brought up.

use super::{App, AppEvent, Open, Spec, Win};
use super::restoring::plan;
use crate::placement;
use crate::settings;
use crate::worker;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event_loop::EventLoopWindowTarget;
use tao::window::WindowBuilder;
use vcx_proto::AttachRequest;
use vcx_shell::pane::{self, Pane};
use vcx_shell::session::Source;

/// 780 wide for the transcript and the composer, 200 for the task bar, which always shows.
const MIN_WINDOW_SIZE: (f64, f64) = (980.0, 560.0);
/// A windowless window's size, never on screen: filling the usable area needs a screen.
const WINDOWLESS_SIZE: (f64, f64) = (1100.0, 760.0);
const TITLE_SUFFIX: &str = " · Vibe Code X";

pub(super) fn title(cwd: &str) -> String {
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

impl App {
    pub(crate) fn new_session(&mut self, target: &EventLoopWindowTarget<AppEvent>, open: Open) -> String {
        let session_id = uuid::Uuid::new_v4().to_string().to_uppercase();
        let socket = worker::socket_for(&self.homes, &session_id);
        self.start_worker(&socket, &open.cwd, None);
        let request = AttachRequest { session_id: session_id.clone(), cwd: open.cwd, prompt: open.prompt, resume: open.resume, existing_only: false };
        self.open_window(target, Spec { socket, request, frame: None, record_id: None, focus: open.focus, desktop: None, scroll: None, state_directory: None, below: None });
        self.schedule_save();
        session_id
    }

    /// Starts the worker of `socket` in `state`, the app's own state folder when none. The settings file is read again
    /// each time, so the worker it names applies from the next session on.
    pub(super) fn start_worker(&mut self, socket: &Path, cwd: &str, state: Option<&Path>) {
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
    pub(super) fn open_window(&mut self, target: &EventLoopWindowTarget<AppEvent>, spec: Spec) -> Option<u64> {
        let (width, height) = spec.frame.map(|frame| (frame.width, frame.height)).or(self.settings.window_size).unwrap_or(WINDOWLESS_SIZE);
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
        placement::dress(&window);
        if let (false, Some(mtm)) = (self.windowless, objc2_foundation::MainThreadMarker::new()) {
            match spec.below {
                Some(number) => placement::show_below(&window, number),
                None => placement::show(&window, mtm, spec.frame.is_none() && self.settings.window_size.is_none(), spec.focus),
            }
        }
        let key = self.next;
        self.next += 1;
        if let (Some(desktop), false) = (spec.desktop, self.windowless) {
            self.restore_desktops.insert(key, desktop);
        }
        let proxy = self.proxy.clone();
        let emit: pane::Emit = Arc::new(move |event| drop(proxy.send_event(AppEvent::Pane(key, event))));
        let options = pane::Options { template: self.settings.template.clone(), chart_pages: Some(self.homes.chart_pages()), wait_for_answer: false, quiet: self.windowless, titlebar: 0.0 };
        let (session_id, cwd) = (spec.request.session_id.clone(), spec.request.cwd.clone());
        let mut pane = match Pane::new(&window, Source::Worker { socket: spec.socket.clone(), request: spec.request }, &options, emit) {
            Ok(pane) => pane,
            Err(problem) => {
                eprintln!("vcx-rust: cannot draw the window: {problem}");
                return None;
            }
        };
        if let Some(notice) = &self.notice {
            pane.note(notice.clone());
        }
        pane.hold_pages();
        if self.predecessor.is_some() {
            self.handoff_windows.insert(session_id.clone());
        }
        self.keys.insert(window.id(), key);
        self.windows.insert(key, Win { window, pane, session_id, socket: spec.socket, cwd, record_id: spec.record_id, summary: None, arrived: BTreeMap::new(), titlebar, tasks_shown: Value::Null, progress_shown: Value::Null, progress_samples: Vec::new(), update_shown: Value::Null, running_since: None, desktop: None, scroll: spec.scroll, state_directory: spec.state_directory, covered_since: None });
        self.schedule_publish();
        Some(key)
    }

    /// Opens a window on a detached session again, on its running worker, or resuming its record if the worker is gone.
    pub(super) fn attach(&mut self, target: &EventLoopWindowTarget<AppEvent>, session_id: &str) {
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

    /// Brings up the window of `session_id`, as a click on its task card asks; a windowless app only marks it focused.
    /// `scroll`: how far the clicked task bar is scrolled, so the bar does not jump when the other window comes up.
    pub(super) fn bring(&mut self, session_id: &str, scroll: Option<f64>) {
        let Some((&key, win)) = self.windows.iter().find(|(_, win)| win.session_id.eq_ignore_ascii_case(session_id)) else { return };
        if let Some(top) = scroll {
            win.pane.to_page(&json!({"type": "tasksScroll", "top": top}));
        }
        self.wake(key);
        let win = &self.windows[&key];
        if !self.windowless {
            win.window.set_minimized(false);
            win.window.set_visible(true);
            win.window.set_focus();
        }
        self.focused = Some(key);
        self.schedule_publish();
    }

    /// Brings up the window showing `session`, else the terminal running it; false when neither does.
    pub(super) fn bring_running(&mut self, target: &EventLoopWindowTarget<AppEvent>, session: &str) -> bool {
        if self.show(target, session).is_some() {
            return true;
        }
        !self.windowless && vcx_shell::bridge::terminal_process(session).is_some_and(placement::raise_host)
    }

    /// A chart's `vcx.open`: the window already showing `session`, else the terminal running it, else a new window
    /// resuming it in `cwd`, so a second click finds the window the first one opened.
    pub(super) fn reopen(&mut self, target: &EventLoopWindowTarget<AppEvent>, from: u64, session: &str, cwd: &str) {
        if self.bring_running(target, session) || self.windowless {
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
}
