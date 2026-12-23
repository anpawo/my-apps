//! Where a window lands and how it looks: a new window fills the screen's usable area; the light look whatever the system's; and only a
//! window he asked for in front, one opened from outside (spawn, Watcher, an update) behind his current window.

use objc2::AnyThread;
use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSColor, NSImage, NSRunningApplication, NSScreen, NSWindow, NSWindowButton, NSWindowOrderingMode, NSWindowStyleMask, NSWindowTitleVisibility};
use objc2_foundation::{MainThreadMarker, NSBundle, NSString};
use tao::platform::macos::WindowExtMacOS;
use tao::window::Window;

/// `Contents/Resources/VCX.icns`, which vcx-bundle puts there.
const ICON: &str = "VCX";

pub(crate) fn ns_window(window: &Window) -> Option<&NSWindow> {
    // SAFETY: tao hands the NSWindow it owns for as long as `window` lives, which outlasts every use here.
    unsafe { (window.ns_window() as *const NSWindow).as_ref() }
}

/// The window's look: no title nor buttons over the page, which runs to the top edge, on a white window in the light
/// appearance. The page moves the window from its top band (`drag.js`).
pub fn dress(window: &Window) {
    let Some(ns_window) = ns_window(window) else { return };
    ns_window.setTitlebarAppearsTransparent(true);
    ns_window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    for kind in [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton] {
        if let Some(button) = ns_window.standardWindowButton(kind) {
            button.setHidden(true);
        }
    }
    // The page runs under the title bar, so its background shows there rather than the window's white. AppKit keeps
    // the content's size through the change, which would shrink the frame by the title bar: the frame is put back.
    let frame = ns_window.frame();
    ns_window.setStyleMask(ns_window.styleMask() | NSWindowStyleMask::FullSizeContentView);
    ns_window.setFrame_display(frame, false);
    // SAFETY: an AppKit constant, read on the main thread.
    let aqua = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua });
    ns_window.setAppearance(aqua.as_deref());
    ns_window.setBackgroundColor(Some(&NSColor::whiteColor()));
}

/// Shows a window built hidden, first filling the main screen's usable area when `place`: in front and active when
/// he asked for it, behind his current window otherwise.
pub fn show(window: &Window, mtm: MainThreadMarker, place: bool, focus: bool) {
    let Some(ns_window) = ns_window(window) else { return };
    if place {
        if let Some(screen) = NSScreen::mainScreen(mtm) {
            ns_window.setFrame_display(screen.visibleFrame(), false);
        }
    }
    let app = NSApplication::sharedApplication(mtm);
    match app.keyWindow() {
        Some(key) if !focus => ns_window.orderWindow_relativeTo(NSWindowOrderingMode::Below, key.windowNumber()),
        _ => ns_window.makeKeyAndOrderFront(None),
    }
    if focus {
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

/// Puts a window handed over from the app it replaces right under that app's window `number`, transparent and
/// letting clicks through until `reveal_below`: it may be on another desktop, where it moves only once shown.
pub fn show_below(window: &Window, number: isize) {
    let Some(ns_window) = ns_window(window) else { return };
    ns_window.setAlphaValue(0.0);
    ns_window.setIgnoresMouseEvents(true);
    ns_window.orderWindow_relativeTo(NSWindowOrderingMode::Below, number);
}

/// The window drawn and on its desktop: under window `number` again, which a desktop move may have lost, and opaque.
/// A minimized one stays in the Dock.
pub fn reveal_below(window: &Window, number: isize, minimized: bool) {
    let Some(ns_window) = ns_window(window) else { return };
    if !minimized {
        ns_window.orderWindow_relativeTo(NSWindowOrderingMode::Below, number);
    }
    ns_window.setIgnoresMouseEvents(false);
    ns_window.setAlphaValue(1.0);
}

/// The app's window numbers from front to back, as AppKit stacks them.
pub fn front_to_back(mtm: MainThreadMarker) -> Vec<isize> {
    NSApplication::sharedApplication(mtm).orderedWindows().iter().map(|window| window.windowNumber()).collect()
}

/// Where the window numbered `number` stands in `order`, front first; one not listed (on no screen) after all others.
pub fn rank(order: &[isize], number: isize) -> usize {
    order.iter().position(|listed| *listed == number).unwrap_or(order.len())
}

/// Stacks windows just reopened as listed, front first, with the front one key: each opens hidden and in turn, so
/// their order on screen would otherwise follow whether the app was active.
pub fn stack(windows: &[&Window]) {
    for window in windows.iter().rev().filter_map(|window| ns_window(window)) {
        window.orderFront(None);
    }
    if let Some(front) = windows.first().and_then(|window| ns_window(window)) {
        front.makeKeyWindow();
    }
}

/// The Dock tile reads the bundle's icon from the running app: the Dock's own cache outlives rebuilds (it
/// served an old icon for weeks). Nothing happens outside the bundle.
pub fn show_icon(mtm: MainThreadMarker) {
    let Some(path) = NSBundle::mainBundle().pathForResource_ofType(Some(&NSString::from_str(ICON)), Some(&NSString::from_str("icns"))) else { return };
    let Some(icon) = NSImage::initWithContentsOfFile(NSImage::alloc(), &path) else { return };
    // SAFETY: a loaded image, set on the main thread.
    unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&icon)) };
}

/// A launch he asked to focus, forwarded to the app already running, hands the focus to `pid`, the app that opened the
/// window: the running app cannot take it from the background ("activation count being 0" with another app in front,
/// 13/11), and during an update the app being replaced runs too, which took it instead (14/12). Nothing happens
/// outside the bundle, as in tests.
pub fn hand_focus_to(pid: i32) {
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        return;
    }
    let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) else { return };
    app.activateFromApplication_options(&NSRunningApplication::currentApplication(), NSApplicationActivationOptions::empty());
}

/// Brings up the terminal app a session runs in: the first of its parents that is an app with a Dock tile.
pub fn raise_host(session: i32) -> bool {
    let host = std::iter::successors(Some(session), |pid| vcx_config::process::parent(*pid))
        .find(|pid| NSRunningApplication::runningApplicationWithProcessIdentifier(*pid).is_some_and(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular));
    host.map(hand_focus_to).is_some()
}

/// Whether this app is the active one.
pub fn app_active() -> bool {
    MainThreadMarker::new().is_some_and(|mtm| NSApplication::sharedApplication(mtm).isActive())
}

/// Whether the window is its app's key window.
pub fn is_key(window: &Window) -> bool {
    ns_window(window).is_some_and(NSWindow::isKeyWindow)
}

/// Makes the window key where it stands.
pub fn make_key(window: &Window) {
    if let Some(window) = ns_window(window) {
        window.makeKeyWindow();
    }
}

/// One of the app's windows as the stack holds it: its number, its frame (x, y, width, height) and whether it is drawn
/// on this desktop, opaque.
pub struct Stacked {
    pub number: isize,
    pub frame: (f64, f64, f64, f64),
    pub shown: bool,
}

/// The app's windows, front first.
pub fn stacked(mtm: MainThreadMarker) -> Vec<Stacked> {
    NSApplication::sharedApplication(mtm).orderedWindows().iter().map(|window| {
        let frame = window.frame();
        let shown = window.isVisible() && !window.isMiniaturized() && window.alphaValue() >= 1.0 && crate::occlusion::seen(&window);
        Stacked { number: window.windowNumber(), frame: (frame.origin.x, frame.origin.y, frame.size.width, frame.size.height), shown }
    }).collect()
}

/// The shown windows a shown window in front of them holds whole. macOS calls such a window visible when the frames
/// match: the one in front leaves its rounded corners out of what it covers, and the corners under them count as seen
/// (18/12: 13 stacked windows all `visible`, one turned `hidden` once 30 px inside the one above).
pub fn covered(stack: &[Stacked]) -> Vec<isize> {
    let holds = |outer: (f64, f64, f64, f64), inner: (f64, f64, f64, f64)| {
        inner.0 >= outer.0 && inner.1 >= outer.1 && inner.0 + inner.2 <= outer.0 + outer.2 && inner.1 + inner.3 <= outer.1 + outer.3
    };
    stack.iter().enumerate()
        .filter(|(index, window)| window.shown && stack[..*index].iter().any(|front| front.shown && holds(front.frame, window.frame)))
        .map(|(_, window)| window.number)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_a_window_by_its_place_in_the_stack_and_one_off_screen_last() {
        let order = [41, 7, 12];

        let ranks: Vec<usize> = [12, 41, 99, 7].iter().map(|number| rank(&order, *number)).collect();

        assert_eq!(ranks, [2, 0, 3, 1]);
    }

    #[test]
    fn counts_as_covered_only_a_window_held_whole_by_a_shown_one_in_front() {
        let full = (0.0, 33.0, 1470.0, 923.0);
        let window = |number, frame, shown| Stacked { number, frame, shown };
        let stack = [
            window(1, full, true),
            window(2, full, true),
            window(3, (-20.0, 33.0, 800.0, 600.0), true),
            window(4, (40.0, 73.0, 600.0, 400.0), false),
            window(5, full, false),
            window(6, (100.0, 100.0, 300.0, 300.0), true),
        ];

        let covered = covered(&stack);

        assert_eq!(covered, [2, 6]);
    }
}
