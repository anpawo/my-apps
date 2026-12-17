//! The window list kept for the next launch, and the presence Fleet reads.

use super::{App, AppEvent, Win};
use crate::{desktops, fleet, placement};
use crate::windows::{self, Frame, Saved};
use std::thread;
use std::time::Duration;
use tao::dpi::{LogicalPosition, LogicalSize};

/// Moves and resizes come in bursts: the window list is written once they stop.
const SAVE_DELAY: Duration = Duration::from_millis(500);
/// Fleet reads presence a few times a second at most.
const PRESENCE_DELAY: Duration = Duration::from_millis(250);

/// The window's frame corner and content size. wry gives the window a content view of its own, so tao's inner size
/// keeps the size the window was made with: the content is the frame less the title bar.
pub(super) fn frame(win: &Win) -> Frame {
    let scale = win.window.scale_factor();
    let position: LogicalPosition<f64> = win.window.outer_position().map(|position| position.to_logical(scale)).unwrap_or(LogicalPosition::new(0.0, 0.0));
    let outer: LogicalSize<f64> = win.window.outer_size().to_logical(scale);
    Frame { x: position.x, y: position.y, width: outer.width, height: outer.height - win.titlebar }
}

impl App {
    pub(crate) fn schedule_save(&mut self) {
        if !self.save_due {
            self.save_due = true;
            self.after(SAVE_DELAY, AppEvent::Save);
        }
    }

    pub(super) fn schedule_publish(&mut self) {
        if !self.publish_due {
            self.publish_due = true;
            self.after(PRESENCE_DELAY, AppEvent::Publish);
        }
    }

    pub(super) fn after(&self, delay: Duration, event: AppEvent) {
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            thread::sleep(delay);
            let _ = proxy.send_event(event);
        });
    }

    pub(crate) fn save_now(&self) {
        // The old app writes the list until the successor takes over from it.
        if self.predecessor.is_some() {
            return;
        }
        let mut wins: Vec<&Win> = self.windows.values().collect();
        // Front to back, so the next launch stacks them again as they were.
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

    pub(super) fn saved(&self, win: &Win, closing: bool) -> Saved {
        Saved { session_id: win.session_id.clone(), socket: win.socket.clone(), cwd: win.cwd.clone(), frame: Some(frame(win)), record_id: win.record_id.clone(), state_directory: win.state_directory.clone(), desktop: self.desktop_of(win), closing, scroll: None, detached: None, linked_to: None, opening_prompt: None }
    }

    pub(super) fn publish_now(&self) {
        let focused = self.focused.and_then(|key| self.windows.get(&key)).map(|win| win.session_id.as_str());
        let listed: Vec<fleet::Window> = self.windows.values().map(|win| fleet::Window { session_id: &win.session_id, cwd: &win.cwd, summary: win.summary.as_ref(), state: self.shown_state(win), window_number: Some(desktops::window_number(&win.window) as i64).filter(|number| *number > 0) }).collect();
        let pid = std::process::id();
        if let Err(problem) = fleet::publish(&self.homes.fleet(), pid, fleet::record(pid, self.started_at, &listed, focused)) {
            eprintln!("vcx-rust: {problem}");
        }
    }
}
