//! Keys and values of the shared map as text, on command lines and in event lines.
//!
//! Keys and values are bytes; most are printable, some (owned keys, hashes) are not. One text
//! form serves both, readable where the bytes are and exact where they are not:
//!
//! - **Bytes**: every byte from `!` to `~` stands for itself, except `%`, `"`, `\` and `@`;
//!   every other byte is `%` and two upper-case hex digits. `site/mode` is `site/mode`, a space
//!   is `%20`, a zero byte `%00`. The empty string is `""`.
//! - **An owned key** (`0x00`, a 32-byte node id, a name) is `@`, the id in 64 lower-case hex
//!   digits, `/`, and the name in the form above (nothing for an empty name):
//!   `@3b6a…c1/facts`.
//!
//! Canonical: every byte string has exactly one text, and [`parse_key`] and [`parse_value`]
//! accept only that one, so a key typed twice is the same key and a line printed can be pasted
//! back. Texts never hold a space or a backslash, so they pass through event lines unchanged.
//!
//! Not chosen: hex for everything (unreadable for the common printable key, and twice as
//! long); base64 (unreadable, and `/` and `+` collide with keys that are paths); quoting with
//! backslash escapes (event lines already use `\x` for their own escaping, and quotes would
//! need spaces inside a word).

use std::fmt::Write as _;

/// The text of a value (or any bytes that are not a key).
pub fn value_text(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "\"\"".to_owned();
    }
    let mut out = String::with_capacity(bytes.len());
    escape(bytes, &mut out);
    out
}

/// The text of a value inside an item of a line's list, whose items are separated by commas and
/// their parts by slashes: [`value_text`], with those two written as `%2C` and `%2F`.
pub(crate) fn item_text(bytes: &[u8]) -> String {
    value_text(bytes).replace(',', "%2C").replace('/', "%2F")
}

/// The text of a key: an owned key as `@<id>/<name>`, any other as [`value_text`].
pub fn key_text(key: &[u8]) -> String {
    if let Some((0, rest)) = key.split_first()
        && let Some((id, name)) = rest.split_first_chunk::<32>()
    {
        let mut out = String::with_capacity(1 + 64 + 1 + name.len());
        out.push('@');
        for b in id {
            let _ = write!(out, "{b:02x}");
        }
        out.push('/');
        escape(name, &mut out);
        return out;
    }
    value_text(key)
}

/// The bytes of a value's text. Fails for a text that is not the canonical text of any bytes.
pub fn parse_value(text: &str) -> Result<Vec<u8>, String> {
    let bytes = if text == "\"\"" {
        Vec::new()
    } else {
        unescape(text)?
    };
    canonical(text, value_text(&bytes))?;
    Ok(bytes)
}

/// The bytes of a key's text. Fails for a text that is not the canonical text of any bytes.
pub fn parse_key(text: &str) -> Result<Vec<u8>, String> {
    let bytes = match text.strip_prefix('@') {
        Some(owned) => {
            let (id, name) = owned
                .split_once('/')
                .ok_or("an owned key is `@<64 hex digits>/<name>`")?;
            if id.len() != 64 {
                return Err("an owned key is `@<64 hex digits>/<name>`".to_owned());
            }
            let mut key = vec![0];
            for i in (0..64).step_by(2) {
                let pair = id.get(i..i + 2).ok_or("not hex")?;
                key.push(u8::from_str_radix(pair, 16).map_err(|_| "not hex")?);
            }
            key.extend(unescape(name)?);
            key
        }
        None if text == "\"\"" => Vec::new(),
        None => unescape(text)?,
    };
    canonical(text, key_text(&bytes))?;
    Ok(bytes)
}

fn plain(b: u8) -> bool {
    b.is_ascii_graphic() && !matches!(b, b'%' | b'"' | b'\\' | b'@')
}

fn escape(bytes: &[u8], out: &mut String) {
    for &b in bytes {
        if plain(b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
}

fn unescape(text: &str) -> Result<Vec<u8>, String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'%' {
            let hex = text
                .get(i + 1..i + 3)
                .ok_or("`%` must be followed by two hex digits")?;
            out.push(
                u8::from_str_radix(hex, 16)
                    .map_err(|_| "`%` must be followed by two hex digits")?,
            );
            i += 3;
        } else {
            out.push(b);
            i += 1;
        }
    }
    Ok(out)
}

fn canonical(text: &str, again: String) -> Result<(), String> {
    if again == text {
        Ok(())
    } else {
        Err(format!("not in canonical form: write it as {again}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn examples() {
        assert_eq!(value_text(b"site/mode"), "site/mode");
        assert_eq!(value_text(b"a b"), "a%20b");
        assert_eq!(value_text(b""), "\"\"");
        assert_eq!(item_text(b"a/b, 5%"), "a%2Fb%2C%205%25");
        assert_eq!(value_text(b"100%"), "100%25");
        assert_eq!(value_text(b"@x"), "%40x");
        assert_eq!(value_text(&[0, 0xff]), "%00%FF");
        let mut owned = vec![0];
        owned.extend([0xab; 32]);
        owned.extend(b"facts");
        let text = key_text(&owned);
        assert_eq!(text, format!("@{}/facts", "ab".repeat(32)));
        assert_eq!(parse_key(&text), Ok(owned));
        // A zero byte too short to be an owned key is written byte by byte.
        assert_eq!(key_text(&[0, 1]), "%00%01");
    }

    #[test]
    fn only_the_canonical_text_is_read() {
        for bad in [
            "%61",
            "%ff",
            "%4",
            "a%",
            "\"",
            "\"x\"",
            "@ab/x",
            &format!("@{}/x", "AB".repeat(32)),
            &format!("%00{}x", "%AB".repeat(32)),
            "é",
        ] {
            assert!(parse_key(bad).is_err(), "{bad:?}");
        }
        assert!(parse_value("%61").is_err());
        assert_eq!(parse_value("\"\""), Ok(Vec::new()));
    }

    proptest! {
        #[test]
        fn round_trips(bytes in proptest::collection::vec(any::<u8>(), 0..80)) {
            let k = key_text(&bytes);
            prop_assert_eq!(parse_key(&k), Ok(bytes.clone()));
            prop_assert!(!k.contains(' ') && !k.contains('\\'));
            let v = value_text(&bytes);
            prop_assert_eq!(parse_value(&v), Ok(bytes));
        }

        #[test]
        fn parsing_never_panics(text in "\\PC{0,40}") {
            let _ = parse_key(&text);
            let _ = parse_value(&text);
        }
    }
}
