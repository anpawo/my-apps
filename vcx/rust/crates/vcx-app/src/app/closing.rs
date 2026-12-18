//! Windows closed and detached, sessions ended, and the ways the app quits.

use super::{App, AppEvent};
use super::opening::title;
use crate::{confirm, fleet, tasks, terminate};
use crate::windows;
use serde_json::json;
use vcx_shell::session::Message;

const EXIT_FAILED: i32 = 1;
const CANNOT_CLOSE: &str = "Cannot close before saving the draft: ";

impl App {
    /// Closes window `key`, asking first while its agent or a background task still runs.
    pub(super) fn ask_close(&mut self, key: u64) -> Option<i32> {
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
    pub(super) fn quit_from_outside(&mut self) -> Option<i32> {
        let code = self.leave(true);
        if let Some(mtm) = objc2_foundation::MainThreadMarker::new() {
            terminate::answer(mtm, true);
        }
        Some(code)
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

    /// Ends the window's session: the window goes at once, and comes back if the worker cannot save the session.
    pub(crate) fn close_window(&mut self, key: u64) -> Option<i32> {
        self.wake_all();
        let win = self.windows.remove(&key)?;
        win.window.set_visible(false);
        win.pane.end();
        self.ending.insert(key, win);
        self.forget(key);
        None
    }

    /// The worker's answer to a close: the app's exit code once its last window closed.
    pub(super) fn ended(&mut self, key: u64, problem: Option<String>) -> Option<i32> {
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

    /// Takes a window away, its session left to the frontend that took it.
    pub(crate) fn drop_window(&mut self, key: u64) {
        self.wake_all();
        let Some(mut win) = self.windows.remove(&key) else { return };
        self.keys.remove(&win.window.id());
        win.pane.release();
        self.forget(key);
    }

    /// A window gone from the list, the report, Fleet, the saved windows and the other windows' task bars.
    pub(super) fn forget(&mut self, key: u64) {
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
}
