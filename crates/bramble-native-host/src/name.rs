//! The name a box gives itself for people (decision 0093), as its node takes it typed and says it on
//! a line: a space, and any other byte that is not printable or that the lines use, as `%XX`.

use bramble_name::Name;

/// What a name must be, in words for the person who typed something else.
pub use bramble_name::RULE;

/// The line that gives a running box the name `name`, or takes its name away: the node's command
/// `name`, as [`Handle::rename`](crate::Handle::rename) types it, for a program that types to a
/// box by another way.
pub fn name_line(name: Option<&Name>) -> String {
    let Some(name) = name else {
        return "name \"\"".to_owned();
    };
    let mut line = "name ".to_owned();
    for &b in name.as_bytes() {
        // A name holds no `"` and no `\`.
        if b.is_ascii_graphic() && b != b'%' && b != b'@' {
            line.push(char::from(b));
        } else {
            line.push_str(&format!("%{b:02X}"));
        }
    }
    line
}

/// The name a line of the node says as `text`, as it is read.
pub fn said(text: &str) -> String {
    let mut out = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((&b, after)) = rest.split_first() {
        let hex = after.get(..2).filter(|_| b == b'%');
        let byte = hex
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(byte.unwrap_or(b));
        rest = match byte {
            Some(_) => after.get(2..).unwrap_or_default(),
            None => after,
        };
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_typed_as_the_node_reads_it() {
        let typed = |n: &str| name_line(Some(&Name::new(n).unwrap()));
        assert_eq!(typed("Pixel 10a"), "name Pixel%2010a");
        assert_eq!(typed("Zo\u{eb} @ 5%"), "name Zo%C3%AB%20%40%205%25");
        assert_eq!(name_line(None), "name \"\"");
        for n in ["Pixel 10a", "\u{96fb}\u{8a71}, a/b", "5%25"] {
            assert_eq!(said(typed(n).strip_prefix("name ").unwrap()), n);
        }
    }
}
