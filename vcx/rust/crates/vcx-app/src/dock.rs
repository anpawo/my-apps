//! The Dock keeps a running app on the tile it started on. A successor starts while the app it replaces still holds
//! the pinned tile, so the Dock gives it a second one, where it stays once the old app quits: the pinned tile then
//! shows nothing running. Leaving the Dock and joining it again puts the app on the pinned tile, free by then.
//!
//! Both steps wait until he is in another app: leaving the Dock takes the menu bar from an active app, and one that
//! joins it while active gets no menu bar until he switches away and back. They come a tick apart: closer, the Dock
//! can keep both tiles (Electron's `app.dock` waits a second for the same reason).

use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSRunningApplication, NSWindow, NSWindowStyleMask};
use objc2_foundation::{MainThreadMarker, NSBundle};

use crate::placement;

pub(crate) enum Claim {
    /// The app being replaced, by pid, is still listed as running: the pinned tile is its own.
    Held(i32),
    /// The old app is gone and the pinned tile free.
    Free,
    /// Out of the Dock, with the windows kept from hiding meanwhile.
    Left(Vec<Retained<NSWindow>>),
}

impl Claim {
    /// For the successor of the app `old`. None outside the bundle, as in tests: the Dock pins no bare binary.
    pub(crate) fn after(old: i32) -> Option<Self> {
        NSBundle::mainBundle().bundleIdentifier().map(|_| Self::Held(old))
    }

    /// One step at most, at each tick; true once the app is back in the Dock.
    pub(crate) fn advance(&mut self) -> bool {
        let Some(mtm) = MainThreadMarker::new() else { return false };
        let app = NSApplication::sharedApplication(mtm);
        match self {
            Self::Held(old) => {
                if NSRunningApplication::runningApplicationWithProcessIdentifier(*old).is_none() {
                    *self = Self::Free;
                }
            }
            // A hidden app's windows must stay hidden, and a full screen window has a desktop only a Dock app keeps.
            Self::Free if !app.isActive() && !app.isHidden() && !app.windows().iter().any(|window| window.styleMask().contains(NSWindowStyleMask::FullScreen)) => {
                // Leaving the Dock hides every window that can hide.
                let kept: Vec<_> = app.windows().iter().filter(|window| window.canHide()).collect();
                for window in &kept {
                    window.setCanHide(false);
                }
                app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
                *self = Self::Left(kept);
            }
            Self::Left(kept) if !app.isActive() => {
                app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
                for window in kept.iter() {
                    window.setCanHide(true);
                }
                placement::show_icon(mtm);
                return true;
            }
            _ => {}
        }
        false
    }
}
