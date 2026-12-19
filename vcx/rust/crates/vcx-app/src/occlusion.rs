//! A window VCX knows to be covered is reported occluded, which macOS does not do for windows sharing a frame (see
//! `placement::covered`). The web view reads the window's occlusion state: told occluded, its page stops drawing and
//! keeps its last frame, which Alt-Tab and Mission Control show (18/12: a hidden web view left them white).

use objc2::ffi;
use objc2::runtime::{AnyClass, AnyObject, Imp, NSObject, Sel};
use objc2::{ClassType, sel};
use objc2_app_kit::{NSWindow, NSWindowDidChangeOcclusionStateNotification, NSWindowOcclusionState};
use objc2_foundation::NSNotificationCenter;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;

type Getter = unsafe extern "C-unwind" fn(*const AnyObject, Sel) -> usize;

thread_local! {
    /// The windows reported occluded, by address.
    static COVERED: RefCell<HashSet<usize>> = RefCell::default();
    /// NSWindow's own `occlusionState`, what macOS computes.
    static SEEN: Cell<Option<Getter>> = const { Cell::new(None) };
}

unsafe extern "C-unwind" fn occlusion_state(window: *const AnyObject, cmd: Sel) -> usize {
    // SAFETY: `install` sets SEEN before this method exists, and it is NSWindow's getter for the same selector.
    let seen = SEEN.get().map_or(NSWindowOcclusionState::Visible.0, |seen| unsafe { seen(window, cmd) });
    if COVERED.with_borrow(|covered| covered.contains(&(window as usize))) { seen & !NSWindowOcclusionState::Visible.0 } else { seen }
}

/// Gives the window's class (tao's, which leaves `occlusionState` to NSWindow) the getter above, once.
fn install(window: &NSWindow) {
    if SEEN.get().is_some() {
        return;
    }
    let selector = sel!(occlusionState);
    // SAFETY: runtime reads of NSWindow's method, then a method added to the window's own class with NSWindow's type
    // encoding; on the main thread, before any window reads it through the new method.
    unsafe {
        let original = ffi::class_getInstanceMethod(NSWindow::class(), selector);
        let Some(seen) = ffi::method_getImplementation(original) else { return };
        SEEN.set(Some(std::mem::transmute::<Imp, Getter>(seen)));
        let class: *const AnyClass = ffi::object_getClass((window as *const NSWindow).cast());
        let ours: Getter = occlusion_state;
        if !ffi::class_addMethod(class.cast_mut(), selector, std::mem::transmute::<Getter, Imp>(ours), ffi::method_getTypeEncoding(original)).as_bool() {
            SEEN.set(None);
        }
    }
}

/// Reports the window occluded or as macOS sees it; true when that changed.
pub fn set_covered(window: &NSWindow, covered: bool) -> bool {
    install(window);
    let address = window as *const NSWindow as usize;
    let changed = COVERED.with_borrow_mut(|set| if covered { set.insert(address) } else { set.remove(&address) });
    if changed {
        // SAFETY: an AppKit constant; the web view rereads the state on this news, as when macOS posts it.
        let name = unsafe { NSWindowDidChangeOcclusionStateNotification };
        let object: &NSObject = window;
        unsafe { NSNotificationCenter::defaultCenter().postNotificationName_object(name, Some(object)) };
    }
    changed
}

pub fn is_covered(window: &NSWindow) -> bool {
    COVERED.with_borrow(|covered| covered.contains(&(window as *const NSWindow as usize)))
}

/// Whether macOS sees part of the window, whatever this module reports.
pub fn seen(window: &NSWindow) -> bool {
    match SEEN.get() {
        // SAFETY: NSWindow's getter, called on a window as its own method would be.
        Some(seen) => (unsafe { seen((window as *const NSWindow).cast(), sel!(occlusionState)) }) & NSWindowOcclusionState::Visible.0 != 0,
        None => window.occlusionState().contains(NSWindowOcclusionState::Visible),
    }
}
