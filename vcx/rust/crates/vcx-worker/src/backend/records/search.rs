//! The `/resume` search over every saved conversation, held in memory so each key he types filters at once: a
//! conversation matches when each word of the query is in its title or in the start of one of his prompts or of the
//! answers that ended his turns, accents and case aside. Title matches come first, then the others with the line that
//! matched; each newest first.

use crate::records::RECENT_LIMIT;
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

/// How much of the matching prompt a row shows, and how far before the word it starts.
const SNIPPET_CHARS: usize = 90;
const SNIPPET_LEAD_CHARS: usize = 30;
const ELLIPSIS: &str = "…";

/// One conversation `/resume` can find, folded once when the list loads.
pub(in crate::backend) struct Findable {
    pub id: String,
    title: String,
    backend: Value,
    prompts: Vec<String>,
    folded_title: String,
    folded_prompts: Vec<String>,
}

impl Findable {
    pub fn new(id: String, title: String, backend: Value, prompts: &str) -> Self {
        let prompts: Vec<String> = prompts.lines().map(str::to_owned).collect();
        Self { folded_title: fold(&title), folded_prompts: prompts.iter().map(|prompt| fold(prompt)).collect(), id, title, backend, prompts }
    }

    fn row(&self, detail: Option<String>) -> Value {
        let mut row = json!({"id": self.id, "title": self.title, "backendID": self.backend});
        if let Some(detail) = detail {
            row["detail"] = json!(detail);
        }
        row
    }

    fn holds(&self, word: &str) -> bool {
        self.folded_title.contains(word) || self.folded_prompts.iter().any(|prompt| prompt.contains(word))
    }

    /// The prompt holding the first word the title lacks, cut around it.
    fn snippet(&self, words: &[String]) -> Option<String> {
        let word = words.iter().find(|word| !self.folded_title.contains(word.as_str()))?;
        let (line, folded) = self.prompts.iter().zip(&self.folded_prompts).find(|(_, folded)| folded.contains(word.as_str()))?;
        let at = folded[..folded.find(word.as_str())?].chars().count();
        let start = at.saturating_sub(SNIPPET_LEAD_CHARS);
        let shown: String = line.chars().skip(start).take(SNIPPET_CHARS).collect();
        let more = line.chars().count() > start + SNIPPET_CHARS;
        Some(format!("{}{shown}{}", if start > 0 { ELLIPSIS } else { "" }, if more { ELLIPSIS } else { "" }))
    }
}

/// The rows `/resume` lists for `query` among `findable` (newest first), skipping the ones `open` holds.
pub(in crate::backend) fn find(findable: &[Findable], query: &str, open: impl Fn(&str) -> bool) -> Vec<Value> {
    let words: Vec<String> = fold(query).split_whitespace().map(str::to_owned).collect();
    let titled = |entry: &Findable| words.iter().all(|word| entry.folded_title.contains(word.as_str()));
    let by_title = findable.iter().filter(|entry| titled(entry)).map(|entry| (entry, None));
    let by_prompt = findable.iter().filter(|entry| !titled(entry) && words.iter().all(|word| entry.holds(word))).map(|entry| (entry, entry.snippet(&words)));
    by_title.chain(by_prompt).filter(|(entry, _)| !open(&entry.id)).take(RECENT_LIMIT).map(|(entry, detail)| entry.row(detail)).collect()
}

/// Lower case without accents, one character for each one of `text`, so a match's place is the same in both.
fn fold(text: &str) -> String {
    text.chars().map(|character| {
        let base = character.nfd().next().unwrap_or(character);
        base.to_lowercase().next().unwrap_or(base)
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, title: &str, prompts: &str) -> Findable {
        Findable::new(id.into(), title.into(), Value::Null, prompts)
    }

    fn ids(rows: &[Value]) -> Vec<&str> {
        rows.iter().map(|row| row["id"].as_str().unwrap()).collect()
    }

    #[test]
    fn finds_words_in_any_order_without_accents_or_case() {
        let findable = [entry("a", "Élèves filters", ""), entry("b", "Other", "")];

        let rows = find(&findable, "FILTERS eleves", |_| false);

        assert_eq!(ids(&rows), ["a"]);
    }

    #[test]
    fn lists_title_matches_before_prompt_matches_with_the_prompt_that_matched() {
        let long = format!("{} reopen the tesla session please", "x".repeat(40));
        let findable = [entry("prompt", "Roadster cutaways", &format!("first line\n{long}")), entry("title", "Tesla session", "")];

        let rows = find(&findable, "tesla", |_| false);

        assert_eq!(ids(&rows), ["title", "prompt"]);
        assert_eq!(rows[1]["detail"], json!(format!("…{} reopen the tesla session please", "x".repeat(18))));
        assert_eq!(rows[0].get("detail"), None);
    }

    #[test]
    fn skips_the_conversations_a_window_holds() {
        let findable = [entry("open", "tesla", ""), entry("closed", "tesla", "")];

        let rows = find(&findable, "tesla", |id| id == "open");

        assert_eq!(ids(&rows), ["closed"]);
    }
}
