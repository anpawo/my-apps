//! The windows `--sessions` lists, read from the Fleet records the app writes (`<state>/fleet/<pid>.json`, the
//! Swift app's `FleetPresence` shape), so the list needs no running app.

use serde_json::Value;
use std::fs;
use std::path::Path;
use vcx_config::process::alive;

/// A window with no task label or goal is named by its prompt's first words, at most this long.
const NAME_CHARS: usize = 24;
const NAME_WORDS: usize = 3;
const UNNAMED: &str = "VCX session";
const PROVIDERS: [&str; 4] = ["claude", "codex", "qwen", "agy"];

#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub id: String,
    pub provider: String,
    pub state: String,
    pub cwd: String,
    pub name: String,
}

/// The windows of every app process still running, by id.
pub fn list(folder: &Path) -> Vec<Listed> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let Some(root) = fs::read(entry.path()).ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()) else { continue };
        let Some(pid) = root["pid"].as_i64().and_then(|pid| i32::try_from(pid).ok()) else { continue };
        if !alive(pid, root["startedAt"].as_u64()) {
            continue;
        }
        for session in root["sessions"].as_array().into_iter().flatten() {
            let text = |key: &str| session[key].as_str().unwrap_or_default().to_owned();
            found.push(Listed {
                id: text("sessionId"),
                provider: provider(session["threadId"].as_str()).to_owned(),
                state: session["state"].as_str().unwrap_or("?").to_owned(),
                cwd: text("cwd"),
                name: session["name"].as_str().map_or_else(|| name(session["context"].as_str(), None, session["prompt"].as_str()), str::to_owned),
            });
        }
    }
    found.sort_by(|a, b| a.id.cmp(&b.id));
    found
}

/// The provider a thread id names (`claude:…`); a Codex thread has no prefix.
pub fn provider(thread: Option<&str>) -> &'static str {
    let thread = thread.unwrap_or_default();
    PROVIDERS.iter().copied().find(|provider| thread.starts_with(&format!("{provider}:"))).unwrap_or("codex")
}

/// The window's one name, the same in its sidebar card, `--sessions`, `--send` and Fleet: its Fleet label's first
/// words, else its task goal's, else its prompt's first words that carry meaning.
pub fn name(context: Option<&str>, goal: Option<&str>, prompt: Option<&str>) -> String {
    let label = |text: Option<&str>| text.map(|text| words(text.split_whitespace(), usize::MAX)).filter(|name| !name.is_empty());
    label(context).or_else(|| label(goal)).or_else(|| prompt.map(|prompt| words(meaningful(prompt), NAME_CHARS)).filter(|name| !name.is_empty())).unwrap_or_else(|| UNNAMED.to_owned())
}

fn words<'a>(words: impl Iterator<Item = &'a str>, limit: usize) -> String {
    let mut name = String::new();
    for word in words.take(NAME_WORDS) {
        if !name.is_empty() && name.chars().count() + 1 + word.chars().count() > limit {
            break;
        }
        if !name.is_empty() {
            name.push(' ');
        }
        name.push_str(word);
    }
    name.trim_end_matches([',', ';', ':', '.']).to_owned()
}

/// The prompt's words less punctuation, short words and the little words of English and French, so
/// "dans m, c quoi les fichiers de clôtures par mail ?" names itself "fichiers clôtures mail", not "dans m, c".
fn meaningful(prompt: &str) -> impl Iterator<Item = &str> {
    prompt.split(|c: char| c.is_whitespace() || (c.is_ascii_punctuation() && !"-'/".contains(c))).filter(|word| {
        let lower = word.to_lowercase();
        let stem = lower.rsplit(['\'', '’']).next().unwrap_or_default();
        stem.chars().count() >= MEANINGFUL_CHARS && !STOP_WORDS.contains(&stem)
    })
}

const MEANINGFUL_CHARS: usize = 3;
const STOP_WORDS: &[&str] = &[
    "the", "and", "for", "with", "that", "this", "these", "those", "from", "into", "what", "why", "how", "when", "where", "who", "which", "can", "could", "should", "would",
    "you", "your", "are", "was", "were", "has", "have", "had", "not", "but", "all", "any", "its", "our", "out", "now", "just", "also", "then", "there", "here", "please",
    "does", "did", "will", "about", "make", "get", "see", "look", "let", "yes", "maybe", "probably", "still", "again", "very", "les", "des", "une", "dans", "pour", "par",
    "sur", "avec", "sans", "que", "qui", "quoi", "est", "sont", "pas", "plus", "mais", "donc", "car", "aussi", "ensuite", "encore", "probablement", "juste", "tout",
    "tous", "toutes", "cette", "ces", "mon", "mes", "ton", "tes", "son", "ses", "nos", "vos", "leur", "lui", "elle", "elles", "ils", "eux", "nous", "vous", "ete", "été",
    "sais", "fait", "faire", "peux", "veux", "faut", "comme", "quand", "alors", "bien",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_window_by_its_task_label_else_by_its_first_prompt() {
        assert_eq!(name(Some("Rust app slice four"), Some("Port the app"), Some("hello")), "Rust app slice");
        assert_eq!(name(None, None, Some("rebuild the whole thing in rust today")), "rebuild whole thing");
        assert_eq!(name(None, None, Some("internationalization considerations everywhere")), "internationalization");
        assert_eq!(name(Some(""), None, None), UNNAMED);
    }

    #[test]
    fn prefers_the_fleet_label_to_a_stale_task_goal_and_the_goal_to_the_prompt() {
        assert_eq!(name(Some("Student data"), Some("Fix Faustine hours, driving rules"), Some("x")), "Student data");
        assert_eq!(name(None, Some("Fix Faustine hours, driving rules"), Some("x")), "Fix Faustine hours");
    }

    #[test]
    fn names_an_unlabelled_window_by_the_words_of_its_prompt_that_carry_meaning() {
        assert_eq!(name(None, None, Some("dans m, c quoi les fichiers de clôtures par mail ?")), "fichiers clôtures mail");
        assert_eq!(name(None, None, Some("c'est probablement lui, la question est: je sais qu'il a ensuite ete prof, est ce que tu trouves ça ?")), "question prof trouves");
        assert_eq!(name(None, None, Some("ok ?")), UNNAMED);
    }

    #[test]
    fn reads_the_provider_from_the_thread_prefix() {
        assert_eq!([provider(Some("claude:x")), provider(Some("qwen:y")), provider(Some("agy:z")), provider(Some("019a")), provider(None)], ["claude", "qwen", "agy", "codex", "codex"]);
    }
}
