//! A small, strict JSON reader (RFC 8259) for desired state: bounded in size and depth, and
//! never panicking on any bytes.
//!
//! Only what the Deployment subset needs: a tree of values, object members in the order
//! written. It is strict where JSON allows a choice, so that every node reads the same text
//! the same way: duplicate member names, lone surrogates, a byte-order mark and anything after
//! the value are errors.

use alloc::string::String;
use alloc::vec::Vec;

/// How deeply arrays and objects may nest.
pub(crate) const MAX_DEPTH: u8 = 16;

/// A JSON value. Numbers are kept as the text written; the subset reads only small integers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Value {
    Null,
    Bool(bool),
    Number(String),
    Str(String),
    Array(Vec<Value>),
    /// Members in the order written; names are distinct.
    Object(Vec<(String, Value)>),
}

impl Value {
    /// Whether the value asks for nothing: `null`, `{}` or `[]`.
    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Self::Null => true,
            Self::Array(a) => a.is_empty(),
            Self::Object(o) => o.is_empty(),
            _ => false,
        }
    }

    /// What kind of value this is, in words, for messages.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "a boolean",
            Self::Number(_) => "a number",
            Self::Str(_) => "a string",
            Self::Array(_) => "an array",
            Self::Object(_) => "an object",
        }
    }
}

/// Why the text is not JSON, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Syntax {
    /// The byte offset of the problem.
    pub(crate) at: usize,
    pub(crate) what: &'static str,
}

/// Reads one JSON value that makes up the whole of `text`, with whitespace around it.
pub(crate) fn parse(text: &[u8]) -> Result<Value, Syntax> {
    let mut p = Parser { text, pos: 0 };
    p.space();
    let value = p.value(0)?;
    p.space();
    if p.pos != text.len() {
        return Err(p.err("text after the value"));
    }
    Ok(value)
}

struct Parser<'a> {
    text: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn err(&self, what: &'static str) -> Syntax {
        Syntax { at: self.pos, what }
    }

    fn peek(&self) -> Option<u8> {
        self.text.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos = self.pos.saturating_add(1);
        Some(b)
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos = self.pos.saturating_add(1);
        }
    }

    fn expect(&mut self, word: &[u8], what: &'static str) -> Result<(), Syntax> {
        let end = self.pos.saturating_add(word.len());
        if self.text.get(self.pos..end) == Some(word) {
            self.pos = end;
            Ok(())
        } else {
            Err(self.err(what))
        }
    }

    fn value(&mut self, depth: u8) -> Result<Value, Syntax> {
        match self.peek() {
            None => Err(self.err("the text ends where a value should be")),
            Some(b'n') => self.expect(b"null", "not a value").map(|()| Value::Null),
            Some(b't') => self
                .expect(b"true", "not a value")
                .map(|()| Value::Bool(true)),
            Some(b'f') => self
                .expect(b"false", "not a value")
                .map(|()| Value::Bool(false)),
            Some(b'"') => self.string().map(Value::Str),
            Some(b'-' | b'0'..=b'9') => self.number().map(Value::Number),
            Some(b'[') => self.array(depth),
            Some(b'{') => self.object(depth),
            Some(_) => Err(self.err("not a value")),
        }
    }

    fn deeper(&self, depth: u8) -> Result<u8, Syntax> {
        if depth >= MAX_DEPTH {
            Err(self.err("nested more than 16 deep"))
        } else {
            Ok(depth.saturating_add(1))
        }
    }

    fn array(&mut self, depth: u8) -> Result<Value, Syntax> {
        let depth = self.deeper(depth)?;
        self.pos = self.pos.saturating_add(1);
        let mut items = Vec::new();
        self.space();
        if self.peek() == Some(b']') {
            self.pos = self.pos.saturating_add(1);
            return Ok(Value::Array(items));
        }
        loop {
            self.space();
            items.push(self.value(depth)?);
            self.space();
            match self.bump() {
                Some(b',') => {}
                Some(b']') => return Ok(Value::Array(items)),
                _ => return Err(self.err("expected , or ] in an array")),
            }
        }
    }

    fn object(&mut self, depth: u8) -> Result<Value, Syntax> {
        let depth = self.deeper(depth)?;
        self.pos = self.pos.saturating_add(1);
        let mut members: Vec<(String, Value)> = Vec::new();
        self.space();
        if self.peek() == Some(b'}') {
            self.pos = self.pos.saturating_add(1);
            return Ok(Value::Object(members));
        }
        loop {
            self.space();
            if self.peek() != Some(b'"') {
                return Err(self.err("expected a member name"));
            }
            let at = self.pos;
            let name = self.string()?;
            if members.iter().any(|(n, _)| *n == name) {
                return Err(Syntax {
                    at,
                    what: "a member name given twice",
                });
            }
            self.space();
            if self.bump() != Some(b':') {
                return Err(self.err("expected : after a member name"));
            }
            self.space();
            let value = self.value(depth)?;
            members.push((name, value));
            self.space();
            match self.bump() {
                Some(b',') => {}
                Some(b'}') => return Ok(Value::Object(members)),
                _ => return Err(self.err("expected , or } in an object")),
            }
        }
    }

    fn number(&mut self) -> Result<String, Syntax> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos = self.pos.saturating_add(1);
        }
        match self.bump() {
            Some(b'0') => {}
            Some(b'1'..=b'9') => self.digits(),
            _ => return Err(self.err("not a number")),
        }
        if self.peek() == Some(b'.') {
            self.pos = self.pos.saturating_add(1);
            if !matches!(self.bump(), Some(b'0'..=b'9')) {
                return Err(self.err("a number needs a digit after its point"));
            }
            self.digits();
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos = self.pos.saturating_add(1);
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos = self.pos.saturating_add(1);
            }
            if !matches!(self.bump(), Some(b'0'..=b'9')) {
                return Err(self.err("a number needs a digit in its exponent"));
            }
            self.digits();
        }
        let text = self.text.get(start..self.pos).unwrap_or_default();
        // Digits, signs, points and letters e: always ASCII.
        Ok(text.iter().map(|&b| char::from(b)).collect())
    }

    fn digits(&mut self) {
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos = self.pos.saturating_add(1);
        }
    }

    fn string(&mut self) -> Result<String, Syntax> {
        self.pos = self.pos.saturating_add(1);
        let mut out = String::new();
        loop {
            let Some(b) = self.peek() else {
                return Err(self.err("a string is not closed"));
            };
            match b {
                b'"' => {
                    self.pos = self.pos.saturating_add(1);
                    return Ok(out);
                }
                b'\\' => {
                    self.pos = self.pos.saturating_add(1);
                    out.push(self.escape()?);
                }
                0x00..=0x1f => return Err(self.err("a control character in a string")),
                _ => out.push(self.utf8()?),
            }
        }
    }

    /// One UTF-8 encoded character, checked: shortest form, no surrogates, at most U+10FFFF.
    fn utf8(&mut self) -> Result<char, Syntax> {
        let rest = self.text.get(self.pos..).unwrap_or_default();
        let len = match rest.first() {
            Some(0x00..=0x7f) => 1,
            Some(0xc2..=0xdf) => 2,
            Some(0xe0..=0xef) => 3,
            Some(0xf0..=0xf4) => 4,
            _ => return Err(self.err("not UTF-8")),
        };
        let bytes = rest.get(..len).ok_or_else(|| self.err("not UTF-8"))?;
        let c = core::str::from_utf8(bytes)
            .ok()
            .and_then(|s| s.chars().next())
            .ok_or_else(|| self.err("not UTF-8"))?;
        self.pos = self.pos.saturating_add(len);
        Ok(c)
    }

    fn escape(&mut self) -> Result<char, Syntax> {
        let c = match self.bump() {
            Some(b'"') => '"',
            Some(b'\\') => '\\',
            Some(b'/') => '/',
            Some(b'b') => '\u{8}',
            Some(b'f') => '\u{c}',
            Some(b'n') => '\n',
            Some(b'r') => '\r',
            Some(b't') => '\t',
            Some(b'u') => {
                let high = self.hex4()?;
                if (0xdc00..0xe000).contains(&high) {
                    return Err(self.err("a lone low surrogate"));
                }
                if (0xd800..0xdc00).contains(&high) {
                    if self.bump() != Some(b'\\') || self.bump() != Some(b'u') {
                        return Err(self.err("a lone high surrogate"));
                    }
                    let low = self.hex4()?;
                    if !(0xdc00..0xe000).contains(&low) {
                        return Err(self.err("a lone high surrogate"));
                    }
                    let code = 0x1_0000u32
                        .saturating_add((high.saturating_sub(0xd800)) << 10)
                        .saturating_add(low.saturating_sub(0xdc00));
                    char::from_u32(code).ok_or_else(|| self.err("not a character"))?
                } else {
                    char::from_u32(high).ok_or_else(|| self.err("not a character"))?
                }
            }
            _ => return Err(self.err("not an escape")),
        };
        Ok(c)
    }

    fn hex4(&mut self) -> Result<u32, Syntax> {
        let mut v = 0u32;
        for _ in 0..4 {
            let d = match self.bump() {
                Some(b @ b'0'..=b'9') => b.wrapping_sub(b'0'),
                Some(b @ b'a'..=b'f') => b.wrapping_sub(b'a').wrapping_add(10),
                Some(b @ b'A'..=b'F') => b.wrapping_sub(b'A').wrapping_add(10),
                _ => return Err(self.err("an escape needs four hex digits")),
            };
            v = (v << 4) | u32::from(d);
        }
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn s(x: &str) -> Value {
        Value::Str(x.into())
    }

    #[test]
    fn reads_what_rfc_8259_allows() {
        let v = parse(br#" {"a": [1, -0.5e+3, true, false, null], "b": "x\u00e9\ud83d\ude00\n"} "#)
            .unwrap();
        assert_eq!(
            v,
            Value::Object(vec![
                (
                    "a".into(),
                    Value::Array(vec![
                        Value::Number("1".into()),
                        Value::Number("-0.5e+3".into()),
                        Value::Bool(true),
                        Value::Bool(false),
                        Value::Null
                    ])
                ),
                ("b".into(), s("x\u{e9}\u{1f600}\n")),
            ])
        );
    }

    #[test]
    fn refuses_what_it_does_not() {
        for bad in [
            &b""[..],
            b"{",
            b"[1,]",
            b"{\"a\":1,}",
            b"01",
            b"1.",
            b"+1",
            b"\"\\ud800\"",
            b"\"\\udc00\"",
            b"\"\x01\"",
            b"\"\xff\"",
            b"\"\xed\xa0\x80\"",
            b"\xef\xbb\xbf{}",
            b"{} {}",
            b"{\"a\":1,\"a\":2}",
            b"nul",
            b"'a'",
        ] {
            assert!(parse(bad).is_err(), "{:?}", core::str::from_utf8(bad));
        }
    }

    #[test]
    fn depth_is_bounded() {
        let ok: Vec<u8> = [vec![b'['; 16], vec![b']'; 16]].concat();
        assert!(parse(&ok).is_ok());
        let deep: Vec<u8> = [vec![b'['; 17], vec![b']'; 17]].concat();
        assert_eq!(parse(&deep).unwrap_err().what, "nested more than 16 deep");
    }
}
