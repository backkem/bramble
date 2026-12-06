//! Discovery on a box's LAN (decision 0054): the box says on its LAN who it is and whether it
//! belongs to a mesh, and hears the other boxes that say the same, by DNS-SD over Multicast DNS
//! (RFC 6763 over RFC 6762). It serves `bramble:node/discovery` to the node it is composed with.
//!
//! ```text
//!  box ── _bramble._tcp.local? (224.0.0.251:5353) ──▶ every box on the LAN
//!      ◀── bramble-0102030405060708._bramble._tcp.local: SRV 7000, TXT node=… mesh=…, A 10.0.0.2 ──
//! ```
//!
//! # What a box says
//!
//! A box with an advert (its node id, its links' port, and its mesh id or none) holds these
//! records, all with a TTL of [`TTL`] seconds. `<label>` is `bramble-` and the first 16
//! hexadecimal digits of its node id: unique on a LAN while node ids are.
//!
//! | owner | type | data |
//! |---|---|---|
//! | `_bramble._tcp.local` | PTR | `<label>._bramble._tcp.local` (shared) |
//! | `<label>._bramble._tcp.local` | SRV | `0 0 <port> <label>.local` (unique) |
//! | `<label>._bramble._tcp.local` | TXT | `v=1`, `node=<64 hex digits>`, then `mesh=<64 hex digits>` or `unclaimed` (unique) |
//! | `<label>.local` | A | the box's IPv4 address (unique) |
//!
//! It announces them (one response to the group, the unique ones with the cache-flush bit) when
//! the advert is given or changes, twice a second apart (the glue sends the second); says
//! goodbye (the same records with TTL 0) when the advert is taken away, and in each announcement
//! of a changed record (the TXT when the box is claimed) to the record it replaces, so that a
//! listener drops the old one a second later however recently it received it (decision 0054,
//! section 6); and answers questions of
//! class IN: `_bramble._tcp.local` PTR or ANY with the PTR and the rest as additional records;
//! the instance's SRV, TXT or ANY with those and the A record; the host's A or ANY with the A
//! record. A PTR the querier lists as a known answer with at least half its TTL left is not
//! repeated (§7.1), and a question that asks for nothing else then gets no answer. A one-shot
//! querier (a source port other than 5353, §6.7) gets a unicast answer with its id and
//! questions and TTLs of at most 10 s; a question with the QU bit gets a unicast answer;
//! everything else goes to the group at once.
//!
//! # What a box hears
//!
//! [`wasmnet_app_kit::mdns::Browser`] browses `_bramble._tcp` (queries 1 s, 2 s, 4 s ... apart
//! up to an hour, with known answers; refreshes at 80 to 95 % of a TTL) and resolves every
//! instance it finds. A resolved instance whose TXT says `v=1` and a well-formed `node=` is a
//! [`Change::Found`], again whenever what it says changes; an instance whose PTR ran out or
//! said goodbye is a [`Change::Gone`]. Anything else (another version, a malformed TXT, an
//! instance with no IPv4 address) is not heard. The box's own records are never heard: the
//! socket's multicast loopback is off, and an instance with its own node id is left out.
//!
//! Not done: probing and conflicts for the unique names (a node id is unique, unless one node
//! runs twice: decision 0053's open point), the 20 to 120 ms delay of a shared answer (§6),
//! IPv6, and the `_services._dns-sd._udp` meta-query.

#![deny(unsafe_code)]

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use wasmnet_app_kit::mdns::{Browser, Event};
use wasmnet_wire::dns::{
    self, CLASS_IN, MDNS_CLASS_BIT, MDNS_PORT, MDNS_V4, Message, RData, Record, TxtPair, rtype,
};

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;

#[cfg(test)]
mod tests;

/// The service type every box says and browses.
pub const SERVICE: &str = "_bramble._tcp";
/// The TTL of every record, in seconds: a box that went away silently is gone this long after
/// it was last heard (RFC 6762 §10 asks 120 s of host records).
pub const TTL: u32 = 120;
/// §6.7: a one-shot querier's answer carries a TTL of at most 10 s.
pub const LEGACY_TTL: u32 = 10;
/// The time between the two announcements, in ns.
pub const ANNOUNCE_INTERVAL_NS: u64 = 1_000_000_000;
/// The version this provider says (`v=1`) and the only one it hears.
pub const VERSION: &[u8] = b"1";
/// The most boxes it holds as heard; more are not heard.
pub const MAX_HEARD: usize = 256;

/// Class ANY, in a question.
const CLASS_ANY: u16 = 255;

/// The response flags of an mDNS answer: QR and AA (RFC 6762 §18).
const RESPONSE: u16 = 0x8400;

/// What a box says of itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Advert {
    /// Its node id.
    pub node: [u8; 32],
    /// Its links' TCP port.
    pub port: u16,
    /// Its mesh's id; `None` while it is unclaimed.
    pub mesh: Option<[u8; 32]>,
}

/// A box heard on the LAN.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Its node id.
    pub node: [u8; 32],
    /// Its mesh's id; `None` if it says it is unclaimed.
    pub mesh: Option<[u8; 32]>,
    /// Where its links listen.
    pub address: SocketAddr,
}

/// A change in the boxes heard.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Change {
    /// A box heard for the first time, or saying something new.
    Found(Found),
    /// A box no longer heard: its node id.
    Gone([u8; 32]),
}

/// Where a message goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dest {
    /// The mDNS group, `224.0.0.251:5353`.
    Group,
    /// One querier.
    Unicast(SocketAddr),
}

/// A message to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    /// Where it goes.
    pub to: Dest,
    /// What it says.
    pub message: Message,
}

/// The mDNS group as a socket address.
pub fn group() -> SocketAddr {
    SocketAddr::from((MDNS_V4, MDNS_PORT))
}

/// Lower-case hexadecimal.
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(char::from(DIGITS[usize::from(b >> 4)]));
        s.push(char::from(DIGITS[usize::from(b & 0x0f)]));
    }
    s
}

/// 32 bytes from exactly 64 lower-case hexadecimal digits; nothing else.
pub fn parse_id(text: &[u8]) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let mut out = [0u8; 32];
    let (pairs, _) = text.as_chunks::<2>();
    for (o, [hi, lo]) in out.iter_mut().zip(pairs) {
        let (Some(hi), Some(lo)) = (digit(*hi), digit(*lo)) else {
            return None;
        };
        *o = (hi << 4) | lo;
    }
    Some(out)
}

/// A box's label: `bramble-` and the first 16 hexadecimal digits of its node id.
pub fn label(node: &[u8; 32]) -> String {
    format!("bramble-{}", hex(node.get(..8).unwrap_or_default()))
}

/// The TXT attributes of an advert: `v=1`, `node=`, then `mesh=` or `unclaimed`.
pub fn attributes(advert: &Advert) -> Vec<TxtPair> {
    let mut pairs: Vec<TxtPair> = vec![
        ("v".to_owned(), Some(VERSION.to_vec())),
        ("node".to_owned(), Some(hex(&advert.node).into_bytes())),
    ];
    match advert.mesh {
        Some(mesh) => pairs.push(("mesh".to_owned(), Some(hex(&mesh).into_bytes()))),
        None => pairs.push(("unclaimed".to_owned(), None)),
    }
    pairs
}

/// What the TXT strings say: the node id and the mesh (`None`: unclaimed). `None` unless they
/// say `v=1`, a well-formed `node=`, and either a well-formed `mesh=` or `unclaimed`, not both.
pub fn read_attributes(txt: &[Vec<u8>]) -> Option<([u8; 32], Option<[u8; 32]>)> {
    let pairs = dns::txt_pairs(txt);
    let get = |key: &str| pairs.iter().find(|(k, _)| k.eq_ignore_ascii_case(key));
    let (_, Some(v)) = get("v")? else {
        return None;
    };
    if v.as_slice() != VERSION {
        return None;
    }
    let (_, Some(node)) = get("node")? else {
        return None;
    };
    let node = parse_id(node)?;
    match (get("mesh"), get("unclaimed")) {
        (Some((_, Some(mesh))), None) => Some((node, Some(parse_id(mesh)?))),
        (None, Some((_, None))) => Some((node, None)),
        _ => None,
    }
}

/// The records a box says, for its advert and address, each with `ttl`.
fn records(advert: &Advert, address: Ipv4Addr, ttl: u32) -> Records {
    let label = label(&advert.node);
    let service = format!("{SERVICE}.local");
    let instance = format!("{label}.{service}");
    let host = format!("{label}.local");
    let unique = CLASS_IN | MDNS_CLASS_BIT;
    Records {
        ptr: Record {
            name: service,
            rtype: rtype::PTR,
            class: CLASS_IN,
            ttl,
            data: RData::Ptr(instance.clone()),
        },
        srv: Record {
            name: instance.clone(),
            rtype: rtype::SRV,
            class: unique,
            ttl,
            data: RData::Srv {
                priority: 0,
                weight: 0,
                port: advert.port,
                target: host.clone(),
            },
        },
        txt: Record {
            name: instance,
            rtype: rtype::TXT,
            class: unique,
            ttl,
            data: RData::Txt(dns::txt_strings(&attributes(advert))),
        },
        a: Record {
            name: host,
            rtype: rtype::A,
            class: unique,
            ttl,
            data: RData::A(address),
        },
    }
}

/// A box's four records.
#[derive(Clone, Debug)]
struct Records {
    ptr: Record,
    srv: Record,
    txt: Record,
    a: Record,
}

impl Records {
    /// All four as one unsolicited response: the PTR, SRV and TXT as answers, then `retired`
    /// (records of the same instance said before, with TTL 0: their goodbye), the A record as an
    /// additional record.
    fn announcement(&self, retired: &[Record]) -> Message {
        let mut answers = vec![self.ptr.clone(), self.srv.clone(), self.txt.clone()];
        answers.extend_from_slice(retired);
        Message {
            flags: RESPONSE,
            answers,
            additionals: vec![self.a.clone()],
            ..Message::default()
        }
    }
}

/// The box's discovery on one LAN: see the [crate docs](crate). No I/O and no clock: the glue
/// feeds it the time, the datagrams it receives on port 5353 and its timer, sends what it
/// returns and hands the node what [`take_changes`](Self::take_changes) gives.
#[derive(Clone, Debug)]
pub struct Lan {
    address: Ipv4Addr,
    advert: Option<Advert>,
    browser: Browser,
    browsing: bool,
    /// The instances heard, by full name in lower case: what was last reported of each.
    heard: BTreeMap<String, Found>,
    changes: Vec<Change>,
    /// The records this box said before its advert last changed and says no more (its TXT when
    /// its mesh changed), with TTL 0: said as goodbyes in each announcement of the new advert
    /// (see [`Lan::advertise`]).
    retired: Vec<Record>,
}

impl Lan {
    /// Discovery for a box at `address`, saying nothing and hearing nothing yet; `seed` drives
    /// the browser's jitter.
    pub fn new(address: Ipv4Addr, seed: u64) -> Self {
        Lan {
            address,
            advert: None,
            browser: Browser::new(seed),
            browsing: false,
            heard: BTreeMap::new(),
            changes: Vec::new(),
            retired: Vec::new(),
        }
    }

    /// Starts hearing other boxes: the first query goes out 20 to 120 ms from `now`. Again
    /// changes nothing.
    pub fn browse(&mut self, now: u64) {
        if !self.browsing {
            self.browsing = true;
            self.browser.browse(now, SERVICE);
        }
    }

    /// What the box says now.
    pub fn advert(&self) -> Option<&Advert> {
        self.advert.as_ref()
    }

    /// Says `advert` from now on: returns the announcement to send to the group now (and once
    /// more [`ANNOUNCE_INTERVAL_NS`] later, while the advert is still this one); the goodbye of
    /// the records said before, if they named another instance; with `None`, only that goodbye.
    /// The same advert again returns nothing.
    ///
    /// When the instance stays and a record of it changes (the TXT when the box is claimed or
    /// joins), each announcement of the new records also says goodbye to the old (TTL 0, RFC 6762 §10.1): a listener then drops
    /// the old record a second after either announcement, however recently it received it.
    /// The cache-flush bit alone does not do that: it flushes only copies more than a second old
    /// (§10.2), and an answer with the old record that crosses the first announcement is
    /// received no more than a second before the second (decision 0054, "Found after merging").
    pub fn advertise(&mut self, advert: Option<Advert>) -> Vec<Message> {
        if self.advert == advert {
            return Vec::new();
        }
        let mut out = Vec::new();
        self.retired.clear();
        if let Some(old) = &self.advert {
            let said = records(old, self.address, 0);
            match &advert {
                Some(new) if new.node == old.node => {
                    let now = records(new, self.address, 0);
                    for (was, is) in [(said.srv, now.srv), (said.txt, now.txt), (said.a, now.a)] {
                        if was.data != is.data {
                            self.retired.push(was);
                        }
                    }
                }
                _ => out.push(said.announcement(&[])),
            }
        }
        if let Some(new) = &advert {
            out.push(records(new, self.address, TTL).announcement(&self.retired));
        }
        self.advert = advert;
        out
    }

    /// The announcement of what the box says now, to send again (with the goodbye of a TXT
    /// record it said before, as [`advertise`](Self::advertise)); none if it says nothing.
    pub fn announcement(&self) -> Option<Message> {
        self.advert
            .as_ref()
            .map(|a| records(a, self.address, TTL).announcement(&self.retired))
    }

    /// Takes one datagram received at `now` from `from`: answers a question about this box,
    /// and hears another box's answers. Returns what to send.
    pub fn on_packet(&mut self, now: u64, from: SocketAddr, payload: &[u8]) -> Vec<Packet> {
        let Ok(message) = Message::parse(payload) else {
            return Vec::new();
        };
        if message.is_response() {
            if self.browsing {
                let events = self.browser.on_message(now, payload);
                self.hear(now, events);
            }
            return Vec::new();
        }
        self.answer(&message, from).into_iter().collect()
    }

    /// Runs the browser's timers at `now`: queries due, records that ran out. Returns what to
    /// send.
    pub fn tick(&mut self, now: u64) -> Vec<Packet> {
        if !self.browsing {
            return Vec::new();
        }
        let (queries, events) = self.browser.tick(now);
        self.hear(now, events);
        queries
            .into_iter()
            .map(|message| Packet {
                to: Dest::Group,
                message,
            })
            .collect()
    }

    /// When [`tick`](Self::tick) must run next.
    pub fn next_deadline(&self) -> Option<u64> {
        if self.browsing {
            self.browser.next_deadline()
        } else {
            None
        }
    }

    /// The changes since the last call, oldest first.
    pub fn take_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }

    /// The boxes heard now, by node id.
    pub fn heard(&self) -> BTreeMap<[u8; 32], Found> {
        self.heard.values().map(|f| (f.node, f.clone())).collect()
    }

    fn hear(&mut self, now: u64, events: Vec<Event>) {
        for event in events {
            match event {
                Event::Found { name, .. } => self.browser.resolve(now, &name),
                Event::Removed { name, .. } => {
                    self.browser.stop_resolving(&name);
                    if let Some(gone) = self.heard.remove(&name.to_ascii_lowercase()) {
                        self.changes.push(Change::Gone(gone.node));
                    }
                }
                Event::Resolved(r) => {
                    let Some((node, mesh)) = read_attributes(&r.txt) else {
                        continue;
                    };
                    let Some(ip) = r.addresses.iter().find(|a| a.is_ipv4() && usable(**a)) else {
                        continue;
                    };
                    if self.advert.as_ref().is_some_and(|a| a.node == node) {
                        continue;
                    }
                    let key = r.name.to_ascii_lowercase();
                    if !self.heard.contains_key(&key) && self.heard.len() >= MAX_HEARD {
                        continue;
                    }
                    let found = Found {
                        node,
                        mesh,
                        address: SocketAddr::new(*ip, r.port),
                    };
                    if self.heard.get(&key) != Some(&found) {
                        self.heard.insert(key, found.clone());
                        self.changes.push(Change::Found(found));
                    }
                }
                _ => {}
            }
        }
    }

    /// The answer to a query from `from`, if it asks about this box.
    fn answer(&self, query: &Message, from: SocketAddr) -> Option<Packet> {
        let advert = self.advert.as_ref()?;
        if query.opcode() != 0 {
            return None;
        }
        let legacy = from.port() != MDNS_PORT;
        let ttl = if legacy { LEGACY_TTL } else { TTL };
        let mine = records(advert, self.address, ttl);
        // §7.1: a PTR the querier holds with at least half its TTL left is not repeated.
        let known = query
            .answers
            .iter()
            .any(|k| k.rtype == rtype::PTR && k.data == mine.ptr.data && k.ttl >= TTL / 2);
        let mut answers: Vec<Record> = Vec::new();
        let mut additionals: Vec<Record> = Vec::new();
        let mut unicast = legacy;
        let push = |list: &mut Vec<Record>, r: &Record| {
            if !list.contains(r) {
                list.push(r.clone());
            }
        };
        for q in &query.questions {
            if q.class() != CLASS_IN && q.class() != CLASS_ANY {
                continue;
            }
            let any = q.qtype == rtype::ANY;
            let mut asked = false;
            if dns::same_name(&q.name, &mine.ptr.name) && (any || q.qtype == rtype::PTR) && !known {
                push(&mut answers, &mine.ptr);
                for r in [&mine.srv, &mine.txt, &mine.a] {
                    push(&mut additionals, r);
                }
                asked = true;
            }
            if dns::same_name(&q.name, &mine.srv.name) {
                if any || q.qtype == rtype::SRV {
                    push(&mut answers, &mine.srv);
                    asked = true;
                }
                if any || q.qtype == rtype::TXT {
                    push(&mut answers, &mine.txt);
                    asked = true;
                }
                if asked {
                    push(&mut additionals, &mine.a);
                }
            }
            if dns::same_name(&q.name, &mine.a.name) && (any || q.qtype == rtype::A) {
                push(&mut answers, &mine.a);
                asked = true;
            }
            unicast |= asked && q.unicast_response();
        }
        if answers.is_empty() {
            return None;
        }
        additionals.retain(|r| !answers.contains(r));
        let mut message = Message {
            flags: RESPONSE,
            answers,
            additionals,
            ..Message::default()
        };
        if legacy {
            // §6.7: the querier's id and questions; no cache-flush bits.
            message.id = query.id;
            message.questions = query.questions.clone();
            for r in message
                .answers
                .iter_mut()
                .chain(message.additionals.iter_mut())
            {
                r.class &= !MDNS_CLASS_BIT;
            }
        }
        Some(Packet {
            to: if unicast {
                Dest::Unicast(from)
            } else {
                Dest::Group
            },
            message,
        })
    }
}

/// The box's IPv4 address from the device's whole config (the netstack's key `ipv4`,
/// `a.b.c.d/len`).
pub fn address_from_config(pairs: &[(String, String)]) -> Result<Ipv4Addr, String> {
    let value = pairs
        .iter()
        .find(|(k, _)| k == "ipv4")
        .map(|(_, v)| v)
        .ok_or_else(|| "config ipv4: required, the box's IPv4 address".to_owned())?;
    value
        .split('/')
        .next()
        .unwrap_or_default()
        .parse()
        .map_err(|_| format!("config ipv4={value:?}: expected an address"))
}

/// Whether an address heard is one a box could listen on: not unspecified, multicast or
/// broadcast.
pub fn usable(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(a) => !a.is_unspecified() && !a.is_multicast() && !a.is_broadcast(),
        IpAddr::V6(a) => !a.is_unspecified() && !a.is_multicast(),
    }
}
