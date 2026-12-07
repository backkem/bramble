//! A stand-in for the meeting's world in scenarios (decision 0067, stage b1.5): the signaller's
//! own relay core, as its standalone host drives it, behind HTTP/1.1 and WebSocket on the fabric.
//! Not part of any box or release; `brambled`'s meeting check serves the same [`Hall`] natively.
//!
//! [`Hall`] is the host's logic without its I/O: requests (`GET /v1/info`, `POST` Send and Ring)
//! and WebSocket opens (Connect and Listen) go to the relay core by the signaller's binding
//! (`siggy-binding`'s `wspost`); what the relay publishes goes to every socket on its channel; a
//! Listen's text ping is answered with a pong; a socket ends with `session_expired` at its
//! expiry. (Its pipes, which stood in for peer connections in stage b1.5's second slice, went
//! when `bramble-peers` came: section 11.8.)
//!
//! `src/component.rs` is the glue (world `wasmnet:app/app`), compiled for wasm only: a TCP
//! listener on [`PORT`] whose connections each take one request or one WebSocket.

extern crate alloc;

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use siggy_admission::Policy;
use siggy_binding::wspost::{self, ControlFrame, ListenFrame, Route};
use siggy_proto::{ErrorCode, LogicalRequest, Op, UnixTime};
use siggy_relay_core::{
    ChannelId, Clock, Config as RelayConfig, DoorbellConfig, NoLimits, Publication, Publisher,
    Relay, Source, StaticChannelKey,
};
use siggy_room_pk::PkScheme;

/// The port it listens on: the forward proxy's customary port, where the boxes' HTTP edge
/// devices send their requests in absolute form.
pub const PORT: u16 = 3128;

/// The relay's channel key: made up, fixed, as a scenario's every input is.
const CHANNEL_KEY: [u8; 32] = [7; 32];

/// What goes to a WebSocket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// A text message.
    Text(String),
    /// A binary message.
    Binary(Vec<u8>),
    /// A close, with its code; the connection ends after it.
    Close(u16),
}

/// An answer to a plain request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    /// Its status.
    pub status: u16,
    /// Its content type, if it has a body.
    pub content_type: Option<&'static str>,
    /// Its body.
    pub body: Vec<u8>,
}

/// Messages to WebSockets, by the connection they go to.
pub type Outs = Vec<(u64, Out)>;

#[derive(Clone, Default)]
struct Now(Arc<AtomicU64>);

impl Clock for Now {
    fn now(&self) -> UnixTime {
        self.0.load(Ordering::SeqCst)
    }
}

/// Envelopes the relay published, by channel.
type Envelopes = Vec<(ChannelId, Vec<u8>)>;

#[derive(Clone, Default)]
struct Published(Arc<Mutex<Envelopes>>);

impl Publisher for Published {
    type Error = ();
    fn publish(&self, p: &Publication<'_>) -> Result<(), ()> {
        self.0
            .lock()
            .map_err(|_| ())?
            .push((p.channel.clone(), p.envelope.to_vec()));
        Ok(())
    }
}

/// A WebSocket the hall holds.
enum Socket {
    /// A Connect's or a Listen's: its channel, its expiry, and whether it is a Listen.
    Session {
        channel: ChannelId,
        expires: UnixTime,
        listen: bool,
    },
}

/// The relay's host, without its I/O: the relay core and its sockets.
pub struct Hall {
    relay: Relay<StaticChannelKey, Now, Published, NoLimits>,
    now: Now,
    published: Published,
    sockets: BTreeMap<u64, Socket>,
}

impl Hall {
    /// A relay with the signaller's default configuration, its rooms of a root and a doorbell,
    /// asking no admission; `None` if the core refuses its own defaults.
    pub fn new() -> Option<Hall> {
        let now = Now::default();
        let published = Published::default();
        let relay = Relay::new(
            RelayConfig::default(),
            vec![Box::new(PkScheme)],
            Policy::default(),
            StaticChannelKey::new(CHANNEL_KEY),
            now.clone(),
            published.clone(),
            NoLimits,
        )
        .with_doorbell(DoorbellConfig::default())
        .ok()?;
        Some(Hall {
            relay,
            now,
            published,
            sockets: BTreeMap::new(),
        })
    }

    fn at(&self, now: UnixTime) {
        self.now.0.store(now, Ordering::SeqCst);
    }

    /// A plain request from `source` (its address's bytes) at `now` (seconds since the epoch):
    /// its answer, and what its publication sends to sockets.
    pub fn request(
        &mut self,
        now: UnixTime,
        source: &[u8],
        path: &str,
        auth: Option<&str>,
        body: Vec<u8>,
    ) -> (Reply, Outs) {
        self.at(now);
        let src = Source(source.to_vec());
        let reply = match wspost::parse_path(path) {
            Some(Route::Info) => Reply {
                status: 200,
                content_type: Some(wspost::CONTENT_TYPE_CBOR),
                body: self.relay.info().encode(),
            },
            Some(Route::Op { op, scheme }) if op == Op::Send || op == Op::Ring => {
                let Some(Ok(auth)) = auth.map(wspost::decode_auth) else {
                    return (refusal(ErrorCode::Unauthorized, &[]), Vec::new());
                };
                let req = LogicalRequest {
                    op,
                    scheme,
                    auth,
                    body,
                };
                let done = if op == Op::Send {
                    self.relay.send(&req, &src).map(|_| ())
                } else {
                    self.relay.ring(&req, &src).map(|_| ())
                };
                match done {
                    Ok(()) => Reply {
                        status: wspost::STATUS_ACCEPTED,
                        content_type: None,
                        body: Vec::new(),
                    },
                    Err(code) => refusal(code, &self.relay.offers(op)),
                }
            }
            _ => refusal(ErrorCode::NotFound, &[]),
        };
        (reply, self.publish())
    }

    /// A WebSocket asked for on connection `conn`: what to send it first, or the status that
    /// refuses it.
    pub fn open(
        &mut self,
        now: UnixTime,
        source: &[u8],
        conn: u64,
        path: &str,
        auth: Option<&str>,
        protocols: Option<&str>,
    ) -> Result<Outs, u16> {
        self.at(now);
        let src = Source(source.to_vec());
        let Some(Route::Op { op, scheme }) = wspost::parse_path(path) else {
            return Err(404);
        };
        let auth = wspost::connect_auth(auth, protocols)
            .map_err(|_| 401_u16)?
            .auth;
        let req = LogicalRequest {
            op,
            scheme,
            auth,
            body: Vec::new(),
        };
        let (channel, expires, listen) = match op {
            Op::Connect => self
                .relay
                .connect(&req, &src)
                .map(|s| (s.channel, s.expires_at, false)),
            Op::Listen => self
                .relay
                .listen(&req, &src)
                .map(|l| (l.channel, l.expires_at, true)),
            _ => return Err(404),
        }
        .map_err(wspost::status)?;
        self.sockets.insert(
            conn,
            Socket::Session {
                channel,
                expires,
                listen,
            },
        );
        let frame = if listen {
            ListenFrame::Subscribed {
                expires_at: expires,
            }
            .to_json()
        } else {
            ControlFrame::Subscribed {
                expires_at: expires,
            }
            .to_json()
        };
        Ok(vec![(conn, Out::Text(frame))])
    }

    /// A message from the client of connection `conn`.
    pub fn message(&mut self, conn: u64, text: bool, data: Vec<u8>) -> Outs {
        match self.sockets.get(&conn) {
            Some(Socket::Session { listen: true, .. }) if text && data == br#"{"type":"ping"}"# => {
                vec![(conn, Out::Text(wspost::PONG_FRAME.to_owned()))]
            }
            _ => Vec::new(),
        }
    }

    /// Connection `conn` ended: what that closes (nothing else).
    pub fn closed(&mut self, conn: u64) -> Outs {
        self.sockets.remove(&conn);
        Vec::new()
    }

    /// The sockets whose sessions have expired by `now`, closed with `session_expired`.
    pub fn expire(&mut self, now: UnixTime) -> Outs {
        let ended: Vec<u64> = self
            .sockets
            .iter()
            .filter(|(_, s)| matches!(s, Socket::Session { expires, .. } if *expires <= now))
            .map(|(id, _)| *id)
            .collect();
        let code = ErrorCode::SessionExpired.close_code();
        ended
            .into_iter()
            .map(|id| {
                self.sockets.remove(&id);
                (id, Out::Close(code))
            })
            .collect()
    }

    /// What the relay published goes to every socket on its channel.
    fn publish(&mut self) -> Outs {
        let published: Vec<_> = match self.published.0.lock() {
            Ok(mut v) => std::mem::take(&mut *v),
            Err(_) => return Vec::new(),
        };
        let mut outs = Vec::new();
        for (channel, bytes) in published {
            for (id, s) in &self.sockets {
                if matches!(s, Socket::Session { channel: c, .. } if *c == channel) {
                    outs.push((*id, Out::Binary(bytes.clone())));
                }
            }
        }
        outs
    }
}

fn refusal(code: ErrorCode, offers: &[siggy_proto::Offer]) -> Reply {
    let e = wspost::error_response(code, offers);
    Reply {
        status: e.status,
        content_type: Some(e.content_type),
        body: e.body,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: UnixTime = 1_800_000_000;

    #[test]
    fn the_info_is_answered_and_a_wrong_path_is_not_found() {
        let mut hall = Hall::new().unwrap();
        let (reply, outs) = hall.request(T, &[1], "/v1/info", None, Vec::new());
        assert_eq!(reply.status, 200);
        assert_eq!(reply.content_type, Some(wspost::CONTENT_TYPE_CBOR));
        assert!(!reply.body.is_empty());
        assert!(outs.is_empty());
        assert_eq!(
            hall.request(T, &[1], "/nope", None, Vec::new()).0.status,
            404
        );
        assert_eq!(hall.open(T, &[1], 1, "/nope", None, None), Err(404));
    }

    #[test]
    fn a_session_without_its_credential_is_refused() {
        let mut hall = Hall::new().unwrap();
        let (reply, _) = hall.request(T, &[1], "/v1/r/pk/send", None, vec![1]);
        assert_eq!(reply.status, 401);
    }
}
