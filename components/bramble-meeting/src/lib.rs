//! How a place meets the other places of its key, once for every host (decision 0067, section
//! 10): the door's rules (`bramble-door`), the owner lines, the rooms derived from the signaller
//! root, and the signaller's session and doorbell (siggy's sans-IO core), joined by one driver.
//!
//! A [`Place`] is a reactor. Its host gives it [`Event`]s with the time, and does the [`Action`]s
//! it gives back: requests and WebSockets to the relay at the binding's level (what a browser's
//! `fetch` and `WebSocket` offer), peer connections at `RTCPeerConnection`'s level (offer, answer,
//! candidates, the three negotiated channels), the frames of port 1, which a learning bridge
//! carries between the place's network and its links ([`bridge`]), a line for the place's
//! reachable box, and words for the person. It does no I/O and reads no clock: the page and
//! `brambled` run the same code, and differ only in how they do the actions. Its random choices
//! come from the bytes its host gives it ([`Config::random`]), but for one: siggy's session draws
//! its own ephemeral keys from the system, so the bytes it seals (envelopes, and the request
//! proofs over them) differ from run to run while everything else repeats.

pub mod bridge;
#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;
pub mod join;
mod relay;
mod rng;
mod session;
#[cfg(test)]
mod tests;
mod work;

// The tests read the crate by its name, as a user of it would.
#[cfg(test)]
extern crate self as bramble_meeting;

use std::collections::BTreeMap;

use bramble_door::{
    Door, FRAMES_CHANNEL, Input, Line, MeetingId, Name, OWNER_CHANNEL, Output, Phase, decode,
    encode,
};

use bridge::Bridge;
pub use join::Join;
use join::Room;
pub use relay::{Answer, Request};
use rng::Rng;
use session::Meeting;

/// The time, in milliseconds since the Unix epoch: the wall clock the relay checks requests by.
pub type Millis = u64;

/// The longest a host waits on its monotonic clock before it reads the wall clock again, in ms.
/// A deadline ([`Place::deadline`]) is a reading of the wall clock, and a machine's monotonic
/// clock stops while it sleeps (Linux, Android, macOS): a deadline that passed in a sleep is seen
/// at most this long after the machine wakes, the capability's hour among them (decision 0088).
pub const WALL_SLICE: Millis = 5_000;

/// How long a host waits, on its monotonic clock, for `deadline` at `now` (both of the wall
/// clock) before it reads the wall clock again: `None` once the deadline has come, else at most
/// [`WALL_SLICE`].
pub fn wait_for(deadline: Millis, now: Millis) -> Option<Millis> {
    match deadline.saturating_sub(now) {
        0 => None,
        left => Some(left.min(WALL_SLICE)),
    }
}

/// What happened, for the place to hear.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// Time passed: the timers.
    Tick,
    /// The place expands with its key: the signaller root, 32 bytes (decision 0064). It goes to
    /// the door.
    Expand([u8; 32]),
    /// The contact of this place's reachable box, as the node takes it in `contact <text>`.
    Contact(String),
    /// A request's answer, or `None` when the relay was not reached.
    Answered {
        /// The request's id, as its action gave it.
        call: u64,
        /// The answer.
        answer: Option<Answer>,
    },
    /// A WebSocket to the relay opened.
    SocketOpen(u64),
    /// A message on a WebSocket: text or binary.
    SocketMessage {
        /// The socket.
        socket: u64,
        /// Text (`true`) or binary.
        text: bool,
        /// Its bytes.
        data: Vec<u8>,
    },
    /// A WebSocket ended: with the close code the relay gave, if any; or failed to open, with
    /// the HTTP status it was refused with, if any.
    SocketClosed {
        /// The socket.
        socket: u64,
        /// The WebSocket close code.
        code: Option<u16>,
        /// The status of a refused upgrade.
        status: Option<u16>,
    },
    /// A peer connection made its offer or answer (`offer`: which), as asked.
    Description {
        /// The peer connection.
        peer: u64,
        /// Its SDP.
        sdp: String,
        /// An offer (`true`) or an answer.
        offer: bool,
    },
    /// A peer connection gathered a candidate (`""`: the end of candidates).
    Candidate {
        /// The peer connection.
        peer: u64,
        /// The candidate line.
        candidate: String,
    },
    /// A channel of a peer connection opened (its negotiated id).
    ChannelOpen {
        /// The peer connection.
        peer: u64,
        /// The channel's id.
        channel: u16,
    },
    /// A message on a channel: a line, a signalling message, or a frame of the link.
    ChannelMessage {
        /// The peer connection.
        peer: u64,
        /// The channel's id.
        channel: u16,
        /// Its bytes.
        data: Vec<u8>,
    },
    /// A peer connection failed or closed.
    PeerClosed(u64),
    /// A frame came in on port 1, from the place's network.
    PortFrame(Vec<u8>),
    /// What this place's boxes hold now (decision 0062), ascending, at most
    /// [`bramble_door::MAX_HELD`]: told to every place it is linked to in a `held` line, now and
    /// to each link as it opens. A stopgap of decision 0067 (section 11.11): its host reads it from
    /// the key `held` of the meeting's disk ([`decode_held`]).
    Held(Vec<[u8; 32]>),
    /// Keep or call a join room (decision 0090). A place has one at a time: a second ends the
    /// first. Its state comes back as [`Action::JoinSaid`].
    Join(Join),
    /// The owner's answer to the join room's question: the phone's admission's text for yes,
    /// `None` for no. Heard only by a keeper that asked.
    JoinAnswer(Option<String>),
    /// End the join room, if there is one: the dialog closed.
    JoinEnd,
}

/// What the host is asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Action {
    /// An HTTPS request to the relay; its answer comes as [`Event::Answered`].
    Request(Request),
    /// Open a WebSocket to `url`, with these headers (a browser carries them as its subprotocol:
    /// `protocols`).
    OpenSocket {
        /// The socket's id.
        socket: u64,
        /// The URL (`wss:`, or `ws:` to a loopback address).
        url: String,
        /// Headers, for a host that sends them.
        headers: Vec<(String, String)>,
        /// The same authentication as WebSocket subprotocols, for a browser.
        protocols: Vec<String>,
    },
    /// Send on a WebSocket.
    SendSocket {
        /// The socket.
        socket: u64,
        /// Text (`true`) or binary.
        text: bool,
        /// The bytes.
        data: Vec<u8>,
    },
    /// Close a WebSocket.
    CloseSocket(u64),
    /// Make a peer connection with the three channels of every link (`bramble_door`'s
    /// `SIGNALING_CHANNEL`, `OWNER_CHANNEL`, `FRAMES_CHANNEL`, negotiated).
    NewPeer(u64),
    /// Create an offer (`true`) or answer, set it as the local description, and give it back as
    /// [`Event::Description`].
    Describe {
        /// The peer connection.
        peer: u64,
        /// An offer or an answer.
        offer: bool,
    },
    /// Set the other end's description.
    SetRemote {
        /// The peer connection.
        peer: u64,
        /// Its SDP.
        sdp: String,
        /// An offer (`true`) or an answer.
        offer: bool,
    },
    /// Add the other end's candidate (`""`: the end of candidates).
    AddCandidate {
        /// The peer connection.
        peer: u64,
        /// The candidate line.
        candidate: String,
    },
    /// Send a message on a channel: binary, or text for the owner channel.
    Send {
        /// The peer connection.
        peer: u64,
        /// The channel's id.
        channel: u16,
        /// Text (`true`) or binary.
        text: bool,
        /// The bytes.
        data: Vec<u8>,
    },
    /// Close a peer connection.
    ClosePeer(u64),
    /// Put a frame out on port 1, to the place's network.
    PortFrame(Vec<u8>),
    /// Type `contact <text>` to the place's reachable box: it joins the keeper's mesh.
    Enter(String),
    /// Words for the person, about the door or a meeting.
    Say(String),
    /// What a linked place said its boxes hold (its `held` line), by its link: the host tells its
    /// page, which weighs the replication mark (decision 0062). Given when what that place said
    /// changed, and once more, empty, when a link that had said something closed.
    Heard {
        /// The link: the meeting it is, never another's (two places the door has not named yet
        /// are two links).
        link: MeetingId,
        /// The other place's name at the door, if the door knows it (`?` if not): words only.
        name: String,
        /// What it said it holds, ascending; empty once the link closed.
        held: Vec<[u8; 32]>,
        /// Whether the link is still open.
        open: bool,
    },
    /// The join room's state changed: one line, its first word for a program ([`join`]'s table).
    /// The host writes it where its page or tool reads it; never to a journal: an `admitted` line
    /// holds the phone's admission.
    JoinSaid(String),
}

/// What a place was told at its start.
#[derive(Clone, Debug)]
pub struct Config {
    /// The relay's base URL, as the place's tabs use it.
    pub relay: String,
    /// Four random bytes: this place's name at the door.
    pub name: [u8; 4],
    /// 32 random bytes, from which every random choice of the place is drawn: the door's moments,
    /// the requests' nonces, the doorbell's. The same bytes and the same events give the same
    /// actions.
    pub random: [u8; 32],
}

/// One place at the door, with its meetings and links.
pub struct Place {
    config: Config,
    root: Option<siggy_passkey::Root>,
    /// The signaller root's bytes: what a join room's answer hands the phone.
    root_bytes: Option<[u8; 32]>,
    door: Option<Door>,
    /// The join room, if one is kept or called.
    join: Option<Room>,
    /// The meetings of join rooms that were left, while they say goodbye.
    leaving: Vec<Meeting>,
    contact: Option<String>,
    meetings: BTreeMap<MeetingId, Meeting>,
    next: u64,
    out: Vec<Action>,
    last_status: String,
    rng: Rng,
    bridge: Bridge,
    /// When each of the place's doorbell listens of the last minute was opened.
    listens: std::collections::VecDeque<Millis>,
    /// What this place's boxes hold, as last told ([`Event::Held`]).
    held: Option<Vec<[u8; 32]>>,
    /// What each linked place last said it holds, by meeting.
    heard: BTreeMap<MeetingId, Vec<[u8; 32]>>,
}

impl std::fmt::Debug for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Place")
            .field("meetings", &self.meetings.len())
            .field("expanded", &self.door.is_some())
            .finish()
    }
}

impl Place {
    /// A place that has not expanded yet: it makes no request until [`Event::Expand`].
    pub fn new(config: Config) -> Place {
        Place {
            root: None,
            root_bytes: None,
            door: None,
            join: None,
            leaving: Vec::new(),
            contact: None,
            meetings: BTreeMap::new(),
            next: 1,
            out: Vec::new(),
            last_status: String::new(),
            rng: Rng::new(config.random),
            bridge: Bridge::new(),
            listens: std::collections::VecDeque::new(),
            held: None,
            heard: BTreeMap::new(),
            config,
        }
    }

    /// The door, once the place expanded.
    pub fn door(&self) -> Option<&Door> {
        self.door.as_ref()
    }

    /// When the place next wants [`Event::Tick`].
    pub fn deadline(&self) -> Option<Millis> {
        self.door
            .as_ref()
            .and_then(Door::poll_timeout)
            .into_iter()
            .chain(self.meetings.values().filter_map(Meeting::deadline))
            .chain(self.join.as_ref().and_then(Room::deadline))
            .chain(self.leaving.iter().filter_map(Meeting::deadline))
            .min()
    }

    /// Hears `event` at `now`; says what to do.
    pub fn handle(&mut self, now: Millis, event: Event) -> Vec<Action> {
        match event {
            Event::Tick => {
                // What this instant may spend on proofs of work, every meeting's together.
                let mut budget = work::SLICE;
                if let Some(r) = self.join.as_mut() {
                    r.tick(now, &mut budget);
                }
                for m in &mut self.leaving {
                    m.tick(now, &mut budget);
                }
                for m in self.meetings.values_mut() {
                    m.tick(now, &mut budget);
                }
                if let Some(d) = self.door.as_mut()
                    && d.poll_timeout().is_some_and(|t| t <= now)
                {
                    let out = d.handle(now, Input::Tick);
                    self.door_outputs(now, out);
                }
            }
            Event::Expand(root) => {
                if self.door.is_none() {
                    self.root = Some(siggy_passkey::Root::from_bytes(root));
                    self.root_bytes = Some(root);
                    let name = Name(self.config.name);
                    self.out.push(Action::Say(format!("at the door as {name}")));
                    let (door, out) = Door::new(name, now, self.rng.u64());
                    self.door = Some(door);
                    self.door_outputs(now, out);
                    if let Some(c) = self.contact.clone() {
                        self.tell_door(now, Input::Contact(c));
                    }
                }
            }
            Event::Contact(c) => {
                self.contact = Some(c.clone());
                self.tell_door(now, Input::Contact(c));
            }
            Event::PortFrame(frame) => {
                for link in self.bridge.from_port(now, &frame) {
                    if let Some(peer) = self.meetings.get(&link).and_then(Meeting::peer) {
                        self.out.push(Action::Send {
                            peer,
                            channel: FRAMES,
                            text: false,
                            data: frame.clone(),
                        });
                    }
                }
            }
            Event::ChannelMessage {
                peer,
                channel: FRAMES,
                data,
            } => {
                let link = self
                    .meetings
                    .iter()
                    .find(|(_, m)| m.peer() == Some(peer))
                    .map(|(id, _)| *id);
                if let Some(link) = link
                    && self.bridge.from_link(now, link, &data)
                {
                    self.out.push(Action::PortFrame(data));
                }
            }
            Event::Held(held) => {
                if self.held.as_ref() != Some(&held) {
                    self.held = Some(held);
                    self.tell_held(None);
                }
            }
            Event::Join(join) => self.join_room(now, join),
            Event::JoinAnswer(answer) => {
                let root = self.root_bytes;
                let relay = self.config.relay.clone();
                if let Some(r) = self.join.as_mut() {
                    r.answer(now, answer, root.as_ref(), &relay);
                }
            }
            Event::JoinEnd => {
                if let Some(r) = self.join.as_mut() {
                    r.leave(now, "the room was closed: nothing was sent");
                }
            }
            other if self.join_owns(&other) => {
                if let Some(r) = self.join.as_mut() {
                    r.meeting.hear(now, other);
                }
            }
            other => {
                if let Some(id) = event_id(&other)
                    && let Some(m) = self.leaving.iter_mut().find(|m| m.owns(id))
                {
                    m.hear(now, other);
                } else if let Some(id) = self.owner_of(&other)
                    && let Some(m) = self.meetings.get_mut(&id)
                {
                    m.hear(now, other);
                }
            }
        }
        self.collect(now);
        self.drain_join(now, None);
        self.drain_leaving();
        self.status();
        std::mem::take(&mut self.out)
    }

    /// The meeting an event of the host belongs to: ids are the place's, each given to one
    /// meeting.
    fn owner_of(&self, e: &Event) -> Option<MeetingId> {
        let id = event_id(e)?;
        self.meetings
            .iter()
            .find(|(_, m)| m.owns(id))
            .map(|(k, _)| *k)
    }

    /// Whether a join room is kept or called.
    pub fn has_join_room(&self) -> bool {
        self.join.is_some()
    }

    /// Whether `e` is of the join room's meeting.
    fn join_owns(&self, e: &Event) -> bool {
        match (self.join.as_ref(), event_id(e)) {
            (Some(r), Some(id)) => r.meeting.owns(id),
            _ => false,
        }
    }

    /// Keeps or calls a join room; one that was there ends.
    fn join_room(&mut self, now: Millis, join: Join) {
        if let Some(mut old) = self.join.take() {
            old.leave(now, "another room was made: this one ended");
            self.drain_join(now, Some(old));
        }
        let refused = match (&join, self.door.is_some(), self.root_bytes.is_some()) {
            (Join::Call { .. }, true, _) => {
                Some("this place meets its key's places already: a code is for a box in no mesh")
            }
            (Join::Keep { .. }, _, false) => Some("this place holds no key: it offers no code"),
            _ => None,
        };
        if let Some(words) = refused {
            self.out.push(Action::JoinSaid(format!("ended {words}")));
            return;
        }
        let base = self.next;
        self.next += 1 << 16;
        // Both call at the place's own relay. A keeper's code names it; a phone's host starts its
        // device at the code's relay (the node app), or at the same relay by another URL (a box
        // whose way to the relay is a front, as in the checks).
        match Room::new(base, join, &self.config.relay, now, self.rng.fork()) {
            Ok(room) => self.join = Some(room),
            Err(e) => self.out.push(Action::JoinSaid(format!(
                "ended the room could not be made: {e}"
            ))),
        }
    }

    /// What the join room did: its meeting's actions and news, its lines; gone once it ended.
    fn drain_join(&mut self, now: Millis, room: Option<Room>) {
        let Some(mut r) = room.or_else(|| self.join.take()) else {
            return;
        };
        loop {
            let news = std::mem::take(&mut r.meeting.news);
            for n in news {
                r.news(now, n);
            }
            let actions = std::mem::take(&mut r.meeting.actions);
            let lines = std::mem::take(&mut r.out);
            if actions.is_empty() && lines.is_empty() && r.meeting.news.is_empty() {
                break;
            }
            self.out.extend(actions);
            self.out.extend(lines);
        }
        if !r.ended {
            self.join = Some(r);
        } else if !r.meeting.over() {
            self.leaving.push(r.meeting);
        }
    }

    /// What the meetings that were left still send; each gone once it is over.
    fn drain_leaving(&mut self) {
        for m in &mut self.leaving {
            self.out.append(&mut m.actions);
            m.news.clear();
        }
        self.leaving.retain(|m| !m.over());
    }

    /// Says what this place holds over the owner channel of link `to`, or of every open link.
    fn tell_held(&mut self, to: Option<MeetingId>) {
        let Some(held) = self.held.as_ref() else {
            return;
        };
        let Ok(text) = encode(&Line::Held(held.clone())) else {
            return;
        };
        let open: Vec<MeetingId> = match (to, self.door.as_ref()) {
            (Some(id), _) => vec![id],
            (None, Some(d)) => d.open_links().map(|(id, _, _)| id).collect(),
            (None, None) => Vec::new(),
        };
        for id in open {
            if let Some(peer) = self.meetings.get(&id).and_then(Meeting::peer) {
                self.out.push(Action::Send {
                    peer,
                    channel: OWNER_CHANNEL.id,
                    text: true,
                    data: text.clone().into_bytes(),
                });
            }
        }
    }

    /// What link `id`'s place said it holds: told to the host when it changed.
    /// Link `id` closed: what it said is said gone, if it said anything.
    fn forget_held(&mut self, id: MeetingId) {
        if self.heard.remove(&id).is_some() {
            self.out.push(Action::Heard {
                link: id,
                name: "?".to_owned(),
                held: Vec::new(),
                open: false,
            });
        }
    }

    fn heard_held(&mut self, id: MeetingId, held: Vec<[u8; 32]>) {
        if self.heard.get(&id) == Some(&held) {
            return;
        }
        let name = self
            .door
            .as_ref()
            .and_then(|d| d.open_links().find(|(l, _, _)| *l == id))
            .and_then(|(_, _, n)| n)
            .map_or_else(|| "?".to_owned(), |n| n.to_string());
        self.heard.insert(id, held.clone());
        self.out.push(Action::Heard {
            link: id,
            name,
            held,
            open: true,
        });
    }

    fn tell_door(&mut self, now: Millis, input: Input) {
        if let Some(d) = self.door.as_mut() {
            let out = d.handle(now, input);
            self.door_outputs(now, out);
        }
    }

    /// What the meetings did: their actions to the host, their news to the door.
    fn collect(&mut self, now: Millis) {
        loop {
            let mut news = Vec::new();
            let mut held = Vec::new();
            for (id, m) in self.meetings.iter_mut() {
                for a in std::mem::take(&mut m.actions) {
                    // The doorbell's listens of every meeting of the place, together, at most
                    // `LISTENS_PER_MINUTE`: each meeting's doorbell backs off on its own, but the
                    // door makes a meeting for every call, and the relay counts the room's.
                    if let Action::OpenSocket { socket, url, .. } = &a
                        && url.ends_with("/listen")
                    {
                        while self
                            .listens
                            .front()
                            .is_some_and(|t| now.saturating_sub(*t) >= 60_000)
                        {
                            self.listens.pop_front();
                        }
                        if self.listens.len() >= LISTENS_PER_MINUTE {
                            held.push((*id, *socket));
                            continue;
                        }
                        self.listens.push_back(now);
                    }
                    self.out.push(a);
                }
                for n in m.news.drain(..) {
                    news.push((*id, n));
                }
            }
            if !held.is_empty() {
                // Refused here, as the relay would refuse one too many (429): the doorbell of
                // that meeting backs off and tries again later.
                for (id, socket) in held {
                    self.out.push(Action::Say(format!(
                        "meeting {id}: a doorbell's listen held back: {LISTENS_PER_MINUTE} in the last minute"
                    )));
                    if let Some(m) = self.meetings.get_mut(&id) {
                        m.hear(
                            now,
                            Event::SocketClosed {
                                socket,
                                code: None,
                                status: Some(429),
                            },
                        );
                    }
                }
                continue;
            }
            if news.is_empty() {
                return;
            }
            for (id, n) in news {
                match n {
                    session::News::Answered => self.tell_door(now, Input::Answered(id)),
                    session::News::Opened => {
                        self.bridge.open(id);
                        self.tell_held(Some(id));
                        self.tell_door(now, Input::Opened(id));
                    }
                    session::News::Line(text) => match decode(&text) {
                        // What a place holds is the page's to weigh (decision 0062), not the
                        // door's: told to the host when it changed.
                        Ok(Line::Held(held)) => self.heard_held(id, held),
                        Ok(line) => self.tell_door(now, Input::Line(id, line)),
                        Err(_) => {}
                    },
                    session::News::Closed => {
                        self.forget_held(id);
                        self.meetings.remove(&id);
                        self.bridge.close(id);
                        self.tell_door(now, Input::Closed(id));
                    }
                    session::News::Say(s) => {
                        self.out.push(Action::Say(format!("meeting {id}: {s}")))
                    }
                    session::News::Clock { words, .. } => {
                        self.out.push(Action::Say(format!("meeting {id}: {words}")))
                    }
                    session::News::Sas(_) | session::News::Restarted | session::News::Left => {}
                }
            }
        }
    }

    fn door_outputs(&mut self, now: Millis, outs: Vec<Output>) {
        for o in outs {
            match o {
                Output::Meet {
                    id,
                    label,
                    initiator,
                    rings,
                } => {
                    let Some(root) = self.root.as_ref() else {
                        continue;
                    };
                    let base = self.next;
                    self.next += 1 << 16;
                    match Meeting::new(
                        base,
                        root,
                        &label,
                        (initiator, rings),
                        &self.config.relay,
                        now,
                        self.rng.fork(),
                    ) {
                        Ok(m) => {
                            self.meetings.insert(id, m);
                        }
                        Err(e) => {
                            self.out.push(Action::Say(format!("meeting {id}: {e}")));
                            let out = self
                                .door
                                .as_mut()
                                .map(|d| d.handle(now, Input::Closed(id)))
                                .unwrap_or_default();
                            self.door_outputs(now, out);
                        }
                    }
                }
                Output::Stop(id) => {
                    self.bridge.close(id);
                    self.forget_held(id);
                    if let Some(mut m) = self.meetings.remove(&id) {
                        m.stop();
                        self.out.append(&mut m.actions);
                    }
                }
                Output::Say(id, line) => {
                    if let (Some(m), Ok(text)) = (self.meetings.get_mut(&id), encode(&line))
                        && let Some(peer) = m.peer()
                    {
                        self.out.push(Action::Send {
                            peer,
                            channel: OWNER_CHANNEL.id,
                            text: true,
                            data: text.into_bytes(),
                        });
                    }
                }
                Output::Enter(contact) => self.out.push(Action::Enter(contact)),
                Output::Decided(mesh) => self
                    .out
                    .push(Action::Say(format!("the door decided: {mesh:?}"))),
                _ => {}
            }
        }
    }

    /// One line of words when what the door does changes.
    fn status(&mut self) {
        let Some(d) = self.door.as_ref() else {
            return;
        };
        let phase = match d.phase() {
            Phase::Calling => "calling",
            Phase::Keeping => "keeping",
            Phase::Checking => "checking",
            Phase::In => "in",
            _ => "other",
        };
        let links: Vec<String> = d
            .open_links()
            .map(|(_, via, n)| format!("{}:{via:?}", n.map_or("?".into(), |n| n.to_string())))
            .collect();
        let line = format!(
            "door {phase} keeper={} links={}",
            d.keeper().map_or("none".into(), |k| k.to_string()),
            if links.is_empty() {
                "none".into()
            } else {
                links.join(",")
            }
        );
        if line != self.last_status {
            self.out.push(Action::Say(line.clone()));
            self.last_status = line;
        }
    }
}

/// The channel whose messages are the link's frames, carried by port 1's bridge.
pub const FRAMES: u16 = FRAMES_CHANNEL.id;

/// The most doorbell listens a place opens in a minute, every meeting of it together: the
/// standalone relay allows six a minute for a room and role.
const LISTENS_PER_MINUTE: usize = 6;

/// The first line of the meeting disk's `held` value, which names its version.
const HELD_MAGIC: &str = "bramble-held/1\n";

/// What a place's boxes hold, as its host writes it under the key `held` of the meeting's disk
/// (decision 0067, section 11.11, a stopgap): `bramble-held/1`, a newline, and the owner line
/// `{"held":[...]}` of `bramble_door` (its one canonical encoding: at most
/// [`bramble_door::MAX_HELD`] hashes, strictly ascending). `None` past those bounds.
pub fn encode_held(held: &[[u8; 32]]) -> Option<String> {
    let line = encode(&Line::Held(held.to_vec())).ok()?;
    Some(format!("{HELD_MAGIC}{line}"))
}

/// What a box's node answers at its out side's `GET /held` (decision 0067, section 11.12, a
/// stopgap): one hash of 64 lower-case hex digits per line. Read for a place of one box, whose
/// node's objects are all its place holds. Any other line refuses the whole text in words; the
/// hashes are taken ascending and once each, at most [`bramble_door::MAX_HELD`] (the rest left
/// out, an undercount).
pub fn decode_node_held(text: &str) -> Result<Vec<[u8; 32]>, String> {
    let mut held = Vec::new();
    for line in text.lines() {
        let digits = line.as_bytes();
        let hex = |b: u8| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        };
        let mut hash = [0u8; 32];
        if digits.len() != 64 {
            return Err("held: the node's answer is not one hash per line".to_owned());
        }
        let (pairs, _) = digits.as_chunks::<2>();
        for (h, &[a, b]) in hash.iter_mut().zip(pairs) {
            let (Some(hi), Some(lo)) = (hex(a), hex(b)) else {
                return Err("held: the node's answer is not one hash per line".to_owned());
            };
            *h = hi << 4 | lo;
        }
        held.push(hash);
    }
    held.sort_unstable();
    held.dedup();
    held.truncate(bramble_door::MAX_HELD);
    Ok(held)
}

/// Reads [`encode_held`]'s text; any other text, a version it does not know among them, is
/// refused in words.
pub fn decode_held(text: &str) -> Result<Vec<[u8; 32]>, String> {
    let line = text
        .strip_prefix(HELD_MAGIC)
        .ok_or_else(|| "held: not bramble-held/1".to_owned())?;
    match decode(line) {
        Ok(Line::Held(held)) => Ok(held),
        Ok(_) => Err("held: not a held line".to_owned()),
        Err(e) => Err(format!("held: {e}")),
    }
}

/// The id an event of the host carries: ids are the place's, each given to one meeting.
fn event_id(e: &Event) -> Option<u64> {
    Some(match e {
        Event::Answered { call, .. } => *call,
        Event::SocketOpen(s) | Event::SocketClosed { socket: s, .. } => *s,
        Event::SocketMessage { socket, .. } => *socket,
        Event::Description { peer, .. }
        | Event::Candidate { peer, .. }
        | Event::ChannelOpen { peer, .. }
        | Event::ChannelMessage { peer, .. } => *peer,
        Event::PeerClosed(p) => *p,
        _ => return None,
    })
}
