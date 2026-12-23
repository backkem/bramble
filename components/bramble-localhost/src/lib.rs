//! A device's own names (decision 0085): one HTTP port whose requests go, by their `Host`, to the
//! page or app called `<name>.localhost`.
//!
//! ```text
//!  browser ── http://pages.localhost:47080/ ──▶ the host's loopback port ──▶ this device
//!      this device ── Host: pages.localhost ──▶ 10.0.0.11:80     (name.pages)
//!                  ── Host: board.localhost ──▶ 10.0.0.12:80     (name.board)
//! ```
//!
//! A browser takes every name under `localhost` for the device it runs on (RFC 6761, section 6.3),
//! on any network and with nothing configured. This component is what tells those names apart.
//!
//! | `Host` | answer |
//! |---|---|
//! | `<name>.localhost`, a name it holds | that address's own |
//! | `localhost` | `GET /`: the names it holds, as links; any other path `404` |
//! | any other name under `localhost` | `404` |
//! | any other host, an IP address too | `421` |
//! | none, or several | `400` |
//!
//! Case, port and the root's dot (`pages.localhost.`) make no difference.
//!
//! **The `421` is what keeps other web sites out by name**: a site may point a name of its own at
//! the loopback address, and its page then reaches this port with that name as `Host` (DNS
//! rebinding). It gets nothing. It is a rule of where a request goes and not of who may ask:
//! whoever reaches the port and says `Host: pages.localhost` reaches that page. Who may ask is the
//! access core's to decide, behind this.
//!
//! # One request
//!
//! The head is read whole (`bramble-http-wire`'s bounds, within [`HEAD_NS`]) and written on with
//! `Connection: close`; what follows it goes on as it comes, unread and unbounded, and the answer
//! comes back untouched, until the page closes. So each connection carries one request, whose name
//! was looked at. A WebSocket's handshake keeps its upgrade, and its frames pass the same way.
//! A page that cannot be reached within [`CONNECT_NS`] is `502`. At most [`MAX_AT_ONCE`]
//! connections; past it a new one is closed.
//!
//! # Settings (`wasi:config`, under `app.bramble-localhost.`)
//!
//! | key | value | default |
//! |---|---|---|
//! | `name.<name>` | where `<name>.localhost` is: `ip:port`; one per name, `<name>` a label in lower case | none |
//! | `listen` | the address it listens on, `ip:port` | `0.0.0.0:80` |
//!
//! # Journal
//!
//! `localhost-listening {address, names}`; for each request `localhost-request`, with `{from, name}`
//! when it goes on and `{from, status, reason}` when it is answered here; when its page is not reached,
//! both, and `localhost-unreached {name, reason}` between. Never a path, a field or a foreign host.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr};

use bramble_appnet::Name;
use bramble_http_wire::{
    Ending, Host, HostFault, Picked, Request, RequestTarget, answer_head, request_to_relay,
};

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;
#[cfg(test)]
mod tests;

/// The name its settings are under.
pub const APP: &str = "bramble-localhost";
/// The ending its names have, which is also the name that lists them.
pub const LOCALHOST: &str = "localhost";
/// The most connections at once.
pub const MAX_AT_ONCE: usize = 256;
/// How long a request's head may take, in ns.
pub const HEAD_NS: u64 = 10_000_000_000;
/// How long connecting to a page may take, in ns.
pub const CONNECT_NS: u64 = 3_000_000_000;

/// The names it takes: one label under `localhost`, and nothing else.
const NAMES: [Ending; 1] = [Ending::Under(LOCALHOST)];

/// What a device is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The address it listens on.
    pub listen: SocketAddr,
    /// Where each name is.
    pub names: BTreeMap<String, SocketAddr>,
}

impl Settings {
    /// The settings from the device's whole config. Fails, naming the key, for a key of this
    /// app it does not know or a value it cannot use.
    pub fn from_config(pairs: Vec<(String, String)>) -> Result<Settings, String> {
        let prefix = format!("app.{APP}.");
        let mut listen = SocketAddr::from((Ipv4Addr::UNSPECIFIED, 80));
        let mut names = BTreeMap::new();
        for (key, value) in pairs {
            let Some(key) = key.strip_prefix(&prefix) else {
                continue;
            };
            let at = value
                .parse::<SocketAddr>()
                .map_err(|_| format!("config {prefix}{key}={value:?}: expected ip:port"));
            if key == "listen" {
                listen = at?;
            } else if let Some(name) = key.strip_prefix("name.") {
                let name = Name::new(name).ok_or_else(|| {
                    format!("config {prefix}{key}: {name:?} is not one label in lower case")
                })?;
                names.insert(name.to_string(), at?);
            } else {
                return Err(format!("config {prefix}{key}: not a key of {APP}"));
            }
        }
        Ok(Settings { listen, names })
    }

    /// What becomes of the request whose head `buf` begins with; `None` while more of it is
    /// needed.
    pub fn read(&self, buf: &[u8]) -> Option<Next> {
        let (request, taken) = match request_to_relay(buf) {
            Ok(None) => return None,
            Ok(Some(read)) => read,
            Err(refusal) => return Some(Own::text(refusal.status, refusal.why).into()),
        };
        let host = match Host::read(request.values("host")) {
            Ok(host) => host.without_root(),
            Err(HostFault::None) => return Some(Own::text(400, "no Host").into()),
            Err(HostFault::Several) => return Some(Own::text(400, "more than one Host").into()),
        };
        Some(match host.pick(&NAMES) {
            Picked::Label(name, _) => match self.names.get(name) {
                Some(to) => match request.relayed() {
                    Some(head) => Next::Relay {
                        name: name.to_owned(),
                        to: *to,
                        head,
                        taken,
                    },
                    None => Own::text(400, "a target that is no path").into(),
                },
                None => Own::text(404, "no such name here").into(),
            },
            Picked::Itself(_) => self.own(&request, host.port()).into(),
            Picked::Below(_) => Own::text(404, "no such name here").into(),
            Picked::Elsewhere => Own::text(421, "not a name of this device").into(),
        })
    }

    /// The answer of `localhost` itself: the names, as links to the port the visitor came by.
    fn own(&self, request: &Request, port: Option<u16>) -> Own {
        let path = match &request.target {
            RequestTarget::Origin(target) => target.split('?').next().unwrap_or_default(),
            _ => return Own::text(400, "a target that is no path"),
        };
        if path != "/" {
            return Own::text(404, "nothing here but the list of names");
        }
        let bodyless = match request.method.as_str() {
            "GET" => false,
            "HEAD" => true,
            _ => return Own::text(405, "the list of names is only read"),
        };
        let port = port.map(|p| format!(":{p}")).unwrap_or_default();
        // A name is a label (`a-z`, `0-9`, `-`) and the port a number: nothing to escape.
        let items: String = self
            .names
            .keys()
            .map(|n| format!("<li><a href=\"//{n}.{LOCALHOST}{port}/\">{n}</a></li>\n"))
            .collect();
        let list = if items.is_empty() {
            "<p>No names yet.</p>\n".to_owned()
        } else {
            format!("<ul>\n{items}</ul>\n")
        };
        Own {
            status: 200,
            why: "the list of names",
            kind: "text/html; charset=utf-8",
            body: format!(
                "<!doctype html>\n<html lang=\"en\">\n<meta charset=\"utf-8\">\n\
                 <meta name=\"viewport\" content=\"width=device-width\">\n\
                 <meta name=\"color-scheme\" content=\"light dark\">\n\
                 <title>{LOCALHOST}</title>\n{list}</html>\n"
            ),
            bodyless,
        }
    }
}

/// What becomes of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// It goes to a page.
    Relay {
        /// The page's name.
        name: String,
        /// Where the page is.
        to: SocketAddr,
        /// The head to write there; the connection's bytes after its first `taken` follow it.
        head: Vec<u8>,
        /// How many of the bytes read were the head's.
        taken: usize,
    },
    /// It is answered here.
    Answer(Own),
}

impl From<Own> for Next {
    fn from(own: Own) -> Next {
        Next::Answer(own)
    }
}

/// An answer of this component's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    /// Its status.
    pub status: u16,
    /// Why, for the journal.
    pub why: &'static str,
    kind: &'static str,
    body: String,
    bodyless: bool,
}

impl Own {
    /// `status` with `why` as its text.
    pub fn text(status: u16, why: &'static str) -> Own {
        Own {
            status,
            why,
            kind: "text/plain; charset=utf-8",
            body: format!("{why}\n"),
            bodyless: false,
        }
    }

    /// The answer's bytes, whole; the connection closes after them.
    pub fn bytes(&self) -> Vec<u8> {
        let mut fields = vec![
            ("Content-Type".to_owned(), self.kind.as_bytes().to_vec()),
            ("Cache-Control".to_owned(), b"no-store".to_vec()),
        ];
        if self.status == 405 {
            fields.push(("Allow".to_owned(), b"GET, HEAD".to_vec()));
        }
        let mut out = answer_head(self.status, &fields, self.body.len());
        if !self.bodyless {
            out.extend_from_slice(self.body.as_bytes());
        }
        out
    }
}
