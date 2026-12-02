//! The node's links on `karyon_p2p` (decision 0021): the karyon [`Node`] it runs, its protocol,
//! its discovery and its access control, and how their events become the host's. Used by the glue
//! (`component.rs`, wasm only); tested natively.
//!
//! ```text
//!   Host ──Dial──▶ Dials (karyon's Discovery) ──▶ karyon Node ──▶ Authenticated<WasiTcp>
//!        ◀─dialed── transport reports ◀────────────────────────────┘ (proves node ids)
//!        ◀─link-up, frame, sent── Bramble (karyon's Protocol, one per session)
//!        ◀─link-down── karyon's peer events (`Removed`)
//!        ──Send, Close──▶ the session's Bramble
//! ```
//!
//! **Sessions and the host's links.** karyon holds one session per peer. Each session runs one
//! [`Bramble`], which announces itself to the glue when it starts and when it ends. A session
//! that starts while the peer has one is a replacement (karyon settles two connections to one
//! peer, and a reconnect): the host hears the link come up again, and never down. The link goes
//! down when karyon removes the peer from its pool (`PeerEvent::Removed`), which it does for a
//! session that ended (its keep-alive failed, the peer closed, the host asked) and not for one
//! that was replaced.
//!
//! **Admission.** karyon's [`AccessControl`] holds a peer to the node id the transport proved on
//! the same connection ([`Admission`]). Who may speak which channel is the host's rule: karyon
//! negotiates one set of protocols per connection, before it knows whether the peer is a
//! member, and a peer becomes one in the middle of a session (decision 0021).

// Only the glue uses all of it, in the component build; tests use parts.
#![cfg_attr(any(test, not(target_arch = "wasm32")), allow(dead_code))]

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use bramble_membership::NodeId;
use karyon_core::async_runtime::Executor;
use karyon_core::async_util::{Either, select};
use karyon_net::{Addr, Endpoint};
use karyon_p2p::protocol::{PeerConn, Protocol, ProtocolFlags, ProtocolID};
use karyon_p2p::{AccessControl, Action, DiscoveredPeer, Discovery, PeerAddr, Subject, Version};
use karyon_wasi::auth::Identities;
use tokio::sync::{Mutex, mpsc, oneshot};

use crate::host::{LinkInfo, WINDOW};
use crate::inbound::{Inbound, Ticket};
use crate::lines::event_line;
use crate::link::{MAX_FRAME, PROTOCOL, PROTOCOL_VERSION};

/// karyon's handshake timeout, in seconds: a dial (connect and the transport's proof) and
/// karyon's own version exchange each get this long. One round trip across sites is tens of
/// ms; a SYN into a tunnel that is not up yet waits it out.
pub(crate) const HANDSHAKE_SECS: u64 = 3;
/// karyon's ping interval, in seconds: each session pings its peer this often.
pub(crate) const PING_INTERVAL_SECS: u64 = 1;
/// karyon's ping timeout, in seconds. Three pings in a row unanswered end the session: a link
/// whose packets are lost is noticed 4 to 6 s after the last answer.
pub(crate) const PING_TIMEOUT_SECS: u64 = 1;

/// What a session tells the glue.
pub(crate) enum Event {
    /// A session with `peer` started: frames for it go to `frames`; `close` ends it.
    Started {
        peer: NodeId,
        serial: u64,
        info: LinkInfo,
        frames: mpsc::Sender<Vec<u8>>,
        close: oneshot::Sender<()>,
    },
    /// The session `serial` ended, for this reason.
    Ended {
        peer: NodeId,
        serial: u64,
        reason: &'static str,
    },
    /// A frame from `peer` on session `serial`, holding its room until the host handled it.
    Frame {
        peer: NodeId,
        serial: u64,
        frame: Vec<u8>,
        ticket: Ticket,
    },
    /// Session `serial` handed one frame to karyon.
    Sent { peer: NodeId, serial: u64 },
}

/// Where sessions report; `false` once no one listens.
pub(crate) type Events = Arc<dyn Fn(Event) -> bool + Send + Sync>;

/// The node's one protocol: every consumer's frames, one karyon message each
/// ([`crate::link`]).
pub(crate) struct Bramble {
    peer: PeerConn,
    events: Events,
    serial: u64,
    inbound: Inbound,
    /// What the transport knows of the session's connection: how far karyon's writer got.
    identities: Identities,
    /// For the writer's timeout.
    executor: Executor,
}

/// The longest a session's writer waits for karyon to write a frame before it hands over the
/// next.
const WRITE_WAIT: Duration = Duration::from_secs(1);

/// What every session's [`Bramble`] shares: where it reports, its receive counter, the
/// transport's record of connections, and the executor.
#[derive(Clone)]
pub(crate) struct Links {
    pub(crate) events: Events,
    pub(crate) waits: Arc<AtomicU64>,
    pub(crate) identities: Identities,
    pub(crate) executor: Executor,
}

/// Numbers the sessions, so that the glue tells a replaced one from the current one.
static SERIALS: AtomicU64 = AtomicU64::new(1);

impl Bramble {
    /// The protocol for one session; `waits` counts how often its reader found no room.
    pub(crate) fn new(peer: PeerConn, links: &Links) -> Bramble {
        Bramble {
            peer,
            events: Arc::clone(&links.events),
            serial: SERIALS.fetch_add(1, Ordering::Relaxed),
            inbound: Inbound::new(Arc::clone(&links.waits)),
            identities: links.identities.clone(),
            executor: links.executor.clone(),
        }
    }
}

/// Reports a session's end exactly once, also when karyon cancels it.
struct Ending {
    events: Events,
    peer: NodeId,
    serial: u64,
    reason: &'static str,
}

impl Drop for Ending {
    fn drop(&mut self) {
        let _ = (self.events)(Event::Ended {
            peer: self.peer,
            serial: self.serial,
            reason: self.reason,
        });
    }
}

#[async_trait]
impl Protocol for Bramble {
    async fn start(self: Arc<Self>) -> karyon_p2p::Result<()> {
        let info = self.peer.info().clone();
        let Ok(peer) = NodeId::from_bytes(info.id.0) else {
            return Err(karyon_p2p::Error::InvalidMsg(
                "a peer id that is no key".into(),
            ));
        };
        let (frames, mut queue) = mpsc::channel::<Vec<u8>>(WINDOW);
        let (close, closed) = oneshot::channel();
        let serial = self.serial;
        let remote = match &info.endpoint {
            Endpoint::Tcp(Addr::Ip(ip), port) => Some(SocketAddr::new(*ip, *port)),
            _ => None,
        };
        let started = Event::Started {
            peer,
            serial,
            info: LinkInfo {
                inbound: info.is_inbound(),
                remote,
            },
            frames,
            close,
        };
        if !(self.events)(started) {
            return Ok(());
        }
        let mut ending = Ending {
            events: Arc::clone(&self.events),
            peer,
            serial,
            // Cancelled by karyon: its keep-alive failed, or the session was replaced or
            // stopped.
            reason: "session ended",
        };
        let read = async {
            // Room first, then the frame: while the host has not handled this session's frames,
            // karyon's queue for it fills and it stops reading the socket.
            loop {
                let Some(ticket) = self.inbound.admit().await else {
                    return "closed";
                };
                let frame = match self.peer.recv().await {
                    Ok(frame) => frame,
                    Err(karyon_p2p::Error::PeerShutdown) => return "peer closed",
                    Err(_) => return "connection",
                };
                if frame.len() > MAX_FRAME {
                    return "frame too long";
                }
                let event = Event::Frame {
                    peer,
                    serial,
                    frame,
                    ticket,
                };
                if !(self.events)(event) {
                    return "closed";
                }
            }
        };
        // A frame counts as taken once karyon's writer has written as many bytes since the
        // session began as the frames handed to it hold (its own framing and pings make that a
        // little early): so karyon's queue holds about one frame of ours, and a frame of one
        // channel never waits behind many of another's ([`crate::host`], "Queues").
        let written = self.identities.written(&info.endpoint);
        let mut handed = written.as_ref().map_or(0, |w| w.bytes());
        let write = async {
            while let Some(frame) = queue.recv().await {
                handed += frame.len() as u64;
                if self.peer.send(frame).await.is_err() {
                    return "connection";
                }
                if let Some(w) = &written {
                    // Bounded: should the count be another connection's, frames still move.
                    let _ = self.executor.timeout(WRITE_WAIT, w.reached(handed)).await;
                }
                if !(self.events)(Event::Sent { peer, serial }) {
                    break;
                }
            }
            "closed"
        };
        let reason = match select(select(read, write), closed).await {
            Either::Left(Either::Left(reason) | Either::Right(reason)) => reason,
            Either::Right(_) => "closed",
        };
        ending.reason = reason;
        Ok(())
    }

    fn version() -> karyon_p2p::Result<Version> {
        PROTOCOL_VERSION.parse()
    }

    fn id() -> ProtocolID {
        PROTOCOL.into()
    }

    /// A peer that does not speak it is not linked at all.
    fn flags() -> ProtocolFlags {
        ProtocolFlags::REQUIRED
    }
}

/// karyon's discovery, fed by the host: every address it asks to dial (the shared map's system
/// addresses, and every address again after its backoff), handed to karyon in order. The
/// addresses known at boot karyon dials itself (`dial_peers`).
pub(crate) struct Dials {
    asked: Mutex<mpsc::UnboundedReceiver<SocketAddr>>,
}

impl Dials {
    /// The discovery, and where the glue puts the host's dials.
    pub(crate) fn new() -> (Dials, mpsc::UnboundedSender<SocketAddr>) {
        let (ask, asked) = mpsc::unbounded_channel();
        (
            Dials {
                asked: Mutex::new(asked),
            },
            ask,
        )
    }
}

#[async_trait]
impl Discovery for Dials {
    async fn start(self: Arc<Self>) -> karyon_p2p::Result<()> {
        Ok(())
    }

    async fn recv(&self) -> DiscoveredPeer {
        loop {
            let Some(to) = self.asked.lock().await.recv().await else {
                return std::future::pending().await;
            };
            if let Some(addr) = PeerAddr::from_endpoint(&Endpoint::new_tcp_addr(to), 0) {
                return DiscoveredPeer {
                    peer_id: None,
                    addrs: vec![addr],
                };
            }
        }
    }
}

/// karyon's access control: a peer's claimed id must be the one the transport proved on the
/// same connection (by its remote endpoint). karyon checks the claim against the certificate
/// the transport hands it as well; this check does not rest on that path, which karyon skips
/// silently for a certificate it cannot read.
pub(crate) struct Admission {
    pub(crate) identities: Identities,
    pub(crate) lines: mpsc::UnboundedSender<String>,
}

impl AccessControl for Admission {
    fn allow(&self, subject: &Subject, _action: Action) -> bool {
        let Subject::Peer(candidate) = subject else {
            // Which addresses may reach the link port is the box's router's business.
            return true;
        };
        let proved = self.identities.at(candidate.remote_endpoint);
        if proved.is_some_and(|node| *node.as_bytes() == candidate.peer_id.0) {
            return true;
        }
        let claimed = NodeId::from_bytes(candidate.peer_id.0)
            .map_or_else(|_| "?".to_owned(), |n| n.to_string());
        let _ = self.lines.send(event_line(
            "link-refused",
            &[
                ("claimed", claimed),
                (
                    "proved",
                    proved.map_or_else(|| "none".to_owned(), |n| n.to_string()),
                ),
                ("remote", candidate.remote_endpoint.to_string()),
            ],
        ));
        false
    }
}

#[cfg(test)]
mod tests;
