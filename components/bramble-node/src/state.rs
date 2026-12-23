//! The second consumer of links: the shared map, `bramble-state`'s [`Replica`].
//!
//! Channel 2, the store prefix `state/` (one record per entry: `state/` and the entry's key),
//! and the commands `put`, `delete`, `get`, `map`, `fill` and `name`. It hears, besides links,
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
//!
//! **The box's name** (decision 0093) is one of its facts, and the one that may change while the
//! node runs: `name <text>` states it (the text as a value's, a space as `%20`), `name ""` states
//! none, `name` answers it. A node that boots with no name in its config states the one its own
//! record in the map holds, so the map is where the name is kept. Whenever a box's name is
//! another than before, this node says so in a line: `named node=<id> name=<text>`, the text as it
//! is typed, so `""` for a box that has none now. The names are read for these lines alone.

use std::collections::BTreeMap;

use bramble_facts::{Facts, Name};
use bramble_gossip::Time;
use bramble_keys::NodeId;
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
    /// The name each box's facts in the map state, for the boxes that state one: what the
    /// `named` lines are told apart by.
    names: BTreeMap<NodeId, Name>,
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
        mut facts: Facts,
        wall: fn() -> u64,
        now: Time,
    ) -> Result<(State, Vec<Request>), Error> {
        let (replica, outputs) = Replica::boot(Config::default(), id, records, at(now))?;
        let all: Vec<Entry> = replica.entries().cloned().collect();
        let names: BTreeMap<NodeId, Name> = all
            .iter()
            .filter_map(|e| Some((bramble_facts::owner_of(e.key())?, stated_name(e)?)))
            .collect();
        if facts.name().is_none() {
            facts = facts.with_name(names.get(&id).cloned());
        }
        let mut state = State {
            wall,
            replica,
            id,
            member: false,
            facts,
            names,
        };
        let mut requests = state.carry(outputs, None);
        // The other consumers learn the whole map once; changes follow.
        if !all.is_empty() {
            requests.push(Request::Tell(Note::Entries(all)));
        }
        Ok((state, requests))
    }

    /// The members, as the access core now counts them.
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
    fn carry(&mut self, outputs: Vec<Output>, asked: Option<Asked>) -> Vec<Request> {
        let mut requests = Vec::with_capacity(outputs.len() + 1);
        let mut changed = Vec::new();
        for output in outputs {
            let request = match output {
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
                    requests.push(Request::Print(self.changed_line(&key)));
                    let Some(entry) = self.replica.get(&key).cloned() else {
                        continue;
                    };
                    let named = self.renamed(&entry);
                    changed.push(entry);
                    match named {
                        Some(line) => Request::Print(line),
                        None => continue,
                    }
                }
                other => Request::Print(event_line("output", &[("text", format!("{other:?}"))])),
            };
            requests.push(request);
        }
        if !changed.is_empty() {
            requests.push(Request::Tell(Note::Entries(changed)));
        }
        requests
    }

    /// The `named` line, if `entry` is a box's facts and they state another name than before.
    fn renamed(&mut self, entry: &Entry) -> Option<String> {
        let node = bramble_facts::owner_of(entry.key())?;
        let now = stated_name(entry);
        if self.names.get(&node) == now.as_ref() {
            return None;
        }
        let text = name_text(now.as_ref());
        match now {
            Some(name) => self.names.insert(node, name),
            None => self.names.remove(&node),
        };
        Some(event_line(
            "named",
            &[("node", node.to_string()), ("name", text)],
        ))
    }

    /// `name`: states `to`, or none; then, or asked nothing, says the name the box states.
    fn name(&mut self, now: Time, to: Option<Option<Name>>) -> Vec<Request> {
        let mut requests = Vec::new();
        if let Some(name) = to {
            self.facts = self.facts.clone().with_name(name);
            // A box in no mesh writes its facts when it is a member.
            if self.member {
                requests = self.write_facts(now);
            }
        }
        let said = name_text(self.facts.name());
        requests.push(Request::Print(event_line(
            "reply",
            &[("command", "name".to_owned()), ("name", said)],
        )));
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
        &["put", "delete", "get", "map", "fill", "name"]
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
            Ok(Command::Name(to)) => self.name(now, to),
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

/// A name on a line, as it is typed: `""` for none.
fn name_text(name: Option<&Name>) -> String {
    value_text(name.map_or(&[], Name::as_bytes))
}

/// The name `entry` states, if it is facts that state one.
fn stated_name(entry: &Entry) -> Option<Name> {
    Facts::decode(entry.value()?).ok()?.name().cloned()
}

/// A command of the shared map, as typed.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    Put(Vec<u8>, Vec<u8>),
    Delete(Vec<u8>),
    Get(Vec<u8>),
    Map,
    /// The box's name: none to only say it, `Some(None)` to state none.
    Name(Option<Option<Name>>),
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
        ["name"] => Ok(Command::Name(None)),
        ["name", text] => {
            let bytes = parse_value(text).map_err(|e| format!("the name: {e}"))?;
            if bytes.is_empty() {
                return Ok(Command::Name(Some(None)));
            }
            let name = Name::from_bytes(&bytes)
                .ok_or_else(|| format!("the name: expected {}", bramble_name::RULE))?;
            Ok(Command::Name(Some(Some(name))))
        }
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
        "name" => "`name`, `name <text>` (a space as %20) or `name \"\"` for none",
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
        assert_eq!(parse(&["name"]), Ok(Command::Name(None)));
        assert_eq!(parse(&["name", "\"\""]), Ok(Command::Name(Some(None))));
        assert_eq!(
            parse(&["name", "Pixel%2010a"]),
            Ok(Command::Name(Some(Name::new("Pixel 10a"))))
        );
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
            &["name", "Pixel", "10a"],
            &["name", "a%0Ab"],
            &["name", "%20"],
            &["fill", "a", "0", "0", "x"],
            &["fill", "a", "x", "1", "x"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
