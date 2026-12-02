//! The second consumer of links: the shared map, `bramble-state`'s [`Replica`].
//!
//! Channel 2, the store prefix `state/` (one record per entry: `state/` and the entry's key),
//! and the commands `put`, `delete`, `get`, `map` and `fill`. It hears, besides links,
//! messages and time, the members gossip tells, and writes other consumers ask for
//! ([`Note::Write`]; the object store's index). It tells the entries that changed after every
//! call that changed any, and every entry at boot ([`Note::Entries`]), and answers each asked
//! write with [`Note::Written`] behind the write's records, so the answer is heard only once
//! the write is durable.
//!
//! **Who takes part.** A node that does not count itself a member holds a replica that takes
//! no part: the replica ignores every peer, and this consumer refuses writes (`not a member`).
//! Such a node's map is empty, because nothing can be written to it. When it first counts
//! itself a member it writes its [node facts](bramble_facts) and takes part from then on.
//!
//! **Node facts.** Under its owned key `facts`, in the encoding of `bramble-facts`. Written
//! when the node counts itself a member and what the map holds under that key differs from
//! what it would write (so not again at every boot).

use bramble_facts::Facts;
use bramble_gossip::Time;
use bramble_membership::NodeId;
use bramble_state::{
    Change, Config, Entry, Error, Event, Input, MAX_ENTRIES, Output, Replica, Reply, Version, Wall,
};

use crate::consumer::{Consumer, Note, Request};
use crate::lines::event_line;
use crate::link::Channel;
use crate::text::{key_text, parse_key, parse_value, value_text};

/// The shared map's prefix in the state store.
pub(crate) const PREFIX: &[u8] = b"state/";

/// The shared map as a consumer: the replica, and whether this node counts itself a member.
pub(crate) struct State {
    replica: Replica,
    id: NodeId,
    member: bool,
    /// What this node says about itself.
    facts: Facts,
    /// Reads the box's wall clock, in ms since the Unix epoch: each write is dated by it.
    wall: fn() -> u64,
}

/// A write, as the replica's reply will report it: a command the owner gave, the node's facts,
/// or another consumer's write.
enum Asked {
    Put,
    Delete,
    Fill,
    Facts,
    Note { asker: Channel, request: u64 },
}

impl State {
    /// Boots the replica of node `id` from its records (keys without the prefix); `wall` reads
    /// the box's wall clock.
    pub(crate) fn boot(
        id: NodeId,
        records: Vec<(Vec<u8>, Vec<u8>)>,
        facts: Facts,
        wall: fn() -> u64,
        now: Time,
    ) -> Result<(State, Vec<Request>), Error> {
        let (replica, outputs) = Replica::boot(Config::default(), id, records, at(now))?;
        let state = State {
            wall,
            replica,
            id,
            member: false,
            facts,
        };
        let mut requests = state.carry(outputs, None);
        // The other consumers learn the whole map once; changes follow.
        let all: Vec<Entry> = state.replica.entries().cloned().collect();
        if !all.is_empty() {
            requests.push(Request::Tell(Note::Entries(all)));
        }
        Ok((state, requests))
    }

    /// The members, as this node's grant set now resolves them.
    fn members(&mut self, now: Time, members: Vec<NodeId>) -> Vec<Request> {
        let was = self.member;
        self.member = members.contains(&self.id);
        let outputs = self.replica.handle(at(now), Input::Members(members));
        let mut requests = self.carry(outputs, None);
        if self.member && !was {
            requests.extend(self.write_facts(now));
        }
        requests
    }

    /// Writes this node's facts if the map does not hold them already.
    fn write_facts(&mut self, now: Time) -> Vec<Request> {
        let key = bramble_facts::key(&self.id);
        let bytes = self.facts.encode();
        if self.replica.get(&key).and_then(Entry::value) == Some(bytes.as_slice()) {
            return Vec::new();
        }
        let outputs = self
            .replica
            .handle(at(now), self.write_input(vec![Change::put(key, bytes)]));
        self.carry(outputs, Some(Asked::Facts))
    }

    /// The replica, to read.
    #[cfg(test)]
    pub(crate) fn replica(&self) -> &Replica {
        &self.replica
    }

    /// A write of `changes`, dated by the box's wall clock now.
    fn write_input(&self, changes: Vec<Change>) -> Input {
        Input::Write {
            changes,
            wall: Wall::from_unix_millis((self.wall)()),
        }
    }

    fn write(&mut self, now: Time, changes: Vec<Change>, asked: Asked) -> Vec<Request> {
        if !self.member {
            return vec![match asked {
                Asked::Note { asker, request } => Request::Tell(Note::Written {
                    asker,
                    request,
                    written: false,
                }),
                asked => Request::Print(event_line(
                    "reply",
                    &[
                        ("command", asked.word().to_owned()),
                        ("refused", "not a member".to_owned()),
                    ],
                )),
            }];
        }
        let outputs = self.replica.handle(at(now), self.write_input(changes));
        self.carry(outputs, Some(asked))
    }

    /// The replica's outputs as requests, in order: stores and forgets, the reply (a line, or
    /// the answer to an asked write), sends, events; then the entries that changed, told. The
    /// event lines read the entries as they are after the call.
    fn carry(&self, outputs: Vec<Output>, asked: Option<Asked>) -> Vec<Request> {
        let mut requests = Vec::with_capacity(outputs.len() + 1);
        let mut changed = Vec::new();
        for output in outputs {
            requests.push(match output {
                Output::Store { key, bytes } => Request::Store { key, value: bytes },
                Output::Forget(key) => Request::Forget(key),
                Output::Send { peer, bytes } => Request::Send { peer, bytes },
                Output::Reply(reply) => match asked {
                    Some(Asked::Note { asker, request }) => Request::Tell(Note::Written {
                        asker,
                        request,
                        written: matches!(reply, Reply::Written(_)),
                    }),
                    _ => Request::Print(reply_line(asked.as_ref(), reply)),
                },
                Output::Event(Event::Changed(key)) => {
                    if let Some(entry) = self.replica.get(&key) {
                        changed.push(entry.clone());
                    }
                    Request::Print(self.changed_line(&key))
                }
                other => Request::Print(event_line("output", &[("text", format!("{other:?}"))])),
            });
        }
        if !changed.is_empty() {
            requests.push(Request::Tell(Note::Entries(changed)));
        }
        requests
    }

    fn changed_line(&self, key: &[u8]) -> String {
        let mut fields = vec![("key", key_text(key))];
        if let Some(entry) = self.replica.get(key) {
            fields.extend(version_fields(entry.version()));
            if entry.value().is_none() {
                fields.push(("deleted", "yes".to_owned()));
            }
        }
        event_line("changed", &fields)
    }

    fn get_line(&self, key: &[u8]) -> String {
        let mut fields = vec![("command", "get".to_owned()), ("key", key_text(key))];
        match self.replica.get(key) {
            None => fields.push(("absent", "yes".to_owned())),
            Some(entry) => {
                fields.extend(version_fields(entry.version()));
                match entry.value() {
                    Some(value) => fields.push(("value", value_text(value))),
                    None => fields.push(("deleted", "yes".to_owned())),
                }
            }
        }
        event_line("reply", &fields)
    }
}

impl Asked {
    fn word(&self) -> &'static str {
        match self {
            Asked::Put => "put",
            Asked::Delete => "delete",
            Asked::Fill => "fill",
            Asked::Facts => "facts",
            Asked::Note { .. } => "?",
        }
    }
}

impl Consumer for State {
    fn channel(&self) -> Channel {
        Channel::STATE
    }

    fn prefix(&self) -> &'static [u8] {
        PREFIX
    }

    fn words(&self) -> &'static [&'static str] {
        &["put", "delete", "get", "map", "fill"]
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
            Ok(Command::Get(key)) => vec![Request::Print(self.get_line(&key))],
            Ok(Command::Map) => vec![Request::Print(event_line(
                "reply",
                &[
                    ("command", "map".to_owned()),
                    ("digest", self.replica.digest().to_string()),
                    ("count", self.replica.len().to_string()),
                    ("member", if self.member { "yes" } else { "no" }.to_owned()),
                ],
            ))],
            Ok(Command::Put(key, value)) => {
                self.write(now, vec![Change::put(key, value)], Asked::Put)
            }
            Ok(Command::Delete(key)) => self.write(now, vec![Change::delete(key)], Asked::Delete),
            Ok(Command::Fill {
                prefix,
                from,
                count,
                value,
            }) => {
                let changes = (from..from.saturating_add(count))
                    .map(|n| {
                        let mut key = prefix.clone();
                        key.extend_from_slice(format!("{n:06}").as_bytes());
                        Change::put(key, value.clone())
                    })
                    .collect();
                self.write(now, changes, Asked::Fill)
            }
        }
    }

    fn link_up(&mut self, now: Time, peer: NodeId) -> Vec<Request> {
        let outputs = self.replica.handle(at(now), Input::PeerUp(peer));
        self.carry(outputs, None)
    }

    fn link_down(&mut self, now: Time, peer: NodeId) -> Vec<Request> {
        let outputs = self.replica.handle(at(now), Input::PeerDown(peer));
        self.carry(outputs, None)
    }

    fn message(&mut self, now: Time, peer: NodeId, bytes: Vec<u8>) -> Vec<Request> {
        let outputs = self.replica.handle(at(now), Input::Message { peer, bytes });
        self.carry(outputs, None)
    }

    /// The members, from gossip; and writes other consumers ask for, one change each.
    fn hear(&mut self, now: Time, note: &Note) -> Vec<Request> {
        match note {
            Note::Members(members) => self.members(now, members.clone()),
            Note::Write {
                asker,
                request,
                change,
            } => self.write(
                now,
                vec![change.clone()],
                Asked::Note {
                    asker: *asker,
                    request: *request,
                },
            ),
            _ => Vec::new(),
        }
    }

    fn tick(&mut self, now: Time) -> Vec<Request> {
        let outputs = self.replica.handle(at(now), Input::Tick);
        self.carry(outputs, None)
    }

    fn next_deadline(&self) -> Option<Time> {
        self.replica
            .next_deadline()
            .map(|t| Time::from_millis(t.as_millis()))
    }
}

/// The node's clock, as the replica counts time (both are milliseconds from the same origin).
fn at(now: Time) -> bramble_state::Time {
    bramble_state::Time::from_millis(now.as_millis())
}

fn version_fields(version: Version) -> [(&'static str, String); 2] {
    [
        ("version", version.counter().to_string()),
        ("writer", version.writer().to_string()),
    ]
}

fn reply_line(asked: Option<&Asked>, reply: Reply) -> String {
    let word = asked.map_or("?", Asked::word).to_owned();
    match reply {
        Reply::Written(versions) => {
            let mut fields = vec![("command", word)];
            match versions.as_slice() {
                [one] => fields.extend(version_fields(*one)),
                many => {
                    fields.push(("keys", many.len().to_string()));
                    if let (Some(first), Some(last)) = (many.first(), many.last()) {
                        fields.push(("first", first.counter().to_string()));
                        fields.push(("last", last.counter().to_string()));
                    }
                }
            }
            event_line("reply", &fields)
        }
        Reply::Refused(e) => event_line("reply", &[("command", word), ("refused", refusal(&e))]),
        other => event_line(
            "reply",
            &[("command", word), ("text", format!("{other:?}"))],
        ),
    }
}

fn refusal(e: &Error) -> String {
    e.to_string()
}

/// A command of the shared map, as typed.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    Put(Vec<u8>, Vec<u8>),
    Delete(Vec<u8>),
    Get(Vec<u8>),
    Map,
    Fill {
        prefix: Vec<u8>,
        from: u32,
        count: u32,
        value: Vec<u8>,
    },
}

/// The most keys one `fill` writes: as many as a map holds.
const MAX_FILL: u32 = MAX_ENTRIES as u32;

fn parse(words: &[&str]) -> Result<Command, String> {
    let key = |text: &str| parse_key(text).map_err(|e| format!("the key: {e}"));
    let value = |text: &str| parse_value(text).map_err(|e| format!("the value: {e}"));
    let number = |text: &str| {
        text.parse::<u32>()
            .map_err(|_| format!("{text}: not a number"))
    };
    match words {
        ["put", k, v] => Ok(Command::Put(key(k)?, value(v)?)),
        ["delete", k] => Ok(Command::Delete(key(k)?)),
        ["get", k] => Ok(Command::Get(key(k)?)),
        ["map"] => Ok(Command::Map),
        ["fill", prefix, from, count, v] => {
            let count = number(count)?;
            if count == 0 || count > MAX_FILL {
                return Err(format!("fill: from 1 to {MAX_FILL} keys"));
            }
            Ok(Command::Fill {
                prefix: value(prefix)?,
                from: number(from)?,
                count,
                value: value(v)?,
            })
        }
        [word, ..] => Err(format!("{word}: expected {}", usage(word))),
        [] => Err("empty line".to_owned()),
    }
}

fn usage(word: &str) -> &'static str {
    match word {
        "put" => "`put <key> <value>`",
        "delete" => "`delete <key>`",
        "get" => "`get <key>`",
        "map" => "`map`",
        _ => "`fill <prefix> <from> <count> <value>`",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        assert_eq!(
            parse(&["put", "site/mode", "eco"]),
            Ok(Command::Put(b"site/mode".to_vec(), b"eco".to_vec()))
        );
        assert_eq!(
            parse(&["put", "a", "\"\""]),
            Ok(Command::Put(b"a".to_vec(), Vec::new()))
        );
        assert_eq!(parse(&["map"]), Ok(Command::Map));
        assert_eq!(
            parse(&["fill", "obj/", "0", "3", "x"]),
            Ok(Command::Fill {
                prefix: b"obj/".to_vec(),
                from: 0,
                count: 3,
                value: b"x".to_vec()
            })
        );
        for bad in [
            &["put", "a"][..],
            &["put", "%61", "b"],
            &["delete"],
            &["get", "a", "b"],
            &["map", "x"],
            &["fill", "a", "0", "0", "x"],
            &["fill", "a", "x", "1", "x"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
