//! The tools a task refuses or allows (`--disallowedTools`, `--tools`), as a provider's permission hook asks them.

use super::text;
use std::path::Path;
use vcx_config::Json;

/// The flags a permission hook runs the `vcx-rust` binary with, followed by the names of tools.
pub const DENIED_FLAG: &str = "--check-denied-tools";
pub const ALLOWED_FLAG: &str = "--check-tools";
/// The names a web search or fetch goes by in the providers' hooks.
const WEB: [&str; 7] = ["web", "web.run", "webrun", "web_search", "web_search_preview", "web_fetch", "mcp__web__run"];
/// The names `--tools` gives them.
pub const WEB_TOOLS: [&str; 2] = ["WebSearch", "WebFetch"];
const SHELL: &str = "Bash";
/// What a shell may leave around a word of a command.
const CHAINING: &[char] = &[';', '|', '&', '(', ')', '$'];

/// Whether `restrictions` refuse what the hook's payload says is about to run.
pub fn denied(payload: &Json, restrictions: &str) -> bool {
    let tool = text(payload, "tool_name").unwrap_or_default();
    restrictions.split(',').filter(|rule| !rule.is_empty()).any(|rule| {
        let name = rule.split('(').next().unwrap_or_default();
        if tool.starts_with(name) && !rule.contains('(') {
            return true;
        }
        if tool != SHELL || name != SHELL {
            return false;
        }
        let Some(prefix) = rule.strip_prefix("Bash(").and_then(|rest| rest.strip_suffix(":*)")) else { return true };
        let command = payload.get("tool_input").and_then(|input| text(input, "command")).unwrap_or_default();
        let (Some(prefix), Some(words)) = (shell_words(prefix), nested_words(command)) else { return true };
        // Deny prefixes conservatively across shell wrappers and git options.
        let mut remaining = words.iter();
        !prefix.is_empty() && prefix.iter().all(|part| remaining.any(|word| Path::new(word).file_name().is_some_and(|name| name == part.as_str())))
    })
}

/// The tool the hook's payload names when `allowed` does not hold it.
pub fn refused<'a>(payload: &'a Json, allowed: &str) -> Option<&'a str> {
    let tool = text(payload, "tool_name").unwrap_or_default();
    let names: Vec<&str> = allowed.split(',').collect();
    let web = WEB.contains(&tool) && WEB_TOOLS.iter().any(|name| names.contains(name));
    (!names.contains(&tool) && !web).then_some(tool)
}

/// The words of a command, those of a command it quotes (`sh -c '…'`) among them.
fn nested_words(command: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    for word in shell_words(command)? {
        words.extend(shell_words(&word)?.iter().map(|part| part.trim_matches(CHAINING).to_owned()));
    }
    Some(words)
}

/// The words a shell would split `command` into; none when a quote or an escape is left open.
pub fn shell_words(command: &str) -> Option<Vec<String>> {
    let (mut words, mut word) = (Vec::new(), None::<String>);
    let mut quote = None;
    let mut characters = command.chars();
    while let Some(character) = characters.next() {
        match (quote, character) {
            (Some(open), _) if character == open => quote = None,
            (Some('"'), '\\') => {
                let next = characters.next()?;
                let kept = word.get_or_insert_default();
                if next != '"' && next != '\\' {
                    kept.push('\\');
                }
                kept.push(next);
            }
            (Some(_), _) => word.get_or_insert_default().push(character),
            (None, '\'' | '"') => {
                quote = Some(character);
                word.get_or_insert_default();
            }
            (None, '\\') => word.get_or_insert_default().push(characters.next()?),
            (None, ' ' | '\t' | '\r' | '\n') => words.extend(word.take()),
            (None, _) => word.get_or_insert_default().push(character),
        }
    }
    words.extend(word);
    quote.is_none().then_some(words)
}

/// One shell command that runs these words as they are.
pub fn shell_line<'a>(words: impl IntoIterator<Item = &'a str>) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);
    let quoted = |word: &str| if !word.is_empty() && word.chars().all(plain) { word.to_owned() } else { format!("'{}'", word.replace('\'', "'\"'\"'")) };
    words.into_iter().map(quoted).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::background::object;

    fn shell(command: &str) -> Json {
        object([("tool_name", "Bash".into()), ("tool_input", object([("command", command.into())]))])
    }

    #[test]
    fn a_refused_push_is_found_behind_shell_wrappers_and_git_options() {
        let refused = ["git push", "git -C /x push origin", "sh -c 'cd x && git push'", "/usr/bin/git push;", "(git push)", "echo 'open"];
        let allowed = ["git status", "echo push", "git pull"];

        assert_eq!(refused.map(|command| denied(&shell(command), "Bash(git push:*)")), [true; 6]);
        assert_eq!(allowed.map(|command| denied(&shell(command), "Bash(git push:*)")), [false; 3]);
    }

    #[test]
    fn a_whole_tool_is_refused_by_its_name() {
        let edit = object([("tool_name", "Edit".into())]);

        let verdicts = [denied(&edit, "Write,Edit"), denied(&edit, "Bash"), denied(&shell("ls"), "Bash"), denied(&shell("ls"), "Bash(*)"), denied(&edit, "")];

        assert_eq!(verdicts, [true, false, true, true, false]);
    }

    #[test]
    fn only_the_tools_a_sealed_task_names_are_allowed() {
        let tools = ["apply_patch", "web_search", "Bash"].map(|tool| object([("tool_name", tool.into())]));

        let refused: Vec<Option<&str>> = tools.iter().map(|payload| refused(payload, "Bash,WebSearch")).collect();

        assert_eq!(refused, [Some("apply_patch"), None, None]);
        assert_eq!(super::refused(&tools[1], "Bash"), Some("web_search"));
    }

    #[test]
    fn splits_and_joins_words_as_a_shell_does() {
        let words = shell_words(r#"a 'b c' "d \" \x" e\ f ''"#).unwrap();

        assert_eq!(words, ["a", "b c", "d \" \\x", "e f", ""]);
        assert_eq!(shell_line(["/a/b", "it's", "", "x,y"]), r#"/a/b 'it'"'"'s' '' x,y"#);
        assert_eq!(shell_words("a\\"), None);
    }
}
