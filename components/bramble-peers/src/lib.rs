//! The real peer connections of a box (decision 0067, sections 12.2 and 12.3): one [`Link`] per
//! peer connection of `bramble:meeting/peers`, `bramble-webrtc`'s peer (str0m) with what a
//! socket on the fabric needs around it, sans-IO: its caller hands it datagrams and the time, and
//! sends the datagrams it gives back from one UDP socket.
//!
//! **Candidates.** A link offers the socket's own address when ICE can take it, and each address
//! a STUN server saw the socket's datagrams come from (server-reflexive). It asks all its servers
//! at once and offers each distinct answer: on `brambled` the box router's uplink answers Binding
//! requests itself with its host socket's address (on a home network, the machine's LAN address),
//! and a server of the Internet named by `--stun` with the address the home's router gives that
//! socket (decision 0067, section 11.10); in a scenario a STUN server on its Internet does. A
//! server known by name is looked up by the caller ([`Link::await_server`],
//! [`Link::server_known`]). A box's meeting device is at a link-local address on its system
//! segment, which ICE refuses (`bramble-webrtc`'s docs), so there its only candidates are the
//! reflexive ones. A link's description carries no candidates: each is trickled as an
//! [`Event::Candidate`] after it, and an empty one ends them, as a browser's peer connection does.
//! What each server answered, or that it never did, is a [`Note`] for the caller to say; so are
//! the candidates each side offered, when the link ends ([`Link::offered`], [`Link::heard`]).
//!
//! **The machine's loopback, inside and out.** On `brambled` a box reaches its machine's loopback
//! at an inside address (`198.51.100.1`), and a grant of the loopback alone makes the uplink's
//! STUN answer name that address. A peer on the same machine does not know it: a browser sends to
//! `127.0.0.1`. So a link told where its machine's loopback is ([`Link::loopback_at`], from the
//! box's description) offers a candidate at that inside address as `127.0.0.1`, and takes a
//! candidate it hears at `127.0.0.1` as the inside address: the one place where the two views meet
//! (decision 0067, section 11.12). str0m itself only ever sees the inside view.
//!
//! **Time and randomness** are the caller's: a link takes the time with every input and the STUN
//! transaction id as bytes. What str0m and its cryptography draw for themselves (ICE credentials,
//! the DTLS key and certificate, DTLS and SCTP randoms) they draw from the platform, which in a
//! component is `wasi:random` and `wasi:clocks`: the device's own, seeded by the fabric, so a run
//! on wasmnet replays (decision 0067, section 11.8).

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bramble_webrtc::{Out, Peer};

pub mod stun;

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;
#[cfg(any(target_arch = "wasm32", test))]
mod drive;

/// The first wait for a STUN answer; each try waits twice the last.
pub const STUN_RETRY: Duration = Duration::from_millis(500);
/// How many Binding requests a link sends before it does without a reflexive candidate.
pub const STUN_TRIES: u32 = 4;
/// How long a link may go without a channel from its making before it gives up. A link that
/// never heard a candidate it can use (an address its box's grant refuses to hear, a browser's
/// mDNS name alone) would otherwise stay checking and say nothing (decision 0067, section 11.13);
/// links that work open within about a second, and ICE gives up on the pairs it tried well
/// within this.
pub const GIVE_UP: Duration = Duration::from_secs(30);

/// What a link tells its caller, as `bramble:meeting/peers`' events say it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// Its offer or answer, made and set as asked; it carries no candidates.
    Description {
        /// Whether it is an offer.
        offer: bool,
        /// The SDP.
        sdp: String,
    },
    /// A candidate for the other end (`candidate:...`); the empty text ends them.
    Candidate(String),
    /// A channel opened, by its negotiated id.
    ChannelOpen(u16),
    /// A message on a channel.
    Message {
        /// The channel's id.
        channel: u16,
        /// Whether it came as text.
        text: bool,
        /// Its bytes.
        data: Vec<u8>,
    },
}

/// The datagrams and bytes a link sent and received.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counters {
    /// Datagrams sent.
    pub sent: u64,
    /// Their bytes.
    pub sent_bytes: u64,
    /// Datagrams received.
    pub received: u64,
    /// Their bytes.
    pub received_bytes: u64,
}

/// What a STUN server told a link, for its caller to say.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Note {
    /// `server` answered: it saw the socket's datagrams come from `mapped`. `candidate` is the
    /// candidate's line when it is a new one (another server may have given the same address,
    /// and ICE may refuse one).
    Reflexive {
        /// The server.
        server: SocketAddr,
        /// The address it saw.
        mapped: SocketAddr,
        /// The new candidate's line, if any.
        candidate: Option<String>,
    },
    /// `server` never answered [`STUN_TRIES`] requests: the link does without it.
    Silent {
        /// The server.
        server: SocketAddr,
    },
}

/// A Binding request in flight.
#[derive(Debug)]
struct Gathering {
    server: SocketAddr,
    tries: u32,
    next: Instant,
}

/// One peer connection on one UDP socket: the peer, its STUN Binding, its events.
#[derive(Debug)]
pub struct Link {
    peer: Peer,
    gathering: Vec<Gathering>,
    /// Servers whose address the caller is still looking up.
    awaited: u32,
    id: [u8; 12],
    notes: VecDeque<Note>,
    /// The addresses of the candidates this link offered, and of those the other end sent.
    offered: Vec<SocketAddr>,
    heard: Vec<SocketAddr>,
    /// Candidate lines held until the description is out.
    held: Vec<String>,
    /// Where this link reaches its machine's loopback, if it is told ([`Link::loopback_at`]).
    loopback: Option<Ipv4Addr>,
    described: bool,
    ended: bool,
    failed: bool,
    events: VecDeque<Event>,
    transmits: VecDeque<(SocketAddr, Vec<u8>)>,
    counters: Counters,
    born: Instant,
    now: Instant,
    open: Option<(Duration, Counters)>,
}

/// An SDP without its candidate lines.
fn without_candidates(sdp: &str) -> String {
    sdp.split_inclusive('\n')
        .filter(|l| {
            let l = l.trim_end();
            !l.starts_with("a=candidate:") && l != "a=end-of-candidates"
        })
        .collect()
}

/// The address a candidate line names (`candidate:<foundation> <component> <protocol>
/// <priority> <address> <port> typ ...`), when it is an IP address.
fn candidate_address(line: &str) -> Option<SocketAddr> {
    let mut fields = line.split_whitespace().skip(4);
    let ip = fields.next()?.parse().ok()?;
    let port = fields.next()?.parse().ok()?;
    Some(SocketAddr::new(ip, port))
}

/// A candidate line with its address replaced by `to` when it is `from`; any other line as it is.
fn readdressed(line: &str, from: IpAddr, to: IpAddr) -> String {
    let mut fields: Vec<String> = line.split(' ').map(str::to_owned).collect();
    match fields.get_mut(4) {
        Some(at) if *at == from.to_string() => {
            *at = to.to_string();
            fields.join(" ")
        }
        _ => line.to_owned(),
    }
}

/// Adds `address` to `list` unless it is there.
fn remember(list: &mut Vec<SocketAddr>, address: Option<SocketAddr>) {
    if let Some(a) = address
        && !list.contains(&a)
    {
        list.push(a);
    }
}

impl Link {
    /// A link whose socket is at `local`, asking each of `stun`, all at once, for its reflexive
    /// address with transaction `id` (random bytes of the caller's).
    pub fn new(
        now: Instant,
        local: SocketAddr,
        stun: &[SocketAddr],
        id: [u8; 12],
    ) -> Result<Link, bramble_webrtc::Error> {
        let peer = Peer::new(now, local)?;
        let held: Vec<String> = peer
            .host_candidate()
            .map(str::to_owned)
            .into_iter()
            .collect();
        let mut gathering: Vec<Gathering> = Vec::new();
        for &server in stun {
            if !gathering.iter().any(|g| g.server == server) {
                gathering.push(Gathering {
                    server,
                    tries: 0,
                    next: now,
                });
            }
        }
        let mut offered = Vec::new();
        for line in &held {
            remember(&mut offered, candidate_address(line));
        }
        let mut link = Link {
            peer,
            gathering,
            awaited: 0,
            id,
            notes: VecDeque::new(),
            offered,
            heard: Vec::new(),
            held,
            loopback: None,
            described: false,
            ended: false,
            failed: false,
            events: VecDeque::new(),
            transmits: VecDeque::new(),
            counters: Counters::default(),
            born: now,
            now,
            open: None,
        };
        link.gather();
        Ok(link)
    }

    /// The machine's loopback is reached from this link's socket at `inside` (the module's docs):
    /// from now on a candidate offered at `inside` goes out at `127.0.0.1`, and one heard at
    /// `127.0.0.1` is taken at `inside`.
    pub fn loopback_at(&mut self, inside: Ipv4Addr) {
        self.loopback = Some(inside);
    }

    /// A candidate line of this link's as the other end is to read it.
    fn outward(&self, line: String) -> String {
        match self.loopback {
            Some(inside) => readdressed(&line, inside.into(), Ipv4Addr::LOCALHOST.into()),
            None => line,
        }
    }

    /// A candidate line of the other end's as str0m is to read it.
    fn inward(&self, line: &str) -> String {
        match self.loopback {
            Some(inside) => readdressed(line, Ipv4Addr::LOCALHOST.into(), inside.into()),
            None => line.to_owned(),
        }
    }

    /// One more STUN server, whose address the caller is still looking up (a name): the
    /// candidates do not end before [`Link::server_known`] says what it found.
    pub fn await_server(&mut self) {
        self.awaited = self.awaited.saturating_add(1);
    }

    /// A server awaited is known: asked from now on; `None`, its name found no address.
    pub fn server_known(&mut self, server: Option<SocketAddr>) {
        self.awaited = self.awaited.saturating_sub(1);
        if let Some(server) = server
            && !self.gathering.iter().any(|g| g.server == server)
        {
            self.gathering.push(Gathering {
                server,
                tries: 0,
                next: self.now,
            });
        }
        self.gather();
        self.drain();
    }

    /// Makes the offer (`true`) or the answer and gives it as an [`Event::Description`],
    /// followed by the candidates known so far.
    pub fn describe(&mut self, offer: bool) {
        let sdp = if offer {
            self.peer.create_offer()
        } else {
            self.peer.create_answer()
        };
        match sdp {
            Ok(sdp) => {
                self.events.push_back(Event::Description {
                    offer,
                    sdp: without_candidates(&sdp),
                });
                self.described = true;
                for line in std::mem::take(&mut self.held) {
                    self.events.push_back(Event::Candidate(line));
                }
                self.end_if_gathered();
            }
            Err(_) => self.failed = true,
        }
        self.drain();
    }

    /// The other end's offer (`true`) or answer. One str0m refuses ends the link.
    pub fn set_remote(&mut self, offer: bool, sdp: &str) {
        if self.peer.set_remote(sdp, offer).is_err() {
            self.failed = true;
        }
        self.drain();
    }

    /// The other end's candidate; one that cannot be read is left out.
    pub fn add_candidate(&mut self, line: &str) {
        let bare = line.trim();
        let bare = bare.strip_prefix("a=").unwrap_or(bare);
        remember(&mut self.heard, candidate_address(bare));
        let line = self.inward(bare);
        self.peer.add_candidate(&line);
        self.drain();
    }

    /// Sends a message on a channel; `false` when it is not open or full (it is dropped).
    pub fn send(&mut self, channel: u16, text: bool, data: &[u8]) -> bool {
        let sent = self.peer.send(channel, !text, data).unwrap_or(false);
        self.drain();
        sent
    }

    /// A datagram that came to the socket from `from`: the STUN server's answer, or the peer's.
    /// Whatever it is, it never ends the link: one str0m refuses is dropped.
    pub fn receive(&mut self, now: Instant, from: SocketAddr, bytes: &[u8]) {
        self.now = now;
        self.counters.received = self.counters.received.saturating_add(1);
        self.counters.received_bytes = self
            .counters
            .received_bytes
            .saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        if let Some(at) = self.gathering.iter().position(|g| g.server == from)
            && stun::is_stun(bytes)
        {
            if let Some(mapped) = stun::mapped_address(bytes, &self.id) {
                self.gathering.remove(at);
                let candidate = self
                    .peer
                    .add_reflexive(mapped)
                    .map(|line| self.outward(line));
                if let Some(line) = &candidate {
                    remember(&mut self.offered, candidate_address(line));
                    self.candidate(line.clone());
                }
                self.notes.push_back(Note::Reflexive {
                    server: from,
                    mapped,
                    candidate,
                });
                self.end_if_gathered();
            }
        } else {
            let _ = self.peer.receive(now, from, bytes);
        }
        self.drain();
    }

    /// Time has passed: call at [`Link::deadline`] or later.
    pub fn timeout(&mut self, now: Instant) {
        self.now = now;
        self.gather();
        if now >= self.peer.deadline() && self.peer.timeout(now).is_err() {
            self.failed = true;
        }
        self.drain();
        if self.open.is_none() && now.saturating_duration_since(self.born) >= GIVE_UP {
            self.failed = true;
        }
    }

    /// When the link next needs [`Link::timeout`].
    pub fn deadline(&self) -> Instant {
        let give_up = self
            .open
            .is_none()
            .then(|| self.born.checked_add(GIVE_UP))
            .flatten()
            .unwrap_or_else(|| self.peer.deadline());
        self.gathering
            .iter()
            .map(|g| g.next)
            .fold(self.peer.deadline().min(give_up), Instant::min)
    }

    /// The next event for the caller.
    pub fn poll_event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    /// Whether [`Link::poll_event`] has one.
    pub fn has_event(&self) -> bool {
        !self.events.is_empty()
    }

    /// The next note for the caller to say.
    pub fn poll_note(&mut self) -> Option<Note> {
        self.notes.pop_front()
    }

    /// The addresses of the candidates this link offered the other end, in the order it learned
    /// them.
    pub fn offered(&self) -> &[SocketAddr] {
        &self.offered
    }

    /// The addresses of the candidates the other end sent, in the order they came (an mDNS name
    /// is not one).
    pub fn heard(&self) -> &[SocketAddr] {
        &self.heard
    }

    /// The next datagram to send from the socket, and where to.
    pub fn poll_transmit(&mut self) -> Option<(SocketAddr, Vec<u8>)> {
        self.transmits.pop_front()
    }

    /// Whether the connection failed or closed (its events may still be waiting).
    pub fn is_over(&self) -> bool {
        self.failed || self.peer.is_closed()
    }

    /// What it sent and received so far.
    pub fn counters(&self) -> Counters {
        self.counters
    }

    /// When its first channel opened, after its making, and what it had sent and received by
    /// then: the cost of its handshake (its STUN Binding included).
    pub fn opened(&self) -> Option<(Duration, Counters)> {
        self.open
    }

    /// Ends the connection.
    pub fn close(&mut self) {
        self.peer.close();
        self.drain();
    }

    /// Sends each Binding request that is due, and gives a server up after [`STUN_TRIES`].
    fn gather(&mut self) {
        let now = self.now;
        let mut due = Vec::new();
        let mut silent = Vec::new();
        self.gathering.retain_mut(|g| {
            if now < g.next {
                return true;
            }
            if g.tries >= STUN_TRIES {
                silent.push(g.server);
                return false;
            }
            g.next = now + STUN_RETRY.saturating_mul(1 << g.tries.min(8));
            g.tries = g.tries.saturating_add(1);
            due.push(g.server);
            true
        });
        for server in due {
            self.transmit(server, stun::binding_request(&self.id));
        }
        for server in silent {
            self.notes.push_back(Note::Silent { server });
        }
        self.end_if_gathered();
    }

    fn candidate(&mut self, line: String) {
        if self.described {
            self.events.push_back(Event::Candidate(line));
        } else {
            self.held.push(line);
        }
    }

    /// The end of the candidates, once described and the STUN Binding is over.
    fn end_if_gathered(&mut self) {
        if self.described && self.gathering.is_empty() && self.awaited == 0 && !self.ended {
            self.ended = true;
            self.events.push_back(Event::Candidate(String::new()));
        }
    }

    fn transmit(&mut self, to: SocketAddr, bytes: Vec<u8>) {
        self.counters.sent = self.counters.sent.saturating_add(1);
        self.counters.sent_bytes = self
            .counters
            .sent_bytes
            .saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        self.transmits.push_back((to, bytes));
    }

    fn drain(&mut self) {
        while let Some(out) = self.peer.poll() {
            match out {
                Out::Transmit { to, bytes } => self.transmit(to, bytes),
                Out::Open(channel) => {
                    if self.open.is_none() {
                        self.open =
                            Some((self.now.saturating_duration_since(self.born), self.counters));
                    }
                    self.events.push_back(Event::ChannelOpen(channel));
                }
                Out::Message {
                    channel,
                    binary,
                    data,
                } => self.events.push_back(Event::Message {
                    channel,
                    text: !binary,
                    data,
                }),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests;
