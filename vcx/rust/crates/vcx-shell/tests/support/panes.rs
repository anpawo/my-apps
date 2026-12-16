use objc2::rc::autoreleasepool;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use vcx_shell::pane::Note;
use vcx_shell::session::Message;
use vcx_testkit::{RustWorker, built_worker};

#[allow(unused_imports)] // The app metrics module also contains standard harness tests.
#[path = "../../../vcx-app/src/metrics.rs"]
mod metrics;

pub const SIZE: (f64, f64) = (980., 720.);
const SCALE: f64 = 2.;
pub const PIXELS: (isize, isize) = ((SIZE.0 * SCALE) as isize, (SIZE.1 * SCALE) as isize);
pub const TITLEBAR: f64 = 28.;
pub const LIMIT: Duration = Duration::from_secs(15);
const PANES: usize = 13;
const SETTLE_SECONDS: f64 = 1.5;
const CYCLES: usize = 5;
const FIRST: &str = "first round";
const SECOND: &str = "second round";

pub trait Client {
    fn worker() -> std::path::PathBuf { built_worker() }
    fn open(worker: RustWorker) -> (RustWorker, Self) where Self: Sized;
    fn send(&mut self, message: Message, ready: impl Fn(&[Note]) -> bool) -> Vec<Note>;
    fn draw(&self);
    fn report(&self) -> Value;
    fn idle(&self);
    fn check_processes(count: usize, processes: u64);
    fn release_check(&self) -> impl Fn() -> bool + 'static;
}

fn measure<C: Client>(stage: &str, count: usize) {
    let report = metrics::report(std::process::id() as i32);
    C::check_processes(count, report["webContent"]["processes"].as_u64().unwrap());
    assert!(report["app"]["footprint"].as_u64().unwrap() > 0);
    println!("panes {}", json!({"stage":stage,"count":count,"metrics":report}));
}

fn settled<C: Client>(stage: &str, count: usize) {
    use objc2_foundation::{NSDate, NSRunLoop};
    // Let graphics buffers and WebKit helpers drain before sampling the idle footprint.
    autoreleasepool(|_| NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(SETTLE_SECONDS)));
    measure::<C>(stage, count);
}

#[derive(Default)]
struct Delays {
    ready: Vec<Duration>,
    snapshot: Vec<Duration>,
    total: Vec<Duration>,
}

fn send(chat: &mut impl Client, expected: &[&str], delays: &mut Delays) {
    let text = *expected.last().unwrap();
    let message = Message::Act { action: "send", params: json!({"text": text, "images": []}) };
    let notes = chat.send(message, |notes| {
        let ready = notes.iter().any(|note| matches!(note, Note::Summary(s) if s.idle && s.prompt.as_deref() == Some(text)));
        let last = notes.iter().rev().find_map(|note| match note {
            Note::Arrived { serial, .. } => Some(*serial),
            _ => None,
        });
        ready && last.is_some_and(|serial| notes.contains(&Note::Rendered(serial)))
    });
    let arrived = notes.iter().rev().find_map(|note| match note {
        Note::Arrived { at, .. } => Some(*at),
        _ => None,
    }).unwrap();
    let ready = Instant::now();
    chat.draw();
    let drawn = Instant::now();
    delays.ready.push(ready - arrived);
    delays.snapshot.push(drawn - ready);
    delays.total.push(drawn - arrived);
    let report = chat.report();
    assert_eq!(report["viewport"], json!([SIZE.0 as u32, SIZE.1 as u32]));
    let rows = report["rows"].as_array().unwrap();
    let prompts = rows.iter().filter(|r| r["kind"] == "user").map(|r| r["text"].as_str().unwrap().trim()).collect::<Vec<_>>();
    assert_eq!(prompts, expected);
    assert_eq!(rows.iter().filter(|r| r["kind"] == "assistant" && r["text"].as_str().unwrap().contains("Fixture answer")).count(), prompts.len());
    chat.idle();
}

pub fn run<C: Client>() {
    measure::<C>("empty", 0);
    let mut chats: Vec<(C, RustWorker)> = Vec::new();
    let mut delays = Delays::default();
    let cycles = if std::env::args().any(|arg| arg == "--cycle-panes") { CYCLES } else { 1 };
    for cycle in 0..cycles {
        fill(&mut chats, &mut delays, cycle);
        let released = chats[1..].iter().map(|(chat, _)| chat.release_check()).collect::<Vec<_>>();
        autoreleasepool(|_| chats.truncate(1));
        assert!(released.iter().all(|check| check()), "a closed pane retained its view");
        settled::<C>("last", chats.len());
        assert_eq!(chats[0].0.report()["rows"].as_array().unwrap().len(), 4);
    }
    if cycles > 1 {
        autoreleasepool(|_| send(&mut chats[0].0, &[FIRST, SECOND, "still here"], &mut delays));
    }
    let released = chats[0].0.release_check();
    autoreleasepool(|_| drop(chats));
    assert!(released(), "last pane retained a view");
    settled::<C>("closed", 0);
    println!("Page acknowledgment and idle summary, ms {}", metrics::spread(&delays.ready));
    println!("Offscreen snapshot, ms {}", metrics::spread(&delays.snapshot));
    println!("Last worker revision through offscreen paint, ms {}", metrics::spread(&delays.total));
}

fn fill<C: Client>(chats: &mut Vec<(C, RustWorker)>, delays: &mut Delays, cycle: usize) {
    let worker_path = C::worker();
    let remaining = chats.len();
    for index in remaining..PANES {
        let pair = autoreleasepool(|_| {
            let (worker, mut chat) = C::open(RustWorker::start_with_history(&worker_path, &format!("panes-{cycle}-{index}")));
            send(&mut chat, &[FIRST], delays);
            (chat, worker)
        });
        chats.push(pair);
        if index == 0 {
            measure::<C>("first", chats.len());
            settled::<C>("firstIdle", chats.len());
        }
    }
    measure::<C>("loaded", chats.len());
    for (chat, _) in &mut chats[remaining..] {
        autoreleasepool(|_| send(chat, &[FIRST, SECOND], delays));
    }
    measure::<C>("answered", chats.len());
    settled::<C>("idle", chats.len());
}
