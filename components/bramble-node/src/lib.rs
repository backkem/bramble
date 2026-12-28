//! The Bramble node as a WASI 0.3 component: the `bramble-gossip` machine, a replica of the
//! shared map (`bramble-state`) and the object store (`bramble-store`) on links between nodes,
//! with their state in a keyed store, objects on an object disk, and their owner on stdin and
//! stdout; the app network's routes and layer 7 router (decision 0015); and the app reconciler
//! (`bramble-apps`) with the app host that runs its replicas (decision 0017).
//!
//! ```text
//!  bramble-node
//!  ┌────────────────────────────────────────────────────────────────────────┐
//!  │ consumers   gossip    channel 1  gossip/held access/r/  enter invite   │
//!  │             state     channel 2  state/   put delete get map fill      │
//!  │             store     channel 3  store/   object-put -make -get -delete│
//!  │             net       channel 4  net/     endpoint-put -delete appnet  │
//!  │             apps      channel 5  apps/    app-apply -delete -status    │
//!  │                 ▲ notes through the host: members, health and          │
//!  │                   incarnations (gossip), changed entries and answered  │
//!  │                   writes (state), what became of a replica (the host)  │
//!  │ app host    replicas as devices on the box's segment   [`apphost`]     │
//!  │ host loop   carries out requests in order, feeds inputs     [`Host`]   │
//!  │ links       karyon_p2p sessions; a queue per channel  [`link`]       │
//!  │ discovery   config peers, the contact, the map's system addresses,  │
//!  │             the boxes heard on the LAN                      [`lan`]    │
//!  │ store       a keyed store; an object disk                   [`store`]  │
//!  └───────┬──────────────┬────────────────┬────────────────┬───────────────┘
//!    wasi:sockets     wasi:clocks      bramble:node/      stdin / stdout
//!    (karyon_p2p)     wasi:random      state, objects     (commands / events)
//! ```
//!
//! The node is a framework plus **consumers** that register with it (`consumer.rs`). A consumer
//! has a channel on every link, a prefix in the state store and command words; it hears links
//! come and go, messages on its channel, its commands, time and what other consumers tell, and
//! answers with sends, closes, writes, notes and event lines. Gossip is the first: version 3 of
//! `bramble-gossip`, with the box's one access core (`bramble-access`) of its mesh, which says
//! who is a member (decision 0081); its keys in the state store are whole, `gossip/held` (the
//! machine's blob) and one key per record, `access/r/` ‖ record id. The shared map is the
//! second, told the members by gossip; the object store the third, told the members and health
//! by gossip and the index and node facts by the map, whose index writes the map answers once
//! they are durable. The order in which one call's notes are delivered is fixed ([`host`],
//! "Cross-consumer effects").
//!
//! # The host contract, kept
//!
//! [`Host`] keeps the contracts `bramble-gossip`, `bramble-state` and `bramble-store` state. A
//! consumer's requests are carried out in order; stores are written to the store, durably,
//! before anything after them, so before any send or note that follows them; the object
//! store's keeps are durable before its call returns. Each machine is ticked at its deadline.
//! A peer's messages reach a consumer only on the peer's current session, after its link-up; a
//! replaced session is a second link-up. The node draws 32 random bytes at boot (its key, when
//! the store holds no state) and fresh random bytes for every command and every link challenge,
//! from `wasi:random`, which the simulator seeds; so does karyon (its nonces), through the
//! same import.
//!
//! # Links
//!
//! `karyon_p2p` sessions (decision 0021): a karyon node under the node's own key, so node id
//! and karyon's `PeerID` are one, on `karyon-wasi`'s runtime and its TCP over `wasi:sockets`,
//! wrapped in `karyon_wasi::auth`. On every connection each end proves the key of its node id
//! before karyon reads a byte, and hands karyon a certificate of that id; karyon's handshake
//! refuses a claim of another id, and so does its access control, against the id the
//! transport proved. There is **no encryption and no integrity** after that proof.
//!
//! - **Dialing.** The configured peers and the contact are dialed by karyon at its start; a
//!   member's system address from the shared map, and every address again after a failure
//!   (200 ms doubling to 5 s, halved and jittered), by the host through karyon's discovery. An
//!   address is not dialed while a link to the node last found there is up, nor ever again
//!   once it proved to be this node. An address of the box's own (its interfaces', `listen`'s,
//!   its system address) is never dialed at all: a configured peer there is left out at boot
//!   (`peer-left-out`; the owner's decision 7 in `PLAN.md`).
//! - **Two connections to one peer** (both dialed at once, or a reconnect) are settled by
//!   karyon, the same way at both ends: of two dialed by opposite ends, the one the lower id
//!   dialed; of two dialed by one end, the one with the lower key from the handshake. A
//!   session that replaces another is a second link-up, never a link-down.
//! - **Liveness.** karyon's ping, every second; three unanswered in a row (a second each) end
//!   the session: a link whose packets are lost is down 4 to 6 s after its last answer. A dial,
//!   and each step of a handshake, gets 3 s.
//! - **Admission.** A peer that is not a member speaks only gossip's channel; its frames on the
//!   others are dropped and counted ([`host`], `Host::frame`).
//! - **Queues.** One per channel per peer, of at most 1 MiB, served in turn; a channel whose
//!   queue overflows is reset on that link, and the others never notice ([`host`], "Queues").
//!   The host hands karyon two frames at a time; karyon queues up to 128 messages per session
//!   before its writer, which the host does not see.
//! - **The receive side.** At most four frames of a session handed to the host and not yet
//!   handled; past that the session's karyon queue (128 messages) fills and karyon stops
//!   reading its socket, and TCP pushes back on the sender.
//!
//! # The store interface
//!
//! With `http` set in its config, the node also serves its store to clients over HTTP/1.1 in
//! the shape of S3: `PUT`, `GET`, `HEAD` and `DELETE` on `/<bucket>/<key>`, a `PUT` answered at
//! `stored` or, with `x-bramble-wait: safe`, at `safe`. It is a way in to the store consumer
//! beside the commands on stdin, not a protocol among nodes. **Who may ask** is
//! `bramble_access`'s rule (decision 0052): a write, a delete or a change to desired state must
//! be signed by the owner key the mesh's seed names, or by an app's key for its own bucket; a
//! request without a signature may read from the LAN, every bucket, and do nothing else. The
//! signature guards this interface only: the console on stdin, and the members through the
//! shared map, are not asked for it. This path has not moved onto the access core yet (rung W3):
//! it takes only the seed's owner key from the core. [`http`] reads request heads; the mapping to
//! the store is `s3.rs`; [`clients`] keeps
//! the connections, checks who asks and states their bounds. The repository's `docs/protocol.md` ("Store interface") has the
//! requests and answers.
//!
//! # The app network
//!
//! The fourth consumer ([`net`]) hears the mesh, the members, their health and the shared map,
//! and from them publishes this box's network record, programs the box's router (port 0 on the
//! link between boxes, port 1 on the box's app segment) with a route to every other box's
//! subnet, through `bramble:node/fabric`, and keeps the endpoints of every app. With `ingress`
//! set, the node also runs the layer 7 router ([`ingress`]): a request for the app its `Host`
//! names goes to the next live replica in turn, on any box.
//!
//! The layer 7 router's **out side** ([`forward`], decision 0067): with `http-out` set, a forward
//! proxy for the box's own devices on the node's system segment, held to an allow-list, which
//! sends what it allows to the box's HTTP edge device (`http-edge`, started through the fabric at
//! the node's boot) and answers `502` on a box with none. It also answers the meeting device's
//! two endpoints: the node's contact, and a `contact` given to it.
//!
//! It also decides whether this box holds its site's **front** ([`front`], decision 0030): the
//! device on the site's LAN at which visitors reach the apps by their LAN names. The first box of
//! the site's ranking that is `up` holds it, and asks its fabric for it.
//!
//! # Apps
//!
//! The fifth consumer (`apps.rs`) runs the reconciler: an owner applies a Deployment on any box
//! (`app-apply`), every box decides from the shared map whether it runs a replica, and the
//! box's app host ([`apphost`]) starts it as a device of its own on the box's app segment
//! through `bramble:node/fabric`, probes it until it serves, watches it, and the reconciler
//! publishes its endpoint (`ep/<app>/managed`). A store client on the app network is served
//! only from this box's own subnet.
//!
//! # Config (`wasi:config/store`, keys under `app.bramble-node.`)
//!
//! `listen` (default `0.0.0.0:7000`), `peers` (addresses to dial, separated by commas),
//! `low-power` and `ephemeral` (labels, `yes` or `no`, default `no`; decision 0031), `site` (the
//! box's site label; none by default), `http` (the store interface's address; none by default),
//! `ingress` (the layer 7 router's; none by default), `front` (where this box's front relays to, if
//! the box may hold its site's front; decision 0030) and `net-transit` (this box's router's
//! address on the link between boxes; none: no app network) and `discovery` (`mdns` to say the
//! box on its LAN and hear the others, decision 0054; `off` by default), and for the layer 7 way
//! out `http-out` (the out side's address on the system segment), `http-edge` (the box's HTTP edge
//! device) and `meeting` (the meeting device and its relay: the one rule; decision 0067); see
//! [`config`].
//!
//! # Commands (lines on stdin) and events (lines on stdout)
//!
//! A command goes to the consumer that answers its first word. Keys and values are written in
//! the text form of [`text`].
//!
//! | command | answered by | does |
//! |---|---|---|
//! | `enter <admission>`, `invite`, `join <invite>`, `id` | gossip | enter the mesh of an admission the owner's tool made for this box (`BRAMBLE-ADMISSION:`, the access core's text; decision 0081): the box holds its records and is a member if they count it one; issue an invite (`BRAMBLE-INVITE:`); join with one, a member answering with the membership grant it makes; this node's id and mesh, for the owner's tool that makes its admission off the box (decision 0064). A line holding an owner secret is refused whole, and not repeated |
//! | `remove <node id>`, `leave for-good` | gossip | take back the records that bind that node's key, or this node's own: a record this node makes, admitted by the core only from one who may, kept and gossiped (decision 0081, section 6) |
//! | `records <text>` | gossip | records the owner's tool made off the box (`BRAMBLE-RECORDS:`, the access core's text: its taking back of a box, say), each inserted, kept and gossiped as a record made here; answered with how many were `taken`, `held` already and `refused` (each refusal in the core's line) |
//! | `membership <node id>` | gossip | the mesh (`mesh`), the ids of the records that bind that node's key (`records`) and the membership closure's heads (`heads`): what the owner's tool signs a taking back on |
//! | `leave` | gossip | say to every linked member, in a word signed by this node's key that each passes on once, that this node is about to stop: they see it `down` at once and cover for its copies (decision 0063). Answered `reply command=leave incarnation=<the one it left> quiet-ms=15000`; the node is then quiet for that long (no heartbeat), and takes every later line as usual. A host that stops sends it first; one that does not stop is `up` again after the quiet time |
//! | `close` | the host | close every link in order, and take or dial none from then on: the last line a host types before it ends, some time after `leave`, which itself closes nothing since the box still serves the copies the others take (decision 0063). Answered `reply command=close links=<how many>` |
//! | `put <key> <value>`, `delete <key>` | state | write the shared map (members only) |
//! | `fill <prefix> <from> <count> <value>` | state | put `count` keys, `prefix` and six-digit numbers from `from`, in one write |
//! | `get <key>` | state | read one key |
//! | `map` | state | the map's digest and count |
//! | `name [<text>]` | state | the box's name for people, stated in its facts (decision 0093): answered `name=<text>`, a value's text (a space as `%20`), so `""` for none, and `name ""` states none |
//! | `object-put <key> <bytes>` | store | store an object (members only) |
//! | `object-put-start <key> <size> <sha256>` | store | begin a put of `size` bytes whose SHA-256 is given, fed by `object-put-more` and answered as `object-put` once they all came; one at a time, given up after 30 s without bytes (decision 0072) |
//! | `object-put-more <bytes>` | store | the next bytes of the put `object-put-start` began |
//! | `object-make <key> <size> <version>` | store | store an object of `size` bytes (any a `u32` holds) made from the key, the version and the size: a SHA-256 stream, the same bytes `bramble-sim` makes for `PutObject` |
//! | `object-get <key>` | store | read an object, from this box or another; prints its hash and size |
//! | `object-delete <key>` | store | delete an object from the index |
//! | `objects` | store | how many objects this box's disk holds, and their bytes; `unsafe`, how many put through it since it started are not `safe` yet; `owed`, how many it is to hold a copy of and does not hold whole (decision 0092) |
//! | `endpoint-put <app> <replica> <address> <port> [http\|socket]` | net | publish an app replica on this box's segment (its address in this box's subnet) |
//! | `endpoint-delete <app> <replica>` | net | withdraw one |
//! | `appnet` | net | this box's subnet and transit address, its routes, the endpoints it knows and how many are live |
//! | `overview` | the host | the mesh as this box sees it, for a host that shows it (decision 0092): `boxes`, this one first, each `<node>/<up, suspect or down>` `/reserve` for one that says it comes and goes and `/name=<text>` for one that states a name (as a value's text, `,` and `/` as `%2C` and `%2F`); `apps`, each `<name>/<the label under .localhost that opens it, or ->/<replicas wanted>/<node>+<node>/<node>+<node>`, the boxes whose replica this one would send a request to, then the boxes it is placed on; `none` for a box in no mesh |
//! | `front-set <site> <a.b.c.d/len>`, `front-delete <site>` | net | set or remove a site's service address in the shared map (`-` for the boxes that state no site; decision 0030) |
//! | `contact <node id>@[<system address>]:<port> via <outer address>` | net | a box at another place, given at run time and kept as config `contact` keeps one from the boot: its contact tunnel, and a dial of its system address (decision 0059) |
//! | `front` | net | this box's site, its service address, who holds its front in this box's view, whether this box does, and the names its front holds |
//! | `app-apply <document>` | apps | apply a Deployment: its JSON in the text form of [`text`], one word, every byte kept (a document of many lines has `%0A` for its line ends) |
//! | `app-delete <name>`, `app-status <name>` | apps | delete an app; how it stands, as this box sees it |
//! | `workbench [shut\|open]` | the host | whether the box's workbench may connect to anything (decision 0096, section 7): `shut` takes it back, and what is open ends within ten seconds; answered `out=open` or `out=shut` |
//! | `stats` | the host | frames and bytes per channel, resets, deepest queue |
//! | `memory` | the glue | the component's linear memory, in bytes, and how often a reader waited for room |
//!
//! Events, one line each, `<kind> <key>=<value> ...` ([`lines::event_line`]):
//!
//! | kind | fields |
//! |---|---|
//! | `listening` | `address`, and `for=http` for the store interface's, `for=ingress` and `for=ingress-loopback` for the layer 7 router's| `address`, and `for=http` for the store interface's |
//! | `http` | `client`, `remote`, `method`, `target`, `status`, `ack` (a put's), `close=yes`: one line per answer of the store interface |
//! | `booted` | `node`, `stored` (`yes`, or `no` for a new key), `entries` (records of the shared map), `objects` (on the object disk) |
//! | `reply` | `command`, then what it gave: `mesh`, `invite`, `incarnation` and `quiet-ms` (`leave`), `links` (`close`), `version` and `writer`, `keys` `first` `last`, `value`, `digest` `count` `member`; for objects `key` and `hash` `size` (found), `absent=yes`, `unavailable=<hash>`, `deleted=yes`, or `held` `bytes`; or `refused` |
//! | `stored` | `key`, `hash`, `size`: a put's first acknowledgement (durable here, and in the index) |
//! | `safe` | `key`, `hash`: a put's second acknowledgement (two boxes, this one counted, hold it) |
//! | `replicated`, `dropped`, `unavailable` | `hash`: this box took a copy; let one go; should hold one that no linked box has |
//! | `command-error` | `reason` |
//! | `member-added`, `member-removed` | `node`: the access core counts it a member now, or no longer |
//! | `digest` | `value`, `records` (how many the box holds) |
//! | `health` | `node`, `state` (`up`, `suspect`, `down`), and `away=yes` when a member in reserve (its facts state low power or ephemeral) is `suspect` or `down`: it said it comes and goes (decision 0031) |
//! | `joined` | `mesh` |
//! | `join-refused` | `peer`, `reason` (the core's word) |
//! | `removed` | `mesh`, `record` and `by` (each taking back that ended this box's key and its issuer, `owner` or a node id; two, comma-separated, when two ended it at once), `words`: this box's key was taken back, and it can never be a member again; said again at every start. Without `record` and `by`, `words` say its admission fell with the member that admitted it, and it may be admitted again |
//! | `other-mesh` | `peer`: a box of another mesh linked |
//! | `gossip-older` | `peer`, `version`, `words`: a box that speaks version 2 linked |
//! | `access …` | the access core's own lines, as it writes them: a record not restored at a start, a record refused, a conflict (`spec/hook.md`) |
//! | `changed` | `key`, `version`, `writer`, and `deleted=yes` for a delete: one line per key of the shared map whose entry changed |
//! | `named` | `node`, `name` (`""` for none now): the name for people a box's facts state is another than before (decision 0093); not said at a boot of what the map held |
//! | `link-up` | `peer`, `dir` (`out`, `in`), `remote`, and `replaced=yes` for a session that replaced the peer's earlier one |
//! | `link-down` | `peer`, `reason` (`session ended`: karyon ended it, its keep-alive among other causes; `peer closed`, `closed`, `connection`, ...) |
//! | `link-refused` | `claimed`, `proved`, `remote`: karyon's access control refused a claimed id the transport did not prove; or `peer` (`?` if unknown), `reason=handshake`: karyon's handshake failed |
//! | `channel-reset` | `peer`, `channel`, `side` (`local`: this node's queue overflowed; `remote`) |
//! | `stats` | `channel`, `sent-frames`, `sent-bytes`, `received-frames`, `received-bytes`, `dropped`, `resets`, `remote-resets`, `refused` (frames of non-members), `queue-peak` |
//! | `memory` | `bytes`, `receive-waits` |
//! | `appnet-net` | `subnet`, `transit`: this box's network record is in the map |
//! | `route-added`, `route-removed` | `destination`, `via`, `owner` |
//! | `router-programmed` | `routes`, `segment`, `transit`: the router was asked for this table |
//! | `router-failed` | `reason`: the fabric refused |
//! | `endpoint-live` | `app`, `replica`, `owner`, `address`, `live` (`yes`, `no` with a `reason`) |
//! | `front-holder` | `site`, `node` (or `none`): who holds this box's site's front, in its view, when that changes (decision 0030) |
//! | `lan-found` | `node`, `mesh` (its id, or `unclaimed`), `address`: a box heard on the LAN, or saying something new, with config `discovery` on (decision 0054) |
//! | `lan-gone` | `node`: a box no longer heard on the LAN |
//! | `front-take`, `front-change`, `front-release` | `site`, and `address` `mac` `names`, or `holder`: this box asks for its site's front, changes it, or lets it go |
//! | `front-named` | `app`, `name`: the name this box's front holds for an app on its LAN |
//! | `front-failed`, `front-events-failed` | `reason`: the fabric refused or could not say |
//! | `appnet-conflict` | `owner`, `subnet`: two members' subnets overlap; neither is routed to |
//! | `ingress` | `client`, `app`, `method`, `status`, `replica`, `owner`, `tries`, `elapsed-ms`, `reason`: one line per request the layer 7 router answered |
//! | `ingress-retry` | `app`, `replica`, `owner`, `reason`: a replica failed a request, which goes to the next |
//! | `http-out`, `ws-out` | `device`, `method`, `target` (`<scheme>://<host>:<port>`, never a path), and `status` `bytes` `ms`, `refused`, `reason`, or `closed` `messages`: one line per request out through the out side, and per WebSocket opened and ended ([`forward`], decision 0067) |
//! | `node-contact` | `device`, `asked` (`read`, `write`), `status`: the meeting device read the node's contact or gave it one ([`forward`]) |
//! | `device-failed` | `role`, `reason`: the fabric did not start a device of the box's own (the HTTP edge device) |
//! | `app-ready`, `app-failed`, `app-cannot-run` | `app`, `template` (and `failures`): the reconciler's events of this box's replicas |
//! | `app-stand-in`, `app-step-back` | `app`: this box stands in for a box it does not count on, or steps back |
//! | `app-refused` | `app`, `why`: desired state in the map that is not run |
//! | `app-publish`, `app-withdraw` | `app` (and `template`, `incarnation`, `address`): this box's endpoint of the app |
//! | `replica-start`, `replica-ready`, `replica-failed`, `replica-stop`, `replica-orphan` | `app`, `replica`, and `image` `address` `after-ms` `reason`: the app host |
//! | `error` | `reason` |
//!
//! # Imports
//!
//! Standard WASI 0.3 (`wasi:sockets` TCP for links and the store interface, `wasi:clocks`, `wasi:random`, `wasi:cli` stdin and
//! stdout), `wasi:config/store` for the config, `bramble:node/state` for the keyed store,
//! `bramble:node/objects` for the object disk and `bramble:node/fabric` for the box's router and
//! app replicas (served by `bramble-fabric` in the same box), `bramble:node/discovery` for the
//! box's LAN (served by `bramble-mdns` in the same box, called only with config `discovery`
//! on), and `wasmnet:sockets-ext/tcp` for
//! `TCP_NODELAY` on link sockets (served by the box's netstack; its one wasmnet-specific import,
//! decision 0021). Exports
//! `wasi:cli/run@0.3.0`.

#![deny(unsafe_code)]

pub mod apphost;
mod apps;
pub mod clients;
pub mod config;
mod consumer;
pub mod forward;
pub mod front;
mod gossip;
pub mod host;
pub mod http;
#[cfg(any(test, target_arch = "wasm32"))]
mod inbound;
pub mod ingress;
pub mod lan;
pub mod lines;
pub mod link;
mod made;
pub mod net;
mod objects;
mod s3;
pub mod signin;
mod state;
pub mod store;
pub mod text;
pub mod tunnels;
pub mod workbench;

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;
#[cfg(any(test, target_arch = "wasm32"))]
mod links;

pub use host::{Effect, Host};
