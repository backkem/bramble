//! How grants spread and who is alive in a Bramble mesh: one sans-IO state machine per node.
//!
//! ```text
//!  command (claim, invite, join) ─┐                          ┌─▶ send(peer, bytes)
//!  peer-up / peer-down ───────────┤                          ├─▶ close(peer)
//!  message(peer, bytes) ──────────┼─▶ handle(now, input) ────┼─▶ persist(bytes)
//!  time passing ──────────────────┘   next_deadline()        ├─▶ event (member-added, health, …)
//!                                                            └─▶ reply to a command (the invite)
//! ```
//!
//! A [`Node`] holds the node's key, its grant set (none while unclaimed), what it believes
//! about every member's health, and its links. It never does I/O, reads a clock or draws
//! randomness. The caller boots it from stored bytes (or none) and 32 random bytes, passes
//! each [`Input`] with the current [`Time`], carries out the [`Output`]s in order, and calls
//! again at [`Node::next_deadline`]. The same machine runs inside the node component, in the
//! simulator and in tests. Grants, members and invites are `bramble-membership`'s.
//!
//! The byte formats are specified in the repository's `docs/protocol.md` ("Gossip").
//!
//! # Links
//!
//! The transport has already authenticated the peer, so a peer is its
//! [`NodeId`](bramble_membership::NodeId). Messages on one link are reliable and ordered;
//! links come and go ([`Input::PeerUp`], [`Input::PeerDown`]). Nothing else is assumed: no
//! order across links, any delay, and anything may be sent again on a new link.
//!
//! Each side's first message on a link is a **hello** naming the mesh it is in or is joining
//! (or none) and the digest of the grants it holds for that mesh. A node sends a new hello on
//! every link when its mesh changes (a claim, a join command). A peer is **of this mesh** if
//! its last hello named this node's mesh.
//!
//! # Grant sync
//!
//! Grants verify themselves (a grant set checks admissibility on insert), so they flow to and
//! from any peer of the mesh, member or not.
//!
//! - A node tells every peer of its mesh its grant set digest: in its hello, in a **digest**
//!   message whenever the set changes, and in every heartbeat.
//! - A node that learns a peer's digest, and holds a different one, sends **ids**: every
//!   grant id it holds. One question is open per link at a time.
//! - A node answers every ids with exactly one **grants** message: the grants it holds that
//!   the list does not name, parents first, as many as fit in one message (empty for a peer
//!   not of its mesh).
//! - The asker inserts them, and asks again if it gained something or the peer's digest
//!   changed since it asked, and the digests still differ.
//!
//! Each side fetches what it lacks; neither pushes. With links up and nothing new being
//! issued, every pair of linked peers of a mesh ends with equal grant sets, and so a connected
//! mesh ends with one digest.
//!
//! # Health
//!
//! Every member has a **beat**: an **incarnation**, raised at every boot and persisted, and a
//! **counter**, reset at boot and bumped every [`Config::heartbeat`] (default 1 s). Beats are
//! ordered by (incarnation, counter), so a restarted node's first beat is later than any
//! before it. On every bump a member sends each member peer a **heartbeat**: its digest and a
//! vector holding its own beat and every beat it holds for other members. Each entry carries
//! its **age**: how long ago, on the sender's clock, that beat rose there (zero for the
//! sender's own). Ages are durations, so no two clocks need agree, and along a chain of relays
//! they add up.
//!
//! A receiver takes a beat as risen `age` before now. It keeps, per member, the highest beat
//! it has been handed and, for that beat, the earliest moment it rose: a maximum, so the same
//! heartbeats give the same state in any order across links. The time a heartbeat spends on
//! the link is not in its age (it cannot be measured without clocks), so a beat may look
//! younger than it is by its delivery delay, and by nothing else; in particular a node's own
//! estimate handed back to it, a little younger for the trip, changes nothing. An age too
//! large for its four bytes (some 49 days) means "too old to tell", and is ignored.
//!
//! **Signed incarnations** (decision 0065). A member signs, with its node key, the mesh id, its
//! node id and its incarnation, and sends this signed incarnation on each link to a member before
//! its first heartbeat of that incarnation. A member that takes one (it verifies, and is later than
//! the one held) holds it and passes it on once to its other member peers; it hands every one it
//! holds to a new link of its mesh, again to a peer whose grant set changed (which may not
//! have counted the member before). When its own grant set gains members, it sends what it
//! passed on to no one while it did not count them: everything it holds to a peer it now counts,
//! and the ones it kept of members it now counts to its other member peers. No beat of an incarnation later than the one its member
//! signed is taken: others can relay a member's incarnation, never mint one.
//!
//! A member whose beat rose [`Config::suspect`] (default 5 s) ago or more is
//! [`Health::Suspect`], and [`Health::Up`] again as soon as a later beat arrives that is younger
//! than that. A beat that arrives already old does not make its member `up`. [`Health::Down`] is
//! this node's own observation (decision 0065): a member is `down` once its beat has not risen
//! here (a later beat taken) for [`Config::down`] (default 15 s), or once it said it leaves;
//! what others say of a beat's age can make it `suspect`, never `down`. A member not heard from
//! since this node booted or learned of it is `down`. Because beats travel through intermediaries, A learns
//! that C is alive through B. Only members have health, health is never persisted, and it
//! never changes membership.
//!
//! If a node restarts from state older than its last boot, it may reuse an incarnation. A
//! node handed its own signed incarnation later than its current one moves past it; one handed a
//! later counter of its current incarnation (said for it, or from its own earlier life) moves to
//! its next incarnation, which only it can sign. So even then a restart is neither silence nor
//! the past. An incarnation at the maximum is not moved past: the node reports
//! [`Event::IncarnationSpent`], and a stored incarnation at the maximum refuses to boot.
//!
//! **Bounds.** Call a heartbeat's **delay** the time from the call that made it on its sender
//! to the call that takes it in on its receiver, and a beat's delay to a node the sum over the
//! heartbeats that carried it there. If a member `x` falls silent at `T` (sends nothing after
//! `T`), then from `T + suspect + D` on no node `y` sees `x` `up`, and from `A + down` on `y` sees
//! it `down`, where `D` is the greatest delay of a beat of `x` that reached `y` and `A` is when
//! the last beat of `x` reached `y` (`A ≤ T + D` when beats reach `y` as they rise). This holds
//! whatever links come and go and whoever restarts: a reconnection hands over old beats, but with
//! their age (a node that took the last beat late, or restarted since, is `suspect` until then). With hops of at most `L` ms over at most `h` hops,
//! `D ≤ h·L`; with links that deliver at once, `D = 0`.
//!
//! **Reach.** A relay passes beats on at its own heartbeat, so a beat ages by up to a
//! heartbeat interval at each relay: over `h` hops of at most `L` that stay up, a live
//! member's latest beat is at most `(h + 1)·heartbeat + h·L` old where it arrives. While that
//! is less than `suspect` (with the defaults and fast links, up to three hops), `y` sees a live
//! `x` `up` throughout; if `x` falls silent at `T`, `y` sees it `suspect` no earlier than
//! `T + suspect − heartbeat`; and when `x` is reachable again at `R`, also after a restart, `y`
//! sees it `up` by `R + h·(heartbeat + L)`. Farther away, a live member may look `suspect` now
//! and then, because its beats really are that old when they arrive (it is never `down` while
//! `(h + 1)·heartbeat + h·L < down`).
//!
//! The first time a node hears of a member, it reports the member's health even if it is
//! unchanged (`suspect`, from a beat that arrives already old), so that the caller can tell a
//! member heard of from one never heard of.
//!
//! **Leaving** (decision 0063). [`Command::Leave`] signs a word that this node leaves its
//! incarnation, over the mesh id, its node id and the incarnation, and sends it on every link to
//! a member. A member that takes in such a word, signed by that member and newer than any it
//! holds (and not older than the beat it holds), sees the member `down` at once, until a beat of
//! a later incarnation arrives, and passes the word on to its other member peers, once; anything
//! else is dropped. So the word crosses each link at most once each way and reaches every member
//! linked, however far. The node that left is then silent for the `down` interval: it sends no
//! heartbeat and reports no member `down` by a word of leaving (it passes the word on), so it is
//! `down` everywhere, as if it had vanished, and its own store takes no copy for a member that
//! leaves with it. After that it beats with its next incarnation: a node that kept running is
//! `up` again. Only the member itself can say it leaves, and a word replayed after its next beat
//! changes nothing. A member also hands the words it holds, of members `down` since, to
//! every new link to a member, so a node that comes later, or was away, knows at once.
//!
//! # Joining
//!
//! - [`Command::Claim`] makes an unclaimed node the first member of a new mesh.
//! - [`Command::Enter`] makes a node a member of the mesh of the grants it is given, if they
//!   count it one: an **admission** (decision 0059), a rooted seed and an owner add naming the
//!   node, made where the owner key is. No member is asked. A pending join is dropped; a node
//!   of another mesh refuses; a member of the same mesh merges the grants.
//! - [`Command::Invite`] on a member replies with an invite, for the owner to carry to the
//!   new node out of band.
//! - [`Command::Join`] on an unclaimed node stores the invite (it survives a restart). The node
//!   names the invite's mesh in its hellos, and fetches that mesh's grants from any peer of
//!   the mesh into a candidate set. It sends the invite to a peer only once the candidate is
//!   rooted at the seed whose id is the invite's mesh id and the peer's authenticated node id
//!   is among its members. One peer at a time, in ascending order of node id.
//! - A member that receives an invite admits the link's authenticated node id, never an id
//!   named in a message, and the new `Add` reaches the joiner through sync. When the joiner
//!   finds itself a member of its candidate, it becomes a member: the invite is dropped, the
//!   grant set persisted, and [`Event::Joined`] raised.
//! - A refusal ([`Refusal`]) is reported as an event; the joiner keeps the invite and tries
//!   the next proven member. It tries a refusing member again once that member's digest
//!   changes, which covers a member that did not yet know the invite's issuer.
//!
//! # Peers that are not members
//!
//! A peer that is not a member of this node's mesh gets sync (if it is of the mesh) and the
//! join exchange, nothing else: its heartbeats are ignored and nothing else it sends is acted
//! on. A member closes a link whose peer names another mesh. A message that does not decode,
//! or arrives before the peer's hello, is dropped without any effect.
//!
//! # Stored state
//!
//! One versioned blob holds the secret key, the incarnation, and either the grant set or a
//! pending invite. The machine emits [`Output::Persist`] whenever it changes (always at boot,
//! since the incarnation is raised). A node whose stored state is gone is a new unclaimed node.
//!
//! # Outputs
//!
//! One call's outputs come in a fixed order: at most one persist, then the reply to a command,
//! then sends and closes in the order made, then events. Collections are ordered, links are
//! visited in ascending order of node id, and nothing depends on the platform's word size, so
//! the same inputs give the same output bytes on every platform.
//!
//! **Bounds.** A message is at most 64 KiB, and a node holds at most 1,024 grants. Every
//! allocation driven by a peer's bytes is bounded by the message size or by the grant set.
//! An idle member with `p` member peers in a mesh of `n` sends `p` heartbeats per heartbeat
//! interval, each `36 + 52·n` bytes or fewer, and nothing else.
//!
//! # Example
//!
//! Two nodes: Alice claims a mesh and invites Bob, Bob joins. Each output a node sends is
//! handed to the other as an input.
//!
//! ```
//! use std::collections::VecDeque;
//!
//! use bramble_gossip::{Command, Config, Health, Input, Node, Output, Reply, Time};
//!
//! /// Hands each input to its node and carries out the outputs: messages go to the other
//! /// node, replies are returned. (A real host would also store `Persist` and show events.)
//! fn run(nodes: &mut [Node; 2], now: Time, inputs: Vec<(usize, Input)>) -> Vec<Reply> {
//!     let mut replies = Vec::new();
//!     let mut queue = VecDeque::from(inputs);
//!     while let Some((i, input)) = queue.pop_front() {
//!         let from = nodes[i].node_id();
//!         for output in nodes[i].handle(now, input) {
//!             match output {
//!                 Output::Send { bytes, .. } => {
//!                     queue.push_back((1 - i, Input::Message { peer: from, bytes }));
//!                 }
//!                 Output::Reply(reply) => replies.push(reply),
//!                 _ => {}
//!             }
//!         }
//!     }
//!     replies
//! }
//!
//! let now = Time::from_millis(0);
//! let (alice, _persist) = Node::boot(Config::default(), None, [1; 32], now)?;
//! let (bob, _persist) = Node::boot(Config::default(), None, [2; 32], now)?;
//! let (a, b) = (alice.node_id(), bob.node_id());
//! let mut nodes = [alice, bob];
//!
//! // Alice claims a new mesh and issues an invite; the owner carries it to Bob.
//! run(&mut nodes, now, vec![(0, Input::Command(Command::Claim { nonce: [7; 32] }))]);
//! let replies = run(&mut nodes, now, vec![(0, Input::Command(Command::Invite { token: [9; 16] }))]);
//! let [Reply::Invite(invite)] = &replies[..] else { panic!("{replies:?}") };
//! run(&mut nodes, now, vec![(1, Input::Command(Command::Join { invite: invite.clone() }))]);
//!
//! // A link comes up. Bob checks that Alice is a member, presents the invite, and Alice
//! // admits him; the grant reaches Bob through sync, and his first heartbeat reaches Alice.
//! run(&mut nodes, now, vec![(0, Input::PeerUp(b)), (1, Input::PeerUp(a))]);
//! let (alices, bobs) = (nodes[0].grants().unwrap(), nodes[1].grants().unwrap());
//! assert_eq!(alices.digest(), bobs.digest());
//! assert!(bobs.resolve().contains(&b));
//! assert_eq!(nodes[0].health(&b), Some(Health::Up));
//!
//! // Then the nodes heartbeat every second. Bob falls silent; Alice suspects him at 5 s.
//! assert!(nodes[0].next_deadline().is_some());
//! run(&mut nodes, now, vec![(0, Input::PeerDown(b)), (1, Input::PeerDown(a))]);
//! let later = Time::from_millis(5_000);
//! run(&mut nodes, later, vec![(0, Input::Tick)]);
//! assert_eq!(nodes[0].health(&b), Some(Health::Suspect));
//! # Ok::<(), bramble_gossip::Error>(())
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
mod error;
mod io;
mod message;
mod node;
mod stored;
mod time;

pub use error::Error;
pub use io::{Command, Event, Health, Input, Output, Refusal, Reply};
pub use node::Node;
pub use time::{Config, Time};
