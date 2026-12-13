//! JSON as Python's `json` reads and writes it, for the runs other programs read (`vcx -p`): the last of two equal
//! keys wins, half a surrogate pair passes through, a number is written the way Python prints it, and an error says
//! what `json.loads` says.

use super::{Json, Number, Style, Text, escape};
use std::fmt::Write as _;

const MAX_DEPTH: usize = 512;
const TOO_DEEP: &str = "maximum recursion depth exceeded while decoding a JSON object from a unicode string";
const HIGH: std::ops::Range<u32> = 0xD800..0xDC00;
const LOW: std::ops::Range<u32> = 0xDC00..0xE000;
const HEX_DIGITS: usize = 4;
const WORDS: [(&str, fn() -> Json); 6] = [
    ("null", || Json::Null),
    ("true", || Json::Bool(true)),
    ("false", || Json::Bool(false)),
    ("NaN", || Json::Number(Number::Raw("NaN".into()))),
    ("Infinity", || Json::Number(Number::Raw("Infinity".into()))),
    ("-Infinity", || Json::Number(Number::Raw("-Infinity".into()))),
];

impl Json {
    pub fn loads(text: &str) -> Result<Json, String> {
        let mut reader = Reader { text, at: 0 };
        if text.starts_with('\u{feff}') {
            return reader.fail("Unexpected UTF-8 BOM (decode using utf-8-sig)", 0);
        }
        reader.blank();
        let value = reader.value(0)?;
        reader.blank();
        if reader.at == text.len() { Ok(value) } else { reader.fail("Extra data", reader.at) }
    }

    pub fn loads_bytes(bytes: &[u8]) -> Result<Json, String> {
        Json::loads(decoded(bytes.strip_prefix("\u{feff}".as_bytes()).unwrap_or(bytes))?)
    }

    pub fn dumps(&self) -> String {
        self.write(Style::Python)
    }
}

/// `bytes` as text, or what Python says of bytes that are no UTF-8.
pub fn decoded(bytes: &[u8]) -> Result<&str, String> {
    const CONTINUATION: std::ops::Range<u8> = 0x80..0xC2;
    const PAST_LEADS: u8 = 0xF5;
    std::str::from_utf8(bytes).map_err(|error| {
        let at = error.valid_up_to();
        let first = bytes[at];
        let length = error.error_len().unwrap_or(bytes.len() - at);
        let reason = match error.error_len() {
            None => "unexpected end of data",
            Some(_) if CONTINUATION.contains(&first) || first >= PAST_LEADS => "invalid start byte",
            Some(_) => "invalid continuation byte",
        };
        match length {
            1 => format!("'utf-8' codec can't decode byte 0x{first:02x} in position {at}: {reason}"),
            _ => format!("'utf-8' codec can't decode bytes in position {at}-{}: {reason}", at + length - 1),
        }
    })
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn blank(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    /// Python counts characters, and its columns start after the last line break.
    fn fail<T>(&self, what: &str, at: usize) -> Result<T, String> {
        let before = &self.text[..at];
        let line = before.matches('\n').count() + 1;
        let column = before.rsplit('\n').next().unwrap_or_default().chars().count() + 1;
        Err(format!("{what}: line {line} column {column} (char {})", before.chars().count()))
    }

    fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > MAX_DEPTH {
            return Err(TOO_DEEP.to_owned());
        }
        let rest = &self.text[self.at..];
        if let Some((word, value)) = WORDS.iter().find(|(word, _)| rest.starts_with(word)) {
            self.at += word.len();
            return Ok(value());
        }
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => self.string().map(Json::String),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => self.fail("Expecting value", self.at),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, String> {
        self.at += 1;
        let mut entries: Vec<(Text, Json)> = Vec::new();
        self.blank();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(Json::Object(entries));
        }
        loop {
            if self.peek() != Some(b'"') {
                return self.fail("Expecting property name enclosed in double quotes", self.at);
            }
            let key = self.string()?;
            self.blank();
            if self.peek() != Some(b':') {
                return self.fail("Expecting ':' delimiter", self.at);
            }
            self.at += 1;
            self.blank();
            let value = self.value(depth + 1)?;
            match entries.iter_mut().find(|(name, _)| *name == key) {
                Some((_, slot)) => *slot = value,
                None => entries.push((key, value)),
            }
            if !self.another(b'}')? {
                return Ok(Json::Object(entries));
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Json, String> {
        self.at += 1;
        let mut items = Vec::new();
        self.blank();
        if self.peek() == Some(b']') {
            self.at += 1;
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            if !self.another(b']')? {
                return Ok(Json::Array(items));
            }
        }
    }

    /// Whether a comma follows, the reader left on what comes after it, or `end`.
    fn another(&mut self, end: u8) -> Result<bool, String> {
        self.blank();
        let next = self.peek();
        if next != Some(b',') && next != Some(end) {
            return self.fail("Expecting ',' delimiter", self.at);
        }
        self.at += 1;
        if next == Some(b',') {
            self.blank();
        }
        Ok(next == Some(b','))
    }

    fn digits(&self, from: usize) -> usize {
        self.text.as_bytes().iter().skip(from).take_while(|byte| byte.is_ascii_digit()).count()
    }

    fn number(&mut self) -> Result<Json, String> {
        let (bytes, start) = (self.text.as_bytes(), self.at);
        let mut end = start + usize::from(bytes[start] == b'-');
        end += match bytes.get(end) {
            Some(b'0') => 1,
            Some(b'1'..=b'9') => self.digits(end),
            _ => return self.fail("Expecting value", start),
        };
        let whole = end;
        if bytes.get(end) == Some(&b'.') && self.digits(end + 1) > 0 {
            end += 1 + self.digits(end + 1);
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let signed = end + 1 + usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
            if self.digits(signed) > 0 {
                end = signed + self.digits(signed);
            }
        }
        self.at = end;
        let text = &self.text[start..end];
        Ok(Json::Number(if end > whole {
            match text.parse::<f64>() {
                Ok(value) if value.is_finite() => Number::Float(value),
                Ok(value) if value < 0.0 => Number::Raw("-Infinity".into()),
                _ => Number::Raw("Infinity".into()),
            }
        } else {
            text.parse().map_or_else(|_| Number::Raw(text.to_owned()), Number::Int)
        }))
    }

    fn string(&mut self) -> Result<Text, String> {
        let opening = self.at;
        self.at += 1;
        let (mut value, mut plain) = (String::new(), self.at);
        // Where in `value` a half pair stands, which a Rust string cannot hold.
        let mut halves: Vec<(usize, u32)> = Vec::new();
        loop {
            match self.peek() {
                None => return self.fail("Unterminated string starting at", opening),
                Some(b'"') => {
                    value.push_str(&self.text[plain..self.at]);
                    self.at += 1;
                    let raw = (!halves.is_empty()).then(|| with_halves(&value, &halves));
                    return Ok(Text { value, raw });
                }
                Some(byte) if byte < b' ' => return self.fail("Invalid control character at", self.at),
                Some(b'\\') => {
                    value.push_str(&self.text[plain..self.at]);
                    let code = self.escaped(opening)?;
                    if char::from_u32(code).is_none() {
                        halves.push((value.len(), code));
                    }
                    value.push(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER));
                    plain = self.at;
                }
                Some(_) => self.at += 1,
            }
        }
    }

    fn escaped(&mut self, opening: usize) -> Result<u32, String> {
        let slash = self.at;
        let plain = match self.text.as_bytes().get(slash + 1) {
            None => return self.fail("Unterminated string starting at", opening),
            Some(b'u') => return self.paired(slash),
            Some(letter @ (b'"' | b'\\' | b'/')) => char::from(*letter),
            Some(b'b') => '\u{8}',
            Some(b'f') => '\u{c}',
            Some(b'n') => '\n',
            Some(b'r') => '\r',
            Some(b't') => '\t',
            _ => return self.fail("Invalid \\escape: ", slash),
        };
        self.at += 2;
        Ok(plain.into())
    }

    /// The character of the `\u` at `slash` and of the one after it when the two are a pair.
    fn paired(&mut self, slash: usize) -> Result<u32, String> {
        let high = self.unit(slash)?;
        let after = self.at;
        if !HIGH.contains(&high) || !self.text[after..].starts_with("\\u") || after + 2 + HEX_DIGITS >= self.text.len() {
            return Ok(high);
        }
        let low = self.unit(after)?;
        if LOW.contains(&low) {
            return Ok(0x10000 + ((high - HIGH.start) << 10) + (low - LOW.start));
        }
        self.at = after;
        Ok(high)
    }

    /// The four digits after the `\u` at `slash`, the reader left after them.
    fn unit(&mut self, slash: usize) -> Result<u32, String> {
        let (digits, end) = (slash + 2, slash + 2 + HEX_DIGITS);
        let written = self.text.as_bytes().get(digits..end).filter(|written| end < self.text.len() && written.iter().all(u8::is_ascii_hexdigit));
        let Some(written) = written else { return self.fail("Invalid \\uXXXX escape", slash + 1) };
        self.at = end;
        Ok(written.iter().fold(0, |unit, digit| unit * 16 + char::from(*digit).to_digit(16).unwrap_or_default()))
    }
}

/// `value` as Python escapes it, each stand-in of `halves` written as the half it stands for.
fn with_halves(value: &str, halves: &[(usize, u32)]) -> String {
    let (mut out, mut from) = (String::new(), 0);
    for (at, half) in halves {
        escape(&mut out, &value[from..*at], Style::Python);
        let _ = write!(out, "\\u{half:04x}");
        from = at + char::REPLACEMENT_CHARACTER.len_utf8();
    }
    escape(&mut out, &value[from..], Style::Python);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_what_it_reads_as_python_prints_it() {
        let read = ["{\"b\":1,\"a\":[1.50,1e3,-0,12345678901234567890],\"b\":\"x\\/y\\u00E9é\"}", "\"cut \\ud83d end \\ud83d\\ude80\"", " [NaN, -Infinity, 1E400, 1E-7] "];

        let written = read.map(|text| Json::loads(text).unwrap().dumps());

        assert_eq!(written, ["{\"b\": \"x/y\\u00e9\\u00e9\", \"a\": [1.5, 1000.0, 0, 12345678901234567890]}", "\"cut \\ud83d end \\ud83d\\ude80\"", "[NaN, -Infinity, Infinity, 1e-07]"]);
    }

    #[test]
    fn says_what_python_says_of_text_that_is_no_json() {
        let cases = [
            ("", "Expecting value: line 1 column 1 (char 0)"),
            ("{invalid", "Expecting property name enclosed in double quotes: line 1 column 2 (char 1)"),
            ("{\"é\" 1}", "Expecting ':' delimiter: line 1 column 6 (char 5)"),
            ("{\"a\": 1\n \"b\"}", "Expecting ',' delimiter: line 2 column 2 (char 9)"),
            ("[1,]", "Expecting value: line 1 column 4 (char 3)"),
            ("01", "Extra data: line 1 column 2 (char 1)"),
            ("[\"abc", "Unterminated string starting at: line 1 column 2 (char 1)"),
            ("\"a\\x\"", "Invalid \\escape: : line 1 column 3 (char 2)"),
            ("\"\\u12\"", "Invalid \\uXXXX escape: line 1 column 3 (char 2)"),
            ("\"a\tb\"", "Invalid control character at: line 1 column 3 (char 2)"),
        ];

        let said = cases.map(|(text, _)| Json::loads(text).unwrap_err());

        assert_eq!(said, cases.map(|(_, message)| message.to_owned()));
    }

    #[test]
    fn says_what_python_says_of_bytes_that_are_no_utf8() {
        let said = [&b"ab\xff"[..], b"\xe9a", b"\xe2\x82"].map(|bytes| Json::loads_bytes(bytes).unwrap_err());

        assert_eq!(said, ["'utf-8' codec can't decode byte 0xff in position 2: invalid start byte", "'utf-8' codec can't decode byte 0xe9 in position 0: invalid continuation byte", "'utf-8' codec can't decode bytes in position 0-1: unexpected end of data"]);
    }
}
