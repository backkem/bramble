//! Base64 (RFC 4648 §4, with padding: `Signature` and `Content-Digest`, RFC 9421 and RFC 9530
//! byte sequences) and base64url (§5, without padding: a context or an instance statement in a
//! field). One spelling each: decoding refuses what encoding the same bytes would not write.

use alloc::string::String;
use alloc::vec::Vec;

const STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn encode_with(bytes: &[u8], alphabet: &[u8; 64], pad: bool) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3).saturating_mul(4));
    for chunk in bytes.chunks(3) {
        let b = [
            chunk.first().copied().unwrap_or(0),
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        let take = chunk.len().saturating_add(1);
        for i in 0..4usize {
            if i < take {
                let shift = 18u32.saturating_sub(6u32.saturating_mul(i as u32));
                let at = ((n >> shift) & 63) as usize;
                out.push(char::from(alphabet.get(at).copied().unwrap_or(b'A')));
            } else if pad {
                out.push('=');
            }
        }
    }
    out
}

fn decode_with(text: &[u8], alphabet: &[u8; 64], pad: bool) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((text.len() / 4).saturating_mul(3).saturating_add(3));
    let value = |c: u8| alphabet.iter().position(|&a| a == c).map(|p| p as u32);
    let body = if pad {
        if !text.len().is_multiple_of(4) {
            return None;
        }
        text.strip_suffix(b"==")
            .or_else(|| text.strip_suffix(b"="))
            .unwrap_or(text)
    } else {
        text
    };
    if body.len() % 4 == 1 {
        return None;
    }
    for chunk in body.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= value(c)? << (18u32.saturating_sub(6u32.saturating_mul(i as u32)));
        }
        let bytes = n.to_be_bytes();
        let got = chunk.len().saturating_sub(1);
        out.extend_from_slice(bytes.get(1..1usize.saturating_add(got))?);
    }
    // One spelling: the bits a short last group leaves over are zero, and the padding is what
    // encoding writes.
    let again = encode_with(&out, alphabet, pad);
    (again.as_bytes() == text).then_some(out)
}

/// `bytes` in base64, padded.
#[cfg(test)]
pub(crate) fn encode(bytes: &[u8]) -> String {
    encode_with(bytes, STD, true)
}

/// Base64, padded, in its one spelling.
pub(crate) fn decode(text: &[u8]) -> Option<Vec<u8>> {
    decode_with(text, STD, true)
}

/// `bytes` in base64url, not padded.
pub(crate) fn encode_url(bytes: &[u8]) -> String {
    encode_with(bytes, URL, false)
}

/// Base64url, not padded, in its one spelling.
pub(crate) fn decode_url(text: &[u8]) -> Option<Vec<u8>> {
    decode_with(text, URL, false)
}
