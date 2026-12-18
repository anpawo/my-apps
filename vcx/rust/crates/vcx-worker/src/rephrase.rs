//! The note that asks every agent to say a request back in its own words before acting on it when it may have misread
//! it. Marius confirms the restatement, so a request with several readings never runs on the wrong one.

use crate::recall::MARKER;

/// Fewer words is an explicit order ("look at this image", "send the message"): the agent acts on it as typed.
const MIN_WORDS: usize = 12;

/// The note for `prompt`, or none for a short order or a command (`/name`).
pub fn note(prompt: &str) -> Option<String> {
    let prompt = prompt.trim();
    if prompt.starts_with('/') || prompt.split_whitespace().count() < MIN_WORDS {
        return None;
    }
    Some(format!(
        "{MARKER} If you are not fully sure what this request asks (even 90% sure), or it could lead to more than one \
         outcome, do not act yet: say it back to him in your own words, in French with the English technical keywords \
         kept, and end on one question asking him to confirm. Act at once when the request is explicit, or when it \
         confirms a restatement you just gave."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_to_restate_a_request_of_a_line_or_more() {
        let prompt = "add a hook to VCX that makes every agent say back what I asked when it is not sure";

        let note = note(prompt);

        assert!(note.is_some_and(|note| note.starts_with(MARKER)));
    }

    #[test]
    fn leaves_a_short_explicit_order_as_typed() {
        assert_eq!(note("look at this image"), None);
        assert_eq!(note("vas-y, c'est parfait"), None);
    }

    #[test]
    fn leaves_a_command_as_typed() {
        let command = "/spawn ~/self/my-apps a long prompt for the new session with many words in it";

        assert_eq!(note(command), None);
    }
}
