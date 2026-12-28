//! What a program puts on the clipboard (`OSC 52`).

/// The text in `<where>;<base64>`; none if it asks what is there, or is no text.
#[must_use]
pub fn copied(said: &[u8]) -> Option<String> {
    let at = said.iter().position(|byte| *byte == b';')?;
    let (mut bits, mut count, mut bytes) = (0_u32, 0, Vec::new());
    for byte in said[at + 1..].iter().filter(|byte| **byte != b'=') {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        (bits, count) = (bits << 6 | u32::from(value), count + 6);
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
        }
    }
    String::from_utf8(bytes)
        .ok()
        .filter(|text| !text.is_empty())
}
