//! The third consumer of links: the object store, `bramble-store`'s [`Store`].
//!
//! Channel 3, the prefix `store/` in the state store (which it does not use: the index lives in
//! the shared map, the bytes on the object disk, and the machine keeps nothing else), and the
//! commands `object-put`, `object-make` (each with an optional content type), `object-get`,
//! `object-delete`, `object-list` and `objects`.
//!
//! It is the first consumer that depends on the other two, and it reaches them only through
//! notes ([`Note`]):
//!
//! | the machine needs (`bramble-store`) | from |
//! |---|---|
//! | `Members` | gossip's [`Note::Members`] |
//! | `Health` | gossip's [`Note::Health`] |
//! | `Index` (every changed `store/` entry; all of them at boot) | the map's [`Note::Entries`] |
//! | `Reserve` (members whose facts state a label: low power or ephemeral) | the map's [`Note::Entries`], read with `bramble-facts` |
//! | `Sites` (the site label each box states in its facts) | the same |
//! | `Indexed` (the index write is durable in the map) | the map's [`Note::Written`], answering this consumer's [`Note::Write`] |
//! | `PeerUp`, `PeerDown`, `Message`, `Tick` | the host, as for every consumer |
//!
//! **The object disk** is this consumer's own ([`ObjectDisk`]), handed over at boot: files (a
//! small object, or a chunk or a list of a larger one, decision 0072). Keeps and drops are made
//! during the call that produced them, before any request of that call is returned, and every
//! keep is answered to the machine in the same call: `Kept` once it is durable, `KeepFailed`
//! if the disk did not take it (a full disk, or any fault). A keep that fails is no stop: the
//! machine refuses that put (`507` to a client) or that copy for room, and says so (`refused
//! hash=… why=…`, the disk's words); a put that reaches fewer than `copies` members for want of
//! room, or of members, is said to be short (`short key=… hash=… why=room` or `why=members`). A
//! read that fails is taken as "not on disk" (the machine fetches the object elsewhere); a
//! drop that fails is reported and otherwise ignored (the object is listed again at boot).
//!
//! **Who takes part.** A node that does not count itself a member refuses the owner's object
//! commands (`refused=not a member`); its machine drops nothing and answers no peer.
//!
//! **Clients of the store interface** (`clients.rs`, `s3.rs`) are a second way in, beside the
//! owner's commands: [`Objects::client`] takes a put, get, head (the machine's `Stat`) or
//! delete under a token, and the answer goes back as [`Request::Answer`] with that token
//! instead of a `reply` line. A put prints `stored` either way. A client's put may ask to wait
//! for `safe`: its answer is then held until the machine reports the object `Safe` (any
//! `Safe` of the same hash will do: safety is the bytes'), or until the wait is over, when it
//! is answered "stored, not yet safe": the deadline passed, which is this consumer's own, or
//! the machine said the put is short, and waiting would change nothing.
//!
//! **Objects of more than one chunk** go as streams (decision 0072): a client's put of more than
//! a chunk is begun with its size and hash ([`ClientOp::PutStart`]) and fed as its body arrives;
//! a client's [`ClientOp::Stream`] is answered with the object's head, then a part at a time,
//! each after the client asks for the next ([`ClientOp::GetMore`]). The owner's `object-get` of a
//! large object takes every part at once and counts them. `object-make` of more than a chunk
//! streams the bytes it makes.
//!
//! **The owner's put in pieces** (decision 0072, part B): `object-put-start <key> <size> <sha256
//! hex> [<content type>]` begins a put of `size` bytes whose SHA-256 the owner states, and each
//! `object-put-more <bytes>` gives its next bytes, as a client's put past a chunk is fed; once
//! `size` bytes came the store answers as for `object-put`. It is how a console whose lines are
//! short (the page's, decision 0071) puts an object of any size. One at a time on a node: another
//! start while one is under way is refused. One that gets no bytes for [`OWNER_PUT_SILENCE`] is
//! given up, its chunks dropped, as a silent client's is.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use bramble_facts::Facts;
use bramble_gossip::Time;
use bramble_keys::NodeId;
use bramble_state::Entry;
use bramble_store::{
    CHUNK, Config, ContentType, Event, Health, INDEX_PREFIX, IndexRecord, Input, List, Listed,
    Listing, Named, ObjectHash, Output, Reply, Shortage, Store,
};
use sha2::{Digest as _, Sha256};

use crate::consumer::{Consumer, Note, Request};
use crate::lines::event_line;
use crate::link::Channel;
use crate::s3::{Ack, Answer, Refusal, shortage};
use crate::store::{ObjectDisk, StoreError, held_all};
use crate::text::{parse_value, value_text};

/// The object store's prefix in the state store. Nothing is written under it.
pub(crate) const PREFIX: &[u8] = b"store/";

/// The most owner requests waiting for their replies at once; more are refused. Puts and
/// deletes are answered within the call (the map answers at once); gets wait for a transfer,
/// and the machine itself refuses more than 64 of those.
const MAX_ASKED: usize = 1024;

/// How long the owner's put in pieces waits for its next bytes before it is given up, in ms: a
/// client's silence bound (decision 0072).
pub(crate) const OWNER_PUT_SILENCE: u64 = 30_000;

/// The object store as a consumer: the machine, its object disk, and what the owner asked.
pub(crate) struct Objects<D> {
    store: Store,
    pub(crate) disk: D,
    id: NodeId,
    member: bool,
    /// Members whose facts state a label: in reserve (decision 0031).
    reserve: BTreeSet<NodeId>,
    /// The site each box states in its facts, for those that state one.
    sites: BTreeMap<NodeId, Vec<u8>>,
    /// The owner's and clients' requests waiting for a reply, by request id.
    asked: BTreeMap<u64, Asked>,
    next: u64,
    /// Clients' puts stored and waiting for `safe`, by token.
    waiting: BTreeMap<u64, Waiter>,
    /// The machine's request of each client request that is a stream (a put in pieces, a get
    /// in parts), by token.
    streams: BTreeMap<u64, u64>,
    /// What the disk said when it last did not take a keep: the reason a refusal gives.
    keep_error: Option<String>,
    /// The owner's `object-make`s of more than a chunk under way, a MiB of work at a time.
    making: Vec<Making>,
    /// When the next MiB of work on them is due, in ms.
    making_at: u64,
    /// The owner's put in pieces under way, if one is.
    owner_put: Option<OwnerPut>,
}

/// The owner's put in pieces (`object-put-start`): its request, the bytes still to come, and
/// when its last bytes came, in ms.
struct OwnerPut {
    request: u64,
    left: u64,
    at: u64,
}

/// An `object-make` of more than a chunk, made across instants: first hashed, then put, a MiB
/// at a time each millisecond, so that no one call does the work of a large object (no one
/// instant has the fuel for it: decision 0072).
struct Making {
    key: Vec<u8>,
    version: u32,
    size: u32,
    content_type: ContentType,
    bytes: MadeBytes,
    /// While hashing: the hash so far. Once put: `None`, and `request` the put's.
    hash: Option<Sha256>,
    request: u64,
}

/// A request of the owner's or a client's, as its reply will report it.
struct Asked {
    word: &'static str,
    key: Vec<u8>,
    size: u64,
    to: To,
    /// A get answered in parts: its head, and what is done with the parts.
    head: Option<Named>,
    parts: Parts,
}

/// What a get answered in parts does with its parts.
enum Parts {
    /// Counts them (the owner's `object-get`).
    Count(u64),
    /// Hands each to the client as it comes (a client's [`ClientOp::Stream`]).
    Forward,
}

/// Who asked: the owner on stdin (answered by a line) or a client of the store interface
/// (answered by [`Request::Answer`]).
#[derive(Clone, Copy)]
enum To {
    Owner,
    Client { token: u64, wait: Option<u64> },
}

/// What a client of the store interface asks of the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ClientOp {
    /// Store `bytes` under `key` with its content type; with `wait`, answer only once `safe`,
    /// or after `wait` ms.
    Put {
        key: Vec<u8>,
        bytes: Vec<u8>,
        content_type: ContentType,
        wait: Option<u64>,
    },
    /// Get in parts: the head ([`Answer::Head`]), then each part ([`Answer::Part`]) after the
    /// client asks for it, then [`Answer::End`] (or [`Answer::Cut`]).
    Stream(Vec<u8>),
    /// The next part of a get in parts.
    GetMore,
    /// The client of a get in parts went, or will not take its parts: the store lets it go.
    GetAbort,
    /// A put of `size` bytes whose SHA-256 is `hash`, its body to follow in pieces; answered
    /// as a put once the last piece is in.
    PutStart {
        key: Vec<u8>,
        size: u64,
        hash: ObjectHash,
        content_type: ContentType,
        wait: Option<u64>,
    },
    /// The next piece of a put begun with [`ClientOp::PutStart`].
    PutBytes(Vec<u8>),
    /// The client of a put in pieces went: what it kept is let go.
    PutAbort,
    /// What the index names under the key, without the bytes.
    Head(Vec<u8>),
    Delete(Vec<u8>),
    /// One page of a listing.
    List(List),
}

/// A client's put that was stored and waits for `safe`.
struct Waiter {
    hash: ObjectHash,
    size: u64,
    /// When to stop waiting, in ms.
    until: u64,
}

/// Why the object store could not boot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BootError {
    Disk(StoreError),
    Store(bramble_store::Error),
}

impl<D: ObjectDisk> Objects<D> {
    /// Boots node `id`'s object store from what `disk` holds.
    pub(crate) fn boot(id: NodeId, mut disk: D, now: Time) -> Result<(Self, usize), BootError> {
        let held = held_all(&mut disk).map_err(BootError::Disk)?;
        let count = held.len();
        let store = Store::boot(Config::default(), id, held, at(now)).map_err(BootError::Store)?;
        Ok((
            Objects {
                store,
                disk,
                id,
                member: false,
                reserve: BTreeSet::new(),
                sites: BTreeMap::new(),
                asked: BTreeMap::new(),
                next: 1,
                waiting: BTreeMap::new(),
                streams: BTreeMap::new(),
                keep_error: None,
                making: Vec::new(),
                making_at: 0,
                owner_put: None,
            },
            count,
        ))
    }

    /// Hands the machine `input`, carries out its disk outputs at once (answering its reads in
    /// the same call), and turns the rest into requests, in order.
    fn run(&mut self, now: Time, input: Input) -> Vec<Request> {
        let mut requests = Vec::new();
        let mut inputs = VecDeque::from([input]);
        while let Some(input) = inputs.pop_front() {
            for output in self.store.handle(at(now), input) {
                match output {
                    Output::Keep { hash, bytes } => match self.disk.keep(&hash, &bytes) {
                        Ok(()) => inputs.push_back(Input::Kept(hash)),
                        Err(e) => {
                            self.keep_error = Some(e.to_string());
                            inputs.push_back(Input::KeepFailed(hash));
                        }
                    },
                    Output::Drop(hash) => {
                        if let Err(e) = self.disk.remove(&hash) {
                            requests.push(Request::Print(event_line(
                                "error",
                                &[("reason", format!("object disk: drop {hash}: {e}"))],
                            )));
                        }
                    }
                    Output::Read {
                        read,
                        hash,
                        offset,
                        len,
                    } => {
                        let bytes = self.disk.read(&hash, offset, len).unwrap_or(None);
                        inputs.push_back(Input::Loaded { read, bytes });
                    }
                    Output::Index { request, change } => {
                        requests.push(Request::Tell(Note::Write {
                            asker: Channel::STORE,
                            request,
                            change,
                        }))
                    }
                    Output::Reply { request, reply } => {
                        requests.extend(self.reply(now, request, reply));
                    }
                    Output::Part { request, bytes } => {
                        let Some(asked) = self.asked.get_mut(&request) else {
                            continue;
                        };
                        match (&mut asked.parts, asked.to) {
                            (Parts::Count(n), _) => {
                                *n = n.saturating_add(bytes.len() as u64);
                                inputs.push_back(Input::GetMore { request });
                            }
                            (Parts::Forward, To::Client { token, .. }) => {
                                requests.push(to_client(token, Answer::Part(bytes)));
                            }
                            (Parts::Forward, To::Owner) => {}
                        }
                    }
                    Output::Send { peer, bytes } => requests.push(Request::Send { peer, bytes }),
                    Output::Event(event) => {
                        requests.push(Request::Print(event_text(
                            &event,
                            self.keep_error.as_deref(),
                        )));
                        match event {
                            Event::Safe { hash, .. } => requests.extend(self.safe(hash)),
                            Event::Short { hash, of, .. } => requests.extend(self.short(hash, of)),
                            _ => {}
                        }
                    }
                    other => requests.push(Request::Print(event_line(
                        "output",
                        &[("text", format!("{other:?}"))],
                    ))),
                }
            }
        }
        requests
    }

    /// What answers request `request`: a line for the owner; for a client, its answer (and the
    /// `stored` line, which every put prints), or nothing yet for a put that waits for `safe`.
    /// A get answered in parts is kept until its end.
    fn reply(&mut self, now: Time, request: u64, reply: Reply) -> Vec<Request> {
        let Some(mut asked) = self.asked.remove(&request) else {
            return vec![Request::Print(event_line(
                "output",
                &[("text", format!("a reply to no request: {reply:?}"))],
            ))];
        };
        // A get in parts: its head now, its parts as they come, its end later.
        let reply = match reply {
            Reply::Head(named) => {
                let answer = match (&asked.parts, asked.to) {
                    (Parts::Forward, To::Client { token, .. }) => Some(to_client(
                        token,
                        Answer::Head {
                            hash: named.hash,
                            size: named.size,
                            content_type: named.content_type.clone(),
                        },
                    )),
                    _ => None,
                };
                asked.head = Some(named);
                self.asked.insert(request, asked);
                return answer.into_iter().collect();
            }
            Reply::End | Reply::Cut => {
                let end = matches!(reply, Reply::End);
                let Some(named) = asked.head.take() else {
                    return Vec::new();
                };
                match std::mem::replace(&mut asked.parts, Parts::Forward) {
                    Parts::Count(n) => {
                        let key = ("key", value_text(&asked.key));
                        let command = ("command", asked.word.to_owned());
                        let mut fields = vec![
                            command,
                            key,
                            ("hash", named.hash.to_string()),
                            ("size", n.to_string()),
                            ("type", named.content_type.to_string()),
                        ];
                        if !end {
                            fields.push(("cut", "yes".to_owned()));
                        }
                        return vec![Request::Print(event_line("reply", &fields))];
                    }
                    Parts::Forward => {
                        if let To::Client { token, .. } = asked.to {
                            self.streams.remove(&token);
                            let answer = if end { Answer::End } else { Answer::Cut };
                            return vec![to_client(token, answer)];
                        }
                        return Vec::new();
                    }
                }
            }
            other => other,
        };
        let stored = |hash: &ObjectHash| {
            Request::Print(event_line(
                "stored",
                &[
                    ("key", value_text(&asked.key)),
                    ("hash", hash.to_string()),
                    ("size", asked.size.to_string()),
                ],
            ))
        };
        if let To::Client { token, wait } = asked.to {
            self.streams.remove(&token);
            let size = asked.size;
            let answer = match reply {
                Reply::Stored(hash) => {
                    let line = stored(&hash);
                    if let Some(ms) = wait {
                        let until = now.as_millis().saturating_add(ms);
                        self.waiting.insert(token, Waiter { hash, size, until });
                        return vec![line];
                    }
                    let ack = Ack::Stored;
                    return vec![line, to_client(token, Answer::Stored { hash, size, ack })];
                }
                Reply::Found {
                    hash,
                    content_type,
                    bytes,
                } => Answer::Found {
                    hash,
                    content_type,
                    bytes,
                },
                Reply::Named(named) => Answer::Named {
                    hash: named.hash,
                    size: named.size,
                    content_type: named.content_type,
                },
                Reply::Listed(listing) => Answer::Listed(listing),
                Reply::Deleted => Answer::Deleted,
                Reply::NotFound => Answer::NotFound,
                Reply::Unavailable(hash) => Answer::Unavailable(hash),
                Reply::Refused(e) => Answer::Refused(match e {
                    bramble_store::Error::Key => Refusal::Key,
                    bramble_store::Error::Index => Refusal::Index,
                    bramble_store::Error::List => Refusal::List,
                    bramble_store::Error::Full => Refusal::Full,
                    bramble_store::Error::Mismatch => Refusal::Mismatch,
                    bramble_store::Error::Length => Refusal::Length,
                    _ => Refusal::Busy,
                }),
                _ => Answer::Refused(Refusal::Busy),
            };
            return vec![to_client(token, answer)];
        }
        let key = ("key", value_text(&asked.key));
        let command = ("command", asked.word.to_owned());
        vec![Request::Print(match reply {
            Reply::Stored(hash) => return vec![stored(&hash)],
            Reply::Found {
                hash,
                content_type,
                bytes,
            } => event_line(
                "reply",
                &[
                    command,
                    key,
                    ("hash", hash.to_string()),
                    ("size", bytes.len().to_string()),
                    ("type", content_type.to_string()),
                ],
            ),
            Reply::Deleted => event_line("reply", &[command, key, ("deleted", "yes".to_owned())]),
            Reply::NotFound => event_line("reply", &[command, key, ("absent", "yes".to_owned())]),
            Reply::Unavailable(hash) => {
                event_line("reply", &[command, key, ("unavailable", hash.to_string())])
            }
            Reply::Refused(e) => event_line("reply", &[command, key, ("refused", e.to_string())]),
            other => event_line("reply", &[command, key, ("text", format!("{other:?}"))]),
        })]
    }

    /// Answers every client put that waits for `safe` on `hash`, which the machine reported
    /// short of copies: stored, and what there is too little of.
    fn short(&mut self, hash: ObjectHash, of: Shortage) -> Vec<Request> {
        let tokens: Vec<u64> = self
            .waiting
            .iter()
            .filter(|(_, w)| w.hash == hash)
            .map(|(t, _)| *t)
            .collect();
        tokens
            .into_iter()
            .filter_map(|token| {
                let w = self.waiting.remove(&token)?;
                let (hash, size, ack) = (w.hash, w.size, Ack::Short(of));
                Some(to_client(token, Answer::Stored { hash, size, ack }))
            })
            .collect()
    }

    /// Answers every client put that waits for `safe` on `hash`.
    fn safe(&mut self, hash: ObjectHash) -> Vec<Request> {
        let tokens: Vec<u64> = self
            .waiting
            .iter()
            .filter(|(_, w)| w.hash == hash)
            .map(|(t, _)| *t)
            .collect();
        tokens
            .into_iter()
            .filter_map(|token| {
                let w = self.waiting.remove(&token)?;
                let (hash, size, ack) = (w.hash, w.size, Ack::Safe);
                Some(to_client(token, Answer::Stored { hash, size, ack }))
            })
            .collect()
    }

    /// Answers the client puts whose wait for `safe` is over: stored, not yet safe.
    fn expire(&mut self, now: Time) -> Vec<Request> {
        let now = now.as_millis();
        let over: Vec<u64> = self
            .waiting
            .iter()
            .filter(|(_, w)| w.until <= now)
            .map(|(t, _)| *t)
            .collect();
        over.into_iter()
            .filter_map(|token| {
                let w = self.waiting.remove(&token)?;
                let (hash, size, ack) = (w.hash, w.size, Ack::NotYetSafe);
                Some(to_client(token, Answer::Stored { hash, size, ack }))
            })
            .collect()
    }

    /// The first `max` objects this box holds, ascending by hash (the out side's `GET /held`).
    pub(crate) fn held_hashes(&self, max: usize) -> Vec<ObjectHash> {
        self.store.held().take(max).copied().collect()
    }

    /// A count that moves whenever what this box holds may have.
    pub(crate) fn held_changes(&self) -> u64 {
        self.store.held_changes()
    }

    /// A client's request of the store interface, under the interface's `token`. Answered by
    /// one [`Request::Answer`] with that token, in this call or a later one.
    pub(crate) fn client(&mut self, now: Time, token: u64, op: ClientOp) -> Vec<Request> {
        // The next step of a stream already begun.
        let more = |request| match op {
            ClientOp::GetMore => Some(Input::GetMore { request }),
            ClientOp::PutBytes(ref bytes) => Some(Input::PutBytes {
                request,
                bytes: bytes.clone(),
            }),
            ClientOp::PutAbort => Some(Input::PutAbort { request }),
            ClientOp::GetAbort => Some(Input::GetAbort { request }),
            _ => None,
        };
        if let ClientOp::GetMore | ClientOp::GetAbort | ClientOp::PutBytes(_) | ClientOp::PutAbort =
            op
        {
            let Some(&request) = self.streams.get(&token) else {
                return Vec::new();
            };
            if matches!(op, ClientOp::PutAbort | ClientOp::GetAbort) {
                self.streams.remove(&token);
                self.asked.remove(&request);
            }
            return match more(request) {
                Some(input) => self.run(now, input),
                None => Vec::new(),
            };
        }
        let (word, key, what, wait) = match op {
            ClientOp::Put {
                key,
                bytes,
                content_type,
                wait,
            } => ("put", key, Ask::Put(bytes, content_type), wait),
            ClientOp::PutStart {
                key,
                size,
                hash,
                content_type,
                wait,
            } => (
                "put",
                key,
                Ask::PutStart {
                    size,
                    hash,
                    content_type,
                },
                wait,
            ),
            ClientOp::Stream(key) => ("get", key, Ask::Stream, None),
            ClientOp::GetMore | ClientOp::GetAbort | ClientOp::PutBytes(_) | ClientOp::PutAbort => {
                return Vec::new();
            }
            ClientOp::Head(key) => ("head", key, Ask::Stat, None),
            ClientOp::Delete(key) => ("delete", key, Ask::Delete, None),
            ClientOp::List(list) => ("list", list.prefix.clone(), Ask::List(list), None),
        };
        self.ask(now, word, key, what, To::Client { token, wait })
    }

    /// An owner's or a client's request: refused while this node is not a member or too many
    /// wait, and a put under `_images/` that is not an image under its name ([`image_refusal`]).
    fn ask(
        &mut self,
        now: Time,
        word: &'static str,
        key: Vec<u8>,
        what: Ask,
        to: To,
    ) -> Vec<Request> {
        let refused = if !self.member {
            Some(("not a member", Refusal::NotMember))
        } else if self.asked.len() >= MAX_ASKED {
            Some(("too many requests are waiting", Refusal::Busy))
        } else {
            image_refusal(&key, &what).map(|why| (why, Refusal::Image))
        };
        if let Some((why, refusal)) = refused {
            if let To::Client { token, .. } = to {
                return vec![to_client(token, Answer::Refused(refusal))];
            }
            return vec![Request::Print(event_line(
                "reply",
                &[
                    ("command", word.to_owned()),
                    ("key", value_text(&key)),
                    ("refused", why.to_owned()),
                ],
            ))];
        }
        let request = self.next;
        self.next += 1;
        let parts = match (&what, to) {
            (Ask::Stream, _) | (_, To::Client { .. }) => Parts::Forward,
            _ => Parts::Count(0),
        };
        if let (Ask::Stream | Ask::PutStart { .. }, To::Client { token, .. }) = (&what, to) {
            self.streams.insert(token, request);
        }
        let (input, size) = match what {
            Ask::PutStart {
                size,
                hash,
                content_type,
            } => (
                Input::PutStart {
                    request,
                    key: key.clone(),
                    size,
                    content_type,
                    hash,
                },
                size,
            ),
            Ask::Put(bytes, content_type) => {
                let size = bytes.len() as u64;
                (
                    Input::Put {
                        request,
                        key: key.clone(),
                        bytes,
                        content_type,
                    },
                    size,
                )
            }
            Ask::List(list) => (Input::List { request, list }, 0),
            Ask::Get | Ask::Stream => (
                Input::Get {
                    request,
                    key: key.clone(),
                },
                0,
            ),
            Ask::Delete => (
                Input::Delete {
                    request,
                    key: key.clone(),
                },
                0,
            ),
            Ask::Stat => (
                Input::Stat {
                    request,
                    key: key.clone(),
                },
                0,
            ),
        };
        self.asked.insert(
            request,
            Asked {
                word,
                key,
                size,
                to,
                head: None,
                parts,
            },
        );
        self.run(now, input)
    }

    /// The index records, the reserve set and the sites in `entries`; the reserve set and the
    /// sites first, if they changed.
    fn entries(&mut self, now: Time, entries: &[Entry]) -> Vec<Request> {
        let mut records = Vec::new();
        let mut reserve = self.reserve.clone();
        let mut sites = self.sites.clone();
        for entry in entries {
            if entry.key().starts_with(INDEX_PREFIX) {
                records.push(IndexRecord {
                    key: entry.key().to_vec(),
                    value: entry.value().map(<[u8]>::to_vec),
                    writer: entry.version().writer(),
                });
            } else if let Some(owner) = bramble_facts::owner_of(entry.key()) {
                let facts = entry.value().and_then(|v| Facts::decode(v).ok());
                if facts.as_ref().is_some_and(Facts::reserve) {
                    reserve.insert(owner);
                } else {
                    reserve.remove(&owner);
                }
                match facts.as_ref().and_then(Facts::site) {
                    Some(site) => sites.insert(owner, site.as_bytes().to_vec()),
                    None => sites.remove(&owner),
                };
            }
        }
        let mut requests = Vec::new();
        if reserve != self.reserve {
            self.reserve = reserve;
            let set = self.reserve.iter().copied().collect();
            requests.extend(self.run(now, Input::Reserve(set)));
        }
        if sites != self.sites {
            self.sites = sites;
            let list = self.sites.iter().map(|(n, s)| (*n, s.clone())).collect();
            requests.extend(self.run(now, Input::Sites(list)));
        }
        if !records.is_empty() {
            requests.extend(self.run(now, Input::Index(records)));
        }
        requests
    }

    /// The owner's `object-list`: every page of the listing, read at once from this node's
    /// index, as one line: `pages`, `entries`, then one `entry` per object or common prefix, in
    /// order. An object's entry is `<key>:<hash>:<size>:<content type>`, a common prefix's is
    /// the prefix (which ends with the delimiter), both in byte text.
    fn list_all(&mut self, mut list: List) -> String {
        let command = ("command", "object-list".to_owned());
        let prefix = ("prefix", value_text(&list.prefix));
        if !self.member {
            let refused = ("refused", "not a member".to_owned());
            return event_line("reply", &[command, prefix, refused]);
        }
        let mut fields = Vec::new();
        let mut pages = 0u64;
        loop {
            let page: Listing = match self.store.list(&list) {
                Ok(page) => page,
                Err(e) => {
                    return event_line("reply", &[command, prefix, ("refused", e.to_string())]);
                }
            };
            pages += 1;
            for entry in &page.entries {
                let text = match entry {
                    Listed::Object { key, named } => format!(
                        "{}:{}:{}:{}",
                        value_text(key),
                        named.hash,
                        named.size,
                        value_text(named.content_type.as_str().as_bytes())
                    ),
                    other => value_text(other.key()),
                };
                fields.push(("entry", text));
            }
            match page.next {
                Some(next) => list.from = next,
                None => break,
            }
        }
        let mut line = vec![
            command,
            prefix,
            ("pages", pages.to_string()),
            ("entries", fields.len().to_string()),
        ];
        line.extend(fields);
        event_line("reply", &line)
    }

    /// The owner's `object-make`: one put of the bytes [`made`] gives, whole for an object of a
    /// chunk at most; past that, begun with its size and hash and fed a piece at a time, so the
    /// bytes are never all in memory (made twice: once for the hash, once for the put).
    fn make(
        &mut self,
        now: Time,
        key: Vec<u8>,
        size: u32,
        version: u32,
        content_type: ContentType,
    ) -> Vec<Request> {
        if size <= CHUNK {
            let what = Ask::Put(made(&key, version, size), content_type);
            return self.ask(now, "object-make", key, what, To::Owner);
        }
        self.making_at = now.as_millis() + 1;
        self.making.push(Making {
            bytes: MadeBytes::new(&key, version, size),
            key,
            version,
            size,
            content_type,
            hash: Some(Sha256::new()),
            request: 0,
        });
        Vec::new()
    }

    /// A MiB of work on each `object-make` under way: hashing its bytes, or putting them.
    fn make_more(&mut self, now: Time) -> Vec<Request> {
        let mut requests = Vec::new();
        if self.making.is_empty() || now.as_millis() < self.making_at {
            return requests;
        }
        self.making_at = now.as_millis() + 1;
        for mut job in std::mem::take(&mut self.making) {
            let done = match job.hash.as_mut() {
                Some(hash) => {
                    hash.update(job.bytes.next(CHUNK as usize));
                    if job.bytes.is_empty() {
                        let hash = job.hash.take().map(Sha256::finalize).unwrap_or_default();
                        let what = Ask::PutStart {
                            size: u64::from(job.size),
                            hash: ObjectHash::from_bytes(hash.into()),
                            content_type: job.content_type.clone(),
                        };
                        job.request = self.next;
                        job.bytes = MadeBytes::new(&job.key, job.version, job.size);
                        let key = job.key.clone();
                        requests.extend(self.ask(now, "object-make", key, what, To::Owner));
                    }
                    false
                }
                None => {
                    // A put the store refused is answered already: nothing more is made.
                    let mut sent = 0;
                    while sent < CHUNK as usize
                        && !job.bytes.is_empty()
                        && self.asked.contains_key(&job.request)
                    {
                        let bytes = job.bytes.next(PIECE);
                        sent += bytes.len();
                        let input = Input::PutBytes {
                            request: job.request,
                            bytes,
                        };
                        requests.extend(self.run(now, input));
                    }
                    job.bytes.is_empty() || !self.asked.contains_key(&job.request)
                }
            };
            if !done {
                self.making.push(job);
            }
        }
        requests
    }

    /// `object-put-start`: begins the owner's put in pieces, unless one is under way.
    fn put_start(
        &mut self,
        now: Time,
        key: Vec<u8>,
        size: u64,
        hash: ObjectHash,
        content_type: ContentType,
    ) -> Vec<Request> {
        if let Some(p) = &self.owner_put
            && self.asked.contains_key(&p.request)
        {
            return vec![owner_refused(
                "object-put-start",
                &key,
                "a put in pieces is under way",
            )];
        }
        let request = self.next;
        let what = Ask::PutStart {
            size,
            hash,
            content_type,
        };
        let requests = self.ask(now, "object-put", key, what, To::Owner);
        self.owner_put = self.asked.contains_key(&request).then(|| OwnerPut {
            request,
            left: size,
            at: now.as_millis(),
        });
        requests
    }

    /// `object-put-more`: the next bytes of the owner's put in pieces.
    fn put_more(&mut self, now: Time, bytes: Vec<u8>) -> Vec<Request> {
        let Some(mut p) = self
            .owner_put
            .take()
            .filter(|p| self.asked.contains_key(&p.request))
        else {
            return vec![owner_refused(
                "object-put-more",
                b"",
                "no put in pieces is under way",
            )];
        };
        let n = bytes.len() as u64;
        let request = p.request;
        if n < p.left {
            p.left -= n;
            p.at = now.as_millis();
            self.owner_put = Some(p);
        }
        self.run(now, Input::PutBytes { request, bytes })
    }

    /// Gives up the owner's put in pieces if it got no bytes for [`OWNER_PUT_SILENCE`].
    fn put_silent(&mut self, now: Time) -> Vec<Request> {
        let Some(p) = &self.owner_put else {
            return Vec::new();
        };
        if !self.asked.contains_key(&p.request) {
            self.owner_put = None;
            return Vec::new();
        }
        if now.as_millis() < p.at.saturating_add(OWNER_PUT_SILENCE) {
            return Vec::new();
        }
        let request = p.request;
        self.owner_put = None;
        let key = self
            .asked
            .remove(&request)
            .map(|a| a.key)
            .unwrap_or_default();
        let mut requests = self.run(now, Input::PutAbort { request });
        requests.push(owner_refused(
            "object-put",
            &key,
            "no bytes for 30 s: given up",
        ));
        requests
    }

    /// How many objects the disk holds, and their bytes; how many put through this box since it
    /// started are not safe yet; and how many this box owes a copy of (decision 0092).
    fn held(&mut self) -> String {
        let (unsafe_here, owed) = (self.store.unconfirmed(), self.store.owed());
        match held_all(&mut self.disk) {
            Ok(held) => event_line(
                "reply",
                &[
                    ("command", "objects".to_owned()),
                    ("held", held.len().to_string()),
                    (
                        "bytes",
                        held.iter()
                            .map(|(_, s)| u64::from(*s))
                            .sum::<u64>()
                            .to_string(),
                    ),
                    ("unsafe", unsafe_here.to_string()),
                    ("owed", owed.to_string()),
                ],
            ),
            Err(e) => event_line(
                "reply",
                &[
                    ("command", "objects".to_owned()),
                    ("refused", e.to_string()),
                ],
            ),
        }
    }
}

/// What the owner or a client asked of the store.
enum Ask {
    Put(Vec<u8>, ContentType),
    PutStart {
        size: u64,
        hash: ObjectHash,
        content_type: ContentType,
    },
    Get,
    Stream,
    Delete,
    Stat,
    List(List),
}

/// Why a put under `_images/` is refused, if it is (decision 0072): there the node takes one
/// kind of key, `_images/<hex>`, and only the bytes whose SHA-256 is `<hex>`, so that an image in
/// the store is never wrong. Whole bytes are hashed; a put in parts must state the name as its
/// hash, and its bytes are checked against that as every stated hash is. Every way a put comes
/// (the store interface, `object-put`, `object-put-start`, `object-make`) passes here.
fn image_refusal(key: &[u8], what: &Ask) -> Option<&'static str> {
    let prefix = bramble_apps::IMAGES_SEGMENT.as_bytes();
    if !(key.starts_with(prefix) && key.get(prefix.len()) == Some(&b'/')) {
        return None;
    }
    let hash = match what {
        Ask::Put(bytes, _) => ObjectHash::of(bytes),
        Ask::PutStart { hash, .. } => *hash,
        _ => return None,
    };
    match bramble_apps::ImageRef::from_key(key) {
        None => Some("not an image's key: _images/<64 lower-case hex>"),
        Some(image) if image.hex() != hash.to_string() => {
            Some("not the bytes its key names: an image is the bytes whose SHA-256 its key is")
        }
        Some(_) => None,
    }
}

/// The owner's command `word` on `key`, refused for `why`.
fn owner_refused(word: &str, key: &[u8], why: &str) -> Request {
    Request::Print(event_line(
        "reply",
        &[
            ("command", word.to_owned()),
            ("key", value_text(key)),
            ("refused", why.to_owned()),
        ],
    ))
}

fn to_client(token: u64, answer: Answer) -> Request {
    Request::Answer { token, answer }
}

impl<D: ObjectDisk> Consumer for Objects<D> {
    fn channel(&self) -> Channel {
        Channel::STORE
    }

    fn prefix(&self) -> &'static [u8] {
        PREFIX
    }

    fn words(&self) -> &'static [&'static str] {
        &[
            "object-put",
            "object-put-start",
            "object-put-more",
            "object-make",
            "object-get",
            "object-delete",
            "object-list",
            "objects",
        ]
    }

    fn command(
        &mut self,
        now: Time,
        words: &[&str],
        _random: &mut dyn FnMut(&mut [u8]),
    ) -> Vec<Request> {
        match parse(words) {
            Err(reason) => vec![Request::Print(event_line(
                "command-error",
                &[("reason", reason)],
            ))],
            Ok(Command::Put(key, bytes, kind)) => {
                self.ask(now, "object-put", key, Ask::Put(bytes, kind), To::Owner)
            }
            Ok(Command::Make {
                key,
                size,
                version,
                content_type,
            }) => self.make(now, key, size, version, content_type),
            Ok(Command::PutStart {
                key,
                size,
                hash,
                content_type,
            }) => self.put_start(now, key, size, hash, content_type),
            Ok(Command::PutMore(bytes)) => self.put_more(now, bytes),
            Ok(Command::Get(key)) => self.ask(now, "object-get", key, Ask::Get, To::Owner),
            Ok(Command::Delete(key)) => self.ask(now, "object-delete", key, Ask::Delete, To::Owner),
            Ok(Command::List(list)) => vec![Request::Print(self.list_all(list))],
            Ok(Command::Held) => vec![Request::Print(self.held())],
        }
    }

    fn link_up(&mut self, now: Time, peer: NodeId) -> Vec<Request> {
        self.run(now, Input::PeerUp(peer))
    }

    fn link_down(&mut self, now: Time, peer: NodeId) -> Vec<Request> {
        self.run(now, Input::PeerDown(peer))
    }

    fn message(&mut self, now: Time, peer: NodeId, bytes: Vec<u8>) -> Vec<Request> {
        self.run(now, Input::Message { peer, bytes })
    }

    fn hear(&mut self, now: Time, note: &Note) -> Vec<Request> {
        match note {
            Note::Members(members) => {
                self.member = members.contains(&self.id);
                self.run(now, Input::Members(members.clone()))
            }
            Note::Health(node, health) => {
                let health = match health {
                    bramble_gossip::Health::Up => Health::Up,
                    bramble_gossip::Health::Suspect => Health::Suspect,
                    bramble_gossip::Health::Down => Health::Down,
                };
                self.run(
                    now,
                    Input::Health {
                        node: *node,
                        health,
                    },
                )
            }
            Note::Entries(entries) => self.entries(now, entries),
            Note::Written {
                asker,
                request,
                written,
            } if *asker == Channel::STORE => self.run(
                now,
                Input::Indexed {
                    request: *request,
                    written: *written,
                },
            ),
            _ => Vec::new(),
        }
    }

    fn tick(&mut self, now: Time) -> Vec<Request> {
        let mut requests = self.make_more(now);
        requests.extend(self.run(now, Input::Tick));
        requests.extend(self.expire(now));
        requests.extend(self.put_silent(now));
        requests
    }

    fn next_deadline(&self) -> Option<Time> {
        let store = self.store.next_deadline().map(|t| t.as_millis());
        let waits = self.waiting.values().map(|w| w.until).min();
        // Work on an `object-make` under way goes on each millisecond.
        let making = (!self.making.is_empty()).then_some(self.making_at);
        let owner_put = self
            .owner_put
            .as_ref()
            .map(|p| p.at.saturating_add(OWNER_PUT_SILENCE));
        [store, waits, making, owner_put]
            .into_iter()
            .flatten()
            .min()
            .map(Time::from_millis)
    }
}

/// The node's clock, as the store counts time.
fn at(now: Time) -> bramble_state::Time {
    bramble_state::Time::from_millis(now.as_millis())
}

/// An event of the machine as a line: `safe`, `replicated`, `dropped`, `unavailable`, `refused`
/// (with what the disk last said when it did not take a keep), `short`.
fn event_text(event: &Event, keep_error: Option<&str>) -> String {
    match event {
        Event::Safe { key, hash } => event_line(
            "safe",
            &[("key", value_text(key)), ("hash", hash.to_string())],
        ),
        Event::Replicated(hash) => event_line("replicated", &[("hash", hash.to_string())]),
        Event::Dropped(hash) => event_line("dropped", &[("hash", hash.to_string())]),
        Event::Unavailable(hash) => event_line("unavailable", &[("hash", hash.to_string())]),
        Event::Refused(hash) => event_line(
            "refused",
            &[
                ("hash", hash.to_string()),
                ("why", keep_error.unwrap_or("full").to_owned()),
            ],
        ),
        Event::Short { key, hash, of } => event_line(
            "short",
            &[
                ("key", value_text(key)),
                ("hash", hash.to_string()),
                ("why", shortage(*of).to_owned()),
            ],
        ),
        other => event_line("event", &[("text", format!("{other:?}"))]),
    }
}

/// The bytes `object-make` puts: a SHA-256 stream. The first block is SHA-256 over the key,
/// the version (`u32`, big-endian) and the size (`u64`, big-endian); each next block is
/// SHA-256 over the one before; the stream is cut at `size`. The same bytes as `bramble-sim`
/// makes for a script's `PutObject`, so both simulators store objects with equal hashes.
/// A piece of made bytes put at once.
const PIECE: usize = 64 * 1024;

/// [`made`]'s bytes, a piece at a time.
struct MadeBytes {
    block: [u8; 32],
    /// How much of `block` was handed out.
    at: usize,
    left: u64,
}

impl MadeBytes {
    fn new(key: &[u8], version: u32, size: u32) -> MadeBytes {
        let size_bytes = u64::from(size).to_be_bytes();
        MadeBytes {
            block: *ObjectHash::of(&[key, &version.to_be_bytes(), &size_bytes].concat()).as_bytes(),
            at: 0,
            left: u64::from(size),
        }
    }

    /// The next bytes, at most `most`; none at the end.
    fn next(&mut self, most: usize) -> Vec<u8> {
        let n = usize::try_from(self.left).map_or(most, |left| left.min(most));
        let mut out = Vec::with_capacity(n);
        while out.len() < n {
            if self.at == self.block.len() {
                self.block = *ObjectHash::of(&self.block).as_bytes();
                self.at = 0;
            }
            let take = (self.block.len() - self.at).min(n - out.len());
            out.extend_from_slice(self.block.get(self.at..self.at + take).unwrap_or_default());
            self.at += take;
        }
        self.left -= n as u64;
        out
    }

    fn is_empty(&self) -> bool {
        self.left == 0
    }
}

pub(crate) fn made(key: &[u8], version: u32, size: u32) -> Vec<u8> {
    let size_bytes = u64::from(size).to_be_bytes();
    let mut out = Vec::with_capacity(size as usize + 32);
    let mut block =
        *ObjectHash::of(&[key, &version.to_be_bytes(), &size_bytes].concat()).as_bytes();
    while out.len() < size as usize {
        out.extend_from_slice(&block);
        block = *ObjectHash::of(&block).as_bytes();
    }
    out.truncate(size as usize);
    out
}

/// A command of the object store, as typed.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    Put(Vec<u8>, Vec<u8>, ContentType),
    PutStart {
        key: Vec<u8>,
        size: u64,
        hash: ObjectHash,
        content_type: ContentType,
    },
    PutMore(Vec<u8>),
    Make {
        key: Vec<u8>,
        size: u32,
        version: u32,
        content_type: ContentType,
    },
    Get(Vec<u8>),
    Delete(Vec<u8>),
    List(List),
    Held,
}

fn parse(words: &[&str]) -> Result<Command, String> {
    let key = |text: &str| parse_value(text).map_err(|e| format!("the key: {e}"));
    let value = |text: &str| parse_value(text).map_err(|e| format!("the object: {e}"));
    let number = |text: &str| {
        text.parse::<u32>()
            .map_err(|_| format!("{text}: not a number"))
    };
    let kind = |text: Option<&&str>| match text {
        None => Ok(ContentType::default()),
        Some(text) => {
            let bytes = parse_value(text).map_err(|e| format!("the content type: {e}"))?;
            ContentType::from_bytes(&bytes).map_err(|e| format!("the content type: {e}"))
        }
    };
    match words {
        ["object-put", k, v, rest @ ..] if rest.len() <= 1 => {
            Ok(Command::Put(key(k)?, value(v)?, kind(rest.first())?))
        }
        ["object-put-start", k, size, hash, rest @ ..] if rest.len() <= 1 => {
            let size = size
                .parse::<u64>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| format!("{size}: a size of at least 1 byte"))?;
            let hash = unhex32(hash).ok_or("the sha256: 64 lower-case hex digits")?;
            Ok(Command::PutStart {
                key: key(k)?,
                size,
                hash: ObjectHash::from_bytes(hash),
                content_type: kind(rest.first())?,
            })
        }
        ["object-put-more", v] => Ok(Command::PutMore(value(v)?)),
        ["object-make", k, size, version, rest @ ..] if rest.len() <= 1 => {
            // Any size a `u32` holds (decision 0072): past a chunk it is streamed.
            let size = number(size)?;
            Ok(Command::Make {
                key: key(k)?,
                size,
                version: number(version)?,
                content_type: kind(rest.first())?,
            })
        }
        ["object-get", k] => Ok(Command::Get(key(k)?)),
        ["object-delete", k] => Ok(Command::Delete(key(k)?)),
        ["object-list", prefix, page, rest @ ..] if rest.len() <= 1 => {
            let delimiter = match rest.first() {
                None => None,
                Some(d) => Some(parse_value(d).map_err(|e| format!("the delimiter: {e}"))?),
            };
            let list = List {
                prefix: parse_value(prefix).map_err(|e| format!("the prefix: {e}"))?,
                delimiter,
                from: Vec::new(),
                limit: u16::try_from(number(page)?).map_err(|_| "the page: too large")?,
            };
            if list.limit == 0 {
                return Err("object-list: a page of at least one".to_owned());
            }
            Ok(Command::List(list))
        }
        ["objects"] => Ok(Command::Held),
        [word, ..] => Err(format!("{word}: expected {}", usage(word))),
        [] => Err("empty line".to_owned()),
    }
}

/// 64 lower-case hex digits as 32 bytes.
fn unhex32(text: &str) -> Option<[u8; 32]> {
    let digits = text.as_bytes();
    if digits.len() != 64 {
        return None;
    }
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let mut out = [0u8; 32];
    for (byte, [hi, lo]) in out.iter_mut().zip(digits.as_chunks::<2>().0) {
        *byte = digit(*hi)? << 4 | digit(*lo)?;
    }
    Some(out)
}

fn usage(word: &str) -> &'static str {
    match word {
        "object-put" => "`object-put <key> <bytes> [<content type>]`",
        "object-put-start" => "`object-put-start <key> <size> <sha256 hex> [<content type>]`",
        "object-put-more" => "`object-put-more <bytes>`",
        "object-make" => "`object-make <key> <size> <version> [<content type>]`",
        "object-get" => "`object-get <key>`",
        "object-delete" => "`object-delete <key>`",
        "object-list" => "`object-list <prefix> <page> [<delimiter>]`",
        _ => "`objects`",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        assert_eq!(
            parse(&["object-put", "site/index.html", "hello"]),
            Ok(Command::Put(
                b"site/index.html".to_vec(),
                b"hello".to_vec(),
                ContentType::default()
            ))
        );
        assert_eq!(
            parse(&["object-make", "video/a", "1048576", "1"]),
            Ok(Command::Make {
                key: b"video/a".to_vec(),
                size: 1 << 20,
                version: 1,
                content_type: ContentType::default(),
            })
        );
        assert_eq!(
            parse(&[
                "object-make",
                "site/a",
                "10",
                "1",
                "text/html;%20charset=utf-8"
            ]),
            Ok(Command::Make {
                key: b"site/a".to_vec(),
                size: 10,
                version: 1,
                content_type: ContentType::new("text/html; charset=utf-8").unwrap(),
            })
        );
        assert_eq!(
            parse(&["object-list", "site/", "2", "/"]),
            Ok(Command::List(List {
                prefix: b"site/".to_vec(),
                delimiter: Some(b"/".to_vec()),
                from: Vec::new(),
                limit: 2,
            }))
        );
        assert_eq!(parse(&["objects"]), Ok(Command::Held));
        for bad in [
            &["object-put", "a"][..],
            &["object-put", "a", "b", "text"],
            &["object-get", "%61"],
            &["object-make", "a", "4294967296", "1"],
            &["object-make", "a", "x", "1"],
            &["object-make", "a", "1", "1", "text/html", "x"],
            &["object-list", "a", "0"],
            &["object-list", "a", "70000"],
            &["object-delete"],
            &["objects", "x"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    /// `object-make`'s bytes, pinned: the first block is SHA-256 over `a`, version 1 and size 40.
    #[test]
    fn made_bytes_are_a_hash_stream() {
        let bytes = made(b"a", 1, 40);
        assert_eq!(bytes.len(), 40);
        let first = ObjectHash::of(&[&b"a"[..], &[0, 0, 0, 1], &40u64.to_be_bytes()].concat());
        assert_eq!(&bytes[..32], first.as_bytes());
        assert_eq!(
            &bytes[32..],
            &ObjectHash::of(first.as_bytes()).as_bytes()[..8]
        );
        assert!(made(b"a", 1, 0).is_empty());
        assert_ne!(made(b"a", 2, 40), bytes, "another version, other bytes");
    }
}
