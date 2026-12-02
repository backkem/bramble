//! From a request target to the object key it names, and from an object key to the store's path.
//!
//! A target is the path of an origin-form request target (`/css/pages.css?v=3`): the query is
//! dropped, the path percent-decoded, and the result must be a **key**: UTF-8, no control bytes
//! and no backslash, segments separated by `/` that are neither empty nor `.` nor `..`. A path
//! that ends in `/` (and `/` itself) names its folder's index document. Everything else is refused
//! rather than guessed at:
//!
//! | target | answer | why |
//! |---|---|---|
//! | longer than [`MAX_TARGET`] | `414` | a bound |
//! | not starting with `/` (`*`, `http://…`) | `400` | the router sends origin-form only |
//! | `%` not followed by two hex digits | `400` | not a percent-encoding |
//! | not UTF-8 after decoding | `400` | S3 keys are UTF-8 |
//! | a control byte, or `\`, after decoding | `400` | no key the owner can put through a browser holds one, and some servers read `\` as `/` |
//! | an empty, `.` or `..` segment, after decoding (`//`, `/a/./b`, `/%2e%2e/x`) | `400` | keys have no folders to climb; a cache or proxy in front might resolve them differently from the store |
//!
//! Decoding comes first, so `%2F` is a `/` and `%2e%2e` is `..`: a check never sees a different
//! path from the one the store is asked for.

/// The longest request target read, in bytes.
pub const MAX_TARGET: usize = 2048;

/// The longest object key the store holds, bucket included (`docs/protocol.md`, "Store
/// interface").
pub const MAX_KEY: usize = 250;

/// Why a target names no key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refused {
    /// `400`, and why.
    BadRequest(&'static str),
    /// `414`: longer than [`MAX_TARGET`].
    TooLong,
}

/// The key under the bucket that `target` names: `prefix`, then the decoded path, with `index`
/// for a folder.
pub fn name(target: &str, prefix: &str, index: &str) -> Result<String, Refused> {
    if target.len() > MAX_TARGET {
        return Err(Refused::TooLong);
    }
    let path = target.split('?').next().unwrap_or_default();
    let Some(rest) = path.strip_prefix('/') else {
        return Err(Refused::BadRequest("the target is not a path"));
    };
    if rest.contains('#') {
        return Err(Refused::BadRequest("a fragment in the target"));
    }
    let decoded = decode(rest.as_bytes()).ok_or(Refused::BadRequest("a % that is not %XX"))?;
    let decoded =
        String::from_utf8(decoded).map_err(|_| Refused::BadRequest("a path that is not UTF-8"))?;
    if decoded.bytes().any(|b| b.is_ascii_control() || b == b'\\') {
        return Err(Refused::BadRequest(
            "a control byte or a backslash in the path",
        ));
    }
    let mut key = String::with_capacity(prefix.len() + decoded.len() + index.len());
    key.push_str(prefix);
    key.push_str(&decoded);
    if decoded.is_empty() || decoded.ends_with('/') {
        key.push_str(index);
    }
    if !is_key(&key) {
        return Err(Refused::BadRequest(
            "an empty, `.` or `..` segment in the path",
        ));
    }
    Ok(key)
}

/// Whether `text` is a key as Pages reads one: not empty; segments separated by `/`, none
/// empty, `.` or `..`; no control byte and no backslash.
pub fn is_key(text: &str) -> bool {
    !text.is_empty()
        && !text.bytes().any(|b| b.is_ascii_control() || b == b'\\')
        && text
            .split('/')
            .all(|s| !s.is_empty() && s != "." && s != "..")
}

/// Whether `name` is a bucket name as the store interface takes one: 3 to 63 of `a-z 0-9 . -`,
/// a letter or digit at each end, no `..`.
pub fn is_bucket(name: &str) -> bool {
    let b = name.as_bytes();
    let edge = |c: Option<&u8>| c.is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    (3..=63).contains(&b.len())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'.' || *c == b'-')
        && edge(b.first())
        && edge(b.last())
        && !name.contains("..")
}

/// The store interface's path for `key` in `bucket`: `/<bucket>/<key>`, the key percent-encoded
/// (every byte but `A-Z a-z 0-9 - . _ ~ /` as `%XX`), so that the store decodes it to exactly
/// `key`.
pub fn store_path(bucket: &str, key: &str) -> String {
    let mut out = String::with_capacity(2 + bucket.len() + key.len() * 3);
    out.push('/');
    out.push_str(bucket);
    out.push('/');
    for &b in key.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Whether the store could hold `key` in `bucket` at all: the whole object key within
/// [`MAX_KEY`] bytes.
pub fn fits(bucket: &str, key: &str) -> bool {
    bucket.len() + 1 + key.len() <= MAX_KEY
}

/// `bytes` percent-decoded; `None` if a `%` is not followed by two hex digits.
fn decode(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'%' {
            let hex = bytes.get(i + 1..i + 3)?;
            let text = std::str::from_utf8(hex).ok()?;
            if !text.bytes().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            out.push(u8::from_str_radix(text, 16).ok()?);
            i += 3;
        } else {
            out.push(b);
            i += 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn named(target: &str) -> Result<String, Refused> {
        name(target, "", "index.html")
    }

    #[test]
    fn paths_name_keys_and_folders_their_index() {
        assert_eq!(named("/"), Ok("index.html".to_owned()));
        assert_eq!(named("/?utm=x"), Ok("index.html".to_owned()));
        assert_eq!(named("/index.html"), Ok("index.html".to_owned()));
        assert_eq!(named("/css/pages.css?v=3"), Ok("css/pages.css".to_owned()));
        assert_eq!(named("/docs/"), Ok("docs/index.html".to_owned()));
        assert_eq!(named("/a%20b/c%2Bd+e"), Ok("a b/c+d+e".to_owned()));
        assert_eq!(named("/a%2Fb"), Ok("a/b".to_owned()), "%2F is a /");
        assert_eq!(named("/caf%C3%A9.html"), Ok("café.html".to_owned()));
        assert_eq!(
            name("/img/", "public/", "home.htm"),
            Ok("public/img/home.htm".to_owned())
        );
        // No redirect from a folder without its slash: `/docs` names the object `docs`.
        assert_eq!(named("/docs"), Ok("docs".to_owned()));
    }

    #[test]
    fn what_is_refused() {
        let bad = |t: &str| matches!(named(t), Err(Refused::BadRequest(_)));
        for t in [
            "*",
            "http://pages/x",
            "x",
            "",
            "//",
            "/a//b",
            "/./a",
            "/a/.",
            "/a/..",
            "/../etc/passwd",
            "/%2e%2e/x",
            "/%2E%2e%2Fx",
            "/a/%2F/b",
            "/%",
            "/%4",
            "/%zz",
            "/%00",
            "/a%0Ab",
            "/a\\b",
            "/a%5Cb",
            "/%FF",
            "/a#b",
        ] {
            assert!(bad(t), "{t:?} gave {:?}", named(t));
        }
        let long = format!("/{}", "a".repeat(MAX_TARGET));
        assert_eq!(named(&long), Err(Refused::TooLong));
        let just = format!("/{}", "a".repeat(MAX_TARGET - 1));
        assert!(named(&just).is_ok());
    }

    #[test]
    fn store_paths_decode_back_to_the_key() {
        assert_eq!(store_path("web", "index.html"), "/web/index.html");
        assert_eq!(store_path("web", "a b/c+d"), "/web/a%20b/c%2Bd");
        assert_eq!(store_path("web", "café"), "/web/caf%C3%A9");
        assert!(fits("web", &"a".repeat(MAX_KEY - 4)));
        assert!(!fits("web", &"a".repeat(MAX_KEY - 3)));
    }

    #[test]
    fn buckets() {
        for ok in ["web", "a.b-c", "123", &"a".repeat(63)] {
            assert!(is_bucket(ok), "{ok}");
        }
        for bad in [
            "ab",
            "Web",
            "-ab",
            "ab-",
            "a..b",
            "a_b",
            &"a".repeat(64),
            "",
        ] {
            assert!(!is_bucket(bad), "{bad}");
        }
    }

    proptest! {
        #[test]
        fn no_target_makes_it_panic(target in "\\PC{0,64}", raw in proptest::collection::vec(any::<u8>(), 0..64)) {
            let _ = named(&target);
            let _ = named(&String::from_utf8_lossy(&raw));
        }

        /// Every key a target names is a key, and the store's path for it decodes to it.
        #[test]
        fn a_named_key_round_trips_through_the_store_path(
            segments in proptest::collection::vec("[a-zA-Z0-9 ._~+%/-]{1,8}", 1..5),
            folder in any::<bool>(),
        ) {
            let mut target = format!("/{}", segments.join("/"));
            if folder {
                target.push('/');
            }
            if let Ok(key) = named(&target) {
                prop_assert!(is_key(&key));
                let path = store_path("web", &key);
                let back = decode(path.strip_prefix("/web/").unwrap().as_bytes()).unwrap();
                prop_assert_eq!(back, key.as_bytes().to_vec());
            }
        }

        /// A path made of plain segments always names exactly those segments.
        #[test]
        fn plain_segments_are_taken_as_they_are(
            segments in proptest::collection::vec("[a-z0-9][a-z0-9._-]{0,8}", 1..5),
        ) {
            prop_assume!(segments.iter().all(|s| s != "." && s != ".."));
            let target = format!("/{}", segments.join("/"));
            prop_assert_eq!(named(&target), Ok(segments.join("/")));
        }
    }
}
