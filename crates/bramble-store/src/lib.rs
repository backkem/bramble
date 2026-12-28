//! Objects of any size, addressed by content, kept on at least two boxes of a Bramble mesh and
//! readable from any of them: one sans-IO state machine per node.
//!
//! ```text
//!  put(key, bytes) / get(key) / delete(key) ──┐                      ┌─▶ reply: stored · found · head, parts, end · not found
//!  index changed (from the shared map) ───────┤                      ├─▶ write the index (to the shared map)
//!  members, reserve, health (from gossip) ────┼─▶ handle(now, in) ───┼─▶ keep / read / drop object bytes (the host's disk)
//!  peer-up / peer-down, message(peer, bytes) ─┤   next_deadline()    ├─▶ send(peer, bytes)
//!  files read back, kept, time passing ───────┘                      └─▶ event: safe · replicated · dropped · refused · short
//! ```
//!
//! A [`Store`] is one node's part of the object store. It never does I/O, reads a clock or draws
//! randomness, and it never holds the set of objects in memory: it asks the host to keep, read
//! back or drop files of object bytes ([`Output::Keep`], [`Output::Read`], [`Output::Drop`]). It is
//! a consumer of the clustering basics, not one of them: the host hands it the members and
//! their health from gossip, and the index from the shared map (`bramble-state`), and carries
//! its index writes back to the map. It has its own channel on the links. The byte formats are
//! specified in the repository's `docs/protocol.md` ("Store").
//!
//! Objects of any size (decision 0072), a fixed number of copies, and last-writer-wins on the
//! index. What it guarantees, and what it does not, is below.
//!
//! # Objects and the index
//!
//! An object is bytes, named by an **object key** (1 to [`MAX_KEY`] bytes) and addressed by its
//! [`ObjectHash`]: SHA-256 over the bytes, with no prefix. The **index** is part of the shared
//! map: for each object key, under [`index_key`] (`store/` and the key), the hash of the
//! object that is current, its size and its [`ContentType`]; a delete is the map's tombstone.
//! Two puts to one key that did not see each other keep one of them, the same one everywhere
//! (the map's last writer wins); the other object is no longer named and is dropped after the
//! grace period. The content type is part of the entry, so it is settled with the bytes it came
//! with: the same bytes put again with another type is a new version of the key, one object on
//! disk, and moves no bytes.
//!
//! # Chunks
//!
//! An object of at most [`CHUNK`] (1 MiB) is one file on the disk, under its hash. A larger one
//! is cut into chunks of [`CHUNK`] bytes, each a file under its own SHA-256, and a **chunk
//! list** of their hashes (cut the same way when it is over a chunk), whose top is the object's
//! **root**: its index entry names the whole object's hash, its size and the root. A box holds
//! such an object only when it holds every file of it; placement, copies and `safe` are per
//! object, by its whole hash. A put is taken a piece at a time ([`Input::PutStart`],
//! [`Input::PutBytes`]) and a get handed out a chunk at a time ([`Reply::Head`],
//! [`Output::Part`], [`Input::GetMore`]), so a box holds a few chunks in memory, whatever the
//! object's size ([`Store::buffered`]). Two objects that share chunks share their files.
//!
//! # Listing
//!
//! [`Input::List`] (and [`Store::list`]) answers one page of the current objects whose keys
//! start with a prefix, in key order, each with its hash, size and content type, at most
//! [`MAX_PAGE`] entries; with a delimiter, keys are rolled up into common prefixes as S3 rolls
//! them up. A page ends with where the next one starts. A listing reads this node's index, so it
//! is this node's view: on a node that has not caught up it lags, as a get does. Pages are not a
//! snapshot: a key present from the first page to the last is listed exactly once, in order; a
//! key written or deleted meanwhile may or may not be.
//!
//! # Two acknowledgements
//!
//! A put is answered [`Reply::Stored`] once the bytes are durable on this box and the index
//! names them. [`Event::Safe`] follows once [`Config::copies`] boxes, this one counted, have
//! confirmed a durable copy. **Between the two, losing this box loses the object.** `Safe` is
//! never reported early: a confirmation is a message a box sends only after its copy is durable,
//! over a link that is up.
//!
//! # Placement
//!
//! Every member is **eligible**. The members are ranked for each object by rendezvous hashing:
//! SHA-256 over a prefix, the object hash and the node id, highest first. The first `copies`
//! are the object's **chosen** boxes. Every node computes the same ranking from the same members,
//! so placement needs no agreement and does not depend on health, which differs from node to
//! node.
//!
//! **Sites** ([`Input::Sites`], decision 0026). A member may state the site it is at (a label
//! in its node facts). The ranking is then split into one queue per site, in ranking order, the
//! sites in the order of their best box, and boxes are taken in rounds, the next box of each
//! site in turn: an object's copies go one to each site as far as `copies` allows. Boxes that
//! state no site are one site together, so where no box states one, placement is the ranking.
//! [`Event::Safe`] still counts copies wherever they are: a mesh with a site cut off can call
//! a write safe with both copies on one side.
//!
//! **Reserve** ([`Input::Reserve`], decision 0031). A member may state a label in its node facts,
//! low power (a phone) or ephemeral (a browser tab); a member that states either is **in
//! reserve**. The ranking then puts the members in reserve after the others, each part in its
//! order, before it is spread over sites. So no member in reserve is chosen, or stands in, while
//! a member of its site that is not in reserve is passed over, and members in reserve fill what
//! the others cannot: the only box at a site, the only one of its site left, the only one left.
//! A site whose boxes are all in reserve still gets its copy, after the sites that have another.
//! With no member in reserve, placement is as above. A copy on a member in reserve counts toward
//! [`Event::Safe`] like any other.
//!
//! Health decides two things. A chosen box that this node has seen `down` for
//! [`Config::stand_in`] is skipped when counting the first `copies` boxes that are not, the
//! **active** boxes: the box is **stood in** for. And a box reported `down` at all, or one this
//! node has not heard of for [`Config::unheard`] since it learned of it, is **missing**: the
//! first `copies` boxes that are not missing are the **covering** boxes (decision 0063), so that
//! a chosen box gone has its copy taken by the next box at once, as a **surplus copy**, without
//! waiting for the stand-in. A box covers only while it is in touch, with some other member not
//! `down` in its view: one that sees every other member `down` (it slept, it is cut off alone,
//! it has just booted) takes nothing until it hears from one. The holders of an object are its
//! chosen, active and covering boxes; a stand-in or a covering box holds a copy until the box it
//! stands in for confirms its own again. A box only `suspect` moves nothing, so an outage
//! shorter than gossip's `down` interval copies no bytes, and a longer one copies each object
//! the box was chosen for once.
//!
//! **A box that cannot hold** (decision 0072). A keep the disk does not take
//! ([`Input::KeepFailed`]) is no stop: a put this box was taking is refused, and a copy it was
//! taking is **refused for room** ([`Event::Refused`]). It tells the members it is linked to,
//! and each passes it over in that object's placement, so the next member takes the copy. It
//! withdraws the refusal once it has freed as many bytes as it was short by. A put that
//! cannot reach `copies` boxes because the rest refuse it is said to be **short**
//! ([`Event::Short`]), and so is one in a mesh of fewer than `copies` members, as soon as each
//! of them holds it.
//!
//! # Replication is pulled
//!
//! A holder that lacks an object fetches it, from (in order) peers that said they hold it, the
//! other holders, the node that wrote it to the index, and any other linked member. A box
//! that holds an object it is not a holder of (a put made here, a copy from before the members
//! changed) **offers** it to the holders: each answers which of the objects it holds and keeps,
//! and one that lacks an object it should hold takes the offering box as a source. A holder
//! that takes a copy tells the boxes it learned of so (a **status**). Confirmations are held per
//! link and forgotten when the link drops, so nothing is kept about who has what beyond the
//! index.
//!
//! A box that is not a holder lets its copy go only once `copies` holders have confirmed theirs
//! over links that are up. A holder never lets a copy go while the index names it. A
//! confirmation is a promise to keep, so three rules keep two boxes from each letting go for the
//! other (decision 0031, finding 1): an offer confirms nothing (the offering box will let its
//! copy go); a box answers "held" only for a copy it is a holder of in its own view, and says so
//! later if it becomes one; and a box forgets every confirmation when its view of placement
//! changes (members, reserve, sites, a member missing or back, a member `down` long enough to
//! stand in for), and asks again.
//!
//! # Reads from anywhere
//!
//! A get on any box returns the object from its own disk, or fetched from another box, and
//! **always checked against the hash** first: a copy that does not match is dropped and the
//! object fetched instead. An object the index names that no linked box can give is
//! [`Reply::Unavailable`], which is not [`Reply::NotFound`] (the index names nothing).
//! [`Input::Stat`] answers what the index names (hash and size) at once, reading and fetching
//! nothing: what an HTTP `HEAD` needs.
//!
//! # Transfer
//!
//! Bytes move in **fetches**: a list of pieces (an object, an offset, up to 32 KiB) whose answer
//! fits one 64 KiB message, so many small objects travel in one round trip and a large one in
//! several. A node keeps at most two fetches unanswered per link, so the store never floods a
//! link, and serves at most two per link at a time. A transfer keeps the bytes it has, so a
//! dropped link or a source that lacks the object resumes from there with another source; bytes
//! that do not match their hash at the end start the transfer again from another source. A
//! fetch unanswered for [`Config::patience`] gives its source up.
//!
//! # Deletes and the grace period
//!
//! A delete writes the index's tombstone. Bytes that no index entry names are dropped only after
//! [`Config::grace`], because a concurrent write on the other side of a split may still be on
//! its way, and last-writer-wins may yet pick it. Confirming a copy to a peer restarts its grace
//! period. Nothing is dropped while this node is not a member.
//!
//! # What is on disk
//!
//! The object disk holds files by hash, nothing else: no journal. [`Store::boot`] takes the
//! list of files held (hash and size); the index and the members follow as inputs, the lists
//! of the objects held are read back, and everything the node owes follows from them. Every
//! keep is answered ([`Input::Kept`]) before anything that depends on it.
//!
//! # What it does not guarantee
//!
//! A put is not acknowledged only once it is safe; between [`Reply::Stored`] and
//! [`Event::Safe`] the object lives on one box. Writes do not need agreement: concurrent puts to
//! one key keep one. A box whose copies are confirmed and that loses its disk in the moment
//! before another lets its copy go can leave fewer copies than wanted, until repair. An object
//! larger than a box's free disk is refused by that box.
//!
//! # Outputs and bounds
//!
//! One call's outputs come in a fixed order: keeps and drops, reads, index writes, replies and
//! parts, sends, events. A keep must be durable before what follows it. Collections are ordered and
//! nothing depends on the platform's word size, so the same inputs give the same output bytes
//! on every platform. A message is at most 64 KiB; every allocation a peer's bytes can drive is
//! bounded by the message size, the objects the index names, or a fixed bound.
//!
//! # Example
//!
//! Two boxes. A put on the first is stored, then safe once the second has a copy; then a get on
//! the second returns it. The host here carries every output at once, and stands in for the
//! shared map by handing each index write to both stores.
//!
//! ```
//! use std::collections::{BTreeMap, VecDeque};
//!
//! use bramble_keys::SecretKey;
//! use bramble_state::Time;
//! use bramble_store::{Config, ContentType, Event, Health, IndexRecord, Input, Output, Reply, Store};
//!
//! let ids = [SecretKey::from_bytes(&[1; 32]).node_id(), SecretKey::from_bytes(&[2; 32]).node_id()];
//! let now = Time::from_millis(0);
//! let mut stores = [
//!     Store::boot(Config::default(), ids[0], Vec::new(), now)?,
//!     Store::boot(Config::default(), ids[1], Vec::new(), now)?,
//! ];
//! let mut disks = [BTreeMap::new(), BTreeMap::new()];
//! let mut queue = VecDeque::new();
//! for i in 0..2 {
//!     queue.push_back((i, Input::Members(ids.to_vec())));
//!     queue.push_back((i, Input::Health { node: ids[1 - i], health: Health::Up }));
//!     queue.push_back((i, Input::PeerUp(ids[1 - i])));
//! }
//! let page = b"<h1>hello</h1>".to_vec();
//! let content_type = ContentType::new("text/html; charset=utf-8")?;
//! queue.push_back((0, Input::Put { request: 1, key: b"site/index.html".to_vec(), bytes: page.clone(), content_type }));
//!
//! let (mut stored, mut safe, mut found) = (false, false, None);
//! while let Some((i, input)) = queue.pop_front() {
//!     for output in stores[i].handle(now, input) {
//!         match output {
//!             Output::Keep { hash, bytes } => {
//!                 disks[i].insert(hash, bytes);
//!                 queue.push_back((i, Input::Kept(hash)));
//!             }
//!             Output::Drop(hash) => drop(disks[i].remove(&hash)),
//!             Output::Read { read, hash, offset, len } => {
//!                 let bytes = disks[i].get(&hash).map(|b: &Vec<u8>| {
//!                     let start = offset as usize;
//!                     b[start..(start + len as usize).min(b.len())].to_vec()
//!                 });
//!                 queue.push_back((i, Input::Loaded { read, bytes }));
//!             }
//!             Output::Index { request, change } => {
//!                 let record = IndexRecord {
//!                     key: change.key().to_vec(),
//!                     value: change.value().map(<[u8]>::to_vec),
//!                     writer: ids[i],
//!                 };
//!                 for j in 0..2 {
//!                     queue.push_back((j, Input::Index(vec![record.clone()])));
//!                 }
//!                 queue.push_back((i, Input::Indexed { request, written: true }));
//!             }
//!             Output::Send { bytes, .. } => {
//!                 queue.push_back((1 - i, Input::Message { peer: ids[i], bytes }));
//!             }
//!             Output::Reply { request: 1, reply: Reply::Stored(_) } => stored = true,
//!             Output::Event(Event::Safe { key, .. }) => {
//!                 safe = true;
//!                 queue.push_back((1, Input::Get { request: 2, key }));
//!             }
//!             Output::Reply { request: 2, reply: Reply::Found { bytes, content_type, .. } } => {
//!                 found = Some((bytes, content_type));
//!             }
//!             _ => {}
//!         }
//!     }
//! }
//! assert!(stored && safe);
//! assert_eq!(found, Some((page, ContentType::new("text/html; charset=utf-8")?)));
//! assert_eq!(disks[0].len() + disks[1].len(), 2);
//! # Ok::<(), bramble_store::Error>(())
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
mod content_type;
mod index;
mod io;
mod list;
mod message;
mod place;
mod store;
mod tree;

pub use content_type::{ContentType, MAX_CONTENT_TYPE};
pub use index::{INDEX_PREFIX, MAX_KEY, index_key};
pub use io::{
    Config, Error, Event, Health, IndexRecord, Input, Named, ObjectHash, Output, Reply, Shortage,
};
pub use list::{List, Listed, Listing, MAX_DELIMITER, MAX_PAGE};
pub use store::{MAX_PUTS, Store};
pub use tree::CHUNK;
