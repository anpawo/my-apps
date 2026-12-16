//! How long since he last touched the keyboard, mouse or trackpad, anywhere in his session.

use std::time::Duration;

const COMBINED_SESSION_STATE: i32 = 0;
const ANY_INPUT_EVENT: u32 = u32::MAX;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
}

pub fn since_last_input() -> Duration {
    // SAFETY: a plain query on the session's event source, with no pointer passed.
    let seconds = unsafe { CGEventSourceSecondsSinceLastEventType(COMBINED_SESSION_STATE, ANY_INPUT_EVENT) };
    Duration::try_from_secs_f64(seconds).unwrap_or(Duration::ZERO)
}
