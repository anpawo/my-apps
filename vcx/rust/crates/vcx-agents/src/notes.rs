//! The notes VCX adds to a prompt (its project's folder). Claude asks for them through a
//! `UserPromptSubmit` hook, so its agent reads them while his message, on his phone too, holds only what he typed.

use serde_json::{Value, json};

/// Starts each note; a conversation read back from its provider shows the prompt without it.
pub const MARKER: &str = "VCX note, not part of the request:";
const CALLBACK: &str = "vcx-prompt-notes";

/// What `initialize` registers: Claude sends a `hook_callback` for each prompt it takes in.
pub fn hooks() -> Value {
    json!({"UserPromptSubmit": [{"hookCallbackIds": [CALLBACK]}]})
}

struct Note {
    prompt_id: String,
    prompt: String,
    text: String,
    given: bool,
}

/// The notes of the turn under way. The hook names its prompt by its text alone.
#[derive(Default)]
pub struct Notes(Vec<Note>);

impl Notes {
    pub fn add(&mut self, prompt_id: &str, prompt: &str, text: String) {
        self.0.push(Note { prompt_id: prompt_id.to_owned(), prompt: words(prompt), text, given: false });
    }

    /// The hook's answer for `prompt`, its note given once: the same words sent from his phone carry none.
    pub fn answer(&mut self, prompt: &str) -> Value {
        let prompt = words(prompt);
        let Some(note) = self.0.iter_mut().find(|note| !note.given && note.prompt == prompt) else { return json!({}) };
        note.given = true;
        json!({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": note.text}})
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The prompts go again to a new process, which asks again.
    pub fn give_again(&mut self) {
        self.0.iter_mut().for_each(|note| note.given = false);
    }

    pub fn remove(&mut self, prompt_id: &str) {
        self.0.retain(|note| note.prompt_id != prompt_id);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// Takes the notes out of a prompt's pieces, with the text its hook will name it by. A command (`/name`) reaches no
/// hook and a prompt without text names nothing: both keep their notes.
pub fn take(content: &mut Vec<Value>) -> Option<(String, String)> {
    let is_note = |piece: &Value| piece["text"].as_str().is_some_and(|text| text.starts_with(MARKER));
    let joined = |pieces: Vec<&Value>| pieces.iter().filter_map(|piece| piece["text"].as_str()).collect::<Vec<_>>().join("\n");
    let note = joined(content.iter().filter(|piece| is_note(piece)).collect());
    let prompt = joined(content.iter().filter(|piece| !is_note(piece)).collect());
    if note.is_empty() || prompt.trim().is_empty() || prompt.trim_start().starts_with('/') {
        return None;
    }
    content.retain(|piece| !is_note(piece));
    Some((prompt, note))
}

/// The request without VCX's notes.
pub fn strip_recall(text: &str) -> &str {
    text.find(MARKER).map_or(text, |at| text[..at].trim())
}

fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "VCX note, not part of the request: This chat's project folder is /tmp/atlas: cd there before working on it.";

    fn piece(text: &str) -> Value {
        json!({"type": "text", "text": text})
    }

    fn noted(prompt: &str) -> Notes {
        let mut notes = Notes::default();
        notes.add("first", prompt, NOTE.to_owned());
        notes
    }

    #[test]
    fn takes_the_note_out_of_the_prompt_and_keeps_its_other_pieces() {
        let image = json!({"type": "image", "source": {}});
        let mut content = vec![piece("yes"), image.clone(), piece(NOTE)];

        let taken = take(&mut content);

        assert_eq!(taken, Some(("yes".to_owned(), NOTE.to_owned())));
        assert_eq!(content, [piece("yes"), image]);
    }

    #[test]
    fn hands_over_every_note_of_a_prompt_together() {
        let other = format!("{MARKER} Another note.");
        let mut content = vec![piece("yes"), piece(&other), piece(NOTE)];

        let taken = take(&mut content);

        assert_eq!(taken, Some(("yes".to_owned(), format!("{other}\n{NOTE}"))));
        assert_eq!(content, [piece("yes")]);
    }

    #[test]
    fn leaves_the_note_in_a_command_which_reaches_no_hook() {
        let mut content = vec![piece("/ck"), piece(NOTE)];

        let taken = take(&mut content);

        assert_eq!(taken, None);
        assert_eq!(content, [piece("/ck"), piece(NOTE)]);
    }

    #[test]
    fn gives_a_note_once_to_the_prompt_with_the_same_words() {
        let mut notes = noted("yes\ndo it ");

        let (other, first, second) = (notes.answer("yes"), notes.answer("yes\n do it"), notes.answer("yes do it"));

        assert_eq!(other, json!({}));
        assert_eq!(first["hookSpecificOutput"]["additionalContext"], NOTE);
        assert_eq!(second, json!({}));
    }

    #[test]
    fn gives_a_note_again_to_a_prompt_sent_to_a_new_process() {
        let mut notes = noted("yes");
        notes.answer("yes");

        notes.give_again();

        assert_eq!(notes.answer("yes")["hookSpecificOutput"]["additionalContext"], NOTE);
    }

    #[test]
    fn gives_nothing_for_a_prompt_he_took_back() {
        let mut notes = noted("yes");

        notes.remove("first");

        assert_eq!(notes.answer("yes"), json!({}));
    }

    #[test]
    fn reads_the_request_before_the_recall_note() {
        assert_eq!(strip_recall("fix fleet\n\nVCX note, not part of the request: past mistakes"), "fix fleet");
    }
}
