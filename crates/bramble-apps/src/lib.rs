//! Decides, on every box of a Bramble mesh, which app replicas that box should run, from
//! desired state in the shared map: one sans-IO state machine per node, with no master.
//!
//! ```text
//!  desired state changed (from the shared map) ──┐                      ┌─▶ start a replica (app, what to run)
//!  endpoints changed (from the shared map) ──────┤                      ├─▶ stop a replica
//!  members, health, incarnations, reserve ───────┼─▶ handle(now, in) ───┼─▶ publish / withdraw this box's endpoint
//!  a local replica: started · ready · failed ────┤   next_deadline()    ├─▶ write desired state (apply, delete)
//!  apply / delete / status (from the owner) ─────┤                      ├─▶ reply to the owner
//!  time passing ─────────────────────────────────┘                      └─▶ event
//! ```
//!
//! A [`Reconciler`] is one node's part. It never does I/O, reads a clock or draws randomness,
//! and it sends no messages of its own: boxes coordinate only through the shared map
//! (`bramble-state`), where desired state lives under shared keys and each box's endpoints
//! under its own owned keys, and through what gossip says about members and health. Every box
//! reads the same desired state and decides **locally** what it should run. Starting and
//! stopping a replica is the host's job; the machine asks, and is told what happened. The
//! formats are specified in the repository's `docs/protocol.md` ("Apps").
//!
//! # Desired state
//!
//! An app is a Kubernetes `apps/v1` **Deployment**, in a subset ([`Deployment`] states it
//! exactly): a name, a number of replicas, a selector and labels, and one container with an
//! image, arguments, environment and ports. Fields outside the subset are refused, each named
//! by its path, unless they ask for nothing (`null`, `{}`, `[]`): nobody is led to believe a
//! rolling-update strategy or a resource limit is honoured. The JSON text is kept in the map as
//! written, under [`desired_key`] (`apps/` and the name), within the map's 16 KiB value cap.
//! An **image** is a name the host resolves to component bytes, or an **image reference**
//! ([`ImageRef`], decision 0070): `sha256:` and the hash of the component's bytes, which the box
//! reads from the store as one object, under the key [`ImageRef::key`] names (decision 0072).
//!
//! The map's rule applies to the whole object: **last writer wins**. Two owners editing one
//! app on both sides of a split keep one edit, the same one on every box; the other is lost.
//! Desired state in the map that is not in the subset (written by another tool) is not run, on
//! any box, and each says why ([`Event::Refused`]).
//!
//! # Placement
//!
//! Every member is **eligible**. The members are ranked per app by rendezvous hashing
//! (SHA-256 over a prefix, the app's name and the node id, highest first), and the first
//! `replicas` are the app's **chosen** boxes. Every box computes the same ranking from the same
//! members, in any order of arrival, and it never depends on health. A box that joins takes
//! over one app's replica with probability `replicas / n` and nothing else moves; a chosen box
//! that leaves moves its one replica to the next box in the ranking. A replica is named by its
//! app and its box: a box runs at most one replica of an app (two while it replaces one).
//!
//! **Sites** ([`Input::Sites`], decision 0026). A member may state the site it is at (a label
//! in its node facts). Placement then spreads: the ranking is split into one queue per site,
//! in ranking order, the sites in the order of their best box, and boxes are taken in rounds,
//! the next box of each site in turn. So the first replicas go one to each site, as far as the
//! count allows, and within a site the ranking holds. Boxes that state no site are one site
//! together; where no box states one, placement is the ranking, as above. Skipping (below)
//! happens inside the walk: a skipped box's place goes to the next box of its own site first.
//! Sites change only where replicas go, never how many: the app does not learn where they are.
//!
//! **Reserve** ([`Input::Reserve`], decision 0031). A member may state a label in its node facts,
//! low power (a phone) or ephemeral (a browser tab); a member that states either is **in
//! reserve**. The ranking then puts the members in reserve after the others, each part in its
//! order, before it is spread over sites. So no member in reserve is chosen, or stands in, while
//! a member of its site that is not in reserve is passed over, and members in reserve fill what
//! the others cannot: the only box at a site, the only one of its site left, the only one left.
//! A site whose boxes are all in reserve still gets its replica, after the sites that have
//! another. With no member in reserve, placement is as above. A member in reserve is otherwise a
//! box like any other: it runs the replicas placement gives it.
//!
//! **Images by reference** ([`Input::RunsImages`], decision 0070). An app whose image is a
//! reference is ranked over the members that state they run images by reference, and no other;
//! an app by catalog name over every member, as above. With no such member it is placed nowhere
//! and every box says so once ([`Event::Unplaced`]). The fact is a hint, not a promise: a member
//! that states it and cannot run the image fails as any replica does, and the others stand in.
//!
//! # Standing in, and stepping back
//!
//! Health decides only **standing in**. A box that has seen a box placement counts on `down`,
//! or without a ready replica of the app in the map, for [`Config::stand_in`] skips it: the
//! **placed** boxes are the first `replicas` boxes of the ranking that it does not skip (it never
//! skips itself). A box runs a replica if it is placed in its own view. A box that runs one it
//! no longer owes (a stand-in whose box came back, a box after a scale-down or a placement
//! move) stops it only once every placed box has a ready replica of the current template, as
//! its map's endpoints say, from boxes it does not see `down`. So protocol action alone never
//! takes an app below its wanted number of ready replicas; faults (a crash, a lost link) can,
//! until the stand-in interval has passed.
//!
//! # At least, not at most
//!
//! Views lag and splits happen. More replicas than wanted can run for a while (stand-ins that
//! have not stepped back, boxes that disagree about health), and on both sides of a split each
//! side runs its own wanted number. The guarantee is **at least the wanted number once quiet,
//! on the placed boxes**, never at most one. An app that must run at most once needs agreement,
//! which the mesh does not have yet.
//!
//! # Change
//!
//! - **A new template** (image, arguments, environment, ports, container name: what
//!   [`TemplateId`] covers): every box that owes a replica starts one of the new template beside
//!   its old one, and stops the old one only once the new one is ready, publishing the new
//!   endpoint first. An app is never left with fewer ready replicas by an update than it had;
//!   while it runs, up to twice the wanted number run. There is no order between boxes.
//! - **A new count** adds or removes boxes at the end of the ranking. Removed boxes step back as
//!   above.
//! - **A deleted app** stops everywhere at once, and its endpoints are withdrawn.
//! - **A replica that fails** (it does not start, or stops by itself) is started again after a
//!   backoff ([`Config::backoff`], doubling to [`Config::backoff_max`]). After
//!   [`Config::give_up`] failures in a row the box says it cannot run the app
//!   ([`Event::CannotRun`]) and keeps trying; the others stand in once it has had no ready
//!   replica for the stand-in interval.
//!
//! # Endpoints
//!
//! A box publishes, under its own key, an endpoint for each app it runs a ready replica of:
//! the template, the box's **incarnation** (gossip's, raised at every boot), and the address
//! the host gave ([`ReplicaEvent::Ready`]), as opaque bytes. It withdraws it when no ready
//! replica is left. How the record is encoded is the host's; the machine needs back from it the
//! box, the app, the template and the incarnation ([`Endpoint`]). A record counts only if its
//! incarnation is the one gossip holds for the box now ([`Input::Incarnation`]): a box that
//! crashed leaves its record behind, and when it comes back up that record names a replica gone
//! with the earlier boot. A box that is off cannot withdraw its endpoints: a reader must combine
//! them with health and incarnations.
//!
//! # Nothing to boot from but the map
//!
//! The machine keeps nothing on disk. After a restart it rebuilds what it owes from the
//! members, the desired state and the endpoints the host hands it; replicas that were running
//! are gone with the box, so it withdraws its own endpoints from before when it sees them.
//!
//! # Outputs and bounds
//!
//! One call's outputs come in a fixed order: endpoint writes, desired-state writes, stops,
//! starts, replies, events. Collections are ordered and nothing depends on the platform's word
//! size, so the same inputs give the same outputs everywhere. Desired state from the map is
//! untrusted: it is at most [`MAX_DESIRED`] bytes, nests at most 16 deep, and no bytes make the
//! machine panic. Everything else it holds is bounded by the shared map.
//!
//! # Example
//!
//! Three boxes. The owner applies an app, `web`, with two replicas on the first; the two chosen boxes
//! start one each and publish their endpoints. Then one of them is lost: the others see it
//! `down`, and after the stand-in interval the third box stands in. The host here carries every
//! output at once, starts every replica ready at once, and stands in for the shared map by
//! handing each write to every box.
//!
//! ```
//! use std::collections::{BTreeSet, VecDeque};
//!
//! use bramble_apps::{
//!     Config, Endpoint, Event, Health, Input, Output, Reconciler, Record, Reply, ReplicaEvent,
//! };
//! use bramble_keys::{NodeId, SecretKey};
//! use bramble_state::Time;
//!
//! /// Carries out every output at once. `running` holds (box, replica) pairs.
//! fn run(
//!     boxes: &mut [Reconciler],
//!     ids: &[NodeId],
//!     lost: Option<usize>,
//!     queue: &mut VecDeque<(usize, Input)>,
//!     now: Time,
//!     running: &mut BTreeSet<(usize, u64)>,
//!     events: &mut Vec<(usize, Event)>,
//! ) {
//!     let live: Vec<usize> = (0..boxes.len()).filter(|&j| Some(j) != lost).collect();
//!     while let Some((i, input)) = queue.pop_front() {
//!         if Some(i) == lost {
//!             continue;
//!         }
//!         for output in boxes[i].handle(now, input) {
//!             match output {
//!                 Output::Start { replica, .. } => {
//!                     running.insert((i, replica.as_u64()));
//!                     let ready = ReplicaEvent::Ready { address: vec![i as u8] };
//!                     queue.push_back((i, Input::Replica { replica, event: ready }));
//!                 }
//!                 Output::Stop { replica } => drop(running.remove(&(i, replica.as_u64()))),
//!                 Output::Write { request, change } => {
//!                     let record = Record {
//!                         key: change.key().to_vec(),
//!                         value: change.value().map(<[u8]>::to_vec),
//!                     };
//!                     for &j in &live {
//!                         queue.push_back((j, Input::Desired(vec![record.clone()])));
//!                     }
//!                     queue.push_back((i, Input::Written { request, written: true }));
//!                 }
//!                 Output::Publish { app, template, incarnation, .. } => {
//!                     let e = Endpoint { node: ids[i], app, template: Some(template), incarnation };
//!                     for &j in &live {
//!                         queue.push_back((j, Input::Endpoints(vec![e.clone()])));
//!                     }
//!                 }
//!                 Output::Withdraw { app } => {
//!                     let e = Endpoint { node: ids[i], app, template: None, incarnation: 0 };
//!                     for &j in &live {
//!                         queue.push_back((j, Input::Endpoints(vec![e.clone()])));
//!                     }
//!                 }
//!                 Output::Reply { reply, .. } => assert_eq!(reply, Reply::Applied),
//!                 Output::Event(event) => events.push((i, event)),
//!                 _ => {}
//!             }
//!         }
//!     }
//! }
//!
//! let ids: Vec<NodeId> = (1..=3u8).map(|k| SecretKey::from_bytes(&[k; 32]).node_id()).collect();
//! let mut now = Time::from_millis(0);
//! let mut boxes = ids
//!     .iter()
//!     .map(|id| Reconciler::boot(Config::default(), *id, 1, now))
//!     .collect::<Result<Vec<_>, _>>()?;
//! let mut queue = VecDeque::new();
//! for i in 0..3 {
//!     queue.push_back((i, Input::Members(ids.clone())));
//!     for j in (0..3).filter(|&j| j != i) {
//!         queue.push_back((i, Input::Health { node: ids[j], health: Health::Up }));
//!         queue.push_back((i, Input::Incarnation { node: ids[j], incarnation: 1 }));
//!     }
//! }
//! let web = r#"{
//!   "apiVersion": "apps/v1", "kind": "Deployment",
//!   "metadata": {"name": "web"},
//!   "spec": {
//!     "replicas": 2,
//!     "selector": {"matchLabels": {"app": "web"}},
//!     "template": {
//!       "metadata": {"labels": {"app": "web"}},
//!       "spec": {"containers": [{"name": "web", "image": "pages:1",
//!                                "ports": [{"containerPort": 8080}]}]}
//!     }
//!   }
//! }"#;
//! queue.push_back((0, Input::Apply { request: 1, text: web.into() }));
//! let (mut running, mut events) = (BTreeSet::new(), Vec::new());
//! run(&mut boxes, &ids, None, &mut queue, now, &mut running, &mut events);
//!
//! // Two replicas, on two boxes, both ready and published.
//! let on: BTreeSet<usize> = running.iter().map(|(i, _)| *i).collect();
//! assert_eq!(on.len(), 2);
//! let status = boxes[0].status("web").unwrap();
//! assert_eq!(status.ready.len(), 2);
//!
//! // One of them is lost. The others see it down, and after the stand-in interval the third
//! // box stands in.
//! let lost = *on.iter().next().unwrap();
//! let spare = (0..3).find(|i| !on.contains(i)).unwrap();
//! running.retain(|(i, _)| *i != lost);
//! now = Time::from_millis(1_000);
//! for i in (0..3).filter(|&i| i != lost) {
//!     queue.push_back((i, Input::Health { node: ids[lost], health: Health::Down }));
//! }
//! run(&mut boxes, &ids, Some(lost), &mut queue, now, &mut running, &mut events);
//! assert!(!running.iter().any(|(i, _)| *i == spare), "not before the stand-in interval");
//!
//! now = boxes[spare].next_deadline().unwrap();
//! assert_eq!(now, Time::from_millis(31_000));
//! for i in (0..3).filter(|&i| i != lost) {
//!     queue.push_back((i, Input::Tick));
//! }
//! run(&mut boxes, &ids, Some(lost), &mut queue, now, &mut running, &mut events);
//! assert!(running.iter().any(|(i, _)| *i == spare));
//! assert_eq!(running.len(), 2);
//! assert!(events.contains(&(spare, Event::StandIn { app: "web".into() })));
//! # Ok::<(), bramble_apps::Error>(())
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
mod deployment;
mod image;
mod io;
mod json;
mod place;
mod reconciler;

use alloc::vec::Vec;

pub use deployment::{
    Deployment, Invalid, LAN_NAME, Labels, MADE_BY, MAX_DESIRED, MAX_ENV, MAX_IMAGE, MAX_LABELS,
    MAX_NAME, MAX_PORTS, MAX_REPLICAS, Port, Protocol, Template, TemplateId,
};
pub use image::{IMAGES_SEGMENT, ImageRef, REFERENCE_PREFIX, is_reference};
pub use io::{
    AppStatus, Config, Endpoint, Error, Event, Health, Input, Output, Record, ReplicaEvent,
    ReplicaId, Reply,
};
pub use reconciler::Reconciler;

/// Desired state lives in the shared map under this prefix and the app's name.
pub const DESIRED_PREFIX: &[u8] = b"apps/";

/// The shared-map key of the app `name`'s desired state: `apps/` and the name.
pub fn desired_key(name: &str) -> Vec<u8> {
    let mut key = DESIRED_PREFIX.to_vec();
    key.extend_from_slice(name.as_bytes());
    key
}
