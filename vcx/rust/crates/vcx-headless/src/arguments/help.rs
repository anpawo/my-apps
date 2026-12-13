//! The usage and the help, laid out as `argparse` lays them out.

use super::{Declared, Parser, Takes};

const PREFIX: &str = "usage: ";
const DEFAULT_COLUMNS: usize = 80;
const MARGIN: usize = 2;
const INDENT: usize = 2;
/// Where the text of an option starts, and the least room it keeps on a narrow terminal.
const HELP_AT: usize = 24;
const HELP_ROOM: usize = 20;
const NARROWEST_HELP: usize = 11;

/// `$COLUMNS`, else the terminal's.
pub fn columns() -> usize {
    let asked = std::env::var("COLUMNS").ok().and_then(|text| text.trim().parse().ok()).filter(|columns| *columns > 0);
    asked.or_else(terminal).unwrap_or(DEFAULT_COLUMNS)
}

fn terminal() -> Option<usize> {
    // SAFETY: `winsize` is plain integers, filled by the call when stdout is a terminal.
    let (answered, size) = unsafe {
        let mut size: libc::winsize = std::mem::zeroed();
        (libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut size), size)
    };
    (answered == 0 && size.ws_col > 0).then_some(size.ws_col.into())
}

impl Declared {
    /// `NAME`, `{a,b}`, or nothing for a switch.
    fn value(&self) -> String {
        match &self.takes {
            Takes::Nothing | Takes::Help => String::new(),
            Takes::OneOf(choices) => format!(" {{{}}}", choices.join(",")),
            Takes::Text | Takes::Number => {
                let long = self.names.iter().find_map(|name| name.strip_prefix("--")).unwrap_or(self.names[0]);
                format!(" {}", long.replace('-', "_").to_uppercase())
            }
        }
    }
}

pub fn usage(parser: &Parser, columns: usize) -> String {
    let width = columns.saturating_sub(MARGIN);
    let options: Vec<String> = parser.options.iter().map(|option| format!("[{}{}]", option.names[0], option.value())).collect();
    let words = format!("[{} ...]", parser.words);
    let line = format!("{PREFIX}{} {} {words}", parser.program, options.join(" "));
    if line.chars().count() <= width {
        return line + "\n";
    }
    let indent = " ".repeat(PREFIX.len() + parser.program.len() + 1);
    let mut lines = wrapped(options.iter().map(String::as_str), width.saturating_sub(indent.len()));
    lines.push(words);
    format!("{PREFIX}{} {}\n", parser.program, lines.join(&format!("\n{indent}")))
}

pub fn page(parser: &Parser, columns: usize) -> String {
    let width = columns.saturating_sub(MARGIN);
    let mut page = format!("{}\npositional arguments:\n{:INDENT$}{}\n\noptional arguments:\n", usage(parser, columns), "", parser.words);
    let at = HELP_AT.min(width.saturating_sub(HELP_ROOM).max(INDENT * 2));
    for option in &parser.options {
        let names = option.names.iter().map(|name| format!("{name}{}", option.value())).collect::<Vec<_>>().join(", ");
        let help = option.help.as_deref().map(|help| wrapped(help.split(' '), width.saturating_sub(at).max(NARROWEST_HELP))).unwrap_or_default();
        let room = at - INDENT * 2;
        let short = !help.is_empty() && names.len() <= room;
        page.push_str(&if short { format!("{:INDENT$}{names:room$}{:INDENT$}", "", "") } else { format!("{:INDENT$}{names}\n", "") });
        for (index, line) in help.iter().enumerate() {
            let indent = if short && index == 0 { 0 } else { at };
            page.push_str(&format!("{:indent$}{line}\n", ""));
        }
    }
    page
}

/// `parts` on as few lines as they fit, each at most `width` long unless one part alone is longer.
fn wrapped<'a>(parts: impl IntoIterator<Item = &'a str>, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for part in parts {
        match lines.last_mut().filter(|line| line.len() + 1 + part.len() <= width) {
            Some(line) => line.extend([" ", part]),
            None => lines.push(part.to_owned()),
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parser() -> Parser {
        let option = |names: &[&'static str], takes, help: Option<&str>| Declared { names: names.to_vec(), takes, help: help.map(str::to_owned) };
        let options = vec![
            option(&["-h", "--help"], Takes::Help, Some("show this help message and exit")),
            option(&["--cwd", "-C"], Takes::Text, None),
            option(&["--format"], Takes::OneOf(vec!["text", "json"]), None),
        ];
        Parser { program: "vcx -p", options, words: "prompt" }
    }

    #[test]
    fn folds_the_usage_and_the_help_at_the_terminals_width() {
        let (wide, narrow) = (page(&parser(), 80), page(&parser(), 30));

        assert_eq!(wide, "usage: vcx -p [-h] [--cwd CWD] [--format {text,json}] [prompt ...]\n\npositional arguments:\n  prompt\n\noptional arguments:\n  -h, --help            show this help message and exit\n  --cwd CWD, -C CWD\n  --format {text,json}\n");
        assert_eq!(narrow, "usage: vcx -p [-h]\n              [--cwd CWD]\n              [--format {text,json}]\n              [prompt ...]\n\npositional arguments:\n  prompt\n\noptional arguments:\n  -h, --help\n        show this help\n        message and exit\n  --cwd CWD, -C CWD\n  --format {text,json}\n");
    }
}
