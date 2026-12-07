//! One meeting through the signaller, and the link it becomes: siggy's sans-IO session and its
//! doorbell, driven as siggy's own (tokio) driver drives them, with every I/O an [`Action`] and
//! every answer an [`Event`]. Once the session has handed over, the meeting is a link and its
//! owner channel's lines go through the place; its frames never do.

use std::collections::VecDeque;

use bramble_door::{OWNER_CHANNEL, SIGNALING_CHANNEL};
use siggy_binding::wspost;
use siggy_client::request;
use siggy_client::{
    Candidate, FailReason, Input, Output, PowProvider, RelayHint, RelayState, Session,
    SessionConfig,
};
use siggy_doorbell::{
    Command as Bell, Config as BellConfig, Doorbell, Health, Input as BellInput, SubId,
    TransportConfig, TransportEvent,
};
use siggy_proto::{AdmissionPolicy, ErrorCode, Info, LogicalRequest, Offer, Op, Role};
use siggy_room::ClientRoomScheme as _;
use siggy_room_client::Ed25519Client;

use crate::relay::{self, Answer, Request};
use crate::rng::Rng;
use crate::{Action, Event, Millis};

/// How long a capability minted for a meeting is valid, in seconds (passkey-keys §3).
const CAPABILITY_S: u64 = 3_600;
/// How many ids a meeting may give out (its requests, sockets and peer connections).
const IDS: u64 = 1 << 16;

/// What a meeting tells its place.
#[derive(Debug)]
pub(crate) enum News {
    /// First contact with the other peer through the relay.
    Answered,
    /// The owner and frames channels are open: the link is.
    Opened,
    /// A line on the owner channel.
    Line(String),
    /// Over: the meeting gave no link, or its link closed.
    Closed,
    /// Words about it.
    Say(String),
}

/// What a socket of the meeting is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sock {
    /// A Connect, its generation and whether it is a rollover's; subscribed or not.
    Connect {
        generation: u64,
        rollover: bool,
        subscribed: bool,
    },
    /// A Listen of the doorbell's subscription.
    Listen(SubId),
}

/// What a request of the meeting is.
#[derive(Clone, Debug)]
enum Call {
    Info,
    Send { envelope: Vec<u8>, retried: bool },
    Ring,
}

/// Doorbell sync (siggy's `sync_bell`): what the doorbell was last told.
#[derive(Default)]
struct BellSync {
    started: bool,
    signaller: bool,
    contact: bool,
    done: bool,
    window: Option<u64>,
}

/// One meeting, and the link it becomes.
pub(crate) struct Meeting {
    base: u64,
    next: u64,
    session: Session,
    bell: Doorbell,
    room: Ed25519Client,
    admission: PowProvider,
    http: String,
    ws: String,
    policy: Option<AdmissionPolicy>,
    info: Option<u64>,
    connect_wanted: bool,
    generation: u64,
    rollover_pending: bool,
    sockets: Vec<(u64, Sock)>,
    calls: Vec<(u64, Call)>,
    send_queue: VecDeque<(Vec<u8>, bool)>,
    sending: bool,
    pending: VecDeque<Output>,
    synced: BellSync,
    peer: Option<u64>,
    channels: [bool; 3],
    answered: bool,
    open: bool,
    ended: bool,
    clock_said: bool,
    rng: Rng,
    pub(crate) actions: Vec<Action>,
    pub(crate) news: Vec<News>,
}

impl Meeting {
    /// A meeting in the room labelled `label`, derived from `root`, as initiator or responder,
    /// ringing at most `rings` times per attempt (`(initiator, rings)`), through the relay at
    /// `relay`. Its ids are `base` and the ones after it; its random bytes come from `rng`.
    pub(crate) fn new(
        base: u64,
        root: &siggy_passkey::Root,
        label: &str,
        (initiator, rings): (bool, u8),
        relay: &str,
        now: Millis,
        mut rng: Rng,
    ) -> Result<Meeting, String> {
        let (http, ws) = relay::base(relay)?;
        let role = if initiator {
            Role::Initiator
        } else {
            Role::Responder
        };
        let keys = root
            .room(label, 0)
            .map_err(|e| format!("room {label}: {e:?}"))?;
        let bundle = keys.bundle(
            role,
            now / 1000 + CAPABILITY_S,
            rng.bytes16(),
            vec![RelayHint {
                binding: siggy_e2e::BINDING_WSPOST,
                base_url: http.clone(),
                ticket: None,
            }],
        );
        drop(keys);
        let room = Ed25519Client::from_bundle(&bundle).map_err(|e| format!("bundle: {e:?}"))?;
        let secret = siggy_e2e::SignalingSecret::from_bytes(*bundle.signaling_secret.as_bytes());
        let config = SessionConfig {
            authorization_expiry: Some(room.expiry()),
            ..SessionConfig::default()
        };
        let session = Session::new(room.room(), room.role(), &secret, config, now)
            .map_err(|e| format!("session: {e:?}"))?;
        let schedule = siggy_e2e::KeySchedule::new(&room.room(), &secret);
        let bell_config = BellConfig {
            // Every place runs these rules, so each knows the other rings (doorbell.md §8).
            peer_rings: true,
            rings_per_attempt: rings,
            ..BellConfig::DEFAULT
        };
        let mut bell = Doorbell::new(schedule.master(), role, bell_config, rng.u64())
            .map_err(|e| format!("doorbell: {e:?}"))?;
        bell.add_transport(TransportConfig::RELAY);
        let mut m = Meeting {
            base,
            next: base,
            session,
            bell,
            room,
            admission: PowProvider::from_offers(),
            http,
            ws,
            policy: None,
            info: None,
            connect_wanted: false,
            generation: 0,
            rollover_pending: false,
            sockets: Vec::new(),
            calls: Vec::new(),
            send_queue: VecDeque::new(),
            sending: false,
            pending: VecDeque::new(),
            synced: BellSync::default(),
            peer: None,
            channels: [false; 3],
            answered: false,
            open: false,
            ended: false,
            clock_said: false,
            rng,
            actions: Vec::new(),
            news: Vec::new(),
        };
        m.feed(now, Input::Tick);
        Ok(m)
    }

    /// Whether an id of the host's events is this meeting's.
    pub(crate) fn owns(&self, id: u64) -> bool {
        id >= self.base && id < self.base + IDS
    }

    /// Its peer connection, once it has one.
    pub(crate) fn peer(&self) -> Option<u64> {
        self.peer
    }

    /// A signed request with a nonce of the place's random bytes (siggy's `request::build`).
    fn build(
        &mut self,
        offers: Option<&[Offer]>,
        op: Op,
        body: Vec<u8>,
        timestamp: u64,
    ) -> LogicalRequest {
        let nonce = self.rng.bytes16();
        request::build(
            &self.room,
            &self.admission,
            offers,
            op,
            body,
            timestamp,
            nonce,
        )
    }

    fn id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// When it next wants a tick.
    pub(crate) fn deadline(&self) -> Option<Millis> {
        if self.ended {
            return None;
        }
        [self.session.poll_timeout(), self.bell.poll_timeout()]
            .into_iter()
            .flatten()
            .min()
    }

    /// Stops the meeting and its link.
    pub(crate) fn stop(&mut self) {
        self.close_relay();
        for (id, s) in std::mem::take(&mut self.sockets) {
            if matches!(s, Sock::Listen(_)) {
                self.actions.push(Action::CloseSocket(id));
            }
        }
        if let Some(p) = self.peer.take() {
            self.actions.push(Action::ClosePeer(p));
        }
        self.ended = true;
    }

    pub(crate) fn tick(&mut self, now: Millis) {
        if self.ended {
            return;
        }
        if self.bell.poll_timeout().is_some_and(|t| t <= now) {
            self.feed_bell(now, BellInput::Tick);
        }
        if self.session.poll_timeout().is_some_and(|t| t <= now) {
            self.feed(now, Input::Tick);
        }
        self.contact();
    }

    fn contact(&mut self) {
        if !self.answered && self.session.in_contact() {
            self.answered = true;
            self.news.push(News::Answered);
        }
    }

    /// An event of the host's, for this meeting.
    pub(crate) fn hear(&mut self, now: Millis, e: Event) {
        if self.ended {
            return;
        }
        match e {
            Event::Answered { call, answer } => self.answered_call(now, call, answer),
            Event::SocketOpen(_) => {}
            Event::SocketMessage { socket, text, data } => {
                self.socket_message(now, socket, text, data)
            }
            Event::SocketClosed {
                socket,
                code,
                status,
            } => self.socket_closed(now, socket, relay::closed_code(code, status)),
            Event::Description { peer, sdp, offer } if Some(peer) == self.peer => {
                self.feed(
                    now,
                    if offer {
                        Input::LocalOffer(sdp)
                    } else {
                        Input::LocalAnswer(sdp)
                    },
                );
            }
            Event::Candidate { peer, candidate } if Some(peer) == self.peer => {
                self.feed(
                    now,
                    Input::LocalCandidate(Candidate {
                        candidate,
                        sdp_mid: None,
                        sdp_mline_index: None,
                        username_fragment: None,
                    }),
                );
            }
            Event::ChannelOpen { peer, channel } if Some(peer) == self.peer => {
                if let Some(slot) = self.channels.get_mut(usize::from(channel)) {
                    *slot = true;
                }
                if channel == SIGNALING_CHANNEL.id {
                    self.feed(now, Input::SignalingOpen);
                }
                if !self.open && self.channels[1] && self.channels[2] {
                    self.open = true;
                    self.news.push(News::Opened);
                }
            }
            Event::ChannelMessage {
                peer,
                channel,
                data,
            } if Some(peer) == self.peer => {
                if channel == SIGNALING_CHANNEL.id {
                    self.feed(now, Input::SignalingMessage(data));
                } else if channel == OWNER_CHANNEL.id
                    && let Ok(text) = String::from_utf8(data)
                {
                    self.news.push(News::Line(text));
                }
            }
            Event::PeerClosed(peer) if Some(peer) == self.peer => {
                self.feed_bell(now, BellInput::PeerConnection(Health::Failed));
                if self.session.is_done() {
                    self.end();
                } else {
                    self.peer = None;
                    self.channels = [false; 3];
                    self.feed(now, Input::PeerFailed);
                }
            }
            _ => {}
        }
        self.contact();
    }

    fn feed(&mut self, now: Millis, input: Input) {
        let outs = self.session.handle(now, input);
        self.pending.extend(outs);
        self.drain(now);
    }

    fn later(&mut self, now: Millis, input: Input) {
        let outs = self.session.handle(now, input);
        self.pending.extend(outs);
    }

    fn feed_bell(&mut self, now: Millis, input: BellInput) {
        for c in self.bell.handle(now, input) {
            self.bell_command(now, c);
        }
    }

    fn drain(&mut self, now: Millis) {
        loop {
            if let Some(out) = self.pending.pop_front() {
                self.execute(now, out);
                continue;
            }
            if self.sync_bell(now) {
                continue;
            }
            break;
        }
    }

    /// siggy's `sync_bell`; whether it left the session more to do.
    fn sync_bell(&mut self, now: Millis) -> bool {
        let signaller = self.session.relay_state() != RelayState::Idle;
        let contact = self.session.in_contact();
        let done = self.session.is_done();
        let window = match self.session.schedule() {
            Some(s) if !contact && !done => {
                let w = s.next_window(now / 1000);
                w.contains(now / 1000).then_some((w.slot, w.level))
            }
            _ => None,
        };
        let mut inputs = Vec::new();
        if !self.synced.started {
            inputs.push(BellInput::Start);
        }
        if signaller != self.synced.signaller {
            inputs.push(BellInput::Signaller(signaller));
        }
        if contact != self.synced.contact {
            inputs.push(BellInput::Contact(contact));
        }
        if let Some((slot, level)) = window
            && self.synced.window != Some(slot)
        {
            inputs.push(BellInput::WindowStarted { level });
        }
        if done && !self.synced.done {
            inputs.push(BellInput::Handover);
        }
        self.synced = BellSync {
            started: true,
            signaller,
            contact,
            done,
            window: window.map(|(s, _)| s).or(self.synced.window),
        };
        for i in inputs {
            self.feed_bell(now, i);
        }
        !self.pending.is_empty()
    }

    fn open_socket(&mut self, path: &str, req: &siggy_proto::LogicalRequest, kind: Sock) {
        let socket = self.id();
        self.sockets.push((socket, kind));
        self.actions.push(Action::OpenSocket {
            socket,
            url: format!("{}{path}", self.ws),
            // The credential once, as subprotocols, as a browser must carry it: a relay refuses
            // a handshake that carries it twice (the binding's `connect_auth`, DuplicateAuth).
            headers: Vec::new(),
            protocols: relay::protocols(req),
        });
    }

    fn call(
        &mut self,
        method: &'static str,
        path: &str,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
        what: Call,
    ) {
        let call = self.id();
        self.calls.push((call, what));
        self.actions.push(Action::Request(Request {
            call,
            method,
            url: format!("{}{path}", self.http),
            headers,
            body,
        }));
    }

    fn bell_command(&mut self, now: Millis, cmd: Bell) {
        match cmd {
            Bell::Subscribe { sub, .. } => {
                let req = self.build(None, Op::Listen, Vec::new(), now / 1000);
                let path = format!("/v1/r/{}/listen", req.scheme);
                self.open_socket(&path, &req, Sock::Listen(sub));
            }
            Bell::Keepalive { sub } => {
                // A browser cannot send a WebSocket ping: the binding's text ping (§7.3) does.
                if let Some((socket, _)) =
                    self.sockets.iter().find(|(_, s)| *s == Sock::Listen(sub))
                {
                    self.actions.push(Action::SendSocket {
                        socket: *socket,
                        text: true,
                        data: br#"{"type":"ping"}"#.to_vec(),
                    });
                }
            }
            Bell::Close { sub } => {
                if let Some(pos) = self
                    .sockets
                    .iter()
                    .position(|(_, s)| *s == Sock::Listen(sub))
                {
                    let (socket, _) = self.sockets.remove(pos);
                    self.actions.push(Action::CloseSocket(socket));
                }
            }
            Bell::Publish { ring, .. } => {
                if let Ok(decoded) = siggy_proto::Ring::decode(&ring) {
                    let req = self.build(None, Op::Ring, ring, decoded.created_at);
                    let path = format!("/v1/r/{}/ring", req.scheme);
                    let headers = relay::headers(&req, Some(wspost::CONTENT_TYPE_CBOR));
                    self.call("POST", &path, headers, req.body, Call::Ring);
                }
            }
            Bell::AttemptNow { until, .. } => self.later(now, Input::AttemptUntil(until)),
            Bell::MaxLevel(level) => self.later(now, Input::MaxLevel(level)),
            Bell::FallbackSchedule(level) => self.later(now, Input::FallbackSchedule(level)),
            _ => {}
        }
    }

    fn execute(&mut self, now: Millis, out: Output) {
        match out {
            Output::Connect => {
                self.generation += 1;
                self.rollover_pending = false;
                if self.policy.is_none() {
                    // The policy first (the proof of work's difficulty), as siggy's driver does.
                    self.connect_wanted = true;
                    if self.info.is_none() {
                        self.ask_info();
                    }
                } else {
                    self.open_connect(now, false);
                }
            }
            Output::Rollover => {
                let connects = self
                    .sockets
                    .iter()
                    .filter(|(_, s)| matches!(s, Sock::Connect { .. }))
                    .count();
                if !self.rollover_pending && connects < 2 {
                    self.rollover_pending = true;
                    self.open_connect(now, true);
                }
            }
            Output::CloseRelay => self.close_relay(),
            Output::RelaySend(env) => {
                self.send_queue.push_back((env, false));
                self.next_send(now);
            }
            Output::ResetPeer => {
                if let Some(p) = self.peer.take() {
                    self.actions.push(Action::ClosePeer(p));
                }
                self.channels = [false; 3];
            }
            Output::CreateOffer => {
                let peer = self.ensure_peer();
                self.actions.push(Action::Describe { peer, offer: true });
            }
            Output::CreateAnswer => {
                let peer = self.ensure_peer();
                self.actions.push(Action::Describe { peer, offer: false });
            }
            Output::SetRemote { sdp, is_offer } => {
                let peer = self.ensure_peer();
                self.actions.push(Action::SetRemote {
                    peer,
                    sdp,
                    offer: is_offer,
                });
            }
            Output::AddCandidates(cs) => {
                if let Some(peer) = self.peer {
                    for c in cs {
                        self.actions.push(Action::AddCandidate {
                            peer,
                            candidate: c.candidate,
                        });
                    }
                }
            }
            Output::SignalingSend(env) => {
                if let Some(peer) = self.peer {
                    self.actions.push(Action::Send {
                        peer,
                        channel: SIGNALING_CHANNEL.id,
                        text: false,
                        data: env,
                    });
                }
            }
            Output::PeerClosed { .. } => self.end(),
            Output::Failed(FailReason::Relay(ErrorCode::ClockSkew)) => {
                self.ask_info();
                self.end();
            }
            Output::Failed(r) => {
                self.news.push(News::Say(format!("meeting failed: {r}")));
                self.end();
            }
            _ => {}
        }
    }

    fn ensure_peer(&mut self) -> u64 {
        if let Some(p) = self.peer {
            return p;
        }
        let p = self.id();
        self.peer = Some(p);
        self.actions.push(Action::NewPeer(p));
        p
    }

    fn ask_info(&mut self) {
        if self.info.is_none() {
            let call = self.id();
            self.info = Some(call);
            self.calls.push((call, Call::Info));
            self.actions.push(Action::Request(Request {
                call,
                method: "GET",
                url: format!("{}/v1/info", self.http),
                headers: Vec::new(),
                body: Vec::new(),
            }));
        }
    }

    fn open_connect(&mut self, now: Millis, rollover: bool) {
        let offers = self.policy.as_ref().map(|p| p.connect.clone());
        let req = self.build(offers.as_deref(), Op::Connect, Vec::new(), now / 1000);
        let path = format!("/v1/r/{}/connect", req.scheme);
        let kind = Sock::Connect {
            generation: self.generation,
            rollover,
            subscribed: false,
        };
        self.open_socket(&path, &req, kind);
    }

    fn close_relay(&mut self) {
        self.generation += 1;
        self.rollover_pending = false;
        self.send_queue.clear();
        let (connects, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.sockets)
            .into_iter()
            .partition(|(_, s)| matches!(s, Sock::Connect { .. }));
        self.sockets = rest;
        for (socket, _) in connects {
            self.actions.push(Action::CloseSocket(socket));
        }
    }

    fn next_send(&mut self, now: Millis) {
        if self.sending {
            return;
        }
        let Some((env, retried)) = self.send_queue.pop_front() else {
            return;
        };
        let offers = self.policy.as_ref().map(|p| p.send.clone());
        let req = self.build(offers.as_deref(), Op::Send, env.clone(), now / 1000);
        self.sending = true;
        let path = format!("/v1/r/{}/send", req.scheme);
        let headers = relay::headers(&req, Some(wspost::CONTENT_TYPE_OCTET_STREAM));
        self.call(
            "POST",
            &path,
            headers,
            req.body,
            Call::Send {
                envelope: env,
                retried,
            },
        );
    }

    fn answered_call(&mut self, now: Millis, call: u64, answer: Option<Answer>) {
        let Some(pos) = self.calls.iter().position(|(c, _)| *c == call) else {
            return;
        };
        let (_, what) = self.calls.remove(pos);
        match what {
            Call::Info => {
                self.info = None;
                if let Some(a) = &answer {
                    if let Some(off) = relay::clock_offset(a, now / 1000) {
                        self.clock_words(off, false);
                    }
                    if a.status == 200
                        && let Ok(info) = Info::decode(&a.body)
                    {
                        self.session.set_max_ciphertext(
                            usize::try_from(info.max_ciphertext).unwrap_or(usize::MAX),
                        );
                        self.policy = Some(info.admission);
                    }
                } else {
                    self.news
                        .push(News::Say("the relay was not reached".into()));
                }
                if self.connect_wanted {
                    self.connect_wanted = false;
                    if self.policy.is_none() {
                        // Unreached, or no policy given: none is asked for.
                        self.policy = Some(AdmissionPolicy {
                            connect: Vec::new(),
                            send: Vec::new(),
                            admit: Vec::new(),
                            grants: Vec::new(),
                            ticket_ttl: 0,
                        });
                    }
                    self.open_connect(now, false);
                }
            }
            Call::Send { envelope, retried } => {
                self.sending = false;
                if let Some(a) = answer
                    && a.status != wspost::STATUS_ACCEPTED
                {
                    match relay::refusal(&a) {
                        (ErrorCode::AdmissionRequired | ErrorCode::AdmissionRejected, offers)
                            if !offers.is_empty() && !retried =>
                        {
                            if let Some(p) = self.policy.as_mut() {
                                p.send = offers;
                            }
                            self.send_queue.push_front((envelope, true));
                        }
                        (ErrorCode::ClockSkew, _) => {
                            if let Some(off) = relay::clock_offset(&a, now / 1000) {
                                self.clock_words(off, true);
                            }
                        }
                        _ => {}
                    }
                }
                self.next_send(now);
            }
            Call::Ring => {}
        }
        self.drain(now);
    }

    fn socket_message(&mut self, now: Millis, socket: u64, text: bool, data: Vec<u8>) {
        let Some(pos) = self.sockets.iter().position(|(id, _)| *id == socket) else {
            return;
        };
        let kind = self.sockets[pos].1;
        match kind {
            Sock::Connect { generation, .. } if generation != self.generation => {}
            Sock::Connect { rollover, .. } => {
                if text {
                    let t = String::from_utf8_lossy(&data);
                    if let Ok(wspost::ControlFrame::Subscribed { expires_at }) =
                        wspost::ControlFrame::from_json(&t)
                    {
                        self.sockets[pos].1 = Sock::Connect {
                            generation: self.generation,
                            rollover,
                            subscribed: true,
                        };
                        if rollover {
                            self.rollover_pending = false;
                        }
                        // A rollover: the older connections close (spec §13.4).
                        let older: Vec<u64> = self
                            .sockets
                            .iter()
                            .filter(|(id, s)| *id != socket && matches!(s, Sock::Connect { .. }))
                            .map(|(id, _)| *id)
                            .collect();
                        self.sockets.retain(|(id, _)| !older.contains(id));
                        for id in older {
                            self.actions.push(Action::CloseSocket(id));
                        }
                        self.feed(now, Input::Subscribed { expires_at });
                    }
                } else {
                    self.feed(now, Input::RelayEnvelope(data));
                }
            }
            Sock::Listen(sub) => {
                let event = if text {
                    let t = String::from_utf8_lossy(&data);
                    match wspost::ListenFrame::from_json(&t) {
                        Ok(wspost::ListenFrame::Subscribed { expires_at }) => {
                            Some(TransportEvent::Subscribed { sub, expires_at })
                        }
                        Ok(wspost::ListenFrame::Pong) => {
                            Some(TransportEvent::KeepaliveAnswered { sub })
                        }
                        _ => None,
                    }
                } else {
                    Some(TransportEvent::Delivered { sub, bytes: data })
                };
                if let Some(e) = event {
                    self.feed_bell(now, BellInput::Transport(e));
                    self.drain(now);
                }
            }
        }
    }

    fn socket_closed(&mut self, now: Millis, socket: u64, code: Option<ErrorCode>) {
        let Some(pos) = self.sockets.iter().position(|(id, _)| *id == socket) else {
            return;
        };
        let (_, kind) = self.sockets.remove(pos);
        // Named, so that a socket's end (a refused doorbell, a session the relay rolled over) can be
        // told apart in the lines from a fault of the meeting.
        let what = match kind {
            Sock::Listen(_) => "the doorbell's listen",
            Sock::Connect { rollover: true, .. } => "a session's rollover connect",
            Sock::Connect { .. } => "a session's connect",
        };
        self.news.push(News::Say(format!(
            "{what} (socket {socket}) ended: {}",
            code.map_or_else(|| "no reason given".to_owned(), |c| format!("{c:?}"))
        )));
        match kind {
            Sock::Listen(sub) => {
                self.feed_bell(now, BellInput::Transport(TransportEvent::Closed { sub }));
                self.drain(now);
            }
            Sock::Connect { generation, .. } if generation != self.generation => {}
            Sock::Connect {
                rollover,
                subscribed,
                ..
            } => {
                if code == Some(ErrorCode::ClockSkew) {
                    self.ask_info();
                }
                if rollover && !subscribed {
                    self.rollover_pending = false;
                    return;
                }
                let others = self.sockets.iter().any(|(_, s)| {
                    matches!(
                        s,
                        Sock::Connect {
                            subscribed: true,
                            ..
                        }
                    )
                });
                if !others {
                    self.feed(now, Input::RelayClosed(code));
                }
            }
        }
    }

    /// Says how far this place's clock is from the relay's, when it matters.
    fn clock_words(&mut self, offset_s: i64, refused: bool) {
        if self.clock_said || (!refused && offset_s.abs() < 60) {
            return;
        }
        self.clock_said = true;
        let minutes = (offset_s.abs() + 30) / 60;
        let way = if offset_s > 0 { "ahead of" } else { "behind" };
        let refusing = if refused || offset_s.abs() >= 300 {
            ", and the relay refuses its requests"
        } else {
            ""
        };
        self.news.push(News::Say(format!(
            "this machine's clock is {minutes} minutes {way} the relay's{refusing}: set the clock right"
        )));
    }

    fn end(&mut self) {
        if !self.ended {
            self.ended = true;
            self.close_relay();
            for (socket, _) in std::mem::take(&mut self.sockets) {
                self.actions.push(Action::CloseSocket(socket));
            }
            self.news.push(News::Closed);
        }
    }
}
