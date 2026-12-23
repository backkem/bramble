//! The edge's leases (decision 0078, section 1): a table of one machine per lease, each of the
//! kind its text names, kept between requests while its text is unchanged. What it decides is
//! here, sans-IO; the glue reads the text from the disk `leases`, makes the asks and the requests,
//! and gives back the answers. It knows no kind: the kinds it can make are given to it.

use std::collections::BTreeMap;
use std::net::IpAddr;

use bramble_http_wire::{self as wire, Scheme, Target};
use bramble_out_rules::{
    Answered, Ask, AskTo, EDGE_FIELD, EDGE_WORDS_FIELD, EdgeRefusal, LeaseKind, LeaseRefusal,
    LeaseText, LeaseUse, Leased, MAX_ASK_WAIT, Refusal, Step,
};

/// The kinds of lease an edge can make, by a lease's text: the kind's machine, or the words of
/// why not (a kind it does not know, settings the kind refuses).
pub type Kinds = fn(&LeaseText) -> Result<Box<dyn LeaseKind>, String>;

/// Which machine an [`Ask`] came from: its answer goes to that machine alone, and is dropped if
/// the lease's text has changed since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    name: String,
    generation: u64,
}

/// What to do for a request that needs a lease.
#[derive(Debug)]
#[non_exhaustive]
pub enum Next {
    /// Make the request with these fields (the lease's value put on in its field, any field of
    /// that name the node sent left out); with `renew`, also make that ask meanwhile. `ticket`
    /// names the machine, for [`Leases::refused_at_use`].
    Use {
        /// The request's fields.
        fields: Vec<(String, Vec<u8>)>,
        /// The value put on, which an answer must not carry.
        leased: Leased,
        /// An ask to make meanwhile.
        renew: Option<(Ticket, Ask)>,
        /// The machine.
        ticket: Ticket,
    },
    /// Make this ask, give its answer to [`Leases::answered`], then ask again.
    Ask(Ticket, Ask),
    /// Another request's ask is outstanding: ask again once it is answered, or at `until_ms`.
    Pending {
        /// The wall clock's milliseconds by which to ask again.
        until_ms: u64,
    },
    /// Answer the node with this refusal ([`refusal`](crate::refusal) or [`lease_refusal`]).
    Refuse(Vec<u8>),
}

struct Held {
    /// The lease's text as read, to see whether it changed; overwritten when dropped.
    text: Vec<u8>,
    generation: u64,
    machine: Box<dyn LeaseKind>,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.text.fill(0);
        std::hint::black_box(&self.text);
    }
}

/// Bytes overwritten when they are dropped (best effort): a lease's text as read at a request.
struct Wiped(Vec<u8>);

impl Drop for Wiped {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

/// The edge's leases, by name.
pub struct Leases {
    kinds: Kinds,
    held: BTreeMap<String, Held>,
    generations: u64,
}

impl Leases {
    /// No lease held yet; machines made by `kinds`.
    pub fn new(kinds: Kinds) -> Leases {
        Leases {
            kinds,
            held: BTreeMap::new(),
            generations: 0,
        }
    }

    /// What to do at `now_ms` for a request to `url` with `fields` that needs `lease`, whose text
    /// on the disk was just read as `text` (`Ok(None)`: none; `Err(NoSecretsHere)`: this host
    /// keeps no leases). `random`: 16 fresh random bytes.
    pub fn next(
        &mut self,
        url: &Target,
        fields: &[(String, Vec<u8>)],
        lease: &LeaseUse,
        text: Result<Option<Vec<u8>>, Refusal>,
        now_ms: u64,
        random: [u8; 16],
    ) -> Next {
        let refuse = |why: EdgeRefusal| Next::Refuse(crate::refusal(why));
        if url.scheme != Scheme::Https {
            return refuse(EdgeRefusal::NotHttps);
        }
        let name = lease.name();
        // The text as read, overwritten when it is dropped: kept only when it is new.
        let mut text = Wiped(match text {
            Ok(Some(t)) => t,
            Ok(None) | Err(Refusal::NoSecretsHere) => {
                self.held.remove(name);
                return refuse(EdgeRefusal::NoLease);
            }
            Err(_) => return refuse(EdgeRefusal::LeaseUnreadable),
        });
        if self.held.get(name).is_none_or(|h| h.text != text.0) {
            self.held.remove(name);
            let made = LeaseText::decode(&text.0)
                .map_err(|e| e.to_string())
                .and_then(|t| (self.kinds)(&t));
            let machine = match made {
                Ok(m) => m,
                Err(words) => {
                    return Next::Refuse(lease_refusal(
                        &LeaseRefusal {
                            why: EdgeRefusal::LeaseUnreadable,
                            words: format!("the lease {name} cannot be read: {words}"),
                            until_ms: None,
                        },
                        now_ms,
                    ));
                }
            };
            self.generations = self.generations.saturating_add(1);
            self.held.insert(
                name.to_owned(),
                Held {
                    text: std::mem::take(&mut text.0),
                    generation: self.generations,
                    machine,
                },
            );
        }
        let Some(held) = self.held.get_mut(name) else {
            return refuse(EdgeRefusal::NoLease);
        };
        let ticket = Ticket {
            name: name.to_owned(),
            generation: held.generation,
        };
        let (host, port) = held.machine.for_host();
        if !host.eq_ignore_ascii_case(&url.host()) || port != url.port() {
            return refuse(EdgeRefusal::NotForHost);
        }
        match held.machine.step(now_ms, random) {
            Step::Use { leased, renew } => {
                if leased.header != lease.header() {
                    return refuse(EdgeRefusal::NotForField);
                }
                if leased.until_ms <= now_ms || !wire::valid_field_value(&leased.value) {
                    return Next::Refuse(lease_refusal(
                        &LeaseRefusal {
                            why: EdgeRefusal::LeaseRefused,
                            words: format!("the lease {name} gave a value that cannot go on"),
                            until_ms: None,
                        },
                        now_ms,
                    ));
                }
                let renew = match renew {
                    Some(ask) if ask_target(&ask).is_some() => Some((ticket.clone(), ask)),
                    Some(_) => {
                        held.machine.answered(now_ms, None);
                        None
                    }
                    None => None,
                };
                let mut fields: Vec<(String, Vec<u8>)> = fields
                    .iter()
                    .filter(|(n, _)| !n.eq_ignore_ascii_case(&leased.header))
                    .cloned()
                    .collect();
                fields.push((leased.header.clone(), leased.value.clone()));
                Next::Use {
                    fields,
                    leased,
                    renew,
                    ticket,
                }
            }
            Step::Ask(ask) if ask_target(&ask).is_some() => Next::Ask(ticket, ask),
            Step::Ask(_) => {
                held.machine.answered(now_ms, None);
                Next::Refuse(lease_refusal(
                    &LeaseRefusal {
                        why: EdgeRefusal::LeaseRefused,
                        words: format!("the lease {name} asked for what it may not"),
                        until_ms: None,
                    },
                    now_ms,
                ))
            }
            Step::Pending { until_ms } => Next::Pending {
                until_ms: until_ms.clamp(now_ms, now_ms.saturating_add(MAX_ASK_WAIT)),
            },
            Step::Refused(r) => Next::Refuse(lease_refusal(&r, now_ms)),
            _ => refuse(EdgeRefusal::LeaseRefused),
        }
    }

    /// The answer to the ask `ticket` names, at `now_ms`; `None`: none. Dropped if the lease's
    /// text changed since the ask.
    pub fn answered(&mut self, ticket: &Ticket, now_ms: u64, answer: Option<&Answered<'_>>) {
        if let Some(held) = self.held.get_mut(&ticket.name)
            && held.generation == ticket.generation
        {
            held.machine.answered(now_ms, answer);
        }
    }

    /// The request's server refused `value`, which the machine `ticket` names gave (`401`), at
    /// `now_ms`: the machine drops it if it still holds it.
    pub fn refused_at_use(&mut self, ticket: &Ticket, now_ms: u64, value: &[u8]) {
        if let Some(held) = self.held.get_mut(&ticket.name)
            && held.generation == ticket.generation
        {
            held.machine.refused_at_use(now_ms, value);
        }
    }
}

/// Where an ask goes, if it is one the edge makes: to the world, an `https:` URL; to a device, an
/// `http:` URL whose host is that device's address on the system segment; a method of upper-case
/// letters; a wait of 1 ms to [`MAX_ASK_WAIT`]. A kind's ask that is not is never made.
pub fn ask_target(ask: &Ask) -> Option<Target> {
    let method = !ask.method.is_empty()
        && ask.method.len() <= 16
        && ask.method.bytes().all(|b| b.is_ascii_uppercase());
    if !method || !(1..=MAX_ASK_WAIT).contains(&ask.wait_ms) {
        return None;
    }
    let target = Target::parse(&ask.url).ok()?;
    let fine = match ask.to {
        AskTo::World => target.scheme == Scheme::Https,
        AskTo::Device(a) => {
            a.is_link_local()
                && target.scheme == Scheme::Http
                && target.host().parse::<IpAddr>().ok() == Some(IpAddr::V4(a))
        }
        _ => false,
    };
    fine.then_some(target)
}

/// The edge's refusal for a lease: `bramble-edge: <word>`, the kind's words in
/// `bramble-edge-words` (at most 200 bytes, printable ASCII), and `retry-after` in whole seconds
/// when the refusal says until when; no body.
pub fn lease_refusal(why: &LeaseRefusal, now_ms: u64) -> Vec<u8> {
    let word = match why.why {
        w @ (EdgeRefusal::NoLease
        | EdgeRefusal::LeaseRefused
        | EdgeRefusal::LeaseUnanswered
        | EdgeRefusal::LeaseUnreadable) => w,
        _ => EdgeRefusal::LeaseRefused,
    };
    let mut fields = vec![(EDGE_FIELD.to_owned(), word.word().as_bytes().to_vec())];
    let words: String = why
        .words
        .chars()
        .filter(|c| matches!(c, ' '..='~'))
        .take(200)
        .collect();
    if !words.trim().is_empty() {
        fields.push((
            EDGE_WORDS_FIELD.to_owned(),
            words.trim().as_bytes().to_vec(),
        ));
    }
    if let Some(until) = why.until_ms.filter(|u| *u > now_ms) {
        let seconds = (until - now_ms).div_ceil(1_000).max(1);
        fields.push(("retry-after".to_owned(), seconds.to_string().into_bytes()));
    }
    wire::answer_head(word.status(), &fields, 0)
}

/// What an answer to a request a lease's value went on must not carry: the value's last word
/// (the token of `Bearer <token>`) when it is 16 bytes or more, else the whole value.
pub fn lease_echo(value: &[u8]) -> &[u8] {
    match value.rsplit(|b| *b == b' ').next() {
        Some(last) if last.len() >= 16 => last,
        _ => value,
    }
}

#[cfg(test)]
mod tests;
