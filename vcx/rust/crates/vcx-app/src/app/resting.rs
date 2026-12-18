//! A window another of the app's windows covers stops drawing its page until it comes up again: macOS takes it for
//! visible (see `placement::covered`), so its page would draw every change unseen.

use super::App;
use crate::{desktops, placement};
use std::time::{Duration, Instant};

/// How long a window stays covered before its page stops drawing, so the one he just left is still drawn when he goes
/// back to it.
const REST_AFTER: Duration = Duration::from_secs(30);

impl App {
    pub(super) fn rest_covered(&mut self) {
        let Some(mtm) = objc2_foundation::MainThreadMarker::new().filter(|_| !self.windowless) else { return };
        let covered = placement::covered(&placement::stacked(mtm));
        let now = Instant::now();
        let mut woke = false;
        for win in self.windows.values_mut() {
            if covered.contains(&desktops::window_number(&win.window)) {
                let since = *win.covered_since.get_or_insert(now);
                woke |= win.pane.rest(now.duration_since(since) >= REST_AFTER) && !win.pane.resting();
            } else {
                win.covered_since = None;
                woke |= win.pane.rest(false);
            }
        }
        if woke {
            placement::flush();
        }
    }

    /// Draws window `key`'s page again before the window comes up.
    pub(super) fn wake(&mut self, key: u64) {
        let Some(win) = self.windows.get_mut(&key) else { return };
        win.covered_since = None;
        if win.pane.rest(false) {
            placement::flush();
        }
    }

    /// Every page drawn again, before a window goes and shows the ones it covered.
    pub(super) fn wake_all(&mut self) {
        let keys: Vec<u64> = self.windows.keys().copied().collect();
        for key in keys {
            self.wake(key);
        }
    }
}
