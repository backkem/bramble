//! An app made of a folder (decision 0117): what is in its `public/` is served as it is, and every other request
//! goes to the script `server.js`, on codelib's JavaScript engine. The files lie in the app as data, so the app is one
//! file, and needs no place in a store and no settings.
//!
//! The script reads its bucket as decision 0046 has it: a run that reads what was not fetched yet ends, the rest is
//! fetched, and the script runs again, up to [`MAX_RUNS`] times.

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;

/// The script, by its path in the folder; what is served begins with [`PUBLIC`].
pub const SCRIPT: &str = "server.js";
/// The folder whose files anybody may have.
pub const PUBLIC: &str = "public/";
/// What the script finds beside `host`: `store`.
pub const STORE: &str = include_str!("store.js");
/// The most runs of the script for one request.
pub const MAX_RUNS: u32 = 32;

/// The path in the folder that a request's target names; a directory's is its `index.html`. `None` for one that leads
/// anywhere else.
pub fn file(target: &str) -> Option<String> {
    let path = target.split('?').next()?.strip_prefix('/')?;
    let (mut bytes, mut from) = (Vec::with_capacity(path.len()), path.bytes());
    while let Some(b) = from.next() {
        bytes.push(if b == b'%' {
            let mut digit = || char::from(from.next()?).to_digit(16);
            u8::try_from(digit()? * 16 + digit()?).ok()?
        } else {
            b
        });
    }
    let mut path = String::from_utf8(bytes).ok()?;
    if path.is_empty() || path.ends_with('/') {
        path.push_str("index.html");
    }
    let plain = path.split('/').all(|part| !part.starts_with('.'));
    plain.then(|| format!("{PUBLIC}{path}"))
}

/// The content type of a file, by its name's ending.
pub fn kind(name: &str) -> &'static str {
    match name.rsplit_once('.').map_or("", |(_, ending)| ending) {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "txt" | "md" => "text/plain; charset=utf-8",
        "json" => "application/json",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_reaches_only_what_is_public() {
        for (target, name) in [
            ("/", Some("public/index.html")),
            ("/a/", Some("public/a/index.html")),
            ("/a%20b.png?x=/../", Some("public/a b.png")),
            ("/server.js", Some("public/server.js")),
            ("/../server.js", None),
            ("/%2e%2e/server.js", None),
            ("/.git/config", None),
            ("/%zz", None),
            ("a", None),
        ] {
            assert_eq!(file(target).as_deref(), name, "{target}");
        }
        assert_eq!(kind("a.b/index.html"), "text/html; charset=utf-8");
    }
}
