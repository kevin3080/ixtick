//! A strict JSON reader for the small metadata files of packages: it accepts only
//! RFC 8259 JSON, rejects duplicate keys in an object, and bounds the nesting depth,
//! as Report Package 1.0 §9 requires of `reportPackage.json`.

use std::collections::HashSet;

/// A JSON value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Value {
    Null,
    Bool(bool),
    /// A number, as written.
    Number(String),
    String(String),
    Array(Vec<Value>),
    /// The members of an object, in document order; keys are unique.
    Object(Vec<(String, Value)>),
}

impl Value {
    /// The value an RFC 6901 pointer made of plain keys leads to, such as
    /// `["documentInfo", "documentType"]`.
    pub(super) fn pointer(&self, keys: &[&str]) -> Option<&Value> {
        keys.iter().try_fold(self, |value, key| match value {
            Value::Object(members) => members
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        })
    }
}

/// Why a document is not JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct JsonError(pub(super) &'static str);

/// Parses `bytes`, UTF-8 with an optional byte order mark, nesting at most
/// `max_depth` arrays and objects.
pub(super) fn parse(bytes: &[u8], max_depth: usize) -> Result<Value, JsonError> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).map_err(|_invalid| JsonError("it is not UTF-8"))?;
    let mut parser = Parser {
        rest: text,
        depth_left: max_depth,
    };
    parser.skip_whitespace();
    let value = parser.value()?;
    parser.skip_whitespace();
    if parser.rest.is_empty() {
        Ok(value)
    } else {
        Err(JsonError("there is text after the value"))
    }
}

struct Parser<'a> {
    rest: &'a str,
    depth_left: usize,
}

impl Parser<'_> {
    fn skip_whitespace(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\n', '\r']);
    }

    fn eat(&mut self, expected: char) -> bool {
        match self.rest.strip_prefix(expected) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn expect(&mut self, expected: char, error: &'static str) -> Result<(), JsonError> {
        if self.eat(expected) {
            Ok(())
        } else {
            Err(JsonError(error))
        }
    }

    fn value(&mut self) -> Result<Value, JsonError> {
        match self.rest.chars().next() {
            Some('{') => self.nested(Self::object),
            Some('[') => self.nested(Self::array),
            Some('"') => self.string().map(Value::String),
            Some('-' | '0'..='9') => self.number().map(Value::Number),
            _ => self.literal(),
        }
    }

    fn nested(
        &mut self,
        read: fn(&mut Self) -> Result<Value, JsonError>,
    ) -> Result<Value, JsonError> {
        self.depth_left = self
            .depth_left
            .checked_sub(1)
            .ok_or(JsonError("it nests too deeply"))?;
        let value = read(self)?;
        self.depth_left = self.depth_left.saturating_add(1);
        Ok(value)
    }

    fn literal(&mut self) -> Result<Value, JsonError> {
        for (word, value) in [
            ("true", Value::Bool(true)),
            ("false", Value::Bool(false)),
            ("null", Value::Null),
        ] {
            if let Some(rest) = self.rest.strip_prefix(word) {
                self.rest = rest;
                return Ok(value);
            }
        }
        Err(JsonError("a value is expected"))
    }

    fn object(&mut self) -> Result<Value, JsonError> {
        self.expect('{', "an object is expected")?;
        self.skip_whitespace();
        let mut members: Vec<(String, Value)> = Vec::new();
        if self.eat('}') {
            return Ok(Value::Object(members));
        }
        let mut keys = HashSet::new();
        loop {
            self.skip_whitespace();
            let key = self.string()?;
            if !keys.insert(key.clone()) {
                return Err(JsonError("an object has a duplicate key"));
            }
            self.skip_whitespace();
            self.expect(':', "a colon is expected after a key")?;
            self.skip_whitespace();
            let value = self.value()?;
            members.push((key, value));
            self.skip_whitespace();
            if self.eat('}') {
                return Ok(Value::Object(members));
            }
            self.expect(',', "a comma or the end of the object is expected")?;
        }
    }

    fn array(&mut self) -> Result<Value, JsonError> {
        self.expect('[', "an array is expected")?;
        self.skip_whitespace();
        let mut items = Vec::new();
        if self.eat(']') {
            return Ok(Value::Array(items));
        }
        loop {
            self.skip_whitespace();
            items.push(self.value()?);
            self.skip_whitespace();
            if self.eat(']') {
                return Ok(Value::Array(items));
            }
            self.expect(',', "a comma or the end of the array is expected")?;
        }
    }

    fn string(&mut self) -> Result<String, JsonError> {
        self.expect('"', "a string is expected")?;
        let mut text = String::new();
        let mut characters = self.rest.chars();
        loop {
            match characters.next() {
                None => return Err(JsonError("a string is not closed")),
                Some('"') => break,
                Some('\\') => text.push(escape(&mut characters)?),
                Some(character) if character < ' ' => {
                    return Err(JsonError("a string has a control character"));
                }
                Some(character) => text.push(character),
            }
        }
        self.rest = characters.as_str();
        Ok(text)
    }

    fn number(&mut self) -> Result<String, JsonError> {
        let start = self.rest;
        self.eat('-');
        if !self.eat('0') && self.digits() == 0 {
            return Err(JsonError("a number has no digits"));
        }
        if self.eat('.') && self.digits() == 0 {
            return Err(JsonError("a number has no digits after its point"));
        }
        if self.eat('e') || self.eat('E') {
            let _sign = self.eat('+') || self.eat('-');
            if self.digits() == 0 {
                return Err(JsonError("a number has no digits in its exponent"));
            }
        }
        let length = start.len().saturating_sub(self.rest.len());
        Ok(start.get(..length).unwrap_or_default().to_owned())
    }

    /// Skips the digits at the start and tells how many there were.
    fn digits(&mut self) -> usize {
        let rest = self.rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let count = self.rest.len().saturating_sub(rest.len());
        self.rest = rest;
        count
    }
}

/// The character an escape stands for, after its backslash.
fn escape(characters: &mut std::str::Chars<'_>) -> Result<char, JsonError> {
    let character = match characters.next() {
        Some('"') => '"',
        Some('\\') => '\\',
        Some('/') => '/',
        Some('b') => '\u{8}',
        Some('f') => '\u{c}',
        Some('n') => '\n',
        Some('r') => '\r',
        Some('t') => '\t',
        Some('u') => return unicode(characters),
        _ => return Err(JsonError("a string has an invalid escape")),
    };
    Ok(character)
}

/// The character of a `\u` escape, joining a surrogate pair.
fn unicode(characters: &mut std::str::Chars<'_>) -> Result<char, JsonError> {
    let first = hex(characters)?;
    if !(0xD800..0xDC00).contains(&first) {
        return char::from_u32(first).ok_or(JsonError("a string escapes a lone surrogate"));
    }
    let low = match (characters.next(), characters.next()) {
        (Some('\\'), Some('u')) => hex(characters)?,
        _ => return Err(JsonError("a string escapes a lone surrogate")),
    };
    let high = first.checked_sub(0xD800);
    let low = low.checked_sub(0xDC00).filter(|low| *low < 0x400);
    high.zip(low)
        .and_then(|(high, low)| {
            let value = high.checked_mul(0x400)?.checked_add(low)?;
            char::from_u32(value.checked_add(0x1_0000)?)
        })
        .ok_or(JsonError("a string escapes a lone surrogate"))
}

fn hex(characters: &mut std::str::Chars<'_>) -> Result<u32, JsonError> {
    let digits: String = characters.by_ref().take(4).collect();
    if digits.len() != 4 {
        return Err(JsonError("a string has an incomplete escape"));
    }
    // from_str_radix would also take a leading sign.
    if !digits.chars().all(|digit| digit.is_ascii_hexdigit()) {
        return Err(JsonError("a string has an invalid escape"));
    }
    u32::from_str_radix(&digits, 16).map_err(|_invalid| JsonError("a string has an invalid escape"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(json: &str) -> Value {
        parse(json.as_bytes(), 8).unwrap()
    }

    #[test]
    fn reads_values_and_follows_pointers() {
        let value = object(
            "\u{feff} {\"documentInfo\": {\"documentType\": \"a\\u00e9\\ud83d\\ude00\\n\", \
             \"n\": [-0.5e+3, 10, true, false, null]}} ",
        );
        assert_eq!(
            value.pointer(&["documentInfo", "documentType"]),
            Some(&Value::String("aé😀\n".to_owned()))
        );
        let numbers = value.pointer(&["documentInfo", "n"]);
        assert_eq!(
            numbers,
            Some(&Value::Array(vec![
                Value::Number("-0.5e+3".to_owned()),
                Value::Number("10".to_owned()),
                Value::Bool(true),
                Value::Bool(false),
                Value::Null,
            ]))
        );
        assert_eq!(value.pointer(&["documentInfo", "n", "x"]), None);
        assert_eq!(object("[]"), Value::Array(vec![]));
        assert_eq!(object("{}"), Value::Object(vec![]));
    }

    #[test]
    fn rejects_what_rfc_8259_does_not_allow() {
        for json in [
            "",
            "{\"a\": 1, \"a\": 2}",
            "{\"a\": 1,}",
            "[1,]",
            "[01]",
            "[1.]",
            "[1e]",
            "[-]",
            "{a: 1}",
            "\"tab\there\"",
            "\"\\x\"",
            "\"\\ud800\"",
            "\"\\ud800\\u0041\"",
            "\"\\u12\"",
            "\"\\u+069\"",
            "\"\\u-069\"",
            "\"open",
            "{\"a\" 1}",
            "nul",
            "[1] 2",
            "[[[[[[[[[1]]]]]]]]]",
        ] {
            assert!(parse(json.as_bytes(), 8).is_err(), "{json}");
        }
        assert!(parse(b"\xff", 8).is_err());
    }
}
