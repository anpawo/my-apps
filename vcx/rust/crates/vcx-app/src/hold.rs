//! Holds the sessions he is not driving at their next tool call while the Mac is saturated: this app says which ones in
//! `HOLD_FILE`, and `claude-hooks hold`, a PreToolUse hook, waits on it. The file is written again at each look, so one
//! that stops changing is an app that died and holds nobody.

use crate::machine;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// In the worker's state folder, which the hook finds in `VCX_STATE_HOME`.
const HOLD_FILE: &str = "hold.json";
const LOOK_EVERY: Duration = Duration::from_secs(2);
const BUSY_CPU: f64 = 0.9;
/// A build or an app that launches fills every core for a few seconds: only a load that lasts counts.
const BUSY_FOR: Duration = Duration::from_secs(10);
const FULL_RAM: f64 = 0.92;

/// A session as the choice needs it: its agent's own id, when he last wrote to it, and what it does.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub thread: String,
    pub prompted_at: f64,
    pub focused: bool,
    /// Its own background work may be the load: it keeps its hands to stop it.
    pub background: bool,
}

/// Every session but the one in front, the one he wrote to last, and those with work of their own in the background.
pub fn held(candidates: &[Candidate]) -> Vec<String> {
    let lead = candidates.iter().max_by(|a, b| a.prompted_at.total_cmp(&b.prompted_at)).map(|lead| lead.thread.as_str());
    candidates.iter().filter(|one| !one.focused && !one.background && Some(one.thread.as_str()) != lead).map(|one| one.thread.clone()).collect()
}

/// How full the CPU and the RAM are, from 0 to 1, and since when every core has been busy.
#[derive(Default)]
struct Load {
    busy_since: Option<Instant>,
}

impl Load {
    /// Why the Mac no longer keeps up, if it does not. Fine again at the first look with a core to spare.
    fn verdict(&mut self, cpu: f64, ram: f64, now: Instant) -> Option<String> {
        self.busy_since = (cpu >= BUSY_CPU).then(|| self.busy_since.unwrap_or(now));
        if self.busy_since.is_some_and(|since| now - since >= BUSY_FOR) {
            return Some(format!("every core is busy ({:.0}% of the CPU)", cpu * 100.0));
        }
        (ram >= FULL_RAM).then(|| format!("{:.0}% of the RAM is in use", ram * 100.0))
    }
}

/// The sessions to hold if need be, written at each tick and read by the thread of `start`.
#[derive(Clone)]
pub struct Hold(Arc<Mutex<Vec<String>>>);

impl Hold {
    pub fn start(worker_state: &Path) -> Self {
        let hold = Self(Arc::new(Mutex::new(Vec::new())));
        let (sessions, file) = (hold.clone(), worker_state.join(HOLD_FILE));
        thread::spawn(move || watch(&sessions, &file));
        hold
    }

    pub fn offer(&self, sessions: Vec<String>) {
        *self.0.lock().unwrap() = sessions;
    }
}

fn watch(hold: &Hold, file: &PathBuf) {
    let (mut load, mut ticks, mut holding) = (Load::default(), machine::cpu_ticks(), false);
    // A build before this one may have ended while it held.
    let _ = std::fs::remove_file(file);
    loop {
        thread::sleep(LOOK_EVERY);
        let now = machine::cpu_ticks();
        let cpu = machine::busy_share(ticks, now);
        ticks = now;
        let sessions = hold.0.lock().unwrap().clone();
        let reason = load.verdict(cpu, machine::ram_share(), Instant::now()).filter(|_| !sessions.is_empty());
        match reason {
            Some(reason) => {
                let text = json!({"sessions": sessions, "reason": reason}).to_string();
                holding = write(file, &text).inspect_err(|error| eprintln!("vcx-rust: cannot write {}: {error}", file.display())).is_ok();
            }
            None if std::mem::take(&mut holding) => drop(std::fs::remove_file(file)),
            None => {}
        }
    }
}

/// Whole or not at all: hooks read it at any moment.
fn write(file: &Path, text: &str) -> std::io::Result<()> {
    let new = file.with_extension("json.new");
    std::fs::write(&new, text)?;
    std::fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(thread: &str, prompted_at: f64) -> Candidate {
        Candidate { thread: thread.into(), prompted_at, focused: false, background: false }
    }

    #[test]
    fn holds_every_session_but_the_one_he_drives_and_those_with_work_running() {
        let sessions = [session("old", 1.0), Candidate { focused: true, ..session("front", 2.0) }, Candidate { background: true, ..session("building", 3.0) }, session("last", 4.0)];

        assert_eq!(held(&sessions), ["old"]);
        assert!(held(&sessions[3..]).is_empty());
    }

    #[test]
    fn calls_the_mac_saturated_only_once_the_load_lasts_and_fine_at_the_first_spare_core() {
        let (mut load, start) = (Load::default(), Instant::now());

        let burst = load.verdict(0.99, 0.5, start);
        let lasting = load.verdict(0.99, 0.5, start + BUSY_FOR);
        let spare = load.verdict(0.6, 0.5, start + BUSY_FOR + LOOK_EVERY);
        let again = load.verdict(0.99, 0.5, start + BUSY_FOR + LOOK_EVERY * 2);

        assert_eq!((burst, lasting.as_deref(), spare, again), (None, Some("every core is busy (99% of the CPU)"), None, None));
    }

    #[test]
    fn calls_the_mac_saturated_at_once_when_the_ram_is_full() {
        assert_eq!(Load::default().verdict(0.1, 0.95, Instant::now()).as_deref(), Some("95% of the RAM is in use"));
    }
}
