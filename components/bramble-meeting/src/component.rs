//! The glue: the meeting device's loop over the core (decision 0067, sections 12 and 13), one
//! set of bytes for every host. Compiled for wasm only.
//!
//! `wasi:cli/run` is the loop: it reads the relay from the config and the signaller root from the
//! disk `meeting`, makes the [`Place`], and then awaits together the place's next deadline, every
//! request (`wasi:http/client`), every WebSocket's next message (`bramble:http/websocket`) and
//! every peer's next event (`peers`), doing each action the place gives back. The device export
//! passes port 0 to the netstack it imports and takes port 1 itself: a frame there goes through
//! the core's bridge to the links at once, inside the device call (the peers' `send` is not
//! async), so frames need no wake of the loop. Anything else such a frame asked for waits for
//! the loop's next turn. What the place does is journalled as `meeting-*` events.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::{Future, poll_fn};
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::task::Poll;

use wasip3::clocks::{monotonic_clock, system_clock};
use wasip3::http::types::{
    ErrorCode, Fields, Method, Request as HttpRequest, Response as HttpResponse, Scheme,
};

use crate::{Action, Answer, Config, Event, Millis, Place, Request};

mod bindings {
    wit_bindgen::generate!({
        world: "bramble:meeting/meeting@0.1.0",
        path: "wit",
        with: {
            "wasi:http/types@0.3.0": wasip3::http::types,
            "wasi:http/client@0.3.0": wasip3::http::client,
            "wasi:clocks/types@0.3.0": wasip3::clocks::types,
        },
        generate_all,
    });
}

use bindings::bramble::http::websocket::{self, Connection, Message, OpenError};
use bindings::bramble::meeting::peers::{Event as PeerEvent, Peer};
use bindings::exports::wasmnet::link::device as exported;
use bindings::wasi::config::store as config;
use bindings::wasi::keyvalue::store as kv;
use bindings::wasmnet::link::types::PortInfo;
use bindings::wasmnet::link::{device, log, wire};

/// The port that carries every link's frames.
const LINKS: u32 = 1;
/// The disk that holds the signaller root, and its key.
const DISK: &str = "meeting";
const ROOT_KEY: &str = "signaller-root";
/// The largest answer body read whole (the node's bound, section 13.4).
const ANSWER_BODY: usize = 1024 * 1024;

/// What the device calls and the loop share.
#[derive(Default)]
struct Shared {
    place: Option<Place>,
    peers: BTreeMap<u64, Rc<Peer>>,
    /// Actions a frame on port 1 asked for that the device call cannot do itself.
    queued: Vec<Action>,
}

thread_local! {
    static SHARED: RefCell<Shared> = RefCell::default();
}

fn note(kind: &str, fields: &[(&str, String)]) {
    let fields: Vec<(String, String)> = fields
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect();
    log::event(kind, &fields);
}

/// The wall clock in milliseconds since the Unix epoch: what the relay checks requests by.
fn now_ms() -> Millis {
    let t = system_clock::now();
    let seconds = u64::try_from(t.seconds).unwrap_or(0);
    seconds
        .saturating_mul(1000)
        .saturating_add(u64::from(t.nanoseconds / 1_000_000))
}

fn random<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    for (o, r) in out
        .iter_mut()
        .zip(wasip3::random::random::get_random_bytes(N as u64))
    {
        *o = r;
    }
    out
}

// ---- the device: port 0 is the netstack's, port 1 the links' ----

struct Component;

impl exported::Guest for Component {
    fn ports() -> Vec<PortInfo> {
        let mut ports = device::ports();
        ports.push(PortInfo {
            id: LINKS,
            name: "links".to_owned(),
            mac: None,
            mtu: 1500,
        });
        ports
    }

    fn receive(now: u64, port: u32, frame: Vec<u8>) {
        if port != LINKS {
            device::receive(now, port, &frame);
            return;
        }
        SHARED.with_borrow_mut(|s| {
            let Some(place) = s.place.as_mut() else {
                return;
            };
            for action in place.handle(now_ms(), Event::PortFrame(frame)) {
                match action {
                    Action::Send {
                        peer,
                        channel,
                        text,
                        data,
                    } => {
                        if let Some(p) = s.peers.get(&peer) {
                            p.send(channel, text, &data);
                        }
                    }
                    Action::PortFrame(f) => wire::transmit(LINKS, &f),
                    other => s.queued.push(other),
                }
            }
        });
    }

    fn poll(now: u64) -> Option<u64> {
        device::poll(now)
    }

    fn link_state(now: u64, port: u32, up: bool) {
        if port != LINKS {
            device::link_state(now, port, up);
        }
    }
}

bindings::export!(Component with_types_in bindings);

// ---- the loop ----

/// What a finished piece of waiting gives the loop.
#[derive(Default)]
struct Step {
    events: Vec<Event>,
    /// A WebSocket that opened, to keep.
    opened: Option<(u64, Rc<Connection>)>,
    /// What to wait on again: a socket's next message or a peer's next event.
    again: Option<Tag>,
    /// What was last read of what the place holds.
    held: Held,
}

/// What this place last read of what it holds, for the next read to compare with: the text, and
/// its tag where the node gave it.
#[derive(Clone, Default)]
struct Held {
    text: Option<String>,
    tag: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tag {
    Request,
    Socket(u64),
    Peer(u64),
    Held,
    Join,
}

type Pending = Pin<Box<dyn Future<Output = Step>>>;

struct Loop {
    sockets: BTreeMap<u64, Rc<Connection>>,
    pending: Vec<(Tag, Pending)>,
    /// The node's out side, whose endpoints give the node's contact and take one
    /// (`app.bramble-meeting.node`, `http://169.254.1.1:3128`); none: `contact` is only
    /// journalled.
    node: Option<String>,
    /// The node's out side again when the place's `held` is its node's (`HELD_FROM_KEY`);
    /// none: the disk's.
    held_from: Option<String>,
}

impl Loop {
    fn act(&mut self, action: Action) {
        match action {
            Action::Request(r) => self.pending.push((Tag::Request, Box::pin(request(r)))),
            Action::OpenSocket {
                socket,
                url,
                headers,
                protocols,
            } => self.pending.push((
                Tag::Request,
                Box::pin(open(socket, url, headers, protocols)),
            )),
            Action::SendSocket { socket, text, data } => {
                if let Some(c) = self.sockets.get(&socket).cloned() {
                    let message = if text {
                        Message::Text(String::from_utf8_lossy(&data).into_owned())
                    } else {
                        Message::Binary(data)
                    };
                    self.pending.push((
                        Tag::Request,
                        Box::pin(async move {
                            let _ = c.send(message).await;
                            Step::default()
                        }),
                    ));
                }
            }
            Action::CloseSocket(socket) => {
                self.pending.retain(|(t, _)| *t != Tag::Socket(socket));
                if let Some(c) = self.sockets.remove(&socket) {
                    note(
                        "meeting-socket",
                        &[
                            ("socket", socket.to_string()),
                            ("closed", "by the place".into()),
                        ],
                    );
                    self.pending.push((
                        Tag::Request,
                        Box::pin(async move {
                            c.close(1000, String::new()).await;
                            Step::default()
                        }),
                    ));
                }
            }
            Action::NewPeer(id) => {
                let peer = Rc::new(Peer::new());
                SHARED.with_borrow_mut(|s| s.peers.insert(id, peer.clone()));
                self.pending
                    .push((Tag::Peer(id), next_peer_event(id, peer)));
            }
            Action::Describe { peer, offer } => with_peer(peer, |p| p.describe(offer)),
            Action::SetRemote { peer, sdp, offer } => {
                with_peer(peer, |p| p.set_remote(offer, &sdp))
            }
            Action::AddCandidate { peer, candidate } => {
                with_peer(peer, |p| p.add_candidate(&candidate));
            }
            Action::Send {
                peer,
                channel,
                text,
                data,
            } => with_peer(peer, |p| p.send(channel, text, &data)),
            Action::ClosePeer(id) => {
                self.pending.retain(|(t, _)| *t != Tag::Peer(id));
                SHARED.with_borrow_mut(|s| s.peers.remove(&id));
            }
            Action::PortFrame(f) => wire::transmit(LINKS, &f),
            Action::Enter(contact) => match &self.node {
                Some(node) => self
                    .pending
                    .push((Tag::Request, Box::pin(give_contact(node.clone(), contact)))),
                None => note("meeting-enter", &[("contact", contact)]),
            },
            Action::Say(words) => note("meeting-say", &[("words", words)]),
            Action::JoinSaid(line) => join_said(&line),
            Action::Heard {
                link,
                name,
                held,
                open,
            } => {
                let hashes: Vec<String> = held.iter().map(|h| hex(h)).collect();
                note(
                    "meeting-held",
                    &[
                        ("link", link.to_string()),
                        ("open", if open { "yes" } else { "no" }.into()),
                        ("name", name),
                        ("count", held.len().to_string()),
                        ("hashes", hashes.join(",")),
                    ],
                );
            }
        }
    }

    /// Hears `event` and does what the place says.
    fn hear(&mut self, event: Event) {
        let actions = SHARED.with_borrow_mut(|s| match s.place.as_mut() {
            Some(place) => place.handle(now_ms(), event),
            None => Vec::new(),
        });
        for a in actions {
            self.act(a);
        }
    }

    fn finish(&mut self, step: Step) {
        if let Some((id, c)) = step.opened {
            self.pending
                .push((Tag::Socket(id), next_message(id, c.clone())));
            self.sockets.insert(id, c);
        }
        match step.again {
            Some(Tag::Socket(id)) => {
                if let Some(c) = self.sockets.get(&id).cloned() {
                    self.pending.push((Tag::Socket(id), next_message(id, c)));
                }
            }
            Some(Tag::Peer(id)) => {
                if let Some(p) = SHARED.with_borrow(|s| s.peers.get(&id).cloned()) {
                    self.pending.push((Tag::Peer(id), next_peer_event(id, p)));
                }
            }
            Some(Tag::Join) => self.pending.push((Tag::Join, Box::pin(watch_join()))),
            Some(Tag::Held) => self.pending.push((
                Tag::Held,
                Box::pin(watch_held(self.held_from.clone(), step.held.clone())),
            )),
            _ => {}
        }
        for e in step.events {
            if let Event::SocketClosed { socket, .. } = &e {
                self.sockets.remove(socket);
            }
            self.hear(e);
        }
    }

    /// Waits for the deadline (if any) or for pending work: what finished, and whether the
    /// deadline came.
    async fn wait(&mut self, deadline: Option<Millis>) -> (Vec<Step>, bool) {
        // By the wall clock: a slice of the monotonic clock at a time, the wall read after each,
        // so that a deadline a sleep passed fires at most a slice after the wake.
        let mut timer = deadline.map(|d| {
            Box::pin(async move {
                while let Some(ms) = crate::wait_for(d, now_ms()) {
                    monotonic_clock::wait_for(ms.saturating_mul(1_000_000)).await;
                }
            })
        });
        poll_fn(|cx| {
            let mut done = Vec::new();
            let mut i = 0;
            while i < self.pending.len() {
                if let Poll::Ready(step) = self.pending[i].1.as_mut().poll(cx) {
                    drop(self.pending.swap_remove(i));
                    done.push(step);
                } else {
                    i += 1;
                }
            }
            let fired = timer
                .as_mut()
                .is_some_and(|t| t.as_mut().poll(cx).is_ready());
            if done.is_empty() && !fired {
                Poll::Pending
            } else {
                Poll::Ready((std::mem::take(&mut done), fired))
            }
        })
        .await
    }
}

fn with_peer(id: u64, f: impl FnOnce(&Peer)) {
    if let Some(p) = SHARED.with_borrow(|s| s.peers.get(&id).cloned()) {
        f(&p);
    }
}

fn next_message(id: u64, c: Rc<Connection>) -> Pending {
    Box::pin(async move {
        match c.receive().await {
            Some(m) => {
                let (text, data) = match m {
                    Message::Text(t) => (true, t.into_bytes()),
                    Message::Binary(b) => (false, b),
                };
                note(
                    "meeting-socket",
                    &[
                        ("socket", id.to_string()),
                        ("message", data.len().to_string()),
                    ],
                );
                Step {
                    events: vec![Event::SocketMessage {
                        socket: id,
                        text,
                        data,
                    }],
                    again: Some(Tag::Socket(id)),
                    ..Step::default()
                }
            }
            None => {
                let code = c.closed().map(|(code, _)| code);
                note(
                    "meeting-socket",
                    &[
                        ("socket", id.to_string()),
                        ("closed", code.map_or("none".into(), |c| c.to_string())),
                    ],
                );
                Step {
                    events: vec![Event::SocketClosed {
                        socket: id,
                        code,
                        status: None,
                    }],
                    ..Step::default()
                }
            }
        }
    })
}

fn next_peer_event(id: u64, p: Rc<Peer>) -> Pending {
    Box::pin(async move {
        let event = match p.next().await {
            None => {
                return Step {
                    events: vec![Event::PeerClosed(id)],
                    ..Step::default()
                };
            }
            Some(PeerEvent::Description((offer, sdp))) => Event::Description {
                peer: id,
                sdp,
                offer,
            },
            Some(PeerEvent::Candidate(candidate)) => Event::Candidate {
                peer: id,
                candidate,
            },
            Some(PeerEvent::ChannelOpen(channel)) => Event::ChannelOpen { peer: id, channel },
            Some(PeerEvent::Message((channel, _text, data))) => Event::ChannelMessage {
                peer: id,
                channel,
                data,
            },
        };
        Step {
            events: vec![event],
            again: Some(Tag::Peer(id)),
            ..Step::default()
        }
    })
}

/// A URL's scheme, authority and path with its query.
fn split_url(url: &str) -> Option<(Scheme, String, String)> {
    let (scheme, rest) = if let Some(r) = url.strip_prefix("https://") {
        (Scheme::Https, r)
    } else {
        (Scheme::Http, url.strip_prefix("http://")?)
    };
    let at = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(at);
    let path = if path.is_empty() { "/" } else { path };
    Some((scheme, authority.to_owned(), path.to_owned()))
}

/// Runs two futures to their ends together.
async fn both<A, B>(a: impl Future<Output = A>, b: impl Future<Output = B>) -> (A, B) {
    let mut a = std::pin::pin!(a);
    let mut b = std::pin::pin!(b);
    let mut ra = None;
    let mut rb = None;
    poll_fn(|cx| {
        if ra.is_none()
            && let Poll::Ready(v) = a.as_mut().poll(cx)
        {
            ra = Some(v);
        }
        if rb.is_none()
            && let Poll::Ready(v) = b.as_mut().poll(cx)
        {
            rb = Some(v);
        }
        match (ra.take(), rb.take()) {
            (Some(x), Some(y)) => Poll::Ready((x, y)),
            (x, y) => {
                ra = x;
                rb = y;
                Poll::Pending
            }
        }
    })
    .await
}

/// One request through `wasi:http/client`: its answer, or `None` when it did not reach the relay.
async fn exchange(r: &Request) -> Result<Answer, String> {
    let (scheme, authority, path) = split_url(&r.url).ok_or("a URL not http: or https:")?;
    let entries: Vec<(String, Vec<u8>)> = r
        .headers
        .iter()
        .map(|(k, v)| (k.clone(), v.as_bytes().to_vec()))
        .collect();
    let headers = Fields::from_list(&entries).map_err(|e| format!("headers: {e:?}"))?;
    let (mut body_writer, body) = wasip3::wit_stream::new::<u8>();
    let (trailers_writer, trailers) =
        wasip3::wit_future::new::<Result<Option<Fields>, ErrorCode>>(|| Ok(None));
    drop(trailers_writer);
    let (request, _sent) = HttpRequest::new(headers, Some(body), trailers, None);
    let method = match r.method {
        "GET" => Method::Get,
        "POST" => Method::Post,
        other => Method::Other(other.to_owned()),
    };
    let set = request.set_method(&method).is_ok()
        && request.set_scheme(Some(&scheme)).is_ok()
        && request.set_authority(Some(&authority)).is_ok()
        && request.set_path_with_query(Some(&path)).is_ok();
    if !set {
        return Err("a request its parts refuse".into());
    }
    let bytes = r.body.clone();
    let write = async move {
        let _ = body_writer.write_all(bytes).await;
    };
    let ((), response) = both(write, wasip3::http::client::send(request)).await;
    let response = response.map_err(|e| format!("{e:?}"))?;
    let status = response.get_status_code();
    let headers = response
        .get_headers()
        .copy_all()
        .into_iter()
        .map(|(k, v)| (k, String::from_utf8_lossy(&v).into_owned()))
        .collect();
    let (done_writer, done) = wasip3::wit_future::new::<Result<(), ErrorCode>>(|| Ok(()));
    let (mut contents, _trailers) = HttpResponse::consume_body(response, done);
    let mut body = Vec::new();
    loop {
        let (result, data) = contents.read(Vec::with_capacity(16 * 1024)).await;
        if !matches!(result, wit_bindgen::StreamResult::Complete(_)) {
            break;
        }
        body.extend_from_slice(&data);
        if body.len() > ANSWER_BODY {
            return Err("an answer too large".into());
        }
    }
    drop(done_writer);
    Ok(Answer {
        status,
        headers,
        body,
    })
}

/// How often, and how far apart, the node's contact is asked for while its out side does not
/// answer yet (it boots beside this device).
const CONTACT_TRIES: u32 = 20;
const CONTACT_RETRY_MS: u64 = 500;

/// The node's contact from its out side (`GET /contact`, decision 0067, section 12.2): heard by
/// the place, which gives it to the door.
async fn read_contact(node: String) -> Step {
    let r = Request {
        call: 0,
        method: "GET",
        url: format!("{}/contact", node.trim_end_matches('/')),
        headers: Vec::new(),
        body: Vec::new(),
    };
    for _ in 0..CONTACT_TRIES {
        match exchange(&r).await {
            Ok(a) if a.status == 200 => {
                let text = String::from_utf8_lossy(&a.body).trim().to_owned();
                note("meeting-contact", &[("status", "200".into())]);
                return Step {
                    events: vec![Event::Contact(text)],
                    ..Step::default()
                };
            }
            Ok(a) => {
                // The node has no contact (no outer address): nothing to give the door.
                note("meeting-contact", &[("status", a.status.to_string())]);
                return Step::default();
            }
            Err(_) => {
                monotonic_clock::wait_until(
                    monotonic_clock::now().saturating_add(CONTACT_RETRY_MS * 1_000_000),
                )
                .await;
            }
        }
    }
    note(
        "meeting-contact",
        &[("failed", "the node did not answer".into())],
    );
    Step::default()
}

/// `contact <text>` to the node (`POST /contact`): the place's reachable box enters the keeper's
/// mesh. Journalled with the node's answer, never the text.
async fn give_contact(node: String, contact: String) -> Step {
    let r = Request {
        call: 0,
        method: "POST",
        url: format!("{}/contact", node.trim_end_matches('/')),
        headers: Vec::new(),
        body: contact.into_bytes(),
    };
    let status = match exchange(&r).await {
        Ok(a) => a.status.to_string(),
        Err(why) => why,
    };
    note("meeting-enter", &[("status", status)]);
    Step::default()
}

async fn request(r: Request) -> Step {
    let host = split_url(&r.url).map(|(_, a, _)| a).unwrap_or_default();
    let answer = match exchange(&r).await {
        Ok(a) => {
            let mut fields = vec![
                ("call", r.call.to_string()),
                ("method", r.method.to_owned()),
                ("host", host),
                ("status", a.status.to_string()),
                ("bytes", format!("{}/{}", a.body.len(), r.body.len())),
            ];
            // A refusal by the box's rules (decision 0067, section 13.5): only the box's node
            // can say it, so it is the box's, not the relay's.
            if let Some((_, why)) = a
                .headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("bramble-refused"))
            {
                fields.push(("refused", why.clone()));
            }
            note("meeting-request", &fields);
            Some(a)
        }
        Err(why) => {
            note(
                "meeting-request",
                &[
                    ("call", r.call.to_string()),
                    ("method", r.method.to_owned()),
                    ("host", host),
                    ("failed", why),
                ],
            );
            None
        }
    };
    Step {
        events: vec![Event::Answered {
            call: r.call,
            answer,
        }],
        ..Step::default()
    }
}

async fn open(
    socket: u64,
    url: String,
    headers: Vec<(String, String)>,
    protocols: Vec<String>,
) -> Step {
    let headers: Vec<(String, Vec<u8>)> = headers
        .into_iter()
        .map(|(k, v)| (k, v.into_bytes()))
        .collect();
    let closed = |status: Option<u16>, why: String| {
        note(
            "meeting-socket",
            &[("socket", socket.to_string()), ("refused", why)],
        );
        Step {
            events: vec![Event::SocketClosed {
                socket,
                code: None,
                status,
            }],
            ..Step::default()
        }
    };
    match websocket::open(url, headers, protocols).await {
        Ok(c) => {
            note(
                "meeting-socket",
                &[
                    ("socket", socket.to_string()),
                    ("open", c.protocol().unwrap_or_default()),
                ],
            );
            Step {
                events: vec![Event::SocketOpen(socket)],
                opened: Some((socket, Rc::new(c))),
                ..Step::default()
            }
        }
        Err(OpenError::Refused(status)) => closed(Some(status), format!("status {status}")),
        Err(OpenError::Forbidden(why)) => closed(Some(403), why),
        Err(OpenError::Failed(e)) => closed(None, format!("{e:?}")),
    }
}

/// The key of the meeting disk's `held` value, which the page writes (decision 0067, section
/// 11.11, a stopgap), and how often it is read again; a node's answer is asked for no more often.
const HELD_KEY: &str = "held";
const HELD_EVERY_MS: u64 = 2_000;
/// How long the node is asked to wait with an answer the place has already (decision 0110), and
/// how much longer it is waited for: a node that went away without a word.
const HELD_WAIT_S: u64 = 60;
const HELD_LATE_S: u64 = 10;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The config key that says where this place's `held` comes from: `node`, its node's out side
/// (`GET /held`), for a place of one box (`brambled`); otherwise the disk's `held` key, which the
/// page writes for its boxes. Both a stopgap (decision 0067, sections 11.11 and 11.12).
const HELD_FROM_KEY: &str = "app.bramble-meeting.held";

/// `f`'s output, unless `seconds` pass first.
async fn within<T>(seconds: u64, f: impl Future<Output = T>) -> Option<T> {
    let mut f = pin!(f);
    let mut late = pin!(monotonic_clock::wait_for(seconds * 1_000_000_000));
    poll_fn(|cx| match f.as_mut().poll(cx) {
        Poll::Ready(t) => Poll::Ready(Some(t)),
        Poll::Pending => late.as_mut().poll(cx).map(|()| None),
    })
    .await
}

/// What this place holds, as a text to compare and the hashes it says: the node's answer, or
/// the disk's `held` value; `None` while there is none to read. The node is told the tag of its
/// answer the place has (`tag`), waits until it has another, and gives that one's.
async fn read_held(
    node: Option<&str>,
    tag: &mut Option<String>,
) -> Option<(String, Result<Vec<[u8; 32]>, String>)> {
    if let Some(node) = node {
        let mut headers = Vec::new();
        if let Some(tag) = tag {
            headers.push(("if-none-match".to_owned(), tag.clone()));
            headers.push(("prefer".to_owned(), format!("wait={HELD_WAIT_S}")));
        }
        let r = Request {
            call: 0,
            method: "GET",
            url: format!("{}/held", node.trim_end_matches('/')),
            headers,
            body: Vec::new(),
        };
        let a = within(HELD_WAIT_S + HELD_LATE_S, exchange(&r)).await?;
        let a = a.ok().filter(|a| a.status == 200)?;
        *tag = (a.headers.iter())
            .find(|(name, _)| name.eq_ignore_ascii_case("etag"))
            .map(|(_, tag)| tag.clone());
        let text = String::from_utf8_lossy(&a.body).into_owned();
        let held = crate::decode_node_held(&text);
        return Some((text, held));
    }
    let bytes = kv::open(DISK)
        .ok()
        .and_then(|b| b.get(HELD_KEY).ok().flatten())?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let held = crate::decode_held(&text);
    Some((text, held))
}

/// Waits until what this place holds differs from `last` ([`read_held`], from `node` when the
/// place's description says so): for the place to tell its links. A text that cannot be read is
/// said once and not told.
async fn watch_held(node: Option<String>, last: Held) -> Step {
    let mut tag = last.tag;
    loop {
        monotonic_clock::wait_until(
            monotonic_clock::now().saturating_add(HELD_EVERY_MS * 1_000_000),
        )
        .await;
        let Some((text, held)) = read_held(node.as_deref(), &mut tag).await else {
            continue;
        };
        if last.text.as_ref() == Some(&text) {
            continue;
        }
        let events = match held {
            Ok(held) => vec![Event::Held(held)],
            Err(why) => {
                note("meeting-say", &[("words", why)]);
                Vec::new()
            }
        };
        return Step {
            events,
            again: Some(Tag::Held),
            held: Held {
                text: Some(text),
                tag,
            },
            ..Step::default()
        };
    }
}

// ---- the join room (decision 0090): asked and answered through keys of the meeting's disk ----

/// What the host asks: `keep <owner key, 64 hex>` (the device draws the room's secret); `call <node, 64 hex>`, the code and the name on
/// the next two lines; `end`. Read and removed by the device.
const JOIN_KEY: &str = "join";
/// The owner's answer, which the keeper's host writes: `yes <admission>` or `no`.
const JOIN_ANSWER_KEY: &str = "join-answer";
/// The room's lines (`crate::join`'s table), one per line, the room's own since its asking.
const JOIN_SAID_KEY: &str = "join-said";
/// How often the two keys a host writes are read, while a room is open and while none is.
const JOIN_EVERY_MS: u64 = 500;
const JOIN_ASKED_MS: u64 = 1_000;

/// Removes what a room of an earlier run left: a device that starts keeps no room.
fn clear_join() {
    let Ok(bucket) = kv::open(DISK) else {
        return;
    };
    let mut left = false;
    for key in [JOIN_KEY, JOIN_ANSWER_KEY, JOIN_SAID_KEY] {
        if bucket.exists(key).unwrap_or(false) {
            left = true;
            let _ = bucket.delete(key);
        }
    }
    if left {
        note(
            "meeting-join",
            &[
                ("state", "cleared".into()),
                ("words", "a join room left from before was removed".into()),
            ],
        );
    }
}

/// A line of the room: appended to the key the host reads, and journalled by its first word
/// alone (an `ended` line with its words, which are the room's own): neither the code, nor a
/// name, nor an admission is ever in a journal line.
fn join_said(line: &str) {
    let state = line.split(' ').next().unwrap_or("");
    let mut fields = vec![("state", state.to_owned())];
    if state == "ended" {
        fields.push(("words", line.trim_start_matches("ended ").to_owned()));
    }
    note("meeting-join", &fields);
    let Ok(bucket) = kv::open(DISK) else {
        return;
    };
    let mut text = bucket
        .get(JOIN_SAID_KEY)
        .ok()
        .flatten()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    text.push_str(line);
    text.push('\n');
    let _ = bucket.set(JOIN_SAID_KEY, text.as_bytes());
}

/// Takes `key` off the disk: its text, if it held one.
fn take(bucket: &kv::Bucket, key: &str) -> Option<String> {
    let bytes = bucket.get(key).ok().flatten()?;
    let _ = bucket.delete(key);
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// 32 bytes from 64 small hex digits.
fn unhex32(text: &str) -> Option<[u8; 32]> {
    let text = text.as_bytes();
    if text.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (o, pair) in out.iter_mut().zip(text.as_chunks::<2>().0) {
        let s = core::str::from_utf8(pair).ok()?;
        if s.bytes().any(|b| b.is_ascii_uppercase()) {
            return None;
        }
        *o = u8::from_str_radix(s, 16).ok()?;
    }
    Some(out)
}

/// What the host asked of the room, as the place hears it; or the words of a refusal.
fn join_asked(text: &str) -> Result<Event, String> {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("").trim_end();
    if first == "end" {
        return Ok(Event::JoinEnd);
    }
    if let Some(owner) = first.strip_prefix("keep ") {
        let owner = unhex32(owner.trim()).ok_or("the owner key is not 64 hex digits")?;
        // The room's secret, drawn here: the host never chooses it.
        let secret = random::<32>();
        return Ok(Event::Join(crate::Join::Keep { secret, owner }));
    }
    let node = first
        .strip_prefix("call ")
        .ok_or("the host asked something no room does")?;
    let node = unhex32(node.trim()).ok_or("this box's node id is not 64 hex digits")?;
    let code = bramble_owner::decode_join_code(lines.next().unwrap_or("").trim()).map_err(|e| {
        match e {
            // A code all the same, of a newer Bramble: its words say what to do.
            bramble_owner::JoinCodeError::UnknownVersion => {
                format!("this join code cannot be used here: {e}")
            }
            _ => format!("this is not a join code: {e}"),
        }
    })?;
    let name = lines.next().unwrap_or("").trim().to_owned();
    if bramble_name::Name::new(&name).is_none() {
        return Err(format!(
            "the name is not plain text of 1 to {} characters",
            bramble_name::MAX_CHARS
        ));
    }
    Ok(Event::Join(crate::Join::Call { code, node, name }))
}

/// Waits until the host asks something of the room or answers its question.
async fn watch_join() -> Step {
    loop {
        let open = SHARED.with_borrow(|s| s.place.as_ref().is_some_and(Place::has_join_room));
        let every = if open { JOIN_EVERY_MS } else { JOIN_ASKED_MS };
        monotonic_clock::wait_for(every * 1_000_000).await;
        let Ok(bucket) = kv::open(DISK) else {
            continue;
        };
        let mut events = Vec::new();
        if let Some(text) = take(&bucket, JOIN_KEY) {
            // A new asking: the room's lines start again.
            let _ = bucket.delete(JOIN_SAID_KEY);
            match join_asked(&text) {
                Ok(e) => events.push(e),
                Err(words) => join_said(&format!("ended {words}")),
            }
        }
        if let Some(text) = take(&bucket, JOIN_ANSWER_KEY) {
            let text = text.trim();
            match text.strip_prefix("yes ") {
                Some(admission) => {
                    events.push(Event::JoinAnswer(Some(admission.trim().to_owned())))
                }
                None if text == "no" => events.push(Event::JoinAnswer(None)),
                None => {
                    join_said("ended the answer is neither yes nor no: nothing was sent");
                    events.push(Event::JoinEnd);
                }
            }
        }
        if !events.is_empty() {
            return Step {
                events,
                again: Some(Tag::Join),
                ..Step::default()
            };
        }
    }
}

/// The signaller root from the disk, if it holds one.
fn root() -> Result<Option<[u8; 32]>, String> {
    let bucket = kv::open(DISK).map_err(|e| format!("the disk {DISK}: {e:?}"))?;
    let Some(bytes) = bucket
        .get(ROOT_KEY)
        .map_err(|e| format!("{ROOT_KEY}: {e:?}"))?
    else {
        return Ok(None);
    };
    let text = String::from_utf8(bytes).map_err(|_| format!("{ROOT_KEY}: not text"))?;
    bramble_owner::decode_root(text.trim())
        .map(Some)
        .map_err(|e| format!("{ROOT_KEY}: {e}"))
}

/// How often the disk is read again while it holds no root: its host puts one there when the
/// owner hands the box the key (decision 0067, section 11.6), which may be after this device
/// started.
const ROOT_RETRY_MS: u64 = 1_000;

/// The signaller root, once the disk holds one: heard by the place as the key's expansion.
async fn await_root() -> Step {
    loop {
        monotonic_clock::wait_until(
            monotonic_clock::now().saturating_add(ROOT_RETRY_MS * 1_000_000),
        )
        .await;
        match root() {
            Ok(None) => {}
            Ok(Some(root)) => {
                note(
                    "meeting-say",
                    &[("words", "a signaller root: meeting".into())],
                );
                return Step {
                    events: vec![Event::Expand(root)],
                    ..Step::default()
                };
            }
            Err(why) => {
                note("meeting-say", &[("words", why)]);
                return Step::default();
            }
        }
    }
}

async fn run() -> Result<(), String> {
    let relay = match config::get("app.bramble-meeting.relay") {
        Ok(Some(r)) => r,
        _ => return Err("no relay in the config".into()),
    };
    let place = Place::new(Config {
        relay,
        name: random::<4>(),
        random: random::<32>(),
    });
    SHARED.with_borrow_mut(|s| s.place = Some(place));
    let node = config::get("app.bramble-meeting.node").ok().flatten();
    let from_node = config::get(HELD_FROM_KEY).ok().flatten().as_deref() == Some("node");
    let mut l = Loop {
        sockets: BTreeMap::new(),
        pending: Vec::new(),
        held_from: node.clone().filter(|_| from_node),
        node,
    };
    if let Some(node) = l.node.clone() {
        l.pending.push((Tag::Request, Box::pin(read_contact(node))));
    }
    l.pending.push((
        Tag::Held,
        Box::pin(watch_held(l.held_from.clone(), Held::default())),
    ));
    clear_join();
    l.pending.push((Tag::Join, Box::pin(watch_join())));
    match root()? {
        Some(root) => l.hear(Event::Expand(root)),
        None => {
            note(
                "meeting-say",
                &[("words", "no signaller root yet: waiting for one".into())],
            );
            l.pending.push((Tag::Request, Box::pin(await_root())));
        }
    }
    loop {
        let queued = SHARED.with_borrow_mut(|s| std::mem::take(&mut s.queued));
        for a in queued {
            l.act(a);
        }
        let deadline = SHARED.with_borrow(|s| s.place.as_ref().and_then(Place::deadline));
        if deadline.is_none() && l.pending.is_empty() {
            note("meeting-say", &[("words", "nothing to wait for".into())]);
            return Ok(());
        }
        let (steps, fired) = l.wait(deadline).await;
        for step in steps {
            l.finish(step);
        }
        if fired {
            l.hear(Event::Tick);
        }
    }
}

impl wasip3::exports::cli::run::Guest for Component {
    async fn run() -> Result<(), ()> {
        run().await.map_err(|why| {
            note("meeting-stopped", &[("why", why)]);
        })
    }
}

wasip3::cli::command::export!(Component);
