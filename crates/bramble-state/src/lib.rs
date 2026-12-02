//! A small replicated map that the members of a Bramble mesh share: one sans-IO state machine
//! per node.
//!
//! ```text
//!  write (put, delete) ───────────┐                          ┌─▶ send(peer, bytes)
//!  members changed ───────────────┤                          ├─▶ store / forget one entry
//!  peer-up / peer-down ───────────┼─▶ handle(now, input) ────┼─▶ event: a key changed
//!  message(peer, bytes) ──────────┤   next_deadline()        └─▶ reply to a write
//!  time passing ──────────────────┘
//! ```
//!
//! A [`Replica`] holds one node's copy of the map. It never does I/O, reads a clock or draws
//! randomness. The host boots it from the records of the node's keyed store, tells it who the
//! members are (from the grant set), hands it each [`Input`] with the current [`Time`],
//! carries out the [`Output`]s in order, and calls again at [`Replica::next_deadline`]. It
//! rides the same links as gossip, on a channel of its own. The byte formats are specified in
//! the repository's `docs/protocol.md` ("State").
//!
//! # The map
//!
//! Keys and values are bytes: a key is 1 to [`MAX_KEY`] bytes, a value 0 to [`MAX_VALUE`]. An
//! [`Entry`] is a value, or a **tombstone** for a deleted key, with a [`Version`]: a counter and
//! the node that wrote it. A local write comes with the writer's wall clock ([`Wall`]), and
//! takes the least counter that is greater than every counter its node has seen and at least
//! the reading in milliseconds times 2^16: a **hybrid logical clock**. So a write is later than
//! everything its node has seen, and otherwise as late as its wall clock says.
//!
//! **Last writer wins.** For each key the entry with the greater version stands: the greater
//! counter, and for equal counters the greater writer id. Merge is a maximum per key, so it is
//! commutative, associative and idempotent, and two nodes that hold the same entries hold the
//! same map, whatever order they met them in. Merge reads no clock: the wall clock only chooses
//! a writer's counter.
//!
//! What this means for consumers: **concurrent writes to one key are settled by the writers'
//! clocks, identically everywhere.** Two writes are concurrent when neither writer had seen the
//! other (on both sides of a split, say, or on a box that has just booted alone); the one made
//! later by the wall clock wins, when the clocks are good enough (next section); on equal
//! counters the writer with the greater id wins. The losing write is gone without a trace. A
//! consumer that cannot lose a concurrent write must give each writer its own key (as owned
//! keys do) or merge values itself. A delete is a write: a later put brings the key back, and a
//! delete concurrent with a put is settled like two puts.
//!
//! # Clocks
//!
//! The machine reads no clock; the caller passes its wall clock with each write. What the map
//! then promises, and what it assumes:
//!
//! - **The later write wins.** If every reading two writers' clocks give is within `S` ms of
//!   the other's at the same instant, two writes to one key made more than `S` ms apart are
//!   settled for the later one, on every node, whatever each writer had seen. (Fewer than 65,536
//!   counters must be taken within one millisecond above the greatest reading: a write of more
//!   changes than that runs its counters into the next millisecond.) A box that is alone takes
//!   its owner's writes as at any other time; nothing waits for a peer.
//! - **Causality holds whatever the clocks.** A write is greater than everything its node has
//!   seen, so an edit made after reading a value beats it even if the clock is wrong.
//! - **A clock that is ahead by `D`** wins every race it runs within `D` of its readings, and
//!   moves every node that hears one of its writes up to its counter. Until real time passes
//!   that reading, those nodes' writes are ordered by the logical clock alone (the writer that
//!   has seen more wins), as before wall clocks were used: never worse than that. A reading of
//!   [`Wall::MAX`] or more (the year 6429) counts as none, so readings alone take counters to
//!   at most 2^63 and cannot use the counter up.
//! - **A clock that steps back** keeps the node's counter where its highest reading put it:
//!   its writes are dated no earlier than that until its clock passes it again. A clock that is
//!   behind loses races by as much as it is behind. A node with no clock (it passes
//!   [`Wall::NONE`]) loses every race to a node with one, unless it has seen that node's write.
//!
//! # Owned keys
//!
//! A key that starts with `0x00` is **owned**: the next 32 bytes are the owner's node id (see
//! [`owned_key`]), and only the owner may write it. Every node rejects a version of an owned
//! key written by anyone else, and refuses a local write of another node's owned key. The
//! bytes `0x01` to `0x1f` are reserved as first bytes; any other first byte makes a **shared**
//! key, which any member may write.
//!
//! # Who takes part
//!
//! Only members. A node takes part while it is among the members it was last given
//! ([`Input::Members`]); it sends to, and accepts messages from, linked peers that are members
//! too, and drops everything from anyone else. Entries are not signed: the trust model is the
//! mesh's, every member is trusted. Any member can write any shared key, and can relay any
//! entry, including an owned key's under its owner's id. The owned-key rule stops mistakes,
//! not a member that lies.
//!
//! # Spreading and repair
//!
//! A local write goes to every member peer at once, in **push** messages. Everything else is
//! repair, which compares digests and never lists the whole map:
//!
//! - Each node keeps its map's **digest**: the XOR of the entry hashes of all its entries, and
//!   the count. It tells it to each member peer in a **root** message when a link comes up or
//!   the peer becomes a member (asking for the peer's root back, in case its own earlier one
//!   arrived before the peer counted it a member), and when its map changes, at most once per
//!   [`Config::announce`] (the first change after a quiet interval at once). An idle map
//!   sends nothing at all.
//! - A node that holds a peer's digest that differs from its own starts a **session** with it:
//!   one at a time per node, going round the peers that differ. It walks a tree over key
//!   hashes, sixteen ways at each level: for each branch it asks about, it sends what it holds
//!   there, either the short digests of the children it holds entries in (if it holds more
//!   than one entry there) or the summary (key hash and version) of its one entry, or none.
//!   The peer answers with the children that differ and in which it holds entries, or with
//!   the entries the asker lacks or holds an older version of. The asker asks again about what
//!   differs, until nothing is left. One ask is open at a time, and each gets exactly one
//!   answer; an ask unanswered for [`Config::patience`] is given up.
//! - A session pulls: each side fetches what it lacks. When it ends, the node goes on to
//!   another peer, or the same one again if the session gained something or the peer's digest
//!   moved meanwhile and the two still differ. A session that followed every difference to
//!   its end has brought everything the peer's map holds, so peers that announced the same
//!   digest are skipped.
//!
//! **Costs.** An idle mesh sends nothing. After a split in which `k` keys changed, a session
//! costs one split item per differing branch on the way down (a few bytes plus 8 per child
//! the asker holds entries in), one summary of 72 bytes per differing key, and the entries
//! themselves: `O(k log n)` bytes for a map of `n` entries, not `O(n)`. A new node with an
//! empty map is sent the whole map, in answers of up to 64 KiB, by one peer at a time.
//!
//! # Persistence
//!
//! The machine stores and boots entry by entry: [`Output::Store`] writes one entry under its
//! key in the node's keyed store, and [`Replica::boot`] takes the store's records back. Each
//! record stands alone, so any subset of what was stored is a consistent map: a crash that
//! loses writes loses whole entries, and peers send them again. A record that does not decode
//! is forgotten at boot. The host should make a call's stores durable before its sends go out;
//! then a write that reached any peer is also on this node's disk, and no version is used
//! twice.
//!
//! # Deletes
//!
//! A delete writes a tombstone, which wins and spreads like any version, and stays for good:
//! there is no collection yet. A map grows by one entry per key ever written.
//!
//! # Outputs and bounds
//!
//! One call's outputs come in a fixed order: stores and forgets, the reply, sends in the order
//! made, events. Collections are ordered, links are visited in ascending order of node id,
//! and nothing depends on the platform's word size, so the same inputs give the same output
//! bytes on every platform. A message is at most 64 KiB, a map at most [`MAX_ENTRIES`] keys,
//! and every allocation driven by a peer's bytes is bounded by the message size, the map, or a
//! fixed bound.
//!
//! # Example
//!
//! Alice and Bob write on both sides of a split, with no link between them; then a link comes
//! up, each carries the other's messages, and they agree on the later write.
//!
//! ```
//! use std::collections::VecDeque;
//!
//! use bramble_membership::SecretKey;
//! use bramble_state::{Change, Config, Input, Output, Replica, Time, Wall};
//!
//! let (a, b) = (SecretKey::from_bytes(&[1; 32]).node_id(), SecretKey::from_bytes(&[2; 32]).node_id());
//! let now = Time::from_millis(0);
//! let (mut alice, _) = Replica::boot(Config::default(), a, Vec::new(), now)?;
//! let (mut bob, _) = Replica::boot(Config::default(), b, Vec::new(), now)?;
//! for replica in [&mut alice, &mut bob] {
//!     replica.handle(now, Input::Members(vec![a, b]));
//! }
//!
//! // The split: each writes the same setting and a key of its own, each with its wall clock.
//! // Bob writes twice, first; Alice writes once, five seconds later by her clock.
//! let noon = 1_767_268_800_000; // 2026-01-01 12:00 UTC, in ms since the Unix epoch
//! let write = |changes, ms| Input::Write { changes, wall: Wall::from_unix_millis(ms) };
//! bob.handle(now, write(vec![Change::put("b", "2")], noon));
//! bob.handle(now, write(vec![Change::put("mode", "fast")], noon + 1));
//! alice.handle(now, write(vec![Change::put("mode", "eco"), Change::put("a", "1")], noon + 5_000));
//! assert_ne!(alice.digest(), bob.digest());
//!
//! // The heal: a link comes up, and every message sent is handed to the other side.
//! let mut nodes = [alice, bob];
//! let mut queue = VecDeque::from([(0, Input::PeerUp(b)), (1, Input::PeerUp(a))]);
//! while let Some((i, input)) = queue.pop_front() {
//!     let from = nodes[i].node_id();
//!     for output in nodes[i].handle(now, input) {
//!         if let Output::Send { bytes, .. } = output {
//!             queue.push_back((1 - i, Input::Message { peer: from, bytes }));
//!         }
//!     }
//! }
//!
//! // One map, and the same winner on both: the write made later by the wall clock.
//! let [alice, bob] = nodes;
//! assert_eq!(alice.digest(), bob.digest());
//! for replica in [&alice, &bob] {
//!     assert_eq!(replica.get(b"mode").unwrap().value(), Some(&b"eco"[..]));
//!     assert_eq!(replica.len(), 3);
//! }
//! # Ok::<(), bramble_state::Error>(())
//! ```
#![no_std]
#![deny(missing_docs)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects
    )
)]

extern crate alloc;

mod codec;
mod entry;
mod io;
mod message;
mod replica;
mod tree;

pub use entry::{Change, Entry, MAX_KEY, MAX_VALUE, Version, owned_key};
pub use io::{Config, Error, Event, Input, MapDigest, Output, Reply, Time, Wall};
pub use replica::{MAX_ENTRIES, Replica};
