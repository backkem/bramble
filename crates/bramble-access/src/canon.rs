//! The canonical request and the string to sign, as Signature Version 4 makes them for S3, and
//! HMAC-SHA256.
//!
//! ```text
//!  METHOD \n canonical URI \n canonical query \n name:value \n ... \n signed;names \n payload
//!  ALGORITHM \n x-amz-date \n date/region/service/aws4_request \n hex(SHA-256(canonical request))
//! ```
//!
//! The URI and the query are percent-decoded and encoded again by one rule (every byte but
//! `A-Z a-z 0-9 - _ . ~` as `%XX` in upper case; `/` kept in the path), so a request names the
//! same canonical bytes however its client chose to escape it. Query parameters are sorted by
//! name, then value. A header's values are trimmed, runs of spaces made one, and several fields
//! of one name joined by `,`.

use alloc::string::String;
use alloc::vec::Vec;

use sha2::{Digest as _, Sha256};

use crate::Refusal;

/// The parts of an HTTP request a signature covers, as they arrived or as they will be sent.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    /// The method, as sent: `GET`, `PUT`.
    pub method: &'a str,
    /// The request target, as sent: the path, and the query after `?` if there is one.
    pub target: &'a str,
    /// The header fields in order: names in lower case, values as sent.
    pub fields: &'a [(&'a str, &'a [u8])],
}

impl<'a> Request<'a> {
    /// The values of every field named `name` (lower case), in order.
    pub(crate) fn all(&self, name: &'a str) -> impl Iterator<Item = &'a [u8]> + 'a {
        self.fields
            .iter()
            .filter(move |(n, _)| *n == name)
            .map(|(_, v)| *v)
    }

    /// The one value of `name`: `None` if there is none, a refusal if there are several.
    pub(crate) fn one(&self, name: &'a str) -> Result<Option<&'a [u8]>, Refusal> {
        let mut values = self.all(name);
        let first = values.next();
        if values.next().is_some() {
            return Err(Refusal::Malformed("a signed field is sent twice"));
        }
        Ok(first)
    }

    /// The path, before any `?`.
    pub(crate) fn path(&self) -> &'a str {
        self.target.split_once('?').map_or(self.target, |(p, _)| p)
    }

    /// The query, after the first `?` (empty if none).
    pub(crate) fn query(&self) -> &'a str {
        self.target.split_once('?').map_or("", |(_, q)| q)
    }
}

/// The canonical request over `signed` (lower case, strictly ascending) and `payload`, the
/// value of `x-amz-content-sha256`.
pub(crate) fn canonical_request(
    request: &Request<'_>,
    signed: &[&str],
    payload: &[u8],
) -> Result<Vec<u8>, Refusal> {
    let mut out = Vec::new();
    out.extend_from_slice(request.method.as_bytes());
    out.push(b'\n');
    let path = decode(request.path().as_bytes())
        .ok_or(Refusal::Malformed("the path has a bad percent escape"))?;
    encode(&mut out, &path, true);
    out.push(b'\n');
    out.extend_from_slice(&canonical_query(request.query())?);
    out.push(b'\n');
    for name in signed {
        out.extend_from_slice(name.as_bytes());
        out.push(b':');
        let mut first = true;
        for value in request.all(name) {
            if !first {
                out.push(b',');
            }
            first = false;
            trimmed(&mut out, value);
        }
        if first {
            return Err(Refusal::Malformed("a signed field is missing"));
        }
        out.push(b'\n');
    }
    out.push(b'\n');
    for (i, name) in signed.iter().enumerate() {
        if i > 0 {
            out.push(b';');
        }
        out.extend_from_slice(name.as_bytes());
    }
    out.push(b'\n');
    out.extend_from_slice(payload);
    Ok(out)
}

/// The string to sign: the algorithm, the time, the scope, and the canonical request's hash.
pub(crate) fn string_to_sign(
    algorithm: &str,
    amz_date: &str,
    scope: &str,
    canonical: &[u8],
) -> Vec<u8> {
    let mut out = Vec::new();
    for part in [algorithm, amz_date, scope] {
        out.extend_from_slice(part.as_bytes());
        out.push(b'\n');
    }
    out.extend_from_slice(hex(&Sha256::digest(canonical)).as_bytes());
    out
}

/// The query's parameters, decoded, encoded again, sorted and joined.
fn canonical_query(query: &str) -> Result<Vec<u8>, Refusal> {
    let mut params: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    for piece in query.split('&').filter(|p| !p.is_empty()) {
        let (name, value) = piece.split_once('=').unwrap_or((piece, ""));
        let bad = Refusal::Malformed("the query has a bad percent escape");
        let mut n = Vec::new();
        encode(&mut n, &decode(name.as_bytes()).ok_or(bad)?, false);
        let mut v = Vec::new();
        encode(&mut v, &decode(value.as_bytes()).ok_or(bad)?, false);
        params.push((n, v));
    }
    params.sort();
    let mut out = Vec::new();
    for (i, (name, value)) in params.iter().enumerate() {
        if i > 0 {
            out.push(b'&');
        }
        out.extend_from_slice(name);
        out.push(b'=');
        out.extend_from_slice(value);
    }
    Ok(out)
}

/// Percent-decodes `bytes`; `None` for a `%` not followed by two hex digits.
fn decode(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut rest = bytes.iter();
    while let Some(&b) = rest.next() {
        if b == b'%' {
            let hi = hex_digit(*rest.next()?)?;
            let lo = hex_digit(*rest.next()?)?;
            out.push(hi << 4 | lo);
        } else {
            out.push(b);
        }
    }
    Some(out)
}

fn hex_digit(d: u8) -> Option<u8> {
    match d {
        b'0'..=b'9' => Some(d.wrapping_sub(b'0')),
        b'a'..=b'f' => Some(d.wrapping_sub(b'a').wrapping_add(10)),
        b'A'..=b'F' => Some(d.wrapping_sub(b'A').wrapping_add(10)),
        _ => None,
    }
}

/// Signature Version 4's URI encoding: unreserved bytes as they are, `/` too in a path, every
/// other byte `%XX` in upper case.
fn encode(out: &mut Vec<u8>, bytes: &[u8], path: bool) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &b in bytes {
        if b.is_ascii_alphanumeric()
            || matches!(b, b'-' | b'_' | b'.' | b'~')
            || (path && b == b'/')
        {
            out.push(b);
        } else {
            out.push(b'%');
            out.extend(HEX.get(usize::from(b >> 4)));
            out.extend(HEX.get(usize::from(b & 0x0f)));
        }
    }
}

/// A field's value trimmed of spaces and tabs at each end, each run of spaces inside made one.
fn trimmed(out: &mut Vec<u8>, value: &[u8]) {
    let is_space = |b: &u8| *b == b' ' || *b == b'\t';
    let start = value
        .iter()
        .position(|b| !is_space(b))
        .unwrap_or(value.len());
    let end = value
        .iter()
        .rposition(|b| !is_space(b))
        .map_or(start, |e| e.saturating_add(1));
    let mut space = false;
    for &b in value.get(start..end).unwrap_or_default() {
        if b == b' ' {
            if !space {
                out.push(b' ');
            }
            space = true;
        } else {
            out.push(b);
            space = false;
        }
    }
}

/// HMAC-SHA256 (RFC 2104) of the concatenation of `parts` under `key`.
pub(crate) fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > block.len() {
        for (b, k) in block.iter_mut().zip(Sha256::digest(key).iter()) {
            *b = *k;
        }
    } else {
        for (b, k) in block.iter_mut().zip(key) {
            *b = *k;
        }
    }
    let mut inner = Sha256::new();
    inner.update(block.map(|b| b ^ 0x36));
    for part in parts {
        inner.update(part);
    }
    let inner = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(block.map(|b| b ^ 0x5c));
    outer.update(inner);
    outer.finalize().into()
}

/// Lowercase hex, two digits a byte.
pub(crate) fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for &b in bytes {
        out.extend(HEX.get(usize::from(b >> 4)).map(|&d| char::from(d)));
        out.extend(HEX.get(usize::from(b & 0x0f)).map(|&d| char::from(d)));
    }
    out
}

/// Lowercase hex back to bytes; `None` unless it is exactly `N` bytes of it.
pub(crate) fn unhex<const N: usize>(text: &[u8]) -> Option<[u8; N]> {
    if text.len() != N.checked_mul(2)? {
        return None;
    }
    let mut out = [0u8; N];
    for (byte, pair) in out.iter_mut().zip(text.chunks(2)) {
        let digit = |d: u8| match d {
            b'0'..=b'9' | b'a'..=b'f' => hex_digit(d),
            _ => None,
        };
        *byte = digit(*pair.first()?)? << 4 | digit(*pair.get(1)?)?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    /// RFC 4231, test cases 1, 2 and 6 (a key longer than the block).
    #[test]
    fn hmac_as_rfc_4231_gives_it() {
        assert_eq!(
            hex(&hmac(&[0x0b; 20], &[b"Hi There"])),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        assert_eq!(
            hex(&hmac(b"Jefe", &[b"what do ya want ", b"for nothing?"])),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert_eq!(
            hex(&hmac(
                &[0xaa; 131],
                &[b"Test Using Larger Than Block-Size Key - Hash Key First"]
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
        assert_eq!(h("0b0c"), [0x0b, 0x0c]);
    }

    #[test]
    fn uris_are_encoded_one_way() {
        let canon = |target: &str| {
            let r = Request {
                method: "GET",
                target,
                fields: &[],
            };
            let c = canonical_request(&r, &[], b"x").unwrap();
            String::from_utf8(c).unwrap()
        };
        // However a client escapes it, a path names one canonical form.
        assert_eq!(canon("/b/a%20b"), canon("/b/a%20b"));
        assert_eq!(canon("/b/a~b"), canon("/b/a%7Eb"));
        assert!(canon("/b/a b").starts_with("GET\n/b/a%20b\n"));
        assert!(canon("/b/%e2%82%ac").starts_with("GET\n/b/%E2%82%AC\n"));
        // The query: sorted, every parameter with `=`, `/` escaped.
        assert!(
            canon("/b?prefix=a/b&list-type=2&x")
                .starts_with("GET\n/b\nlist-type=2&prefix=a%2Fb&x=\n")
        );
        assert!(
            canonical_request(
                &Request {
                    method: "GET",
                    target: "/b/%zz",
                    fields: &[]
                },
                &[],
                b""
            )
            .is_err()
        );
    }

    #[test]
    fn values_are_trimmed() {
        let mut out = Vec::new();
        trimmed(&mut out, b"  a   b  c\t");
        assert_eq!(out, b"a b c");
        let mut out = Vec::new();
        trimmed(&mut out, b"   ");
        assert_eq!(out, b"");
    }

    #[test]
    fn hex_both_ways() {
        assert_eq!(hex(&[0, 0xab, 0xff]), "00abff");
        assert_eq!(unhex::<3>(b"00abff"), Some([0, 0xab, 0xff]));
        assert_eq!(unhex::<3>(b"00ABFF"), None);
        assert_eq!(unhex::<3>(b"00abf"), None);
    }
}
