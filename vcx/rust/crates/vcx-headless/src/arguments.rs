//! The words of a command line read as Python's `argparse` reads them, which the programs that call `vcx -p` were
//! written against: a long option may be shortened, `--x=y` and `-Cfolder` carry their value, and the prompt is one
//! run of words.

mod help;

use std::ops::Range;

pub struct Declared {
    pub names: Vec<&'static str>,
    pub takes: Takes,
    pub help: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Takes {
    Nothing,
    Text,
    OneOf(Vec<&'static str>),
    Number,
    /// Prints the help.
    Help,
}

pub struct Parser {
    pub program: &'static str,
    pub options: Vec<Declared>,
    /// What the words that are no option are.
    pub words: &'static str,
}

/// What was given: each option by its first name, in order.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Given {
    options: Vec<(&'static str, String)>,
    pub words: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Stop {
    Help(String),
    /// The usage and what is wrong, for stderr.
    Refused(String),
}

#[derive(Clone, Copy)]
enum Word<'a> {
    Plain,
    /// The first `--`.
    End,
    Option { declared: Option<&'a Declared>, name: &'a str, value: Option<&'a str> },
}

impl Given {
    pub fn all<'a>(&'a self, name: &'a str) -> impl DoubleEndedIterator<Item = &'a str> {
        self.options.iter().filter(move |(given, _)| *given == name).map(|(_, value)| value.as_str())
    }

    pub fn last(&self, name: &str) -> Option<String> {
        self.options.iter().rev().find(|(given, _)| *given == name).map(|(_, value)| value.clone())
    }

    pub fn has(&self, name: &str) -> bool {
        self.options.iter().any(|(given, _)| *given == name)
    }
}

impl Parser {
    pub fn read(&self, line: &[String]) -> Result<Given, Stop> {
        Reading { parser: self, line, words: self.sorted(line)?, given: Given::default(), prompted: false, extra: Vec::new() }.finish()
    }

    pub fn refuse(&self, problem: &str) -> Stop {
        Stop::Refused(format!("{}{}: error: {problem}\n", help::usage(self, help::columns()), self.program))
    }

    fn refuse_option(&self, declared: &Declared, problem: &str) -> Stop {
        self.refuse(&format!("argument {}: {problem}", declared.names.join("/")))
    }

    fn sorted<'a>(&'a self, line: &'a [String]) -> Result<Vec<Word<'a>>, Stop> {
        let mut ended = false;
        line.iter().map(|word| {
            if ended {
                return Ok(Word::Plain);
            }
            ended = word == "--";
            if ended { Ok(Word::End) } else { self.sort(word) }
        }).collect()
    }

    fn named(&self, name: &str) -> Option<&Declared> {
        self.options.iter().find(|declared| declared.names.contains(&name))
    }

    fn sort<'a>(&'a self, word: &'a str) -> Result<Word<'a>, Stop> {
        if !word.starts_with('-') {
            return Ok(Word::Plain);
        }
        if let Some(declared) = self.named(word) {
            return Ok(Word::Option { declared: Some(declared), name: word, value: None });
        }
        if word.len() == 1 {
            return Ok(Word::Plain);
        }
        let (start, value) = word.split_once('=').map_or((word, None), |(start, value)| (start, Some(value)));
        if let Some(declared) = self.named(start).filter(|_| value.is_some()) {
            return Ok(Word::Option { declared: Some(declared), name: start, value });
        }
        let found = if word.starts_with("--") { self.begun(start, value) } else { self.joined(word) };
        match found.as_slice() {
            [only] => Ok(*only),
            [] if negative_number(word) || word.contains(' ') => Ok(Word::Plain),
            [] => Ok(Word::Option { declared: None, name: word, value: None }),
            several => {
                let names: Vec<&str> = several.iter().filter_map(|option| if let Word::Option { name, .. } = option { Some(*name) } else { None }).collect();
                Err(self.refuse(&format!("ambiguous option: {word} could match {}", names.join(", "))))
            }
        }
    }

    fn names(&self) -> impl Iterator<Item = (&Declared, &'static str)> {
        self.options.iter().flat_map(|declared| declared.names.iter().map(move |name| (declared, *name)))
    }

    /// The long options `start` is the beginning of.
    fn begun<'a>(&'a self, start: &str, value: Option<&'a str>) -> Vec<Word<'a>> {
        self.names().filter(|(_, name)| name.starts_with(start)).map(|(declared, name)| Word::Option { declared: Some(declared), name, value }).collect()
    }

    /// `-Cfolder`: a short option and its value, or the next short ones.
    fn joined<'a>(&'a self, word: &'a str) -> Vec<Word<'a>> {
        let Some((at, _)) = word.char_indices().nth(2) else { return Vec::new() };
        self.names().filter(|(_, name)| *name == &word[..at]).map(|(declared, name)| Word::Option { declared: Some(declared), name, value: Some(&word[at..]) }).collect()
    }
}

/// `-5` or `-.5`, which is no option.
fn negative_number(word: &str) -> bool {
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    let number = word.strip_prefix('-').unwrap_or_default();
    match number.split_once('.') {
        Some((whole, part)) => digits(whole) && digits(part) && !part.is_empty(),
        None => digits(number) && !number.is_empty(),
    }
}

struct Reading<'a> {
    parser: &'a Parser,
    line: &'a [String],
    words: Vec<Word<'a>>,
    given: Given,
    /// The first run of plain words is the prompt; a later one belongs to nothing.
    prompted: bool,
    extra: Vec<&'a str>,
}

impl<'a> Reading<'a> {
    fn finish(mut self) -> Result<Given, Stop> {
        let mut at = 0;
        while at < self.words.len() {
            at = match self.words[at] {
                Word::Option { declared, name, value } => self.option(at, declared, name, value)?,
                _ => self.plain(at),
            };
        }
        if self.extra.is_empty() { Ok(self.given) } else { Err(self.parser.refuse(&format!("unrecognized arguments: {}", self.extra.join(" ")))) }
    }

    fn plain(&mut self, start: usize) -> usize {
        let run: Range<usize> = start..self.words[start..].iter().position(|word| matches!(word, Word::Option { .. })).map_or(self.words.len(), |length| start + length);
        if std::mem::replace(&mut self.prompted, true) {
            self.extra.extend(self.line[run.clone()].iter().map(String::as_str));
        } else {
            self.given.words.extend(run.clone().filter(|at| !matches!(self.words[*at], Word::End)).map(|at| self.line[at].clone()));
        }
        run.end
    }

    fn option(&mut self, at: usize, declared: Option<&'a Declared>, name: &'a str, value: Option<&'a str>) -> Result<usize, Stop> {
        let Some(mut declared) = declared else {
            self.extra.push(&self.line[at]);
            return Ok(at + 1);
        };
        let (mut value, mut switches) = (value, Vec::new());
        // `-pC folder`: each short switch hands the rest to the next.
        while let (Some(rest), Takes::Nothing | Takes::Help) = (value, &declared.takes) {
            let next = rest.chars().next().filter(|_| !name.starts_with("--")).and_then(|letter| self.parser.named(&format!("-{letter}")).map(|next| (next, letter.len_utf8())));
            let Some((next, length)) = next else {
                return Err(self.parser.refuse_option(declared, &format!("ignored explicit argument {}", quoted(rest))));
            };
            switches.push(std::mem::replace(&mut declared, next));
            value = Some(&rest[length..]).filter(|rest| !rest.is_empty());
        }
        for switch in switches {
            self.take(switch, "")?;
        }
        if matches!(declared.takes, Takes::Nothing | Takes::Help) {
            return self.take(declared, "").map(|()| at + 1);
        }
        if let Some(value) = value {
            return self.take(declared, value).map(|()| at + 1);
        }
        match self.words.get(at + 1) {
            Some(Word::Plain) => self.take(declared, &self.line[at + 1]).map(|()| at + 2),
            _ => Err(self.parser.refuse_option(declared, "expected one argument")),
        }
    }

    fn take(&mut self, declared: &'a Declared, value: &str) -> Result<(), Stop> {
        let problem = match &declared.takes {
            Takes::Help => return Err(Stop::Help(help::page(self.parser, help::columns()))),
            Takes::OneOf(choices) if !choices.contains(&value) => {
                format!("invalid choice: {} (choose from {})", quoted(value), choices.iter().map(|choice| quoted(choice)).collect::<Vec<_>>().join(", "))
            }
            Takes::Number if number(value).is_none() => format!("invalid int value: {}", quoted(value)),
            _ => {
                self.given.options.push((declared.names[0], value.to_owned()));
                return Ok(());
            }
        };
        Err(self.parser.refuse_option(declared, &problem))
    }
}

/// A whole number, with the blanks and the underscores between digits Python takes.
pub fn number(text: &str) -> Option<i64> {
    let text = text.trim();
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    let written = digits.split('_').all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    let bound = if text.starts_with('-') { i64::MIN } else { i64::MAX };
    written.then(|| text.replace('_', "").parse().unwrap_or(bound))
}

/// `text` as Python's `repr` shows it.
fn quoted(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut shown = String::from(quote);
    for character in text.chars() {
        match character {
            '\n' => shown.push_str("\\n"),
            '\r' => shown.push_str("\\r"),
            '\t' => shown.push_str("\\t"),
            '\\' => shown.push_str("\\\\"),
            _ if character == quote => shown.extend(['\\', quote]),
            _ if character.is_control() => shown.push_str(&format!("\\x{:02x}", u32::from(character))),
            _ => shown.push(character),
        }
    }
    shown.push(quote);
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declared(names: &[&'static str], takes: Takes) -> Declared {
        Declared { names: names.to_vec(), takes, help: None }
    }

    fn parser() -> Parser {
        let options = vec![
            declared(&["-h", "--help"], Takes::Help),
            declared(&["-p", "--print"], Takes::Nothing),
            declared(&["--cwd", "-C"], Takes::Text),
            declared(&["--session-id"], Takes::Text),
            declared(&["--session-id-format"], Takes::OneOf(vec!["native", "uuid"])),
            declared(&["--most"], Takes::Number),
        ];
        Parser { program: "run", options, words: "prompt" }
    }

    fn read(line: &[&str]) -> Result<Given, Stop> {
        parser().read(&line.iter().map(|word| word.to_string()).collect::<Vec<_>>())
    }

    fn refused(line: &[&str]) -> String {
        let Err(Stop::Refused(text)) = read(line) else { panic!("{line:?} was taken") };
        text.lines().last().unwrap().to_owned()
    }

    #[test]
    fn reads_an_option_and_its_value_in_every_spelling() {
        let spellings: [&[&str]; 7] = [&["--cwd", "/a"], &["--cwd=/a"], &["--cw", "/a"], &["--c=/a"], &["-C", "/a"], &["-C/a"], &["-pC", "/a"]];

        let folders = spellings.map(|line| read(line).unwrap().last("--cwd"));

        assert_eq!(folders, [const { "/a" }; 7].map(|folder| Some(folder.to_owned())));
        assert!(read(&["-pC/a"]).unwrap().has("-p"));
    }

    #[test]
    fn the_first_run_of_words_is_the_prompt_and_a_later_one_belongs_to_nothing() {
        let prompts: [&[&str]; 5] = [&["-p", "a", "b"], &["a", "b", "-p"], &["-p", "--", "a", "b"], &["-5", "a b"], &["- x", "-", ""]];

        let words = prompts.map(|line| read(line).unwrap().words);

        assert_eq!(words, [vec!["a", "b"], vec!["a", "b"], vec!["a", "b"], vec!["-5", "a b"], vec!["- x", "-", ""]]);
        assert_eq!(refused(&["a", "-p", "b", "--none"]), "run: error: unrecognized arguments: b --none");
        assert_eq!(read(&["-p", "--", "--", "-p"]).unwrap().words, ["--", "-p"]);
    }

    #[test]
    fn refuses_what_argparse_refuses_in_its_words() {
        let problems = [
            refused(&["--session-id-format", "it's"]), refused(&["--session", "x"]), refused(&["--most", "two"]), refused(&["--cwd", "-p"]),
            refused(&["--print=1"]), refused(&["-px"]),
        ];

        assert_eq!(problems, [
            "run: error: argument --session-id-format: invalid choice: \"it's\" (choose from 'native', 'uuid')",
            "run: error: ambiguous option: --session could match --session-id, --session-id-format",
            "run: error: argument --most: invalid int value: 'two'",
            "run: error: argument --cwd/-C: expected one argument",
            "run: error: argument -p/--print: ignored explicit argument '1'",
            "run: error: argument -p/--print: ignored explicit argument 'x'",
        ]);
    }

    #[test]
    fn a_whole_number_is_read_as_python_reads_one() {
        let numbers = ["12", " +1_000 ", "-3", "", "1__0", "1.5", "99999999999999999999"].map(number);

        assert_eq!(numbers, [Some(12), Some(1000), Some(-3), None, None, None, Some(i64::MAX)]);
    }
}
