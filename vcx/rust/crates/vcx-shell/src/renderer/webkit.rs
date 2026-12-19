use super::*;
use crate::{bridge, pane::PaneEvent, template};
use objc2_app_kit::NSView;
use objc2_foundation::NSString;
use std::cell::Cell;
use wry::{BackgroundThrottlingPolicy, DragDropEvent, WebViewBuilder, WebViewBuilderExtDarwin, WebViewExtMacOS};
pub use wry::WebView;

impl Renderer for WebView {
    const NAME: &'static str = "WebKit";

    fn attach(window: &Window, store: &Arc<Store>, emit: &Emit, titlebar: f64) -> Result<Self, String> {
        web_view(window, store, emit, titlebar)
    }

    fn watch_key(&self) -> Option<front::Watch> {
        let view = self.webview();
        let script = NSString::from_str(&bridge::deliver(&serde_json::json!({"type": "windowKey"})));
        Some(front::watch(&self.ns_window(), move || {
            // Keys go to the page whenever its window is key: a first responder left outside the web view (the window
            // itself) would drop what he types.
            if let Some(window) = view.window() {
                let responder = window.firstResponder();
                let inside = responder.as_deref().and_then(|responder| responder.downcast_ref::<NSView>()).is_some_and(|held| held.isDescendantOf(&view));
                if !inside {
                    window.makeFirstResponder(Some(&view));
                }
            }
            // AppKit posts this on the main thread before delivering the first click.
            unsafe { view.evaluateJavaScript_completionHandler(&script, None) };
        }))
    }

    fn push_chart(&self, update: &crate::chart::Update) -> Result<(), String> {
        self.evaluate_script(&update.script()).map_err(|error| error.to_string())
    }

    fn query(&self, script: &str, then: impl Fn(String) + Send + 'static) -> Result<(), String> {
        self.evaluate_script_with_callback(script, then).map_err(|error| error.to_string())
    }

    fn receive(&self, message: &Value) -> Result<(), String> {
        self.evaluate_script(&bridge::deliver(message)).map_err(|error| error.to_string())
    }

    fn restyle(&self, version: u64) -> Result<(), String> {
        self.evaluate_script(&format!("window.vcx&&vcx.restyle({version})")).map_err(|error| error.to_string())
    }

    fn reload_page(&self, load: u64) -> Result<(), String> {
        self.load_url(&format!("{}?load={load}", template::HOME)).map_err(|error| error.to_string())
    }

    // A hidden view is what WebKit takes for a page out of sight: it stops drawing and says `hidden` to the page.
    fn rest(&self, resting: bool) {
        self.webview().setHidden(resting);
    }
}

fn web_view(window: &Window, store: &Arc<Store>, emit: &Emit, titlebar: f64) -> Result<WebView, String> {
    let files = store.clone();
    let from_page = emit.clone();
    let dropped = emit.clone();
    let crashed = emit.clone();
    // Files dragged over the window are the composer's: WebKit would put their URL in the text or open them.
    let carrying_files = Cell::new(false);
    let webview = WebViewBuilder::new()
        .with_custom_protocol(template::SCHEME.into(), move |_, request| files.respond(request.uri().host(), request.uri().path()))
        .with_ipc_handler(move |request| {
            if bridge::is_template(&request.uri().to_string()) {
                let load = request.uri().query().and_then(|query| query.strip_prefix("load=")?.parse().ok()).unwrap_or_default();
                from_page(PaneEvent::FromPage(load, request.into_body()));
            }
        })
        .with_drag_drop_handler(move |event| match event {
            DragDropEvent::Enter { paths, .. } => {
                carrying_files.set(!paths.is_empty());
                carrying_files.get()
            }
            DragDropEvent::Over { .. } => carrying_files.get(),
            DragDropEvent::Drop { paths, .. } if carrying_files.replace(false) => {
                let paths: Vec<String> = paths.iter().map(|path| path.to_string_lossy().into_owned()).collect();
                dropped(PaneEvent::Dropped(paths));
                true
            }
            _ => carrying_files.replace(false),
        })
        .with_navigation_handler(|url| bridge::may_load(&url))
        // A task card answers the click that brings its window forward (`front`).
        .with_accept_first_mouse(true)
        // A window that is covered or on another desktop keeps following its session at full speed.
        .with_background_throttling(BackgroundThrottlingPolicy::Disabled)
        .with_on_web_content_process_terminate_handler(move || crashed(PaneEvent::PageCrashed))
        .with_initialization_script(include_str!("../startup.js"))
        .with_initialization_script(format!("document.addEventListener('DOMContentLoaded', () => document.documentElement.style.setProperty('--titlebar', '{titlebar}px'))"))
        .with_url(template::HOME)
        // wry's default activates the app at every build: each window a new build took over during an update pulled
        // the focus from the window he typed in (11/12). Whether a window comes forward is the caller's to decide.
        .with_focused(false)
        .build(window)
        .map_err(|error| error.to_string())?;
    // Unfocused, wry leaves the window's keys to the window: the page takes them, as before, without activating.
    webview.focus().map_err(|error| error.to_string())?;
    Ok(webview)
}
