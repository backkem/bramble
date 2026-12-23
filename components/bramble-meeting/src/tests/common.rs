//! A test host for places: the signaller's own relay core in memory (siggy's `relay-core`, as its
//! standalone host drives it), peer connections faked as siggy's own tests fake them, and a
//! queue of events in virtual time. Nothing touches a network.

#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use bramble_meeting::{Action, Answer, Config, Event, Millis, Place, Request};
use siggy_admission::Policy;
use siggy_binding::wspost::{self, ControlFrame, ListenFrame, Route};
use siggy_proto::{LogicalRequest, Op, UnixTime};
use siggy_relay_core::{
    ChannelId, Clock, Config as RelayConfig, DoorbellConfig, NoLimits, Publication, Publisher,
    Relay, Source, StaticChannelKey,
};
use siggy_room_pk::PkScheme;

/// The start of every run: a round number of seconds, as milliseconds.
pub(crate) const T0: Millis = 1_800_000_000_000;
/// The relay's base URL as the places know it. Nothing listens there: the host answers.
pub(crate) const RELAY: &str = "http://127.0.0.1:47913";
/// How long a message takes through the relay, or between two peers.
const RELAY_MS: Millis = 20;
const PEER_MS: Millis = 5;

#[derive(Clone, Default)]
pub(crate) struct TestClock(Arc<AtomicU64>);

impl Clock for TestClock {
    fn now(&self) -> UnixTime {
        self.0.load(Ordering::SeqCst)
    }
}

/// Envelopes the relay published, by channel.
type Envelopes = Vec<(ChannelId, Vec<u8>)>;

#[derive(Clone, Default)]
pub(crate) struct Published(Arc<Mutex<Envelopes>>);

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

type TestRelay = Relay<StaticChannelKey, TestClock, Published, NoLimits>;

/// A WebSocket the host holds for a place: its channel, until when, and whether it is a Listen.
struct Socket {
    channel: ChannelId,
    expires: UnixTime,
    listen: bool,
}

/// A fake peer connection: its local description, and the end its remote one names.
#[derive(Default)]
struct Peer {
    local: bool,
    remote: Option<(usize, u64)>,
    linked: Option<(usize, u64)>,
}

/// Everything a place was told to do and said, kept for the laws.
#[derive(Default)]
pub(crate) struct Record {
    /// Every action, in order, with its instant.
    pub(crate) actions: Vec<(Millis, Action)>,
}

impl Record {
    /// What the place was told to type to its box.
    pub(crate) fn entered(&self) -> Vec<String> {
        self.actions
            .iter()
            .filter_map(|(_, a)| match a {
                Action::Enter(c) => Some(c.clone()),
                _ => None,
            })
            .collect()
    }

    /// The lines it sent on owner channels.
    pub(crate) fn lines(&self) -> Vec<String> {
        self.actions
            .iter()
            .filter_map(|(_, a)| match a {
                Action::Send {
                    channel: 1, data, ..
                } => Some(String::from_utf8_lossy(data).into_owned()),
                _ => None,
            })
            .collect()
    }

    /// The lines of its join room.
    pub(crate) fn join(&self) -> Vec<String> {
        self.actions
            .iter()
            .filter_map(|(_, a)| match a {
                Action::JoinSaid(s) => Some(s.clone()),
                _ => None,
            })
            .collect()
    }

    /// Its words.
    pub(crate) fn said(&self) -> Vec<String> {
        self.actions
            .iter()
            .filter_map(|(_, a)| match a {
                Action::Say(s) => Some(s.clone()),
                _ => None,
            })
            .collect()
    }
}

/// A run: places, the relay, the fake peers, and the events on their way.
pub(crate) struct Sim {
    pub(crate) now: Millis,
    pub(crate) places: Vec<Option<Place>>,
    pub(crate) records: Vec<Record>,
    relay: TestRelay,
    clock: TestClock,
    published: Published,
    sockets: BTreeMap<(usize, u64), Socket>,
    peers: BTreeMap<(usize, u64), Peer>,
    queue: BTreeMap<(Millis, u64), (usize, Event)>,
    seq: u64,
    /// The most hashes of proofs of work one event of a place took (`crate::work`).
    pub(crate) most_hashes: u64,
    /// Peers never reach each other (two places the relay joins and no path between them).
    pub(crate) unreachable: bool,
    /// How far a place's clock is ahead of the relay's, in ms (none: right).
    pub(crate) ahead: BTreeMap<usize, i64>,
    /// Places the relay is out of reach of.
    pub(crate) offline: BTreeSet<usize>,
}

impl Sim {
    /// A run whose relay asks the admission `policy` (none by default).
    pub(crate) fn new(policy: Policy) -> Sim {
        let clock = TestClock::default();
        clock.0.store(T0 / 1000, Ordering::SeqCst);
        let published = Published::default();
        let relay = Relay::new(
            RelayConfig::default(),
            vec![Box::new(PkScheme)],
            policy,
            StaticChannelKey::new([7; 32]),
            clock.clone(),
            published.clone(),
            NoLimits,
        )
        .with_doorbell(DoorbellConfig::default())
        .expect("a doorbell");
        Sim {
            now: T0,
            places: Vec::new(),
            records: Vec::new(),
            relay,
            clock,
            published,
            sockets: BTreeMap::new(),
            peers: BTreeMap::new(),
            queue: BTreeMap::new(),
            seq: 0,
            most_hashes: 0,
            unreachable: false,
            ahead: BTreeMap::new(),
            offline: BTreeSet::new(),
        }
    }

    /// A place, started now with the key's signaller root `root`, its name and its random bytes
    /// from `seed`, and the contact `contact-<index>`.
    pub(crate) fn start(&mut self, root: [u8; 32], seed: u8) -> usize {
        let p = self.places.len();
        let mut random = [seed; 32];
        random[0] = u8::try_from(p).unwrap_or(0);
        let config = Config {
            relay: RELAY.into(),
            name: [seed, 0x51, 0x7e, u8::try_from(p).unwrap_or(0)],
            random,
        };
        self.places.push(Some(Place::new(config)));
        self.records.push(Record::default());
        self.deliver(p, Event::Contact(format!("contact-{p}")));
        self.deliver(p, Event::Expand(root));
        p
    }

    /// A place started now with no key (a phone that joins by a code): nothing until it is asked
    /// a join room.
    pub(crate) fn start_bare(&mut self, seed: u8) -> usize {
        let p = self.places.len();
        let mut random = [seed; 32];
        random[0] = u8::try_from(p).unwrap_or(0);
        let config = Config {
            relay: RELAY.into(),
            name: [seed, 0x51, 0x7e, u8::try_from(p).unwrap_or(0)],
            random,
        };
        self.places.push(Some(Place::new(config)));
        self.records.push(Record::default());
        p
    }

    /// The place `p` stops, as a tab closed: its sockets and peers go with it.
    pub(crate) fn stop(&mut self, p: usize) {
        self.places[p] = None;
        self.sockets.retain(|(q, _), _| *q != p);
        let gone: Vec<_> = self
            .peers
            .keys()
            .filter(|(q, _)| *q == p)
            .copied()
            .collect();
        for k in gone {
            if let Some(Peer {
                linked: Some((q, qp)),
                ..
            }) = self.peers.remove(&k)
            {
                self.peers.remove(&(q, qp));
                self.later(PEER_MS, q, Event::PeerClosed(qp));
            }
        }
        self.queue.retain(|_, (q, _)| *q != p);
    }

    fn later(&mut self, after: Millis, p: usize, e: Event) {
        self.seq += 1;
        self.queue.insert((self.now + after, self.seq), (p, e));
    }

    /// Hands `p` an event now and carries out what it says.
    pub(crate) fn deliver(&mut self, p: usize, e: Event) {
        let Some(place) = self.places.get_mut(p).and_then(Option::as_mut) else {
            return;
        };
        let before = crate::work::SPENT.get();
        let ahead = self.ahead.get(&p).copied().unwrap_or(0);
        let actions = place.handle(self.now.saturating_add_signed(ahead), e);
        self.most_hashes = self.most_hashes.max(crate::work::SPENT.get() - before);
        for a in actions {
            self.records[p].actions.push((self.now, a.clone()));
            self.act(p, a);
        }
    }

    /// Runs until `until`, or until `done` holds.
    pub(crate) fn run_until(&mut self, until: Millis, mut done: impl FnMut(&Sim) -> bool) {
        while self.now < until && !done(self) {
            let next_event = self.queue.keys().next().map(|(t, _)| *t);
            let next_tick = self
                .places
                .iter()
                .enumerate()
                .filter_map(|(p, place)| Some(self.at(p, place.as_ref()?.deadline()?)))
                .min();
            let next_expiry = self.sockets.values().map(|s| s.expires * 1000).min();
            let Some(t) = [next_event, next_tick, next_expiry]
                .into_iter()
                .flatten()
                .min()
            else {
                return;
            };
            self.now = t.max(self.now).min(until);
            self.clock.0.store(self.now / 1000, Ordering::SeqCst);
            // Sockets the relay ends at their expiry, with `session_expired`.
            let expired: Vec<_> = self
                .sockets
                .iter()
                .filter(|(_, s)| s.expires * 1000 <= self.now)
                .map(|(k, _)| *k)
                .collect();
            for (p, socket) in expired {
                self.sockets.remove(&(p, socket));
                let code = siggy_proto::ErrorCode::SessionExpired.close_code();
                self.later(
                    0,
                    p,
                    Event::SocketClosed {
                        socket,
                        code: Some(code),
                        status: None,
                    },
                );
            }
            let due: Vec<_> = self
                .queue
                .range(..=(self.now, u64::MAX))
                .map(|(k, _)| *k)
                .collect();
            for k in due {
                if let Some((p, e)) = self.queue.remove(&k) {
                    self.deliver(p, e);
                }
            }
            for p in 0..self.places.len() {
                let due = self.places[p]
                    .as_ref()
                    .and_then(Place::deadline)
                    .is_some_and(|d| self.at(p, d) <= self.now);
                if due {
                    self.deliver(p, Event::Tick);
                }
            }
        }
    }

    /// The run's instant for `t` of place `p`'s clock.
    fn at(&self, p: usize, t: Millis) -> Millis {
        t.saturating_add_signed(-self.ahead.get(&p).copied().unwrap_or(0))
    }

    fn act(&mut self, p: usize, a: Action) {
        match a {
            Action::Request(r) if self.offline.contains(&p) => {
                let (call, answer) = (r.call, None);
                self.later(RELAY_MS, p, Event::Answered { call, answer });
            }
            Action::OpenSocket { socket, .. } if self.offline.contains(&p) => {
                let (code, status) = (None, None);
                let closed = Event::SocketClosed {
                    socket,
                    code,
                    status,
                };
                self.later(RELAY_MS, p, closed);
            }
            Action::Request(r) => self.request(p, r),
            Action::OpenSocket {
                socket,
                url,
                headers,
                protocols,
            } => self.open_socket(p, socket, &url, &headers, &protocols.join(", ")),
            Action::SendSocket { socket, text, data } => {
                let listen = self.sockets.get(&(p, socket)).map(|s| s.listen);
                if listen == Some(true) && text && data == br#"{"type":"ping"}"# {
                    self.later(
                        RELAY_MS,
                        p,
                        Event::SocketMessage {
                            socket,
                            text: true,
                            data: ListenFrame::Pong.to_json().into_bytes(),
                        },
                    );
                }
            }
            Action::CloseSocket(socket) => {
                self.sockets.remove(&(p, socket));
            }
            Action::NewPeer(peer) => {
                self.peers.insert((p, peer), Peer::default());
            }
            Action::Describe { peer, offer } => {
                if let Some(pc) = self.peers.get_mut(&(p, peer)) {
                    pc.local = true;
                    let kind = if offer { "offer" } else { "answer" };
                    self.later(
                        1,
                        p,
                        Event::Description {
                            peer,
                            sdp: format!("fake {kind} {p} {peer}"),
                            offer,
                        },
                    );
                    self.later(
                        2,
                        p,
                        Event::Candidate {
                            peer,
                            candidate: format!("candidate:fake {p} {peer}"),
                        },
                    );
                    self.later(
                        3,
                        p,
                        Event::Candidate {
                            peer,
                            candidate: String::new(),
                        },
                    );
                    self.try_link(p, peer);
                }
            }
            Action::SetRemote { peer, sdp, .. } => {
                let mut words = sdp.split(' ').skip(2);
                let q = words.next().and_then(|w| w.parse().ok());
                let qp = words.next().and_then(|w| w.parse().ok());
                if let (Some(pc), Some(q), Some(qp)) = (self.peers.get_mut(&(p, peer)), q, qp) {
                    pc.remote = Some((q, qp));
                    self.try_link(p, peer);
                }
            }
            Action::Send {
                peer,
                channel,
                data,
                ..
            } => {
                if let Some(Peer {
                    linked: Some((q, qp)),
                    ..
                }) = self.peers.get(&(p, peer))
                {
                    let (q, qp) = (*q, *qp);
                    self.later(
                        PEER_MS,
                        q,
                        Event::ChannelMessage {
                            peer: qp,
                            channel,
                            data,
                        },
                    );
                }
            }
            Action::ClosePeer(peer) => {
                if let Some(Peer {
                    linked: Some((q, qp)),
                    ..
                }) = self.peers.remove(&(p, peer))
                {
                    self.peers.remove(&(q, qp));
                    self.later(PEER_MS, q, Event::PeerClosed(qp));
                }
            }
            _ => {}
        }
    }

    /// Two fake peer connections that each have a local description and name the other as
    /// remote open their three channels, as negotiated channels do.
    fn try_link(&mut self, p: usize, peer: u64) {
        if self.unreachable {
            return;
        }
        let Some(mine) = self.peers.get(&(p, peer)) else {
            return;
        };
        let (Some((q, qp)), true, None) = (mine.remote, mine.local, mine.linked) else {
            return;
        };
        let theirs_ready = self
            .peers
            .get(&(q, qp))
            .is_some_and(|t| t.local && t.remote == Some((p, peer)) && t.linked.is_none());
        if !theirs_ready {
            return;
        }
        if let Some(m) = self.peers.get_mut(&(p, peer)) {
            m.linked = Some((q, qp));
        }
        if let Some(t) = self.peers.get_mut(&(q, qp)) {
            t.linked = Some((p, peer));
        }
        for channel in 0..3 {
            self.later(PEER_MS, p, Event::ChannelOpen { peer, channel });
            self.later(PEER_MS, q, Event::ChannelOpen { peer: qp, channel });
        }
    }

    fn path(url: &str) -> &str {
        let rest = url
            .strip_prefix("http://")
            .or_else(|| url.strip_prefix("ws://"))
            .unwrap_or(url);
        rest.find('/').map_or("/", |i| &rest[i..])
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn answer(&mut self, p: usize, call: u64, status: u16, content: Option<&str>, body: Vec<u8>) {
        let mut headers = vec![("date".to_owned(), http_date(self.now / 1000))];
        if let Some(c) = content {
            headers.push(("content-type".to_owned(), c.to_owned()));
        }
        self.later(
            RELAY_MS,
            p,
            Event::Answered {
                call,
                answer: Some(Answer {
                    status,
                    headers,
                    body,
                }),
            },
        );
    }

    fn refuse(&mut self, p: usize, call: u64, code: siggy_proto::ErrorCode) {
        let e = wspost::error_response(code, &[]);
        self.answer(p, call, e.status, Some(e.content_type), e.body);
    }

    fn request(&mut self, p: usize, r: Request) {
        let src = Source(vec![u8::try_from(p).unwrap_or(0)]);
        match wspost::parse_path(Sim::path(&r.url)) {
            Some(Route::Info) => {
                let body = self.relay.info().encode();
                self.answer(p, r.call, 200, Some(wspost::CONTENT_TYPE_CBOR), body);
            }
            Some(Route::Op { op, scheme }) if op == Op::Send || op == Op::Ring => {
                let auth =
                    match Sim::header(&r.headers, wspost::AUTH_HEADER).map(wspost::decode_auth) {
                        Some(Ok(a)) => a,
                        _ => return self.refuse(p, r.call, siggy_proto::ErrorCode::Unauthorized),
                    };
                let req = LogicalRequest {
                    op,
                    scheme,
                    auth,
                    body: r.body,
                };
                let done = if op == Op::Send {
                    self.relay.send(&req, &src).map(|_| ())
                } else {
                    self.relay.ring(&req, &src).map(|_| ())
                };
                match done {
                    Ok(()) => {
                        self.answer(p, r.call, wspost::STATUS_ACCEPTED, None, Vec::new());
                        self.publish();
                    }
                    Err(code) => {
                        let offers = self.relay.offers(op);
                        let e = wspost::error_response(code, &offers);
                        self.answer(p, r.call, e.status, Some(e.content_type), e.body);
                    }
                }
            }
            _ => self.refuse(p, r.call, siggy_proto::ErrorCode::NotFound),
        }
    }

    fn open_socket(
        &mut self,
        p: usize,
        socket: u64,
        url: &str,
        headers: &[(String, String)],
        protocols: &str,
    ) {
        let src = Source(vec![u8::try_from(p).unwrap_or(0)]);
        let refused = |sim: &mut Sim, status: u16| {
            sim.later(
                RELAY_MS,
                p,
                Event::SocketClosed {
                    socket,
                    code: None,
                    status: Some(status),
                },
            );
        };
        let Some(Route::Op { op, scheme }) = wspost::parse_path(Sim::path(url)) else {
            return refused(self, 404);
        };
        // Both ways a handshake may carry its credential, as the binding reads them.
        let offered = Some(protocols).filter(|p| !p.is_empty());
        let auth = match wspost::connect_auth(Sim::header(headers, wspost::AUTH_HEADER), offered) {
            Ok(c) => c.auth,
            Err(_) => return refused(self, 401),
        };
        let req = LogicalRequest {
            op,
            scheme,
            auth,
            body: Vec::new(),
        };
        let opened = match op {
            Op::Connect => self
                .relay
                .connect(&req, &src)
                .map(|s| (s.channel, s.expires_at, false)),
            Op::Listen => self
                .relay
                .listen(&req, &src)
                .map(|l| (l.channel, l.expires_at, true)),
            _ => return refused(self, 404),
        };
        match opened {
            Ok((channel, expires, listen)) => {
                self.sockets.insert(
                    (p, socket),
                    Socket {
                        channel,
                        expires,
                        listen,
                    },
                );
                self.later(RELAY_MS, p, Event::SocketOpen(socket));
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
                self.later(
                    RELAY_MS,
                    p,
                    Event::SocketMessage {
                        socket,
                        text: true,
                        data: frame.into_bytes(),
                    },
                );
            }
            Err(code) => refused(self, wspost::status(code)),
        }
    }

    /// What the relay published goes to every socket on its channel.
    fn publish(&mut self) {
        let published: Vec<_> = match self.published.0.lock() {
            Ok(mut v) => std::mem::take(&mut *v),
            Err(_) => return,
        };
        for (channel, bytes) in published {
            let to: Vec<_> = self
                .sockets
                .iter()
                .filter(|(_, s)| s.channel == channel)
                .map(|(k, _)| *k)
                .collect();
            for (p, socket) in to {
                self.later(
                    RELAY_MS,
                    p,
                    Event::SocketMessage {
                        socket,
                        text: false,
                        data: bytes.clone(),
                    },
                );
            }
        }
    }
}

/// An HTTP date (RFC 9110's IMF-fixdate) of a Unix time.
pub(crate) fn http_date(t: u64) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let days = t / 86_400;
    let secs = t % 86_400;
    // Civil from days (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{}, {:02} {} {} {:02}:{:02}:{:02} GMT",
        DAYS[(days % 7) as usize],
        d,
        MONTHS[(m - 1) as usize],
        y,
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}
