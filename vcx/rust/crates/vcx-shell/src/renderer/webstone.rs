use super::*;
use crate::{bridge, chart, pane::PaneEvent, template};
use host::frames::Source;
use host::page::{FontMetrics, Page, Resources};
use host::template::{Files, PageFiles, Scripts, Template};
use host::view::PageView;
use js::dom::geometry::Window as Viewport;
use objc2::MainThreadMarker;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::{NSAutoresizingMaskOptions as Resize, NSView, NSWorkspace};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use tao::platform::macos::WindowExtMacOS;

#[global_allocator]
static ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

// Panes share the main thread. Release empty pages on close instead of waiting for more allocations.
#[unsafe(export_name = "_rjem_malloc_conf")]
pub static MALLOC_CONF: &u8 = &b"narenas:1,retain:false,dirty_decay_ms:0,muzzy_decay_ms:0,tcache_max:4096\0"[0];

pub struct WebView {
    view: Retained<PageView>,
    store: Arc<Store>,
    emit: Emit,
    titlebar: f64,
    // Fields drop in order. Flush after the view has freed the page's small allocations.
    _trim: TrimOnClose,
}

struct TrimOnClose;

impl Drop for TrimOnClose {
    fn drop(&mut self) {
        use std::ptr::null_mut;
        // SAFETY: this jemalloc command takes no input or output buffers.
        let code = unsafe { tikv_jemalloc_sys::mallctl(c"thread.tcache.flush".as_ptr(), null_mut(), null_mut(), null_mut(), 0) };
        if code != 0 { eprintln!("vcx: could not flush the renderer thread cache ({code})"); }
    }
}

struct Snapshot(Arc<template::Template>);

impl Files for Snapshot {
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        self.0.files.get(name).cloned()
    }
}

fn files(store: &Store) -> PageFiles {
    PageFiles::new(Rc::new(Snapshot(store.current())))
}

fn document(store: &Store, titlebar: f64) -> Result<Template, String> {
    let files = files(store);
    let html = String::from_utf8(files.read("index.html").ok_or("Missing index.html")?).map_err(|e| e.to_string())?;
    let inset = format!("document.addEventListener('DOMContentLoaded', () => document.documentElement.style.setProperty('--titlebar', '{titlebar}px'))");
    let scripts = Scripts::Markup { prelude: vec![include_bytes!("../startup.js").to_vec(), inset.into_bytes()] };
    Ok(Template { html, scripts, files })
}

fn image_path(url: &str) -> Option<PathBuf> {
    template::picture_path(url.strip_prefix(bridge::IMAGE_ORIGIN)?)
}

fn frame(store: &Store, url: &str) -> Option<Source> {
    let id = chart::frame_path(url)?;
    let html = chart::respond(id, store.chart_pages.as_deref()).into_body().into_owned();
    let assets = files(store);
    let css = assets.read("chart/frame.css")?;
    Some(Source {
        html: String::from_utf8(html).ok()?,
        sheets: vec![("vcx://template/chart/frame.css".into(), String::from_utf8(css).ok()?)],
        scripts: Some(Rc::new(move |url| {
            let path = url.strip_prefix("vcx://template/")?;
            if !matches!(path, "chart/kit.js" | "chart/lightweight-charts.js") { return None; }
            assets.read(path)
        })),
    })
}

// An early script can post ready before a later module fails. Only publish events from a successful load.
fn load_page<T>(emit: &Emit, load: u64, open: impl FnOnce(js::dom::ipc::Handler) -> std::io::Result<T>) -> Result<T, String> {
    let pending = Rc::new(RefCell::new(Some(Vec::new())));
    let (queue, send) = (pending.clone(), emit.clone());
    let page = open(Box::new(move |_, body| {
        let event = PaneEvent::FromPage(load, body.to_owned());
        match queue.borrow_mut().as_mut() {
            Some(events) => events.push(event),
            None => send(event),
        }
    })).map_err(|e| e.to_string())?;
    for event in pending.take().unwrap() {
        emit(event);
    }
    Ok(page)
}

impl WebView {
    fn create(store: &Arc<Store>, emit: &Emit, titlebar: f64, window: Viewport, metrics: FontMetrics) -> Result<Self, String> {
        let mtm = MainThreadMarker::new().ok_or("VCX runs on the main thread.")?;
        let source = store.clone();
        let resources = Resources {
            frame: Some(Rc::new(move |url| frame(&source, url))),
            url: Some(template::HOME.into()), metrics, image_path: Some(image_path),
        };
        let template = document(store, titlebar)?;
        let page = load_page(emit, 0, |handler| Page::from_template(&template, window, handler, &[], resources))?;
        let view = PageView::new(mtm, page);
        // Core Animation runs the opacity and transform animations; reduced motion stops them, so no layer is needed.
        if !window.reduced_motion { view.set_compositing(true); }
        view.set_accept_first_mouse(true);
        let dropped = emit.clone();
        view.set_file_drop_handler(Some(Rc::new(move |paths| dropped(PaneEvent::Dropped(paths)))));
        Ok(Self { view, store: store.clone(), emit: emit.clone(), titlebar, _trim: TrimOnClose })
    }

    pub(crate) fn detached(store: &Arc<Store>, emit: &Emit, titlebar: f64, viewport: (f64, f64), reduced_motion: bool, metrics: FontMetrics) -> Result<Self, String> {
        Self::create(store, emit, titlebar, Viewport { viewport, device_pixel_ratio: 2., reduced_motion }, metrics)
    }

    pub fn webview(&self) -> Retained<PageView> {
        self.view.clone()
    }
}

impl Renderer for WebView {
    const NAME: &'static str = "Webstone";

    fn attach(window: &Window, store: &Arc<Store>, emit: &Emit, titlebar: f64) -> Result<Self, String> {
        // Tao owns the parent for the lifetime of the pane. Keep it as the window's content view.
        let parent = unsafe { (window.ns_view() as *const NSView).as_ref() }.ok_or("Missing content view")?;
        let bounds = parent.bounds();
        let viewport = (bounds.size.width, bounds.size.height);
        let page = Self::create(store, emit, titlebar, Viewport {
            viewport, device_pixel_ratio: window.scale_factor(),
            reduced_motion: unsafe { objc2::msg_send![&*NSWorkspace::sharedWorkspace(), accessibilityDisplayShouldReduceMotion] },
        }, FontMetrics::Rounded)?;
        page.view.setFrame(bounds);
        page.view.setAutoresizingMask(Resize::ViewWidthSizable | Resize::ViewHeightSizable);
        parent.addSubview(&page.view);
        crate::input::focus(&page)?;
        Ok(page)
    }

    fn watch_key(&self) -> Option<front::Watch> {
        let window = self.view.window()?;
        let weak = Weak::from_retained(&self.view);
        Some(front::watch(&window, move || {
            let Some(view) = weak.load() else { return };
            view.update(|page| {
                if let Err(e) = page.call_json("vcx", "receive", r#"[{"type":"windowKey"}]"#) {
                    eprintln!("vcx: the page refused a window key event: {e}");
                }
            });
        }))
    }

    fn push_chart(&self, update: &chart::Update) -> Result<(), String> {
        let args = serde_json::to_string(&(update.frame, update.id, &update.body)).unwrap();
        self.view.update(|page| page.call_json("vcxCharts", "push", &args))
    }

    fn query(&self, script: &str, then: impl Fn(String) + Send + 'static) -> Result<(), String> {
        let value = self.view.update(|page| page.read(script))?;
        then(value);
        Ok(())
    }

    fn receive(&self, message: &Value) -> Result<(), String> {
        self.view.update(|page| page.call_json("vcx", "receive", &format!("[{message}]")))
    }

    fn restyle(&self, version: u64) -> Result<(), String> {
        self.view.update(|page| {
            page.update_files(files(&self.store));
            page.call_json("vcx", "restyle", &format!("[{version}]"))
        })
    }

    fn reload_page(&self, load: u64) -> Result<(), String> {
        let template = document(&self.store, self.titlebar)?;
        load_page(&self.emit, load, |handler| self.view.update(|page| page.reload_template(&template, handler, &[])))
    }

    fn rest(&self, resting: bool) {
        self.view.setHidden(resting);
    }
}

impl Drop for WebView {
    fn drop(&mut self) {
        self.view.set_realtime(false);
        self.view.removeFromSuperview();
    }
}

pub mod snapshot {
    use super::WebView;

    pub fn take(webview: &WebView, done: impl Fn(Result<Vec<u8>, String>) + 'static) {
        let scale = webview.view.page().window().device_pixel_ratio;
        let mut png = Vec::new();
        let image = host::offscreen::snapshot(&webview.view, scale);
        done(image.write_png(&mut png).map(|_| png).map_err(|e| e.to_string()));
    }
}
