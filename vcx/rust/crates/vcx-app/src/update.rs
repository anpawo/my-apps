//! The status bar's updating chip, shown while the windows move to an installed build, each once its agent is idle
//! (`app/handoff.rs`), on a window only while its own agent keeps it on the old build (18/12).

use serde_json::{Value, json};

/// The page's message for a window its agent keeps on the old build, with how many such windows wait, this one
/// included; `None` and empty words hide the chip.
pub fn message(waiting: Option<usize>) -> Value {
    match waiting {
        Some(1) => json!({"type": "update", "words": "installed, this window moves once its agent is idle", "fraction": 1.0}),
        Some(waiting) => json!({"type": "update", "words": format!("installed, moves once idle, {waiting} windows waiting"), "fraction": 1.0}),
        None => json!({"type": "update", "words": ""}),
    }
}
