//! An object's content type: a media type with optional parameters, checked on the way in.

use alloc::borrow::ToOwned;
use alloc::string::String;
use core::fmt;

use crate::Error;

/// The longest content type, in bytes: its length is one byte in the index entry.
pub const MAX_CONTENT_TYPE: usize = 255;

/// The content type of an object, as the index names it: a media type such as `text/html` or
/// `text/html; charset=utf-8`, kept exactly as it was given.
///
/// Checked on the way in: 1 to [`MAX_CONTENT_TYPE`] bytes of printable ASCII (space to `~`),
/// in the shape `type "/" subtype *( *SP ";" *SP name "=" value )`, where `type`, `subtype` and
/// `name` are HTTP tokens (RFC 9110, section 5.6.2) and `value` is a token or a quoted string
/// (whose `\` escapes a printable character). No tabs, no line ends, nothing outside ASCII, no
/// space before the type or after the last parameter. Case is kept: `Text/HTML` and
/// `text/html` are two content types, as two byte strings are two keys.
///
/// The default, for a put that names none, is `application/octet-stream`, as in S3.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentType(String);

impl ContentType {
    /// The content type of an object whose put names none: `application/octet-stream`.
    pub const DEFAULT: &'static str = "application/octet-stream";

    /// Checks `text` and wraps it. Fails with [`Error::ContentType`] if it is not a media type
    /// in the shape above.
    pub fn new(text: &str) -> Result<Self, Error> {
        if valid(text.as_bytes()) {
            Ok(Self(text.to_owned()))
        } else {
            Err(Error::ContentType)
        }
    }

    /// The same as [`new`](Self::new), from bytes (as an index entry or an HTTP field holds
    /// them).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        let text = core::str::from_utf8(bytes).map_err(|_| Error::ContentType)?;
        Self::new(text)
    }

    /// The content type as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for ContentType {
    /// `application/octet-stream`.
    fn default() -> Self {
        Self(Self::DEFAULT.to_owned())
    }
}

impl fmt::Display for ContentType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for ContentType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ContentType({:?})", self.0)
    }
}

/// An HTTP token character (RFC 9110, `tchar`).
fn tchar(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

/// The length of the token at the start of `s` (0 if there is none).
fn token(s: &[u8]) -> usize {
    s.iter().take_while(|b| tchar(**b)).count()
}

/// The length of the quoted string at the start of `s`, if one is there whole.
fn quoted(s: &[u8]) -> Option<usize> {
    if s.first() != Some(&b'"') {
        return None;
    }
    let mut i = 1;
    loop {
        match *s.get(i)? {
            b'"' => return i.checked_add(1),
            b'\\' => {
                // An escape takes the next byte, which must be printable (checked by `valid`).
                s.get(i.checked_add(1)?)?;
                i = i.checked_add(2)?;
            }
            _ => i = i.checked_add(1)?,
        }
    }
}

/// Whether `s` is a content type in the shape documented on [`ContentType`].
fn valid(s: &[u8]) -> bool {
    if s.is_empty() || s.len() > MAX_CONTENT_TYPE || !s.iter().all(|b| (0x20..=0x7e).contains(b)) {
        return false;
    }
    // type "/" subtype
    let kind = token(s);
    if kind == 0 || s.get(kind) != Some(&b'/') {
        return false;
    }
    let mut rest = s.get(kind.saturating_add(1)..).unwrap_or_default();
    let subtype = token(rest);
    if subtype == 0 {
        return false;
    }
    rest = rest.get(subtype..).unwrap_or_default();
    // *( *SP ";" *SP name "=" value )
    while !rest.is_empty() {
        let spaces = rest.iter().take_while(|b| **b == b' ').count();
        rest = rest.get(spaces..).unwrap_or_default();
        if rest.first() != Some(&b';') {
            return false;
        }
        rest = rest.get(1..).unwrap_or_default();
        let spaces = rest.iter().take_while(|b| **b == b' ').count();
        rest = rest.get(spaces..).unwrap_or_default();
        let name = token(rest);
        if name == 0 {
            return false;
        }
        rest = rest.get(name..).unwrap_or_default();
        if rest.first() != Some(&b'=') {
            return false;
        }
        rest = rest.get(1..).unwrap_or_default();
        let value = match quoted(rest) {
            Some(n) => n,
            None => token(rest),
        };
        if value == 0 {
            return false;
        }
        rest = rest.get(value..).unwrap_or_default();
    }
    true
}
