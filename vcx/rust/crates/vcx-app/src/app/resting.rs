//! A window another of the app's windows covers is reported occluded until it comes up again: macOS takes it for
//! visible (see `placement::covered`), so its page would draw every change unseen.

use super::App;
use crate::{desktops, occlusion, placement};
use std::time::{Duration, Instant};

/// How long a window stays covered before its page stops drawing: a covered page keeps its last frame, so only a window
/// covered for a moment keeps drawing (19/12: "not even 5sec").
const REST_AFTER: Duration = Duration::from_secs(2);

impl App {
    pub(super) fn rest_covered(&mut self) {
        let Some(mtm) = objc2_foundation::MainThreadMarker::new().filter(|_| !self.windowless) else { return };
        let covered = placement::covered(&placement::stacked(mtm));
        let now = Instant::now();
        for win in self.windows.values_mut() {
            let Some(window) = placement::ns_window(&win.window) else { continue };
            if covered.contains(&desktops::window_number(&win.window)) {
                let since = *win.covered_since.get_or_insert(now);
                occlusion::set_covered(window, now.duration_since(since) >= REST_AFTER);
            } else {
                win.covered_since = None;
                occlusion::set_covered(window, false);
            }
        }
    }

    /// Draws window `key`'s page again before the window comes up.
    pub(super) fn wake(&mut self, key: u64) {
        let Some(win) = self.windows.get_mut(&key) else { return };
        win.covered_since = None;
        if let Some(window) = placement::ns_window(&win.window) {
            occlusion::set_covered(window, false);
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
