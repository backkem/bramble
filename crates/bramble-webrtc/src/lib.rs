//! One WebRTC peer connection between two places of one key, sans-IO: the caller hands it
//! datagrams and the time, and sends the datagrams it gives back (decisions 0056 and 0067).
//!
//! Underneath is str0m 0.26 (ICE, DTLS through dimpl, SCTP through sctp-proto) with its pure-Rust
//! cryptography, patched in this tree so that it builds no C. A [`Peer`] holds the three
//! negotiated channels every link of the door has ([`bramble_door::SIGNALING_CHANNEL`],
//! [`bramble_door::OWNER_CHANNEL`], [`bramble_door::FRAMES_CHANNEL`]), created with the offer or
//! the answer as the page creates them, and does what the signaller's session asks of a peer
//! connection: an offer, an answer, a remote description, trickled candidates, messages.
//!
//! str0m's one rule is kept for the caller: every change is followed by draining its output, so
//! [`Peer::poll`] only hands out what is already queued.
//!
//! A peer whose socket's address cannot be a candidate (link-local, as a box's meeting device's
//! on its system segment, or unspecified) offers no host candidate: str0m knows its socket by the
//! IPv4 dummy address (RFC 7600, [`DUMMY`]) at the socket's port, which is never offered, and its
//! candidates are the server-reflexive ones its caller learns and adds ([`Peer::add_reflexive`]).
//!
//! Candidates the peer names by an mDNS name
//! (`<uuid>.local`, a browser's host candidate) are left out: a box cannot resolve them, and
//! learns the browser's address from its connectivity checks instead (peer-reflexive).

use std::collections::{BTreeSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;

use bramble_door::{Channel, FRAMES_CHANNEL, OWNER_CHANNEL, SIGNALING_CHANNEL};
use str0m::change::{SdpAnswer, SdpOffer, SdpPendingOffer};
use str0m::channel::{ChannelConfig, ChannelId, Reliability};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcError};

/// The channels of every link, in id order.
pub const CHANNELS: [Channel; 3] = [SIGNALING_CHANNEL, OWNER_CHANNEL, FRAMES_CHANNEL];

/// The largest message either end takes, as a browser does: 256 KiB.
pub const MAX_MESSAGE: u32 = 256 * 1024;

/// What str0m knows a socket by when its own address cannot be a candidate: the IPv4 dummy
/// address of RFC 7600, never offered.
pub const DUMMY: Ipv4Addr = Ipv4Addr::new(192, 0, 0, 8);

/// The send buffer's level below which a full channel says [`Out::Writable`].
const BUFFER_LOW: usize = 64 * 1024;

/// What the peer connection asks of its caller, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Out {
    /// Send `bytes` from the peer's socket to `to`.
    Transmit {
        /// ICE's choice of the other end's address (it may change).
        to: SocketAddr,
        /// The datagram.
        bytes: Vec<u8>,
    },
    /// The channel of this id is open.
    Open(u16),
    /// A message on the channel of this id.
    Message {
        /// The channel's id.
        channel: u16,
        /// Whether it came as binary (or as text).
        binary: bool,
        /// Its bytes.
        data: Vec<u8>,
    },
    /// The channel of this id has room again after [`Peer::send`] answered `false`.
    Writable(u16),
    /// The connection is over: ICE disconnected, or a channel closed.
    Closed,
}

/// Why the peer connection could not do what it was asked.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The offer or answer is not SDP str0m accepts, or comes when it cannot be taken.
    Sdp(String),
    /// str0m refused an input.
    Rtc(RtcError),
    /// The local address is not one ICE can use.
    Candidate(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Sdp(e) => write!(f, "sdp: {e}"),
            Error::Rtc(e) => write!(f, "rtc: {e}"),
            Error::Candidate(e) => write!(f, "candidate: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<RtcError> for Error {
    fn from(e: RtcError) -> Self {
        Error::Rtc(e)
    }
}

/// One peer connection with its three channels.
pub struct Peer {
    rtc: Rtc,
    local: SocketAddr,
    /// The address str0m knows the socket by: `local`, or [`DUMMY`] at its port.
    base: SocketAddr,
    /// The host candidate's line, when `local` can be one.
    host: Option<String>,
    pending: Option<SdpPendingOffer>,
    answer: Option<String>,
    /// str0m's id of each channel, with ours.
    channels: Vec<(ChannelId, u16)>,
    out: VecDeque<Out>,
    /// The addresses the peer has sent to: ICE's candidates of the other end.
    others: BTreeSet<SocketAddr>,
    /// ICE and DTLS are done: what comes from here on proves itself.
    up: bool,
    deadline: Instant,
    closed: bool,
}

impl std::fmt::Debug for Peer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Peer")
            .field("local", &self.local)
            .field("channels", &self.channels.len())
            .field("closed", &self.closed)
            .finish()
    }
}

/// A channel's config, negotiated out of band with its fixed id, as the page makes it.
fn config(c: &Channel) -> ChannelConfig {
    ChannelConfig {
        label: c.label.into(),
        ordered: c.reliable,
        reliability: if c.reliable {
            Reliability::Reliable
        } else {
            Reliability::MaxRetransmits { retransmits: 0 }
        },
        negotiated: Some(c.id),
        protocol: String::new(),
    }
}

/// An SDP the peer sent, with the candidates str0m cannot use left out (mDNS names).
pub fn without_mdns_candidates(sdp: &str) -> String {
    let mut out = String::with_capacity(sdp.len());
    for line in sdp.split_inclusive('\n') {
        let t = line.trim_end();
        let mdns = t.starts_with("a=candidate:") && is_mdns(t);
        if !mdns {
            out.push_str(line);
        }
    }
    out
}

/// An SDP with every candidate line at `ip` left out.
fn without_candidates_at(sdp: &str, ip: IpAddr) -> String {
    let ip = ip.to_string();
    let mut out = String::with_capacity(sdp.len());
    for line in sdp.split_inclusive('\n') {
        let t = line.trim_end();
        let at = t.starts_with("a=candidate:") && t.split(' ').nth(4) == Some(ip.as_str());
        if !at {
            out.push_str(line);
        }
    }
    out
}

/// Whether ICE takes `ip` as a host candidate's address (str0m's rule: not link-local,
/// broadcast, multicast or unspecified).
fn offerable(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            !v.is_link_local() && !v.is_broadcast() && !v.is_multicast() && !v.is_unspecified()
        }
        IpAddr::V6(v) => !v.is_multicast() && !v.is_unspecified(),
    }
}

/// Whether a candidate line names its address by an mDNS name.
fn is_mdns(candidate: &str) -> bool {
    candidate
        .split(' ')
        .nth(4)
        .is_some_and(|host| host.ends_with(".local"))
}

impl Peer {
    /// A peer connection whose socket is at `local`: its host candidate if ICE can take that
    /// address, else none (the module's docs).
    pub fn new(now: Instant, local: SocketAddr) -> Result<Self, Error> {
        let mut rtc = Rtc::builder()
            .set_crypto_provider(Arc::new(str0m::crypto::from_feature_flags()))
            .set_sctp_max_message_size(MAX_MESSAGE)
            .build(now);
        let offered = offerable(local.ip());
        let base = if offered {
            local
        } else {
            SocketAddr::new(IpAddr::V4(DUMMY), local.port())
        };
        let candidate =
            Candidate::host(base, "udp").map_err(|e| Error::Candidate(e.to_string()))?;
        let line = rtc
            .add_local_candidate(candidate)
            .map(|c| c.to_sdp_string());
        Ok(Peer {
            rtc,
            local,
            base,
            host: line.filter(|_| offered),
            pending: None,
            answer: None,
            channels: Vec::new(),
            out: VecDeque::new(),
            others: BTreeSet::new(),
            up: false,
            deadline: now,
            closed: false,
        })
    }

    /// The offer's SDP, with the three channels; its candidate is in it.
    pub fn create_offer(&mut self) -> Result<String, Error> {
        let mut change = self.rtc.sdp_api();
        let mut ids = Vec::new();
        if self.channels.is_empty() {
            for c in &CHANNELS {
                ids.push((change.add_channel_with_config(config(c)), c.id));
            }
        }
        let (offer, pending) = change
            .apply()
            .ok_or_else(|| Error::Sdp("nothing to offer".into()))?;
        self.channels.extend(ids);
        self.pending = Some(pending);
        self.drain()?;
        Ok(self.offered(&offer.to_sdp_string()))
    }

    /// An SDP of this peer's as it may be sent: without the never-offered base.
    fn offered(&self, sdp: &str) -> String {
        if self.host.is_some() {
            sdp.to_owned()
        } else {
            without_candidates_at(sdp, self.base.ip())
        }
    }

    /// The host candidate's line (`candidate:...`), when the socket's address can be one.
    pub fn host_candidate(&self) -> Option<&str> {
        self.host.as_deref()
    }

    /// Adds a server-reflexive candidate: `mapped`, the socket's address as a STUN server saw
    /// it. Its line (`candidate:...`) is for the other end; `None` when ICE refuses the address
    /// or already has it.
    pub fn add_reflexive(&mut self, mapped: SocketAddr) -> Option<String> {
        let c = Candidate::server_reflexive(mapped, self.base, "udp").ok()?;
        let line = self.rtc.add_local_candidate(c).map(|c| c.to_sdp_string());
        let _ = self.drain();
        line
    }

    /// The other end's description: an offer, answered at once (its answer is
    /// [`Peer::create_answer`]'s), or the answer to this peer's offer.
    pub fn set_remote(&mut self, sdp: &str, is_offer: bool) -> Result<(), Error> {
        let sdp = without_mdns_candidates(sdp);
        if is_offer {
            let offer = SdpOffer::from_sdp_string(&sdp).map_err(|e| Error::Sdp(e.to_string()))?;
            let answer = self.rtc.sdp_api().accept_offer(offer)?;
            if self.channels.is_empty() {
                let mut api = self.rtc.direct_api();
                for c in &CHANNELS {
                    let id = api.create_data_channel(config(c));
                    self.channels.push((id, c.id));
                }
            }
            self.answer = Some(self.offered(&answer.to_sdp_string()));
        } else {
            let pending = self
                .pending
                .take()
                .ok_or_else(|| Error::Sdp("an answer with no offer pending".into()))?;
            let answer = SdpAnswer::from_sdp_string(&sdp).map_err(|e| Error::Sdp(e.to_string()))?;
            self.rtc.sdp_api().accept_answer(pending, answer)?;
        }
        self.drain()
    }

    /// The answer to the offer [`Peer::set_remote`] took.
    pub fn create_answer(&mut self) -> Result<String, Error> {
        self.answer
            .take()
            .ok_or_else(|| Error::Sdp("no offer to answer".into()))
    }

    /// A trickled candidate of the other end (its `candidate:` line). An mDNS name, an end of
    /// candidates (`""`) or a line str0m cannot read is left out.
    pub fn add_candidate(&mut self, line: &str) {
        let line = line.trim();
        if line.is_empty() || is_mdns(line) {
            return;
        }
        let line = line.strip_prefix("a=").unwrap_or(line);
        if let Ok(c) = Candidate::from_sdp_string(line) {
            self.rtc.add_remote_candidate(c);
            let _ = self.drain();
        }
    }

    /// A datagram that came to the peer's socket from `from`. One that is not ICE, DTLS or SCTP
    /// is dropped.
    ///
    /// Until the connection is up, so is anything but a connectivity check from an address the
    /// peer has sent nothing to: str0m takes DTLS from any address, and one record of a stranger's
    /// would end the handshake. A true check is answered, so the other end is heard wherever its
    /// checks come from. Once up, every record proves itself, and the other end may be heard from a
    /// new address before its first check from there (a home router's new mapping).
    pub fn receive(&mut self, now: Instant, from: SocketAddr, bytes: &[u8]) -> Result<(), Error> {
        // RFC 7983: a first byte below 4 is STUN's.
        let check = bytes.first().is_some_and(|b| *b < 4);
        if !self.up && !check && !self.others.contains(&from) {
            return Ok(());
        }
        let Ok(receive) = Receive::new(Protocol::Udp, from, self.base, bytes) else {
            return Ok(());
        };
        self.rtc.handle_input(Input::Receive(now, receive))?;
        self.drain()
    }

    /// Time has passed: call at [`Peer::deadline`] or later.
    pub fn timeout(&mut self, now: Instant) -> Result<(), Error> {
        self.rtc.handle_input(Input::Timeout(now))?;
        self.drain()
    }

    /// Sends one message on the channel of id `channel`, as binary or as text. `false` when the
    /// channel is not open or its send buffer is full; an [`Out::Writable`] follows when it has
    /// room again.
    pub fn send(&mut self, channel: u16, binary: bool, data: &[u8]) -> Result<bool, Error> {
        let Some((id, _)) = self.channels.iter().find(|(_, c)| *c == channel).copied() else {
            return Ok(false);
        };
        let Some(mut ch) = self.rtc.channel(id) else {
            return Ok(false);
        };
        let accepted = ch.write(binary, data)?;
        if !accepted {
            ch.set_buffered_amount_low_threshold(BUFFER_LOW);
        }
        self.drain()?;
        Ok(accepted)
    }

    /// The next thing the peer asks of its caller.
    pub fn poll(&mut self) -> Option<Out> {
        self.out.pop_front()
    }

    /// When the peer next needs [`Peer::timeout`].
    pub fn deadline(&self) -> Instant {
        self.deadline
    }

    /// Whether the connection is over.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// The peer's socket address, as given.
    pub fn local(&self) -> SocketAddr {
        self.local
    }

    /// Ends the connection.
    pub fn close(&mut self) {
        self.rtc.disconnect();
        self.end();
    }

    fn ours(&self, id: ChannelId) -> Option<u16> {
        self.channels
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, c)| *c)
    }

    /// str0m's rule: after every change, drain its output to the next timeout.
    fn drain(&mut self) -> Result<(), Error> {
        loop {
            match self.rtc.poll_output()? {
                Output::Timeout(t) => {
                    self.deadline = t;
                    return Ok(());
                }
                Output::Transmit(t) => {
                    self.others.insert(t.destination);
                    self.out.push_back(Out::Transmit {
                        to: t.destination,
                        bytes: t.contents.into(),
                    });
                }
                Output::Event(e) => self.event(e),
            }
        }
    }

    fn event(&mut self, e: Event) {
        match e {
            Event::Connected => self.up = true,
            Event::ChannelOpen(id, _) => {
                if let Some(c) = self.ours(id) {
                    self.out.push_back(Out::Open(c));
                }
            }
            Event::ChannelData(d) => {
                if let Some(c) = self.ours(d.id) {
                    self.out.push_back(Out::Message {
                        channel: c,
                        binary: d.binary,
                        data: d.data,
                    });
                }
            }
            Event::ChannelBufferedAmountLow(id) => {
                if let Some(c) = self.ours(id) {
                    self.out.push_back(Out::Writable(c));
                }
            }
            Event::ChannelClose(id) if self.ours(id).is_some() => self.end(),
            Event::IceConnectionStateChange(IceConnectionState::Disconnected) => self.end(),
            _ => {}
        }
    }

    fn end(&mut self) {
        if !self.closed {
            self.closed = true;
            self.out.push_back(Out::Closed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Two peers in memory, every datagram delivered at once, the clock advanced to the next
    /// deadline when nothing is in flight.
    fn pump(a: &mut Peer, b: &mut Peer, now: &mut Instant, got: &mut [Vec<(u16, Vec<u8>)>; 2]) {
        let mut moved = true;
        while moved {
            moved = false;
            for (side, received) in got.iter_mut().enumerate() {
                let (from, to) = if side == 0 {
                    (&mut *a, &mut *b)
                } else {
                    (&mut *b, &mut *a)
                };
                let src = from.local();
                while let Some(o) = from.poll() {
                    match o {
                        Out::Transmit { to: dst, bytes } => {
                            assert_eq!(dst, to.local());
                            to.receive(*now, src, &bytes).unwrap();
                            moved = true;
                        }
                        Out::Message { channel, data, .. } => received.push((channel, data)),
                        _ => {}
                    }
                }
            }
        }
        *now = a
            .deadline()
            .min(b.deadline())
            .max(*now + Duration::from_millis(1));
        a.timeout(*now).unwrap();
        b.timeout(*now).unwrap();
    }

    /// An offer and an answer open the three channels at both ends, each carrying its messages.
    #[test]
    fn two_peers_open_the_three_channels() {
        let mut now = Instant::now();
        let mut a = Peer::new(now, "127.0.0.1:1000".parse().unwrap()).unwrap();
        let mut b = Peer::new(now, "127.0.0.1:2000".parse().unwrap()).unwrap();
        let offer = a.create_offer().unwrap();
        b.set_remote(&offer, true).unwrap();
        let answer = b.create_answer().unwrap();
        a.set_remote(&answer, false).unwrap();
        let mut got = [Vec::new(), Vec::new()];
        let start = now;
        loop {
            pump(&mut a, &mut b, &mut now, &mut got);
            if a.send(2, true, &[7; 1514]).unwrap() && b.send(1, false, b"{}").unwrap() {
                break;
            }
            assert!(now - start < Duration::from_secs(10), "no channels in 10 s");
        }
        assert!(a.send(0, true, b"sig").unwrap());
        for _ in 0..10 {
            pump(&mut a, &mut b, &mut now, &mut got);
        }
        // got[1] is what b received, got[0] what a received.
        assert!(got[1].contains(&(2, vec![7; 1514])));
        assert!(got[1].contains(&(0, b"sig".to_vec())));
        assert!(got[0].contains(&(1, b"{}".to_vec())));
    }

    /// Two peers, the time in ms, whose datagrams a test may add to and readdress.
    struct Pair {
        peers: [Peer; 2],
        at: [SocketAddr; 2],
        start: Instant,
        ms: u64,
        air: Vec<(usize, SocketAddr, Vec<u8>)>,
        /// The channels open at each end.
        open: [usize; 2],
        got: [Vec<Vec<u8>>; 2],
    }

    impl Pair {
        /// The first offers, the second answers: DTLS's server and its client.
        fn new() -> Pair {
            Pair::knowing([true; 2])
        }

        /// The same, each end told of the other's candidates or not (a browser names its own by an
        /// mDNS name, which is left out): untold, it learns the address from the checks.
        fn knowing(told: [bool; 2]) -> Pair {
            let start = Instant::now();
            let at = ["10.0.0.1:1000", "10.0.0.2:2000"].map(|a| a.parse().unwrap());
            let mut peers = at.map(|a| Peer::new(start, a).unwrap());
            let sdp = |told, sdp: String, at: SocketAddr| match told {
                true => sdp,
                false => without_candidates_at(&sdp, at.ip()),
            };
            let offer = sdp(told[1], peers[0].create_offer().unwrap(), at[0]);
            peers[1].set_remote(&offer, true).unwrap();
            let answer = sdp(told[0], peers[1].create_answer().unwrap(), at[1]);
            peers[0].set_remote(&answer, false).unwrap();
            Pair {
                peers,
                at,
                start,
                ms: 0,
                air: Vec::new(),
                open: [0; 2],
                got: [Vec::new(), Vec::new()],
            }
        }

        fn now(&self) -> Instant {
            self.start + Duration::from_millis(self.ms)
        }

        fn stranger(&mut self, to: usize, bytes: &[u8]) {
            // What a caller does with an error: nothing, as `bramble-peers` does.
            let from = "10.0.0.3:3000".parse().unwrap();
            let _ = self.peers[to].receive(self.now(), from, bytes);
        }

        /// One millisecond: what was sent in the last arrives, and each end does its work.
        fn step(&mut self) {
            self.ms += 1;
            let now = self.now();
            for (to, from, bytes) in std::mem::take(&mut self.air) {
                let _ = self.peers[to].receive(now, from, &bytes);
            }
            for i in 0..2 {
                if self.peers[i].deadline() <= now {
                    let _ = self.peers[i].timeout(now);
                }
                while let Some(out) = self.peers[i].poll() {
                    match out {
                        Out::Transmit { to, bytes } if to == self.at[1 - i] => {
                            self.air.push((1 - i, self.at[i], bytes));
                        }
                        Out::Open(_) => self.open[i] += 1,
                        Out::Message { data, .. } => self.got[i].push(data),
                        Out::Closed => panic!("closed at {} ms", self.ms),
                        _ => {}
                    }
                }
            }
        }

        fn is_up(&self) -> bool {
            self.open == [CHANNELS.len(); 2]
        }
    }

    /// What a stranger who knows only an address can send: the first DTLS flight of a client of
    /// its own, whole and well made.
    fn a_strangers_hello() -> Vec<u8> {
        let mut own = Pair::new();
        while own.ms < 5000 {
            own.step();
            let hello = own.air.iter().find(|(to, _, b)| *to == 0 && b[0] == 22);
            if let Some((_, _, bytes)) = hello {
                return bytes.clone();
            }
        }
        panic!("no hello");
    }

    /// A stranger's DTLS neither stops a link that is being set up nor ends one that is up.
    #[test]
    fn a_strangers_dtls_does_not_end_a_link() {
        let hello = a_strangers_hello();
        let mut pair = Pair::new();
        while !pair.is_up() {
            assert!(pair.ms < 5000, "not up: channels open {:?}", pair.open);
            for to in 0..2 {
                pair.stranger(to, &hello);
            }
            pair.step();
        }
        for n in 0..500_u16 {
            for to in 0..2 {
                pair.stranger(to, &hello);
            }
            if n < 100 {
                assert!(
                    pair.peers[0]
                        .send(0, true, &n.to_be_bytes())
                        .unwrap_or(false)
                );
            }
            pair.step();
        }
        let sent = (0..100_u16).map(|n| n.to_be_bytes().to_vec());
        assert_eq!(pair.got[1], sent.collect::<Vec<_>>());
    }

    /// An end that was told no address of the other links all the same, a stranger's DTLS or not:
    /// what answers a true check is where the other end is.
    #[test]
    fn a_peer_known_by_its_checks_alone_links() {
        let hello = a_strangers_hello();
        for told in [[true, false], [false, true]] {
            let mut pair = Pair::knowing(told);
            while !pair.is_up() {
                assert!(pair.ms < 5000, "not up, told {told:?}: {:?}", pair.open);
                for to in 0..2 {
                    pair.stranger(to, &hello);
                }
                pair.step();
            }
        }
    }

    /// The other end's address changes under a link that is up (a home router's new mapping):
    /// what it sends goes on arriving at once, before any check comes from there.
    #[test]
    fn a_link_that_is_up_bears_a_new_address() {
        let mut pair = Pair::new();
        while !pair.is_up() {
            assert!(pair.ms < 5000, "not up");
            pair.step();
        }
        pair.at[1] = "10.0.0.2:2999".parse().unwrap();
        // The channel for frames: nothing is sent twice there.
        assert!(pair.peers[1].send(2, true, b"moved").unwrap());
        for _ in 0..5 {
            pair.step();
        }
        assert_eq!(pair.got[0], [b"moved".to_vec()]);
    }

    /// A socket at a link-local address offers no candidate of its own, and none at the dummy
    /// address; a reflexive one it is told of is offered.
    #[test]
    fn a_link_local_socket_offers_only_what_it_is_told() {
        let now = Instant::now();
        let mut a = Peer::new(now, "169.254.1.2:5000".parse().unwrap()).unwrap();
        assert_eq!(a.host_candidate(), None);
        let offer = a.create_offer().unwrap();
        assert!(!offer.contains("a=candidate:"), "{offer}");
        let line = a.add_reflexive("192.0.2.20:4000".parse().unwrap()).unwrap();
        assert!(line.starts_with("candidate:"), "{line}");
        assert!(line.contains(" 192.0.2.20 4000 typ srflx"), "{line}");
        assert!(!line.contains("169.254"), "{line}");
        let b = Peer::new(now, "127.0.0.1:5000".parse().unwrap()).unwrap();
        assert!(
            b.host_candidate()
                .is_some_and(|l| l.contains(" 127.0.0.1 5000 typ host"))
        );
    }

    #[test]
    fn mdns_candidates_are_left_out() {
        let sdp = "v=0\r\na=candidate:1 1 udp 2113937151 0b6e1c9a-1111.local 54400 typ host generation 0\r\na=candidate:2 1 udp 2113937151 127.0.0.1 54401 typ host\r\na=end\r\n";
        let out = without_mdns_candidates(sdp);
        assert!(!out.contains(".local"));
        assert!(out.contains("127.0.0.1 54401"));
        assert!(out.ends_with("a=end\r\n"));
        assert!(is_mdns(
            "candidate:1 1 udp 2113937151 0b6e1c9a-1111.local 54400 typ host"
        ));
    }
}
