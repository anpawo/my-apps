//! Keeps the Mac awake while a session works, or while another program says it is at a task: against idle sleep by an
//! assertion, and with the lid closed by `pmset disablesleep`, since a lid-close sleep ignores every assertion. Only on
//! Wi-Fi or Ethernet and above `MIN_BATTERY`: past those a turn could not go on, and the Mac sleeps as usual.
//!
//! `/etc/sudoers.d/fleet-sleep` allows exactly the three `pmset` calls made here.

mod power;

use std::io::Read;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const MIN_BATTERY: i64 = 10;
const LOOK_EVERY: Duration = Duration::from_secs(10);
/// After a `sudo` that refused: the rule is missing, asking again at each look only fills the log.
const RETRY_AFTER: Duration = Duration::from_secs(600);
/// Holds the lid until its input closes, which the kernel does however this app ends: a crash cannot leave the Mac
/// unable to sleep.
const HOLD_LID: &str = "sudo -n /usr/bin/pmset -a disablesleep 1 || exit 1; echo held; cat >/dev/null; sudo -n /usr/bin/pmset -a disablesleep 0";

/// What this app's sessions ask for, written at each tick and read by the thread of `start`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Wish {
    Resting,
    Working,
    /// A newer build runs beside this app and holds the lid; sessions here may still work.
    Leaving,
}

#[derive(Clone)]
pub struct Awake(Arc<AtomicU8>);

impl Awake {
    pub fn start() -> Self {
        let awake = Self(Arc::new(AtomicU8::new(Wish::Resting as u8)));
        let wishes = awake.clone();
        thread::spawn(move || {
            let mut holds = Holds::default();
            loop {
                holds.follow(wishes.wish());
                thread::sleep(LOOK_EVERY);
            }
        });
        awake
    }

    pub fn wish_for(&self, wish: Wish) {
        self.0.store(wish as u8, Ordering::Relaxed);
    }

    fn wish(&self) -> Wish {
        [Wish::Resting, Wish::Working, Wish::Leaving].into_iter().find(|wish| *wish as u8 == self.0.load(Ordering::Relaxed)).unwrap_or(Wish::Resting)
    }
}

/// Whether sessions in these states keep the Mac awake: one at work, or waiting on what runs for it.
pub fn working<'a>(states: impl IntoIterator<Item = &'a str>) -> bool {
    states.into_iter().any(|state| matches!(state, "working" | "pending" | crate::tasks::LINKED))
}

fn allowed(online: bool, battery: Option<i64>) -> bool {
    online && battery.is_none_or(|percent| percent > MIN_BATTERY)
}

#[derive(Default)]
struct Holds {
    idle: Option<power::Assertion>,
    lid: Option<Lid>,
    refused_at: Option<Instant>,
}

impl Holds {
    fn follow(&mut self, wish: Wish) {
        let allowed = allowed(power::online(), power::battery());
        self.idle = (wish != Wish::Resting && allowed).then(|| self.idle.take().or_else(power::Assertion::take)).flatten();
        if wish == Wish::Leaving {
            self.lid = None;
            return;
        }
        if allowed && (wish == Wish::Working || power::others_at_work()) {
            self.hold_lid();
        } else if let Some(lid) = self.lid.take() {
            lid.release();
            // Clearing the flag with the lid already shut does not by itself put the Mac to sleep.
            if power::lid_closed() {
                let _ = Command::new("/usr/bin/sudo").args(["-n", "/usr/bin/pmset", "sleepnow"]).status();
            }
        }
    }

    /// Taken again when something cleared it: the app an update replaces lets go after this one took hold.
    fn hold_lid(&mut self) {
        if self.lid.is_some() && power::lid_sleep_disabled() || self.refused_at.is_some_and(|at| at.elapsed() < RETRY_AFTER) {
            return;
        }
        self.lid = None;
        self.lid = Lid::hold();
        self.refused_at = self.lid.is_none().then(Instant::now);
        if self.lid.is_none() {
            eprintln!("vcx-rust: sudo refused pmset, the Mac will sleep with its lid closed");
        }
    }
}

struct Lid {
    keeper: Child,
    input: Option<ChildStdin>,
}

impl Lid {
    fn hold() -> Option<Self> {
        let mut keeper = Command::new("/bin/sh").args(["-c", HOLD_LID]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let input = keeper.stdin.take();
        let mut said = [0; 4];
        let held = keeper.stdout.take().is_some_and(|mut output| output.read_exact(&mut said).is_ok());
        let lid = Self { keeper, input };
        held.then_some(lid)
    }

    /// Returns once the flag is cleared.
    fn release(self) {
        drop(self);
    }
}

impl Drop for Lid {
    fn drop(&mut self) {
        self.input = None;
        let _ = self.keeper.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_awake_for_a_session_at_work_and_not_for_one_that_waits_on_him() {
        assert!(working(["ready", "working"]) && working(["pending"]) && working(["linked"]));
        assert!(!working(["ready", "waiting", "fresh", "failed", "detached"]));
    }

    #[test]
    fn lets_the_mac_sleep_offline_or_on_a_low_battery() {
        assert!(allowed(true, None) && allowed(true, Some(11)));
        assert!(!allowed(false, None) && !allowed(true, Some(10)));
    }

    #[test]
    fn reads_the_power_state_of_this_mac() {
        assert!(power::battery().is_none_or(|percent| (0..=100).contains(&percent)));
        let _ = (power::lid_closed(), power::lid_sleep_disabled(), power::others_at_work(), power::online());
    }
}
