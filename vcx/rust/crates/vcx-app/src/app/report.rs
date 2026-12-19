//! The report `--report` prints: what every page shows and what the app costs.

use super::{App, AppEvent, Win};
use super::saving::frame;
use super::ticking::on_screen;
use crate::{menus, metrics};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;
use std::time::Duration;

/// A page still loading never answers a script: a report gives up on it after this long and says so.
const PAGE_READ_WAIT: Duration = Duration::from_secs(2);

/// What a page shows, read for a report: enough to tell what it drew, without the whole document.
const PAGE_REPORT: &str = r#"(() => JSON.stringify({
  visibility: document.visibilityState,
  location: location.href,
  ready: document.readyState,
  loaded: Math.round(performance.timeOrigin),
  status: document.getElementById('status-text')?.textContent ?? null,
  notice: document.getElementById('notice')?.hidden === false ? document.getElementById('notice').textContent : null,
  rows: [...document.querySelectorAll('[data-row]')].map(row => ({ kind: row.dataset.kind, text: row.innerText })),
  tasks: [...document.querySelectorAll('#tasks .card:not([data-ghost])')].map(card => ({ text: card.textContent, state: card.dataset.state, current: card.hasAttribute('aria-current') })),
}))()"#;

pub(super) struct Report {
    number: u64,
    answer: Sender<Value>,
    pub(super) waiting: HashSet<u64>,
    pages: HashMap<u64, Value>,
}

fn describe(win: &Win, page: Option<Value>) -> Value {
    let frame = frame(win);
    let summary = win.summary.clone().unwrap_or_default();
    json!({
        "sessionId": win.session_id, "socket": win.socket, "cwd": win.cwd, "recordID": win.record_id,
        "frame": [frame.x, frame.y, frame.width, frame.height], "visible": win.window.is_visible(), "onScreen": on_screen(&win.window), "resting": crate::placement::ns_window(&win.window).is_some_and(crate::occlusion::is_covered), "desktop": win.desktop,
        // A snapshot came from the worker.
        "attached": win.summary.is_some(), "draftGeneration": summary.draft_generation,
        "state": summary.state, "idle": summary.idle, "taskFile": summary.task_file, "progressFile": summary.progress_file, "prompt": summary.prompt, "threadId": summary.thread_id,
        "name": crate::tasks::name(&summary), "pageDue": win.pane.page_due(),
        "page": page.unwrap_or(Value::Null),
    })
}

impl App {
    pub(crate) fn begin_report(&mut self, answer: Sender<Value>) {
        if self.report.is_some() {
            return drop(answer.send(json!({"error": "A report is already being read."})));
        }
        self.reports += 1;
        self.report = Some(Report { number: self.reports, answer, waiting: self.windows.keys().copied().collect(), pages: HashMap::new() });
        self.after(PAGE_READ_WAIT, AppEvent::ReportDue(self.reports));
        for (&key, win) in &self.windows {
            let proxy = self.proxy.clone();
            win.pane.read(PAGE_REPORT, move |page| drop(proxy.send_event(AppEvent::Dumped(key, page))));
        }
        self.finish_report();
    }

    pub(super) fn dumped(&mut self, key: u64, page: &str) {
        let Some(report) = &mut self.report else { return };
        if report.waiting.remove(&key) {
            report.pages.insert(key, vcx_shell::check::unwrap(page).unwrap_or_else(|problem| json!({"error": problem})));
        }
        self.finish_report();
    }

    pub(super) fn finish_report(&mut self) {
        if self.report.as_ref().is_none_or(|report| !report.waiting.is_empty()) {
            return;
        }
        let Some(mut report) = self.report.take() else { return };
        let windows: Vec<Value> = self.windows.iter().map(|(key, win)| describe(win, report.pages.remove(key))).collect();
        let pid = std::process::id();
        let _ = report.answer.send(json!({"pid": pid, "windows": windows, "metrics": metrics::report(pid as i32), "delays": metrics::spread(&self.delays), "menus": objc2_foundation::MainThreadMarker::new().map(menus::outline)}));
    }

    /// A page still loading by now is reported as silent.
    pub(super) fn report_due(&mut self, number: u64) {
        if let Some(report) = self.report.as_mut().filter(|report| report.number == number) {
            report.waiting.clear();
        }
        self.finish_report();
    }
}
