//! JSON as Python's `json` module reads and writes it, for the files and rows VCX's Python wrote and those written
//! beside them: the same text comes out of the same text in.

use super::{Json, Number, Parser, Style, Text};

/// Python stops near its recursion limit of 1000.
pub(super) const MAX_DEPTH: usize = 900;

impl Json {
    /// As `json.loads`: a key given twice keeps its first place and last value, a number its value only, `NaN` and
    /// `Infinity` are numbers, and half of a surrogate pair is kept (it reads as U+FFFD and is written back as it was).
    pub fn loads(bytes: &[u8]) -> Result<Json, String> {
        let text = std::str::from_utf8(bytes).map_err(|_| "The text is not UTF-8.".to_owned())?;
        let mut parser = Parser { text, at: 0, spaced: None, escaped_slash: false, python: true };
        let value = parser.value(0)?;
        parser.blank();
        if parser.at == text.len() { Ok(value) } else { parser.fail("Unexpected text") }
    }

    /// As `json.dumps`: ASCII only.
    pub fn dumps(&self) -> String {
        self.write(Style::Python)
    }

    /// As `json.dumps(value, ensure_ascii=False)` encoded in UTF-8, which half of a surrogate pair cannot be.
    pub fn dumps_unicode(&self) -> Result<String, String> {
        if self.broken() { Err("The text holds half of a surrogate pair.".into()) } else { Ok(self.write(Style::PythonUnicode)) }
    }

    fn broken(&self) -> bool {
        match self {
            Json::String(text) => text.raw.is_some(),
            Json::Array(items) => items.iter().any(Json::broken),
            Json::Object(entries) => entries.iter().any(|(key, value)| key.raw.is_some() || value.broken()),
            _ => false,
        }
    }

    /// As Python's `bool(value)`.
    pub fn truthy(&self) -> bool {
        match self {
            Json::Null => false,
            Json::Bool(value) => *value,
            Json::Number(number) => number.as_f64() != 0.0,
            Json::String(text) => !text.value.is_empty(),
            Json::Array(items) => !items.is_empty(),
            Json::Object(entries) => !entries.is_empty(),
        }
    }
}

impl Parser<'_> {
    pub(super) fn constant(&mut self) -> Result<Json, String> {
        let known = [("NaN", f64::NAN), ("Infinity", f64::INFINITY), ("-Infinity", f64::NEG_INFINITY)];
        let Some((word, value)) = known.into_iter().find(|(word, _)| self.text[self.at..].starts_with(word)) else { return self.fail("Unknown word") };
        self.at += word.len();
        Ok(Json::Number(Number::Float(value)))
    }

    /// Whether the surrogate just read is the first of a whole pair.
    pub(super) fn completes(&self, unit: u32) -> bool {
        let next = self.text[self.at..].strip_prefix("\\u").and_then(|rest| rest.get(..4)).and_then(|digits| u32::from_str_radix(digits, 16).ok());
        unit < 0xDC00 && next.is_some_and(|low| (0xDC00..0xE000).contains(&low))
    }
}

/// An integer keeps all its digits, whatever its size.
pub(super) fn number(text: &str) -> Number {
    if text.contains(['.', 'e', 'E']) {
        return Number::Float(text.parse().unwrap_or(f64::NAN));
    }
    text.parse().map_or_else(|_| Number::Raw(text.to_owned()), Number::Int)
}

/// The text `json.dumps` writes for a string whose surrogates do not all pair; none for any other string.
pub(super) fn broken_text(raw: &str, value: &str) -> Option<String> {
    // Only a lone escape, or U+FFFD itself, leaves this character in the value.
    if !value.contains(char::REPLACEMENT_CHARACTER) {
        return None;
    }
    let mut units = Vec::new();
    let mut rest = raw;
    while let Some(character) = rest.chars().next() {
        rest = &rest[character.len_utf8()..];
        if character != '\\' {
            units.extend(character.encode_utf16(&mut [0; 2]).iter());
            continue;
        }
        let escape = rest.chars().next()?;
        rest = &rest[1..];
        units.push(match escape {
            'u' => {
                let unit = u16::from_str_radix(&rest[..4], 16).ok()?;
                rest = &rest[4..];
                unit
            }
            'b' => 8,
            'f' => 12,
            'n' => 10,
            'r' => 13,
            't' => 9,
            other => other as u16,
        });
    }
    let decoded: Vec<Result<char, u16>> = char::decode_utf16(units).map(|unit| unit.map_err(|error| error.unpaired_surrogate())).collect();
    if decoded.iter().all(Result::is_ok) {
        return None;
    }
    let written = |unit: &Result<char, u16>| match unit {
        Ok(character) => {
            let quoted = Json::String(Text::new(character.to_string())).write(Style::Python);
            quoted[1..quoted.len() - 1].to_owned()
        }
        Err(unit) => format!("\\u{unit:04x}"),
    };
    Some(decoded.iter().map(written).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rewritten(text: &str) -> String {
        Json::loads(text.as_bytes()).unwrap().dumps()
    }

    #[test]
    fn writes_what_python_writes_for_the_text_it_read() {
        let cases = [
            (r#"{"b":"x\/y é","a":[1,2.50,-0,1e+16,1E5,-0.0]}"#, r#"{"b": "x/y \u00e9", "a": [1, 2.5, 0, 1e+16, 100000.0, -0.0]}"#),
            (r#"{"a":1,"b":2,"a":3}"#, r#"{"a": 3, "b": 2}"#),
            ("[123456789012345678901234567890, 1e999, NaN, -Infinity]", "[123456789012345678901234567890, Infinity, NaN, -Infinity]"),
            ("\"\u{7f}\u{1f680}\\u0041\"", r#""\u007f\ud83d\ude80A""#),
        ];

        for (read, written) in cases {
            assert_eq!(rewritten(read), written);
        }
    }

    #[test]
    fn keeps_half_of_a_surrogate_pair_that_unicode_text_cannot_hold() {
        let text = "\"é\\n\\ud83d x \\ude00\\ud83d\\ude80\"";

        let read = Json::loads(text.as_bytes()).unwrap();

        assert_eq!(read.dumps(), r#""\u00e9\n\ud83d x \ude00\ud83d\ude80""#);
        assert_eq!(read.as_str(), Some("é\n\u{fffd} x \u{fffd}\u{1f680}"));
        assert!(read.dumps_unicode().is_err());
    }

    #[test]
    fn a_replacement_character_is_no_half_pair() {
        let read = Json::loads("\"\u{fffd}\"".as_bytes()).unwrap();

        assert_eq!((read.dumps(), read.dumps_unicode().unwrap()), (r#""\ufffd""#.to_owned(), "\"\u{fffd}\"".to_owned()));
    }

    #[test]
    fn writes_unicode_text_with_only_the_escapes_it_needs() {
        let read = Json::loads(r#"{"k":"\u00e9\u2028\u007f\u0001\"\\ \ud83d\ude80","n":1.0}"#.as_bytes()).unwrap();

        assert_eq!(read.dumps_unicode().unwrap(), "{\"k\": \"é\u{2028}\u{7f}\\u0001\\\"\\\\ \u{1f680}\", \"n\": 1.0}");
    }

    #[test]
    fn refuses_what_python_refuses() {
        for text in ["", "{", "[1,]", "01", "{} x", "nan", "\"a\u{1}\"", "{'a':1}", "-", "1."] {
            assert!(Json::loads(text.as_bytes()).is_err(), "{text}");
        }
    }

    #[test]
    fn reads_the_depth_python_reads_and_no_more() {
        let nested = |depth: usize| "[".repeat(depth) + &"]".repeat(depth);

        assert!(Json::loads(nested(MAX_DEPTH).as_bytes()).is_ok());
        assert!(Json::loads(nested(MAX_DEPTH + 2).as_bytes()).is_err());
    }
}
