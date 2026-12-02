//! A site's front (decisions 0023 and 0030): the device on a site's LAN that visitors reach. It
//! holds the site's service address and MAC, answers the apps' LAN names (`<name>.local`) by
//! Multicast DNS with that address, and passes each TCP connection, unread, to its own box's
//! layer 7 router.
//!
//! ```text
//!  visitor ── noticeboard.local? (mDNS, 224.0.0.251:5353) ──▶ front: 10.0.0.250 is-at 02:…
//!  visitor ── TCP to 10.0.0.250:80 ──▶ front ── TCP, bytes as they come ──▶ its box's router
//! ```
//!
//! A box's fabric creates the front while the box holds its site's front, and removes it when
//! the box stops holding it; the front knows nothing of the mesh. It is composed with wasmnet's
//! netstack, which takes its address and MAC from the device's config (`ipv4`, `mac`).
//!
//! # Config (`wasi:config`)
//!
//! | key | value | default |
//! |---|---|---|
//! | `ipv4` | the device's address and prefix length (the netstack's key): the service address | required |
//! | `app.bramble-front.relay` | where each connection goes: the box's layer 7 router, `ip:port` | required |
//! | `app.bramble-front.listen` | the TCP port visitors connect to | `80` |
//! | `app.bramble-front.names` | the LAN names to answer, one DNS label each, separated by commas | none |
//!
//! # The responder (RFC 6762), for several names
//!
//! Each name is claimed on its own, as wasmnet's `mdns-responder` claims its one name: three
//! probes 250 ms apart (the first asking for a unicast answer), after a delay of 0 to 249 ms
//! derived from the name (FNV-1a), then two announcements a second apart. It answers from the end
//! of its probes on. Another host's answer for a name it claims, with an address record other than
//! its own, is a **conflict**: it picks the next name (`noticeboard-2`, `-3`, …) and probes again
//! at once. A record exactly its own is no conflict, so two fronts of one site that hold the
//! front at once for a moment (the old and the new) do not rename each other. Another host's
//! probe for a name it is probing is settled by §8.2's tiebreak. A question for a name it holds
//! (`A`, `AAAA` or `ANY`, class `IN`) is answered at once: a one-shot querier (a source port other
//! than 5353, §6.7) by unicast, with its id and question and a TTL of at most 10 s (and for `AAAA`
//! an answer of no records: the name has no IPv6 address); a question with the QU bit by unicast;
//! otherwise by multicast. Known answers with at least half their TTL left are left out. IPv4
//! only.
//!
//! # Events (`wasmnet:link/log`, the device's journal)
//!
//! `front-listening {address, relay, names}`, `front-probing {asked, name}`, `front-named {asked,
//! name, address}` (the name is held: its first announcement), `front-conflict {asked, name,
//! from}`, `front-renamed {asked, from, to}`, `front-probe-lost {asked, name, from}`,
//! `front-answered {name, to, mode}`, `front-relay-failed {from, reason}`, `front-error
//! {reason}`. The box's fabric follows `front-named` to tell its node which name each LAN name
//! is held as.

#![deny(unsafe_code)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use wasmnet_wire::dns::{self, CLASS_IN, MDNS_CLASS_BIT, MDNS_PORT, Message, RData, Record, rtype};

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;

/// The app's name: its config prefix (`app.bramble-front.`) and its export (`app-bramble-front`).
pub const APP: &str = "bramble-front";
/// The TCP port visitors connect to when the config does not say.
pub const DEFAULT_LISTEN: u16 = 80;
/// The most names one front answers.
pub const MAX_NAMES: usize = 64;
/// The longest name, in bytes: a DNS label.
pub const MAX_NAME: usize = 63;
/// The TTL of the address records, in seconds (RFC 6762 §10: 120 s for host records).
pub const TTL: u32 = 120;
/// §6.7: a one-shot querier's answer carries a TTL of at most 10 s.
pub const LEGACY_TTL: u32 = 10;
/// §8.1: three probes, 250 ms apart.
pub const PROBES: u32 = 3;
/// The time between two probes, in ns.
pub const PROBE_INTERVAL_NS: u64 = 250_000_000;
/// §8.3: two announcements, one second apart.
pub const ANNOUNCEMENTS: u32 = 2;
/// The time between two announcements, in ns.
pub const ANNOUNCE_INTERVAL_NS: u64 = 1_000_000_000;
/// §8.2: the loser of a tiebreak probes again one second later.
pub const TIEBREAK_DEFER_NS: u64 = 1_000_000_000;
const MS: u64 = 1_000_000;

/// What the front is told by its config.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The service address: the device's own.
    pub address: Ipv4Addr,
    /// The TCP port visitors connect to.
    pub listen: u16,
    /// Where each connection goes.
    pub relay: SocketAddr,
    /// The LAN names to answer, in the order given, each once.
    pub names: Vec<String>,
}

/// Whether `name` is a LAN name: a DNS label in lower case.
pub fn is_name(name: &str) -> bool {
    let b = name.as_bytes();
    let ok = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    !b.is_empty()
        && b.len() <= MAX_NAME
        && b.iter().all(|c| ok(c) || *c == b'-')
        && b.first().is_some_and(ok)
        && b.last().is_some_and(ok)
}

impl Settings {
    /// The settings from the device's whole config. Fails, naming the key, for a key of this
    /// app it does not know or a value it cannot use.
    pub fn from_config(pairs: Vec<(String, String)>) -> Result<Settings, String> {
        let prefix = format!("app.{APP}.");
        let mut address = None;
        let mut listen = DEFAULT_LISTEN;
        let mut relay = None;
        let mut names: Vec<String> = Vec::new();
        for (key, value) in pairs {
            if key == "ipv4" {
                let a = value.split('/').next().unwrap_or_default();
                address = Some(
                    a.parse::<Ipv4Addr>()
                        .map_err(|_| format!("config ipv4={value:?}: expected an address"))?,
                );
                continue;
            }
            let Some(key) = key.strip_prefix(&prefix) else {
                continue;
            };
            match key {
                "relay" => {
                    relay = Some(value.parse::<SocketAddr>().map_err(|_| {
                        format!("config {prefix}relay={value:?}: expected ip:port")
                    })?);
                }
                "listen" => {
                    listen = value.parse().ok().filter(|p| *p > 0).ok_or_else(|| {
                        format!("config {prefix}listen={value:?}: expected a port")
                    })?;
                }
                "names" => {
                    for name in value.split(',').filter(|n| !n.is_empty()) {
                        if !is_name(name) {
                            return Err(format!(
                                "config {prefix}names: {name:?} is not a DNS label in lower case"
                            ));
                        }
                        if !names.iter().any(|n| n == name) {
                            names.push(name.to_owned());
                        }
                    }
                    if names.len() > MAX_NAMES {
                        return Err(format!("config {prefix}names: at most {MAX_NAMES}"));
                    }
                }
                other => return Err(format!("config {prefix}{other}: not a key of {APP}")),
            }
        }
        Ok(Settings {
            address: address.ok_or("config ipv4: required (the service address)")?,
            listen,
            relay: relay.ok_or_else(|| format!("config {prefix}relay: required"))?,
            names,
        })
    }
}

/// Where a packet goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dest {
    /// To the mDNS group, 224.0.0.251:5353.
    Group,
    /// To one querier.
    Unicast(SocketAddr),
}

/// One packet to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    /// Where it goes.
    pub to: Dest,
    /// What it says.
    pub message: Message,
}

/// One journal event: its kind and fields.
pub type Note = (&'static str, Vec<(String, String)>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Probe `n` (from 0) goes out at `at`.
    Probing { n: u32, at: u64 },
    /// Announcement `n` goes out at `at`; the name is answered.
    Announcing { n: u32, at: u64 },
    /// Announced: the name is answered.
    Ready,
}

/// One LAN name the front claims.
#[derive(Clone, Debug)]
struct Claim {
    /// The name it was asked to claim, a label.
    asked: String,
    /// The name it claims now: `<asked>.local`, or `<asked>-<n>.local` after conflicts.
    name: String,
    renames: u32,
    state: State,
}

impl Claim {
    fn answering(&self) -> bool {
        !matches!(self.state, State::Probing { .. })
    }
}

/// FNV-1a of a name: the probe delay's stand-in for randomness, so the timeline does not move
/// with the seed.
fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

fn kv(k: &str, v: impl ToString) -> (String, String) {
    (k.to_owned(), v.to_string())
}

/// A record's place in §8.2's order: class without the cache-flush bit, type, rdata's bytes.
fn order_key(r: &Record) -> (u16, u16, Vec<u8>) {
    (r.class & !MDNS_CLASS_BIT, r.rtype, r.data.wire_bytes())
}

/// The responder of one front: several names, one address. Every input carries the time;
/// nothing reads a clock.
#[derive(Clone, Debug)]
pub struct Responder {
    address: Ipv4Addr,
    claims: Vec<Claim>,
}

impl Responder {
    /// A responder for `names` with `address`, starting at `start` (virtual ns).
    pub fn new(address: Ipv4Addr, names: &[String], start: u64) -> Self {
        let claims = names
            .iter()
            .map(|asked| {
                let name = format!("{asked}.local");
                let at = start.saturating_add((fnv(&name) % 250).saturating_mul(MS));
                Claim {
                    asked: asked.clone(),
                    name,
                    renames: 0,
                    state: State::Probing { n: 0, at },
                }
            })
            .collect();
        Self { address, claims }
    }

    /// Every name asked for, the name it is claimed as now, and whether it is answered.
    pub fn names(&self) -> Vec<(&str, &str, bool)> {
        self.claims
            .iter()
            .map(|c| (c.asked.as_str(), c.name.as_str(), c.answering()))
            .collect()
    }

    /// When [`tick`](Self::tick) must run next.
    pub fn next_deadline(&self) -> Option<u64> {
        self.claims
            .iter()
            .filter_map(|c| match c.state {
                State::Probing { at, .. } | State::Announcing { at, .. } => Some(at),
                State::Ready => None,
            })
            .min()
    }

    fn record(&self, name: &str, ttl: u32, flush: bool) -> Record {
        Record {
            name: name.to_owned(),
            rtype: rtype::A,
            class: if flush {
                CLASS_IN | MDNS_CLASS_BIT
            } else {
                CLASS_IN
            },
            ttl,
            data: RData::A(self.address),
        }
    }

    /// Runs the timers at `now`.
    pub fn tick(&mut self, now: u64) -> (Vec<Packet>, Vec<Note>) {
        let mut out = Vec::new();
        let mut notes = Vec::new();
        for i in 0..self.claims.len() {
            let Some(claim) = self.claims.get(i).cloned() else {
                continue;
            };
            let state = match claim.state {
                State::Probing { n, at } if at <= now => {
                    if n == 0 {
                        notes.push((
                            "front-probing",
                            vec![kv("asked", &claim.asked), kv("name", &claim.name)],
                        ));
                    }
                    let mut q = Message::query(0, &claim.name, rtype::ANY);
                    q.flags = 0;
                    if n == 0
                        && let Some(first) = q.questions.first_mut()
                    {
                        first.qclass |= MDNS_CLASS_BIT;
                    }
                    q.authorities = vec![self.record(&claim.name, TTL, false)];
                    out.push(Packet {
                        to: Dest::Group,
                        message: q,
                    });
                    if n + 1 < PROBES {
                        State::Probing {
                            n: n + 1,
                            at: now.saturating_add(PROBE_INTERVAL_NS),
                        }
                    } else {
                        // §8.3: the first announcement 250 ms after the last probe.
                        State::Announcing {
                            n: 0,
                            at: now.saturating_add(PROBE_INTERVAL_NS),
                        }
                    }
                }
                State::Announcing { n, at } if at <= now => {
                    let r = Message {
                        flags: 0x8400,
                        answers: vec![self.record(&claim.name, TTL, true)],
                        ..Message::default()
                    };
                    out.push(Packet {
                        to: Dest::Group,
                        message: r,
                    });
                    if n == 0 {
                        notes.push((
                            "front-named",
                            vec![
                                kv("asked", &claim.asked),
                                kv("name", &claim.name),
                                kv("address", self.address),
                            ],
                        ));
                    }
                    if n + 1 < ANNOUNCEMENTS {
                        State::Announcing {
                            n: n + 1,
                            at: now.saturating_add(ANNOUNCE_INTERVAL_NS),
                        }
                    } else {
                        State::Ready
                    }
                }
                other => other,
            };
            if let Some(c) = self.claims.get_mut(i) {
                c.state = state;
            }
        }
        (out, notes)
    }

    /// Handles one datagram that came at `now` from `from` to port 5353.
    pub fn on_packet(
        &mut self,
        now: u64,
        from: SocketAddr,
        payload: &[u8],
    ) -> (Vec<Packet>, Vec<Note>) {
        let mut out = Vec::new();
        let mut notes = Vec::new();
        let Ok(m) = Message::parse(payload) else {
            return (out, notes);
        };
        if m.opcode() != 0 {
            return (out, notes);
        }
        for i in 0..self.claims.len() {
            let Some(claim) = self.claims.get(i).cloned() else {
                continue;
            };
            if m.is_response() {
                let mine = self.record(&claim.name, 0, false);
                let conflicting = m.answers.iter().chain(&m.additionals).any(|r| {
                    dns::same_name(&r.name, &claim.name)
                        && (r.rtype == rtype::A || r.rtype == rtype::AAAA)
                        && !(r.rtype == rtype::A && r.data == mine.data)
                });
                if conflicting {
                    self.conflict(i, now, from, &mut notes);
                }
                continue;
            }
            match claim.state {
                State::Probing { .. } => self.tiebreak(i, now, from, &m, &mut notes),
                _ => {
                    if let Some(p) = self.answer(&claim, from, &m, &mut notes) {
                        out.push(p);
                    }
                }
            }
        }
        (out, notes)
    }

    /// §9: another host holds the claim's name. The next name, probed at once.
    fn conflict(&mut self, i: usize, now: u64, from: SocketAddr, notes: &mut Vec<Note>) {
        let Some(c) = self.claims.get_mut(i) else {
            return;
        };
        notes.push((
            "front-conflict",
            vec![
                kv("asked", &c.asked),
                kv("name", &c.name),
                kv("from", from.ip()),
            ],
        ));
        c.renames = c.renames.saturating_add(1);
        let to = format!("{}-{}.local", c.asked, c.renames.saturating_add(1));
        let old = std::mem::replace(&mut c.name, to);
        notes.push((
            "front-renamed",
            vec![kv("asked", &c.asked), kv("from", old), kv("to", &c.name)],
        ));
        c.state = State::Probing { n: 0, at: now };
    }

    /// §8.2: a query while probing that holds records for the claim's name in its authority
    /// section is another host's probe. Ours earlier in the order: we lost, and probe again in a
    /// second. Equal (another front of the same site) or later: we go on.
    fn tiebreak(
        &mut self,
        i: usize,
        now: u64,
        from: SocketAddr,
        m: &Message,
        notes: &mut Vec<Note>,
    ) {
        let Some(claim) = self.claims.get(i) else {
            return;
        };
        let for_us = m
            .questions
            .iter()
            .any(|q| dns::same_name(&q.name, &claim.name));
        let mut theirs: Vec<(u16, u16, Vec<u8>)> = m
            .authorities
            .iter()
            .filter(|r| dns::same_name(&r.name, &claim.name))
            .map(order_key)
            .collect();
        if !for_us || theirs.is_empty() {
            return;
        }
        theirs.sort();
        let mine = vec![order_key(&self.record(&claim.name, TTL, false))];
        if mine < theirs {
            notes.push((
                "front-probe-lost",
                vec![
                    kv("asked", &claim.asked),
                    kv("name", &claim.name),
                    kv("from", from.ip()),
                ],
            ));
            if let Some(c) = self.claims.get_mut(i) {
                c.state = State::Probing {
                    n: 0,
                    at: now.saturating_add(TIEBREAK_DEFER_NS),
                };
            }
        }
    }

    /// The answer to a query `m` from `from` for the claim's name, if it asks for it.
    fn answer(
        &self,
        claim: &Claim,
        from: SocketAddr,
        m: &Message,
        notes: &mut Vec<Note>,
    ) -> Option<Packet> {
        let asked: Vec<&dns::Question> = m
            .questions
            .iter()
            .filter(|q| dns::same_name(&q.name, &claim.name))
            .filter(|q| q.class() == CLASS_IN || q.class() == 255)
            .collect();
        if asked.is_empty() {
            return None;
        }
        let wants_a = asked
            .iter()
            .any(|q| q.qtype == rtype::A || q.qtype == rtype::ANY);
        let wants_aaaa = asked.iter().any(|q| q.qtype == rtype::AAAA);
        if !wants_a && !wants_aaaa {
            return None;
        }
        let legacy = from.port() != MDNS_PORT;
        let ttl = if legacy { TTL.min(LEGACY_TTL) } else { TTL };
        let mut answers = Vec::new();
        if wants_a {
            let r = self.record(&claim.name, ttl, !legacy);
            // Known-answer suppression (§7.1).
            let known = m.answers.iter().any(|k| {
                dns::same_name(&k.name, &claim.name) && k.data == r.data && k.ttl >= TTL / 2
            });
            if !known {
                answers.push(r);
            }
        }
        // A one-shot querier waits for an answer to each of its questions: an `AAAA` of no
        // records says the name has no IPv6 address. An mDNS querier gets nothing for it.
        if answers.is_empty() && !(legacy && wants_aaaa) {
            return None;
        }
        let mut r = Message {
            flags: 0x8400,
            answers,
            ..Message::default()
        };
        let (to, mode) = if legacy {
            r.id = m.id;
            r.questions = asked.iter().map(|q| (*q).clone()).collect();
            for q in &mut r.questions {
                q.qclass &= !MDNS_CLASS_BIT;
            }
            (Dest::Unicast(from), "legacy-unicast")
        } else if asked.iter().any(|q| q.unicast_response()) {
            (Dest::Unicast(from), "unicast")
        } else {
            (Dest::Group, "multicast")
        };
        notes.push((
            "front-answered",
            vec![kv("name", &claim.name), kv("to", from), kv("mode", mode)],
        ));
        Some(Packet { to, message: r })
    }
}

/// The address of the mDNS group, as a socket address.
pub fn group() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(dns::MDNS_V4), MDNS_PORT)
}

#[cfg(test)]
mod tests;
