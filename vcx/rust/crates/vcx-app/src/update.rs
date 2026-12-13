//! The status bar's updating chip, shown while the windows move to an installed build, each once its agent is idle
//! (`app/handoff.rs`).

use serde_json::{Value, json};

/// The page's message; empty words hide the chip.
pub fn message(installed: bool) -> Value {
    if installed {
        json!({"type": "update", "words": "installed, each window moves to it once idle", "fraction": 1.0})
    } else {
        json!({"type": "update", "words": ""})
    }
}
