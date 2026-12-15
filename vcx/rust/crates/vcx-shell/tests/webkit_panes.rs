//! The installed WebKit engine without a window. Wry requires an NSWindow even for a child view.
use block2::RcBlock;
use objc2::{AnyThread, DeclaredClass, MainThreadOnly, MainThreadMarker, define_class, msg_send};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::rc::{Retained, Weak, autoreleasepool};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSImage};
use objc2_foundation::{NSData, NSDate, NSError, NSHTTPURLResponse, NSMutableDictionary, NSObjectProtocol,
    NSPoint, NSRect, NSRunLoop, NSSize, NSString, NSURL, NSURLRequest};
use objc2_web_kit::{WKInactiveSchedulingPolicy, WKScriptMessage, WKScriptMessageHandler,
    WKURLSchemeHandler, WKURLSchemeTask, WKUserContentController, WKUserScript, WKUserScriptInjectionTime,
    WKWebView, WKWebViewConfiguration, WKWebsiteDataStore};
use serde_json::Value;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;
use vcx_proto::AttachRequest;
use vcx_shell::{bridge::{self, FromPage}, check, pane::{Note, PaneEvent}, session::{self, Message, Output, Source}, template};
use vcx_testkit::RustWorker;

#[path = "support/panes.rs"]
mod panes;
use panes::{LIMIT, SIZE, TITLEBAR};

const SPIN_SECONDS: f64 = 0.001;
const IPC: &str = "window.ipc = window.webkit.messageHandlers.ipc;";

struct Bridge {
    store: template::Store,
    tx: Sender<PaneEvent>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Bridge]
    struct PaneBridge;

    unsafe impl NSObjectProtocol for PaneBridge {}

    unsafe impl WKScriptMessageHandler for PaneBridge {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn receive(&self, _: &WKUserContentController, message: &WKScriptMessage) {
            // WebKit retains the frame and message body for the callback.
            unsafe {
                if !message.frameInfo().isMainFrame() { return; }
                if let Ok(body) = message.body().downcast::<NSString>() {
                    let _ = self.ivars().tx.send(PaneEvent::FromPage(0, body.to_string()));
                }
            }
        }
    }

    unsafe impl WKURLSchemeHandler for PaneBridge {
        #[unsafe(method(webView:startURLSchemeTask:))]
        fn start(&self, _: &WKWebView, task: &ProtocolObject<dyn WKURLSchemeTask>) {
            // Finish synchronously on the main thread, before cancellation is possible.
            unsafe {
                let url = task.request().URL().unwrap();
                let reply = self.ivars().store.respond(url.host().map(|s| s.to_string()).as_deref(), &url.path().unwrap().to_string());
                let headers = NSMutableDictionary::new();
                for (key, value) in reply.headers() {
                    headers.insert(&*NSString::from_str(key.as_str()), &*NSString::from_str(value.to_str().unwrap()));
                }
                let response = NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
                    NSHTTPURLResponse::alloc(), &url, reply.status().as_u16() as isize, None, Some(&headers),
                ).unwrap();
                task.didReceiveResponse(&response);
                task.didReceiveData(&NSData::with_bytes(reply.body()));
                task.didFinish();
            }
        }

        #[unsafe(method(webView:stopURLSchemeTask:))]
        fn stop(&self, _: &WKWebView, _: &ProtocolObject<dyn WKURLSchemeTask>) {}
    }
);

fn assert_offscreen() {
    let app = NSApplication::sharedApplication(MainThreadMarker::new().unwrap());
    assert_eq!(app.activationPolicy(), NSApplicationActivationPolicy::Prohibited);
    // With the composer loaded, AppKit can have a hidden TUINSWindow.
    for window in app.windows().iter() {
        assert!(!window.isVisible() && !window.isKeyWindow());
        assert_eq!(window.class().name().to_bytes(), b"TUINSWindow");
    }
}

fn open_view(tx: Sender<PaneEvent>) -> Retained<WKWebView> {
    let mtm = MainThreadMarker::new().unwrap();
    let (store, problem) = template::Store::open(None);
    assert!(problem.is_none());
    let owner = PaneBridge::alloc(mtm).set_ivars(Bridge { store, tx });
    let inset = format!("document.addEventListener('DOMContentLoaded',()=>document.documentElement.style.setProperty('--titlebar','{TITLEBAR}px'))");
    let bounds = NSRect::new(NSPoint::ZERO, NSSize::new(SIZE.0, SIZE.1));
    // The configuration retains the main-thread handlers. The test uses an ephemeral data store.
    unsafe {
        let handler: Retained<PaneBridge> = msg_send![super(owner), init];
        let config = WKWebViewConfiguration::new(mtm);
        thread_local! {
            static STORE: Retained<WKWebsiteDataStore> = unsafe {
                WKWebsiteDataStore::nonPersistentDataStore(MainThreadMarker::new().unwrap())
            };
        }
        STORE.with(|store| config.setWebsiteDataStore(store));
        config.preferences().setInactiveSchedulingPolicy(WKInactiveSchedulingPolicy::None);
        config.setURLSchemeHandler_forURLScheme(Some(ProtocolObject::from_ref(&*handler)), &NSString::from_str(template::SCHEME));
        let content = config.userContentController();
        content.addScriptMessageHandler_name(ProtocolObject::from_ref(&*handler), &NSString::from_str("ipc"));
        for source in [IPC, include_str!("../src/startup.js"), &inset] {
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(mtm), &NSString::from_str(source), WKUserScriptInjectionTime::AtDocumentStart, true,
            );
            content.addUserScript(&script);
        }
        let view = WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), bounds, &config);
        let url = NSURL::URLWithString(&NSString::from_str(template::HOME)).unwrap();
        view.loadRequest(&NSURLRequest::requestWithURL(&url)).unwrap();
        view
    }
}

struct Chat {
    view: Retained<WKWebView>,
    handle: Option<session::Handle>,
    events: Receiver<PaneEvent>,
}

fn spin() {
    NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(SPIN_SECONDS));
}

fn receive<T>(rx: Receiver<T>) -> T {
    let end = Instant::now() + LIMIT;
    loop {
        if let Ok(value) = rx.try_recv() { return value; }
        assert!(Instant::now() < end, "WebKit did not answer");
        spin();
    }
}

impl Chat {
    fn wait(&self, ready: impl Fn(&[Note]) -> bool) -> Vec<Note> {
        let end = Instant::now() + LIMIT;
        let mut notes = Vec::new();
        while !ready(&notes) {
            assert!(Instant::now() < end, "WebKit timeout {notes:?}");
            let Ok(event) = self.events.try_recv() else { spin(); continue };
            match event {
                PaneEvent::FromPage(_, body) => match bridge::parse(&body) {
                    Some(FromPage::Ready { .. }) => self.handle.as_ref().unwrap().send(Message::PageReady),
                    Some(FromPage::Rendered { serial }) => notes.push(Note::Rendered(serial)),
                    Some(FromPage::StartupError(error)) => panic!("{error}"),
                    _ => {}
                },
                PaneEvent::Session(Output::Page(message)) => unsafe {
                    self.view.evaluateJavaScript_completionHandler(&NSString::from_str(&bridge::deliver(&message)), None);
                },
                PaneEvent::Session(Output::Open(serial)) => notes.push(Note::Shown(serial)),
                PaneEvent::Session(Output::Summary(summary)) => notes.push(Note::Summary(summary)),
                PaneEvent::Session(Output::Arrived { serial, at }) => notes.push(Note::Arrived { serial, at }),
                _ => {}
            }
        }
        notes
    }
}

impl Drop for Chat {
    fn drop(&mut self) {
        self.handle.take().unwrap().close();
    }
}

impl panes::Client for Chat {
    fn open(worker: RustWorker) -> (RustWorker, Self) {
        let request = AttachRequest {
            session_id: uuid::Uuid::new_v4().to_string(), cwd: worker.directory.to_string_lossy().into_owned(), ..Default::default()
        };
        let source = Source::Worker { socket: worker.socket.clone(), request };
        let (tx, events) = mpsc::channel();
        let view = open_view(tx.clone());
        let handle = session::spawn(source, true, move |out| drop(tx.send(PaneEvent::Session(out)))).unwrap();
        let chat = Self { view, handle: Some(handle), events };
        chat.wait(|notes| notes.iter().any(|note| matches!(note, Note::Shown(n) if notes.contains(&Note::Rendered(*n)))));
        (worker, chat)
    }

    fn send(&mut self, message: Message, ready: impl Fn(&[Note]) -> bool) -> Vec<Note> {
        self.handle.as_ref().unwrap().send(message);
        self.wait(ready)
    }

    fn draw(&self) {
        let (tx, rx) = mpsc::channel();
        let handler = RcBlock::new(move |image: *mut NSImage, _error: *mut NSError| {
            let _ = tx.send(unsafe { image.as_ref() }.and_then(|im| {
                let pixels = im.representations().firstObject()?;
                Some((im.size(), pixels.pixelsWide(), pixels.pixelsHigh()))
            }));
        });
        // WebKit copies the completion block and supplies the image on the main thread.
        unsafe { self.view.takeSnapshotWithConfiguration_completionHandler(None, &handler) };
        let (size, width, height) = receive(rx).expect("WebKit returned no snapshot");
        assert_eq!(size, NSSize::new(SIZE.0, SIZE.1));
        assert_eq!((width, height), panes::PIXELS);
        assert!(self.view.window().is_none());
    }

    fn report(&self) -> Value {
        let (tx, rx) = mpsc::channel();
        let handler = RcBlock::new(move |value: *mut AnyObject, _error: *mut NSError| {
            let text = unsafe { value.as_ref() }.and_then(|v| v.downcast_ref::<NSString>()).map(|s| s.to_string());
            let _ = tx.send(text);
        });
        unsafe { self.view.evaluateJavaScript_completionHandler(&NSString::from_str(check::DUMP), Some(&handler)) };
        serde_json::from_str(&receive(rx).unwrap()).unwrap()
    }

    fn idle(&self) { spin(); }

    fn check_processes(count: usize, processes: u64) {
        assert_offscreen();
        if count > 0 { assert_eq!(processes as usize, count, "missing WebContent footprint"); }
    }

    fn release_check(&self) -> impl Fn() -> bool + 'static {
        let view = Weak::from_retained(&self.view);
        move || {
            let end = Instant::now() + LIMIT;
            while view.load().is_some() && Instant::now() < end { spin(); }
            view.load().is_none()
        }
    }
}

fn main() {
    if !std::env::args().any(|arg| arg == "--measure-panes") { return; }
    autoreleasepool(|_| {
        assert_offscreen();
        panes::run::<Chat>();
    });
}
