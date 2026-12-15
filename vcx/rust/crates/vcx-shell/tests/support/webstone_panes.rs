use super::*;
use vcx_shell::session::Message;

const PANES: usize = 13;
const IDLE_MS: f64 = 1500.;
const FIRST: &str = "first round";
const SECOND: &str = "second round";

fn measure(stage: &str, count: usize) {
    let report = metrics::report(std::process::id() as i32);
    assert_eq!(report["webContent"]["processes"], 0);
    assert!(report["app"]["footprint"].as_u64().unwrap() > 0);
    println!("panes {}", json!({"stage":stage,"count":count,"metrics":report}));
}

fn send(chat: &mut Chat, text: &str, delays: &mut Vec<Duration>) {
    chat.notes.clear();
    chat.pane.tell(Message::Act { action: "send", params: json!({"text": text, "images": []}) });
    chat.wait(|notes| {
        let ready = notes.iter().any(|note| matches!(note, Note::Summary(s) if s.idle && s.prompt.as_deref() == Some(text)));
        let last = notes.iter().rev().find_map(|note| match note {
            Note::Arrived { serial, .. } => Some(*serial),
            _ => None,
        });
        ready && last.is_some_and(|serial| notes.contains(&Note::Rendered(serial)))
    });
    let view = chat.pane.webview().webview();
    let before = view.draws();
    let scale = view.page().window().device_pixel_ratio;
    let frame = offscreen::snapshot(&view, scale);
    delays.push(chat.notes.iter().rev().find_map(|note| match note {
        Note::Arrived { at, .. } => Some(at.elapsed()),
        _ => None,
    }).unwrap());
    assert!(view.draws() > before);
    assert!(frame.pixels().chunks_exact(4).any(|p| p[3] != 0));
    let report = chat.report();
    let rows = report["rows"].as_array().unwrap();
    let prompts = rows.iter().filter(|r| r["kind"] == "user").map(|r| r["text"].as_str().unwrap().trim()).collect::<Vec<_>>();
    assert_eq!(prompts, if text == FIRST { vec![FIRST] } else { vec![FIRST, SECOND] });
    assert_eq!(rows.iter().filter(|r| r["kind"] == "assistant" && r["text"].as_str().unwrap().contains("Fixture answer")).count(), prompts.len());
    chat.notes.clear();
    view.tick(IDLE_MS);
}

pub(super) fn run() {
    measure("empty", 0);
    let mut chats = Vec::new();
    let mut delays = Vec::new();
    for index in 0..PANES {
        let pair = autoreleasepool(|_| {
            let (worker, mut chat) = attach(RustWorker::start_with_history(&built_worker(), &format!("panes-{index}")));
            send(&mut chat, FIRST, &mut delays);
            (chat, worker)
        });
        chats.push(pair);
        if index == 0 { measure("first", chats.len()); }
    }
    measure("loaded", chats.len());
    for (chat, _) in &mut chats {
        autoreleasepool(|_| send(chat, SECOND, &mut delays));
    }
    measure("answered", chats.len());
    println!("Last worker revision through offscreen paint, ms {}", metrics::spread(&delays));
    let views = chats.iter().map(|(chat, _)| objc2::rc::Weak::from_retained(&chat.pane.webview().webview())).collect::<Vec<_>>();
    autoreleasepool(|_| drop(chats));
    assert!(views.iter().all(|v| v.load().is_none()), "closed pane retained a view");
    measure("closed", 0);
}
