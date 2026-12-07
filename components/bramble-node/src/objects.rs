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
//! **The object disk** is this consumer's own ([`ObjectDisk`]), handed over at boot. Keeps and
//! drops are made during the call that produced them, before any request of that call is
//! returned, so a keep is durable before anything that follows it, as the machine requires.
//! Reads are answered at once: the bytes go back to the machine as `Loaded` in the same call.
//! A keep that fails (a full disk) stops the node ([`Request::Fail`]): the machine has no input
//! for it, and a confirmation sent after a keep that did not happen would make `Safe` a lie.
//! A read that fails is taken as "not on disk" (the machine fetches the object elsewhere); a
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
//! is answered "stored, not yet safe". Waits are this consumer's own deadlines.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use bramble_facts::Facts;
use bramble_gossip::Time;
use bramble_membership::NodeId;
use bramble_state::Entry;
use bramble_store::{
    Config, ContentType, Event, Health, INDEX_PREFIX, IndexRecord, Input, List, Listed, Listing,
    ObjectHash, Output, Reply, Store,
};

use crate::consumer::{Consumer, Note, Request};
use crate::lines::event_line;
use crate::link::Channel;
use crate::s3::{Ack, Answer, Refusal};
use crate::store::{ObjectDisk, StoreError, held_all};
use crate::text::{parse_value, value_text};

/// The object store's prefix in the state store. Nothing is written under it.
pub(crate) const PREFIX: &[u8] = b"store/";

/// The most owner requests waiting for their replies at once; more are refused. Puts and
/// deletes are answered within the call (the map answers at once); gets wait for a transfer,
/// and the machine itself refuses more than 64 of those.
const MAX_ASKED: usize = 1024;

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
}

/// A request of the owner's or a client's, as its reply will report it.
struct Asked {
    word: &'static str,
    key: Vec<u8>,
    size: u32,
    to: To,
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
    Get(Vec<u8>),
    /// What the index names under the key, without the bytes.
    Head(Vec<u8>),
    Delete(Vec<u8>),
    /// One page of a listing.
    List(List),
}

/// A client's put that was stored and waits for `safe`.
struct Waiter {
    hash: ObjectHash,
    size: u32,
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
                    Output::Keep { hash, bytes } => {
                        if let Err(e) = self.disk.keep(&hash, &bytes) {
                            requests.push(Request::Fail(format!("object disk: keep {hash}: {e}")));
                            return requests;
                        }
                    }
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
                    Output::Send { peer, bytes } => requests.push(Request::Send { peer, bytes }),
                    Output::Event(event) => {
                        requests.push(Request::Print(event_text(&event)));
                        if let Event::Safe { hash, .. } = event {
                            requests.extend(self.safe(hash));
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
    fn reply(&mut self, now: Time, request: u64, reply: Reply) -> Vec<Request> {
        let Some(asked) = self.asked.remove(&request) else {
            return vec![Request::Print(event_line(
                "output",
                &[("text", format!("a reply to no request: {reply:?}"))],
            ))];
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
                    bramble_store::Error::TooLarge => Refusal::TooLarge,
                    bramble_store::Error::Index => Refusal::Index,
                    bramble_store::Error::List => Refusal::List,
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

    /// A client's request of the store interface, under the interface's `token`. Answered by
    /// one [`Request::Answer`] with that token, in this call or a later one.
    pub(crate) fn client(&mut self, now: Time, token: u64, op: ClientOp) -> Vec<Request> {
        let (word, key, what, wait) = match op {
            ClientOp::Put {
                key,
                bytes,
                content_type,
                wait,
            } => ("put", key, Ask::Put(bytes, content_type), wait),
            ClientOp::Get(key) => ("get", key, Ask::Get, None),
            ClientOp::Head(key) => ("head", key, Ask::Stat, None),
            ClientOp::Delete(key) => ("delete", key, Ask::Delete, None),
            ClientOp::List(list) => ("list", list.prefix.clone(), Ask::List(list), None),
        };
        self.ask(now, word, key, what, To::Client { token, wait })
    }

    /// An owner's or a client's request: refused while this node is not a member or too many
    /// wait.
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
            None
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
        let (input, size) = match what {
            Ask::Put(bytes, content_type) => {
                let size = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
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
            Ask::Get => (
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

    /// How many objects the disk holds, and their bytes.
    fn held(&mut self) -> String {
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
    Get,
    Delete,
    Stat,
    List(List),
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
            }) => {
                let bytes = made(&key, version, size);
                let what = Ask::Put(bytes, content_type);
                self.ask(now, "object-make", key, what, To::Owner)
            }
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
        let mut requests = self.run(now, Input::Tick);
        requests.extend(self.expire(now));
        requests
    }

    fn next_deadline(&self) -> Option<Time> {
        let store = self.store.next_deadline().map(|t| t.as_millis());
        let waits = self.waiting.values().map(|w| w.until).min();
        match (store, waits) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
        .map(Time::from_millis)
    }
}

/// The node's clock, as the store counts time.
fn at(now: Time) -> bramble_state::Time {
    bramble_state::Time::from_millis(now.as_millis())
}

/// An event of the machine as a line: `safe`, `replicated`, `dropped`, `unavailable`.
fn event_text(event: &Event) -> String {
    match event {
        Event::Safe { key, hash } => event_line(
            "safe",
            &[("key", value_text(key)), ("hash", hash.to_string())],
        ),
        Event::Replicated(hash) => event_line("replicated", &[("hash", hash.to_string())]),
        Event::Dropped(hash) => event_line("dropped", &[("hash", hash.to_string())]),
        Event::Unavailable(hash) => event_line("unavailable", &[("hash", hash.to_string())]),
        other => event_line("event", &[("text", format!("{other:?}"))]),
    }
}

/// The bytes `object-make` puts: a SHA-256 stream. The first block is SHA-256 over the key,
/// the version (`u32`, big-endian) and the size (`u64`, big-endian); each next block is
/// SHA-256 over the one before; the stream is cut at `size`. The same bytes as `bramble-sim`
/// makes for a script's `PutObject`, so both simulators store objects with equal hashes.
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

/// The largest object `object-make` makes: the store's default cap, 1 MiB.
const MAX_MAKE: u32 = 1 << 20;

/// A command of the object store, as typed.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    Put(Vec<u8>, Vec<u8>, ContentType),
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
        ["object-make", k, size, version, rest @ ..] if rest.len() <= 1 => {
            let size = number(size)?;
            if size > MAX_MAKE {
                return Err(format!("object-make: at most {MAX_MAKE} bytes"));
            }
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

fn usage(word: &str) -> &'static str {
    match word {
        "object-put" => "`object-put <key> <bytes> [<content type>]`",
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
            &["object-make", "a", "1048577", "1"],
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
