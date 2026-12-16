// VCX's busy state run live through VCX's own Webstone pane (Pane::offscreen at full motion, the view and compositing
// set up as WebView::create sets them in a window): the demo session, then one busy state message (webstone's
// bench/states --busy: its status dot drifting, the model chip's loading spinner turning), then the view runs on its
// real-time clock while a display loop at the screen's refresh draws what it asks for into an offscreen backing store,
// as AppKit's display cycle would. After WARMUP_SECONDS, this process's retired instructions and cycles per second over
// BUSY_SECONDS (proc_pid_rusage). The view is never in a window and the process is barred from the screen.
// Composited layers are rendered by the window server's render server on screen, outside this process: here nothing
// renders them unless --render draws the frames it would composite in-process (CARenderer into a Metal texture).
// usage: cargo bench --bench busy -- <state json file> [--no-compositing | --render]
use host::compositor::Screen;
use host::{offscreen, page::FontMetrics};
use objc2_foundation::{NSDate, NSRunLoop, NSTimer};
use objc2_quartz_core::CACurrentMediaTime;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use vcx_shell::pane::{Note, Options, Pane};
use vcx_shell::session::Source;

const VIEWPORT: (f64, f64) = (1200.0, 900.0);
const TITLEBAR: f64 = 28.0;
const FRAME_MS: f64 = 1000.0 / 60.0;
const SETTLE_FRAMES: usize = 18;
const READY_LIMIT: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(5);
const WARMUP_SECONDS: f64 = 1.0;
const BUSY_SECONDS: f64 = 10.0;
/// The display's refresh interval, 60 Hz.
const REFRESH_SECONDS: f64 = 1.0 / 60.0;
const ANIMATIONS: &str = "JSON.stringify(document.getAnimations().filter(a => a.playState === 'running').map(a => a.animationName))";

fn counters() -> (u64, u64) {
    let mut ri: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
    let r = unsafe { libc::proc_pid_rusage(std::process::id() as i32, libc::RUSAGE_INFO_V4, &mut ri as *mut _ as *mut libc::rusage_info_t) };
    assert_eq!(r, 0, "proc_pid_rusage failed");
    (ri.ri_instructions, ri.ri_cycles)
}

fn run_for(seconds: f64) {
    NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(seconds));
}

fn read(pane: &Pane, script: &str) -> String {
    let (tx, rx) = mpsc::channel();
    pane.read(script, move |s| drop(tx.send(s)));
    rx.recv_timeout(READY_LIMIT).expect("the page answers")
}

fn main() {
    objc2::rc::autoreleasepool(|_| run());
}

fn run() {
    let mtm = objc2::MainThreadMarker::new().expect("main runs on the main thread");
    offscreen::forbid_on_screen(mtm);
    let args: Vec<String> = std::env::args().skip(1).filter(|a| a != "--bench").collect();
    let (off, render) = (args.iter().any(|a| a == "--no-compositing"), args.iter().any(|a| a == "--render"));
    let state = std::fs::read_to_string(args.iter().find(|a| !a.starts_with("--")).expect("a state json file")).expect("the state reads");
    let demo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/demo_state.json");
    let options = Options { template: None, chart_pages: None, wait_for_answer: true, quiet: true, titlebar: TITLEBAR };
    let (tx, events) = mpsc::channel();
    let mut pane = Pane::offscreen(Source::Demo(demo), &options, Arc::new(move |e| drop(tx.send(e))), VIEWPORT, false, FontMetrics::Rounded).expect("the pane opens");
    let view = pane.webview().webview();
    let (deadline, mut notes) = (Instant::now() + READY_LIMIT, Vec::new());
    while !notes.iter().any(|n| matches!(n, Note::Settled(k) if notes.contains(&Note::Rendered(*k)))) {
        assert!(Instant::now() < deadline, "timed out with {notes:?}");
        if let Ok(event) = events.recv_timeout(POLL) { notes.extend(pane.on(event)); }
        view.tick(FRAME_MS);
    }
    read(&pane, &format!("vcx.receive({})", state.trim()));
    for _ in 0..SETTLE_FRAMES { view.tick(FRAME_MS); }
    if off { view.set_compositing(false); }
    let scale = view.page().window().device_pixel_ratio;
    let (store, ns) = offscreen::store(&view, scale);
    // On screen the window server composites the layers over the view's backing store; detached from the view here,
    // so the store holds the page alone.
    let screen = (!off).then(|| Screen::new(&view, &store, &ns, scale));
    offscreen::display(&view, &ns);
    view.set_realtime(true);
    let frames = Rc::new(Cell::new(0u64));
    let (shown, context, count) = (view.clone(), ns.clone(), frames.clone());
    let display = unsafe {
        NSTimer::scheduledTimerWithTimeInterval_repeats_block(REFRESH_SECONDS, true, &block2::RcBlock::new(move |_: std::ptr::NonNull<NSTimer>| {
            let changed = shown.page().needs_frame();
            if changed {
                shown.displayRectIgnoringOpacity_inContext(shown.changed_rect(), &context);
                count.set(count.get() + 1);
            }
            if let Some(s) = &screen {
                if changed { s.page_drawn(); }
                if render { s.present(CACurrentMediaTime()); }
            }
        }))
    };
    run_for(WARMUP_SECONDS);
    println!("running: {}", view.page().read(ANIMATIONS).expect("the page lists its animations"));
    println!("composited layers: {}", view.compositor().as_ref().map_or(0, |c| c.count()));
    let (paints, drawn) = (view.page().paints(), frames.get());
    let (i0, c0) = counters();
    run_for(BUSY_SECONDS);
    let (i1, c1) = counters();
    display.invalidate();
    assert_eq!(offscreen::own_windows(), 0, "the process owns no window");
    println!("{} frames displayed, {} paints in {BUSY_SECONDS} s", frames.get() - drawn, view.page().paints() - paints);
    println!("{:<16}{:>18}{:>18}", "process", "instructions/s", "cycles/s");
    println!("{:<16}{:>18.0}{:>18.0}", "vcx webstone", (i1 - i0) as f64 / BUSY_SECONDS, (c1 - c0) as f64 / BUSY_SECONDS);
    pane.close();
}
