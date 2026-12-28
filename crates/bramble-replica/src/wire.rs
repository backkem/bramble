//! The store interface's paths, listings and an app's log line, as text.

/// The object's path at the store interface: every byte but letters, digits and `-._~/` as `%XX`.
/// `None` for a key that is no name: empty, over 512 bytes, or with an empty, `.` or `..` part.
pub(crate) fn object_path(bucket: &str, key: &[u8]) -> Option<String> {
    if key.is_empty() || key.len() > 512 {
        return None;
    }
    if key
        .split(|b| *b == b'/')
        .any(|part| matches!(part, b"" | b"." | b".."))
    {
        return None;
    }
    Some(format!("/{bucket}/{}", encoded(key)))
}

/// The most pages of a listing asked for one `list`. The store gives at most 1,000 keys a page.
pub(crate) const PAGES: usize = 10;

/// The path that lists the bucket's keys that begin with `prefix`, from the page that `from` names
/// (`next_page`) or from the first; `None` for a prefix over 512 bytes.
pub(crate) fn list_path(bucket: &str, prefix: &[u8], from: Option<&str>) -> Option<String> {
    let prefix = (prefix.len() <= 512).then(|| encoded(prefix).replace('/', "%2F"))?;
    let from = from.map(|t| format!("&continuation-token={}", encoded(t.as_bytes())));
    let from = from.unwrap_or_default();
    Some(format!(
        "/{bucket}?list-type=2&encoding-type=url&max-keys=1000&prefix={prefix}{from}"
    ))
}

/// Where a listing goes on, if this page is not its last.
pub(crate) fn next_page(body: &[u8]) -> Option<&str> {
    let rest = std::str::from_utf8(body).ok()?;
    let token = rest.split_once("<NextContinuationToken>")?.1;
    Some(token.split_once("</NextContinuationToken>")?.0)
}

fn encoded(key: &[u8]) -> String {
    let mut out = String::with_capacity(key.len());
    for &b in key {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The keys of a listing (S3's `ListBucketResult`, asked with `encoding-type=url`), a line each;
/// `None` if it is not one. A key with a line end in it is left out.
pub(crate) fn listed(body: &[u8]) -> Option<Vec<u8>> {
    let mut rest = std::str::from_utf8(body).ok()?;
    if !rest.contains("<ListBucketResult") {
        return None;
    }
    let mut out = Vec::new();
    while let Some((_, after)) = rest.split_once("<Contents>") {
        let (one, tail) = after.split_once("</Contents>")?;
        let key = one.split_once("<Key>")?.1.split_once("</Key>")?.0;
        let key = decoded(key)?;
        if !key.contains(&b'\n') {
            out.extend_from_slice(&key);
            out.push(b'\n');
        }
        rest = tail;
    }
    Some(out)
}

fn decoded(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        out.push(if b == b'%' {
            let mut digit = || char::from(bytes.next()?).to_digit(16);
            u8::try_from(digit()? * 16 + digit()?).ok()?
        } else {
            b
        });
    }
    Some(out)
}

/// The line an app logs, as the box's host takes it (decision 0101): its text, on one line.
pub(crate) fn log_line(line: &[u8]) -> String {
    let text = String::from_utf8_lossy(line);
    text.replace('\n', "\\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_stays_in_its_bucket() {
        assert_eq!(
            object_path("board", b"note/1 a").unwrap(),
            "/board/note/1%20a"
        );
        assert_eq!(
            object_path("board", b"a?x=1#%").unwrap(),
            "/board/a%3Fx%3D1%23%25"
        );
        for out in [
            &b""[..],
            b"/",
            b"../other/x",
            b"a/../../other",
            b"a//b",
            b"./a",
            &[b'a'; 513],
        ] {
            assert_eq!(object_path("board", out), None);
        }
    }

    #[test]
    fn a_listing_gives_its_keys_as_they_were_put() {
        let xml = b"<ListBucketResult><Contents><Key>note/1%20a</Key></Contents>\
            <Contents><Key>caf%C3%A9</Key></Contents><Contents><Key>x%0Ay</Key></Contents></ListBucketResult>";
        assert_eq!(listed(xml).unwrap(), "note/1 a\ncaf\u{e9}\n".as_bytes());
        assert_eq!(listed(b"<Error/>"), None);
        assert_eq!(listed(b"<ListBucketResult><Contents><Key>%4"), None);
    }

    #[test]
    fn a_listing_goes_on_where_its_page_says() {
        let first = b"<ListBucketResult><IsTruncated>true</IsTruncated>\
            <NextContinuationToken>6e6f74</NextContinuationToken></ListBucketResult>";
        let next = next_page(first);
        assert_eq!(next, Some("6e6f74"));
        assert_eq!(
            list_path("board", b"note/", next).unwrap(),
            "/board?list-type=2&encoding-type=url&max-keys=1000&prefix=note%2F&continuation-token=6e6f74"
        );
        let last = b"<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>";
        assert_eq!(next_page(last), None);
        assert!(!list_path("board", b"", None).unwrap().contains("token"));
        assert_eq!(list_path("board", &[b'a'; 513], None), None);
    }

    #[test]
    fn a_log_line_is_one_line() {
        assert_eq!(log_line(b"a b\nc"), "a b\\nc\n");
    }
}
