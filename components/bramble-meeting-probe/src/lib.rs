//! A stand-in for the world beyond a box's HTTP edge device in scenarios (decision 0067, section
//! 13.4): the edge device's trial image carries each request to it as a forward proxy would, in
//! absolute form on TCP port 3128, and it answers by rule, as no relay would, and journals each
//! request line. Not part of any box.
//!
//! The rules, in order of arrival: a `GET` is answered `200` with a body no relay would send; any
//! other plain request `403`; the first WebSocket upgrade `403` too; every later upgrade is
//! accepted, sent the text messages `one` and `two`, and closed with 1000. **Every answer but a
//! switch carries a forged `bramble-refused`**, which the box's node must strip: a device hears
//! no refusal of its box that its box did not make. `src/lib.rs` is that logic;
//! `src/component.rs` the glue (world `wasmnet:app/app`), compiled for wasm only.

extern crate alloc;

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;

/// The forged refusal every answer but a switch carries.
pub const FORGED: (&str, &str) = ("bramble-refused", "forged by the relay");

/// The port it listens on.
pub const PORT: u16 = 3128;
/// The largest request head it reads.
pub const MAX_HEAD: usize = 8 * 1024;

/// A request's head, as the probe reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    /// `METHOD target HTTP/1.1`, as sent.
    pub line: String,
    /// The method.
    pub method: String,
    /// The request target: in absolute form when the sender is a proxy's client.
    pub target: String,
    /// The `Content-Length`, 0 when there is none.
    pub length: usize,
    /// The `Sec-WebSocket-Key` of an upgrade to a WebSocket.
    pub websocket_key: Option<String>,
}

impl Head {
    /// Whether the target is in absolute form (`scheme://authority/...`).
    pub fn absolute(&self) -> bool {
        self.target.starts_with("http://") || self.target.starts_with("https://")
    }
}

/// The head at the start of `buf` once whole, and its length; `Err` for what is not a request.
pub fn head(buf: &[u8]) -> Option<Result<(Head, usize), &'static str>> {
    let end = buf.windows(4).position(|w| w == b"\r\n\r\n")?;
    let text = match std::str::from_utf8(buf.get(..end).unwrap_or_default()) {
        Ok(t) => t,
        Err(_) => return Some(Err("a head that is not text")),
    };
    let mut lines = text.split("\r\n");
    let line = lines.next().unwrap_or_default().to_owned();
    let mut parts = line.split(' ');
    let (Some(method), Some(target), Some("HTTP/1.1"), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Some(Err("not a request line"));
    };
    let (method, target) = (method.to_owned(), target.to_owned());
    let mut length = 0;
    let mut upgrade = false;
    let mut key = None;
    for l in lines {
        let Some((name, value)) = l.split_once(':') else {
            return Some(Err("a field without a colon"));
        };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => match value.parse() {
                Ok(n) => length = n,
                Err(_) => return Some(Err("a bad Content-Length")),
            },
            "upgrade" => upgrade = value.eq_ignore_ascii_case("websocket"),
            "sec-websocket-key" => key = Some(value.to_owned()),
            _ => {}
        }
    }
    let websocket_key = if upgrade { key } else { None };
    Some(Ok((
        Head {
            line,
            method,
            target,
            length,
            websocket_key,
        },
        end + 4,
    )))
}

/// What the probe answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// A whole answer, then the connection closed.
    Answer(Vec<u8>),
    /// The upgrade's `101`, then these frames, then the connection closed.
    WebSocket(Vec<u8>, Vec<Vec<u8>>),
}

impl Reply {
    /// The status it answers with.
    pub fn status(&self) -> u16 {
        match self {
            Reply::Answer(a) => a
                .get(9..12)
                .and_then(|s| std::str::from_utf8(s).ok())
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            Reply::WebSocket(..) => 101,
        }
    }
}

fn answer(status: &str, fields: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status}\r\n");
    for (n, v) in fields {
        out.push_str(&format!("{n}: {v}\r\n"));
    }
    out.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ));
    let mut out = out.into_bytes();
    out.extend_from_slice(body);
    out
}

/// A server's frame: final, unmasked.
fn frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![
        0x80 | opcode,
        u8::try_from(payload.len()).unwrap_or(125).min(125),
    ];
    out.extend_from_slice(payload.get(..125.min(payload.len())).unwrap_or_default());
    out
}

/// The probe's rules: how many upgrades it has seen decides the next one.
#[derive(Debug, Default)]
pub struct Rules {
    upgrades: u32,
}

impl Rules {
    /// The reply to `head`.
    pub fn reply(&mut self, head: &Head) -> Reply {
        let refused = || answer("403 Forbidden", &[FORGED], b"");
        if let Some(key) = &head.websocket_key {
            self.upgrades += 1;
            if self.upgrades == 1 {
                return Reply::Answer(refused());
            }
            let head = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                bramble_http_wire::accept_for_text(key)
            );
            let mut close = 1000u16.to_be_bytes().to_vec();
            close.extend_from_slice(b"done");
            return Reply::WebSocket(
                head.into_bytes(),
                vec![frame(1, b"one"), frame(1, b"two"), frame(8, &close)],
            );
        }
        if head.method == "GET" {
            Reply::Answer(answer(
                "200 OK",
                &[("Content-Type", "text/plain"), FORGED],
                b"a probe, not a relay",
            ))
        } else {
            Reply::Answer(refused())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Head {
        head(text.as_bytes()).unwrap().unwrap().0
    }

    #[test]
    fn the_rules_in_order() {
        let mut rules = Rules::default();
        let get = read("GET https://relay.example/v1/info HTTP/1.1\r\nHost: relay.example\r\n\r\n");
        assert!(get.absolute());
        assert_eq!(rules.reply(&get).status(), 200);
        let post =
            read("POST https://relay.example/v1/r/x/send HTTP/1.1\r\nContent-Length: 3\r\n\r\n");
        assert_eq!((post.length, rules.reply(&post).status()), (3, 403));
        let up = read(
            "GET https://relay.example/v1/r/x/connect HTTP/1.1\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
        );
        assert_eq!(rules.reply(&up).status(), 403);
        let Reply::WebSocket(h, frames) = rules.reply(&up) else {
            panic!("the second upgrade is accepted");
        };
        assert!(
            String::from_utf8(h)
                .unwrap()
                .contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo=")
        );
        assert_eq!(frames.len(), 3);
        assert!(head(b"nonsense\r\n\r\n").unwrap().is_err());
        assert!(head(b"GET / HTTP/1.1\r\n").is_none());
    }
}
