//! The status bar's updating chip, shown while the windows move to an installed build, each once its agent is idle
//! (`app/handoff.rs`).

use serde_json::{Value, json};

/// The page's message, with how many windows have yet to move; empty words hide the chip.
pub fn message(installed: bool, left: usize) -> Value {
    if installed {
        let windows = if left == 1 { "1 window".to_owned() } else { format!("{left} windows") };
        json!({"type": "update", "words": format!("installed, {windows} left, each moves once idle"), "fraction": 1.0})
    } else {
        json!({"type": "update", "words": ""})
    }
}
