//! The workbench's page and what it asks: requests read, answers written.
//!
//! One page shows the console and types into it, over plain requests, since the box's way in
//! carries no WebSocket (decision 0030): `GET /screen` is the output from the last screenful on, an answer
//! that never ends; `POST /keys` is what was typed, one request at a time so that it stays in
//! order; `POST /size` the window's size, `<columns> <rows>`. Where the guest has a
//! microphone, `GET /hears` is what the person is told of it; `POST /hears/<n>` what is said to the program
//! that was the so-many-th to listen, as the console tells; and `DELETE /hears/<n>` that no more comes. The terminal itself is files the
//! owner brings beside the image: `GET /<name>` is the file `page-<name>`, and `GET /view/<path>`, for the terminal that
//! draws itself (decision 0116), `page-view.<path>` in small letters and with dots for the slashes.
//!
//! `GET /apps/<name>.wasm` is the file of an app deployed from here (decision 0109): the node is asked
//! for it and its answer handed on. Nothing of the home, nor of the store but that, is reached so.
//!
//! Who may open it is not decided here: the node asks its access core about every request before
//! it brings it (decision 0096).

use bramble_http_wire::{Request, RequestTarget};

/// The page.
pub const PAGE: &str = include_str!("../page/index.html");
/// Its script, `workbench.js`.
pub const SCRIPT: &str = include_str!("../page/workbench.js");

/// What a request asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    /// The page.
    Page,
    /// Its script.
    Script,
    /// A file of the page's, by its name on the disk of files.
    File(String),
    /// The console's output, from here on.
    Screen,
    /// These bytes typed.
    Keys(Vec<u8>),
    /// The window's size: columns, rows.
    Size(u16, u16),
    /// Whether a program there can hear, and what the person is told of that.
    Hears,
    /// What is said, for the program that was the so-many-th to listen: 16-bit samples, least byte first; none: the microphone is
    /// closed.
    Sound(u32, Option<Vec<u8>>),
    /// The file of the app of this name.
    App(String),
}

/// What `request` with its `body` asks for, or the status and words it is refused with.
pub fn call(request: &Request, body: &[u8]) -> Result<Call, (u16, &'static str)> {
    let RequestTarget::Origin(path) = &request.target else {
        return Err((400, "not a request for this page"));
    };
    let path = path.split('?').next().unwrap_or_default();
    match (request.method.as_str(), path) {
        ("GET", "/") => Ok(Call::Page),
        ("GET", "/workbench.js") => Ok(Call::Script),
        ("GET", "/screen") => Ok(Call::Screen),
        ("POST", "/keys") => Ok(Call::Keys(body.to_vec())),
        ("POST", "/size") => std::str::from_utf8(body)
            .ok()
            .and_then(|text| text.split_once(' '))
            .and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?)))
            .filter(|(c, r)| (2..=1000).contains(c) && (2..=1000).contains(r))
            .map(|(c, r)| Call::Size(c, r))
            .ok_or((400, "not `<columns> <rows>`")),
        ("GET", "/hears") => Ok(Call::Hears),
        ("POST" | "DELETE", path) if path.starts_with("/hears/") => path
            .strip_prefix("/hears/")
            .and_then(|count| count.parse().ok())
            .filter(|_| body.len().is_multiple_of(2))
            .map(|count| Call::Sound(count, (request.method == "POST").then(|| body.to_vec())))
            .ok_or((400, "not whole samples for the so-many-th that listens")),
        ("GET", path) if path.starts_with("/apps/") => path
            .strip_prefix("/apps/")
            .and_then(|name| name.strip_suffix(".wasm"))
            .filter(|name| {
                (1..=63).contains(&name.len())
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
            .map(|name| Call::App(name.to_owned()))
            .ok_or((404, "no app's file has that name")),
        ("GET", path) => {
            let name = path.strip_prefix('/').unwrap_or_default();
            // The disk's names have no slashes and no large letters.
            let name = if name.starts_with("view/") {
                name.replace('/', ".").to_ascii_lowercase()
            } else {
                name.to_owned()
            };
            let known = !name.is_empty()
                && name.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.'
                });
            known
                .then(|| Call::File(format!("page-{name}")))
                .ok_or((404, "no such file"))
        }
        _ => Err((405, "the page asks GET, and POST /keys, /size and /hears")),
    }
}

/// What the node is asked for the file of the app `name`.
pub fn image_of(name: &str) -> Vec<u8> {
    let head =
        format!("GET /_apps/{name}/image HTTP/1.1\r\nHost: box\r\nConnection: close\r\n\r\n");
    head.into_bytes()
}

/// An answer's fields beside its length: its type, and what keeps the page to itself.
pub fn fields(name: &str) -> Vec<(String, Vec<u8>)> {
    let kind = match name.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("txt") => "text/plain; charset=utf-8",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    };
    [
        ("Content-Type", kind),
        // The terminal sets styles of its own, and may be WebAssembly; nothing else comes from anywhere but this page, and
        // no other page may hold it in a frame.
        (
            "Content-Security-Policy",
            "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; \
             connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        ),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
        ("Cross-Origin-Resource-Policy", "same-origin"),
        ("Cross-Origin-Opener-Policy", "same-origin"),
        ("Cache-Control", "no-store"),
    ]
    .map(|(n, v)| (n.to_owned(), v.as_bytes().to_vec()))
    .into()
}

/// The head of an answer that ends when its connection does.
pub fn endless() -> Vec<u8> {
    let mut out = b"HTTP/1.1 200 OK\r\n".to_vec();
    for (name, value) in fields("") {
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(b": ");
        out.extend_from_slice(&value);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b"Connection: close\r\n\r\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(head: &str, body: &[u8]) -> Result<Call, (u16, &'static str)> {
        let text = format!(
            "{head} HTTP/1.1\r\nHost: workbench\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        let (request, _) = bramble_http_wire::request(text.as_bytes())
            .unwrap()
            .unwrap();
        call(&request, body)
    }

    #[test]
    fn what_the_page_asks_is_read() {
        assert_eq!(ask("GET /", b""), Ok(Call::Page));
        assert_eq!(ask("GET /workbench.js", b""), Ok(Call::Script));
        assert_eq!(ask("GET /screen?again", b""), Ok(Call::Screen));
        assert_eq!(
            ask("GET /xterm.js", b""),
            Ok(Call::File("page-xterm.js".into()))
        );
        assert_eq!(
            ask("GET /view/gfx-shim/common-Bk.js", b""),
            Ok(Call::File("page-view.gfx-shim.common-bk.js".into()))
        );
        assert_eq!(
            ask("POST /keys", b"\x1b[A"),
            Ok(Call::Keys(b"\x1b[A".to_vec()))
        );
        assert_eq!(ask("POST /size", b"134 40"), Ok(Call::Size(134, 40)));
        assert_eq!(ask("GET /hears", b""), Ok(Call::Hears));
        assert_eq!(
            ask("POST /hears/3", b"\x01\x02"),
            Ok(Call::Sound(3, Some(vec![1, 2])))
        );
        assert_eq!(ask("DELETE /hears/3", b""), Ok(Call::Sound(3, None)));
        assert_eq!(
            ask("GET /apps/lab-spin.wasm", b""),
            Ok(Call::App("lab-spin".into()))
        );
    }

    #[test]
    fn anything_else_is_refused() {
        for (head, body, status) in [
            ("GET /../settings", &b""[..], 404),
            ("GET /Settings", b"", 404),
            ("GET /keys/x", b"", 404),
            ("GET /view/a_b.js", b"", 404),
            ("GET /other/view/x.js", b"", 404),
            ("GET /apps/", b"", 404),
            ("GET /apps/.wasm", b"", 404),
            ("GET /apps/lab-spin", b"", 404),
            ("GET /apps/../settings.wasm", b"", 404),
            ("GET /apps/a/b.wasm", b"", 404),
            ("GET /apps/a%2Fb.wasm", b"", 404),
            ("GET /apps/a%20b.wasm", b"", 404),
            ("GET /apps/A.wasm", b"", 404),
            ("DELETE /apps/lab-spin.wasm", b"", 405),
            ("DELETE /", b"", 405),
            ("POST /", b"", 405),
            ("POST /size", b"134x40", 400),
            ("POST /size", b"0 40", 400),
            ("POST /hears/", b"", 400),
            ("POST /hears/x", b"", 400),
            ("POST /hears/3", b"\x01", 400),
            ("POST /size", b"70000 40", 400),
        ] {
            assert_eq!(ask(head, body).unwrap_err().0, status, "{head}");
        }
    }

    #[test]
    fn the_files_it_loads_are_its_own() {
        for file in [
            "xterm.js",
            "xterm.css",
            "addon-fit.js",
            "addon-webgl.js",
            "./view/view-host.js",
        ] {
            assert!(SCRIPT.contains(&format!("\"{file}\"")), "{file}");
        }
        assert!(PAGE.contains("\"workbench.js\""));
        assert!(
            !PAGE.contains("<script>"),
            "the policy lets no inline script run"
        );
        assert!(endless().ends_with(b"\r\n\r\n"));
    }
}
