//! A click on a window behind the others brings it forward and reaches the page too: the web view takes the first
//! click (`with_accept_first_mouse`), so a task card answers at once. The page lets such a click act on its side panel
//! only, and knows it by the news sent here, which AppKit posts before it hands the click to the web view.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use std::ptr::NonNull;
use wry::{WebView, WebViewExtMacOS};

const BECAME_KEY: &str = "NSWindowDidBecomeKeyNotification";

/// Runs its script in the page each time the window comes forward, for as long as this lives.
pub struct Watch(Retained<AnyObject>);

pub fn watch(webview: &WebView, script: &str) -> Watch {
    let (view, window, script) = (webview.webview(), webview.ns_window(), NSString::from_str(script));
    let block = RcBlock::new(move |_: NonNull<AnyObject>| {
        // SAFETY: called on the main thread, where the web view lives, with a script and no completion handler.
        unsafe { view.evaluateJavaScript_completionHandler(&script, None) };
    });
    // SAFETY: the default center, a name, the window as the only poster heard, no queue (the block runs as the news
    // is posted) and a block that only reads what it holds.
    let observer = unsafe {
        let center: Retained<AnyObject> = msg_send![class!(NSNotificationCenter), defaultCenter];
        msg_send![&*center, addObserverForName: &*NSString::from_str(BECAME_KEY), object: &*window, queue: Option::<&AnyObject>::None, usingBlock: &*block]
    };
    Watch(observer)
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: the token the center gave for this observer, removed once.
        unsafe {
            let center: Retained<AnyObject> = msg_send![class!(NSNotificationCenter), defaultCenter];
            let _: () = msg_send![&*center, removeObserver: &*self.0];
        }
    }
}
