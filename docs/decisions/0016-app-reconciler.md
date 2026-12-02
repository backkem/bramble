# 0016. Apps: a reconciler on every box, Deployment-shaped desired state, rendezvous placement

Status: accepted for the app-reconciler rung (`bramble-apps`). The formats are in
`docs/protocol.md` ("Apps").

## Context

The general app is a stateless component with at least two replicas and its state in the
store (PLAN, "After v0: the layers"). Someone has to decide which boxes run those replicas and
keep that true as boxes come and go, with no master and on both sides of a split. The owner
wants desired state in Kubernetes object shapes where that is cheap, so familiar tools can write
it later; stock Kubernetes as the control plane is not wanted, since one datastore means a
master. This rung is that decision-maker, a consumer of the clustering basics like the store
(ADR 0011): members, health and incarnations from gossip (ADR 0006), desired state and endpoints
in the shared map (ADR 0009). Starting and stopping a replica (on the fabric, its own device) is
the app host's job, the next rung; the routing of requests to replicas is the app network's.

## Decisions

### One machine, `Reconciler`, with no messages of its own

`Reconciler::boot(config, id, incarnation, now)`, `handle(now, input) -> outputs`,
`next_deadline()`. Inputs: members, the avoid set, health, incarnations, desired-state records,
endpoint records, what the app host says of a replica (started, ready with an address, failed),
the owner's apply, delete and status, and the map's answer to a desired-state write. Outputs in a
fixed order: publish and withdraw (endpoint writes), desired-state writes, stops, starts,
replies, events. So a box's endpoint for a new template replaces the old one before the old
replica stops, and an endpoint is withdrawn before its replica stops.

Every box reads the same desired state and decides **locally** what it should run. Boxes
coordinate only through the map and gossip: there is no channel, no message, nothing to
authenticate beyond what the map and gossip already do. A box with no app wanted has no timer.

### Desired state: a Deployment subset, as written, refused by path

Under the shared key `apps/<name>` the value is the JSON text of an `apps/v1` Deployment, kept
exactly as given (within the map's 16 KiB value cap). The subset: `apiVersion`, `kind`,
`metadata.name` (a DNS label, equal to the key's name), `metadata.namespace` (`default` only),
labels and annotations (kept, not acted on), `spec.replicas` (0 to 16, 1 if absent),
`spec.selector.matchLabels` (required, each on the template), `spec.template.metadata.labels`,
and exactly one container with `name`, `image`, `args`, `env` (`name`, `value`) and `ports`
(`containerPort`, `protocol`, `name`). The exact rules are in the protocol document.

- **Everything else is refused, by path, unless it asks for nothing** (`null`, `{}`, `[]`). A
  Deployment with a `spec.strategy` or a container's `resources` is not taken, and the refusal
  names `spec.strategy` and `spec.template.spec.containers[0].resources`, so nobody believes a
  rolling-update strategy or a limit is honoured. Empty values are taken because `kubectl`
  writes them (`creationTimestamp: null`, `strategy: {}`, `resources: {}`, `status: {}`), and
  they ask for nothing.
- **The text is the record.** It is not re-encoded: what the owner wrote is what every box
  reads, and the facade can serve it back. What is ours is the template's canonical encoding
  (ADR 0003 rules: versioned, fixed-width, length-prefixed) and its id, which endpoints carry.
- **The JSON reader is our own**, about 300 lines: strict RFC 8259, duplicate member names,
  lone surrogates, a byte-order mark and trailing text refused, at most 16 deep, at most 16 KiB,
  no panic on any bytes (a property test feeds it arbitrary and mutated bytes). Not chosen:
  `serde` and `serde_json` (`no_std` with `alloc` works, but the refusal by path needs a walk of
  a generic value anyway, `deny_unknown_fields` names only the first unknown field, and a
  dependency would have to be pinned and kept for a reader this small).
- **Desired state in the map that is refused is not run**, on any box, and every box says why
  (`Event::Refused`). Only another tool writing the map directly can put such a value there
  (the machine refuses an apply it cannot read). Not chosen: keeping the last valid version,
  which would make what runs depend on each box's history, not on the map.

### An image is a name the host resolves

The template's `image` is a string the app host turns into component bytes. How the bytes reach
a box is not designed here; they will live in the store, as objects named by the image, which
already keeps whole objects on two boxes and reads them from anywhere. *0017:* on the node an
image is a name `bramble-fabric` resolves from images its embedder declares (a catalog
component and its settings); what taking one from the store would need is listed there.

### Last writer wins on the whole object

The map's rule applies to the app's one key: two owners editing one app on both sides of a split
keep one edit, the same one everywhere after the heal, and the other is lost whole (never the
count of one with the image of the other). Each side runs its own version meanwhile. A
mergeable form (a value per field with its own version, or a CRDT of the object) would keep
both edits when they touch different fields, and still pick one for a field both changed. Per-
writer keys (`apps/<name>/<writer>`) would keep every edit and leave the choice to a rule every
box applies when reading, at the cost of a key per writer and a rule nobody wrote. Neither is
needed for the first apps.

### Placement: rendezvous over the eligible members; a replica is an app on a box

For each app, the eligible members (members minus the avoid set) are ranked by
`SHA-256("bramble-apps place" 00 ‖ len ‖ name ‖ node id)`, highest first, and the first
`replicas` are **chosen**. Every node computes the same ranking from the same members, in any
order of arrival (a law), and health never enters it. A box that joins enters an app's chosen
set with probability `replicas / n` and pushes out exactly one box; a box that leaves is
replaced by the next in the ranking; nothing else moves (a law).

**Departure from the brief: no slot numbers.** A replica is named by its app and its box. A
slot number per position in the ranking would shift every slot after a box that joins, and
slots chosen per slot by separate rankings cascade when one moves; with the box as the name,
a change of one box moves one replica. A box runs at most one replica of an app (two while it
replaces one), so its endpoint for the app is one key it owns, and withdrawing it is one
tombstone. A changed count adds or removes boxes at the end of the ranking.

### Standing in: health, or no ready replica, for the stand-in interval

A node **skips** a box it has seen `down` for `stand_in` (30 s), or that it has counted on to
run the app and seen without a valid endpoint for it for `stand_in`; it never skips itself. The
**placed** boxes are the first `replicas` of the ranking it does not skip, and a box runs a
replica if it is placed in its own view. The second reason covers a box that is up but cannot
run the app (its starts fail): the next box stands in for it, as for a box that is off.

### Stepping back: only once every placed box is ready

A box that runs a replica it no longer owes (a stand-in whose box came back, a box after a
scale-down or a placement move) stops it at once if it is not ready, and, if it is ready, only
once every placed box, in its view, has a valid endpoint naming the current template and is not
`down`. Two boxes cannot step back on each other: a box that is not placed in its own view has
`replicas` boxes ranked above it that it does not skip; a box ranked lower that counts it as
placed must count itself too, since it never skips itself. So protocol action alone never takes
an app below its wanted number of ready replicas on the boxes a stopping box can reach. Views can
still be wrong after a fault (a crashed replica whose withdraw has not arrived, a box not yet
seen down); the simulator measures that window and I21 allows exactly it.

### Endpoints carry the publisher's incarnation

Found by the crate's laws before the simulator ran: a box that crashed left its endpoint in the
map (an owned key only its owner can delete). When it came back, the others saw it `up` again
with an endpoint naming the current template, and the stand-in stepped back before the box had
started anything: zero ready replicas (`a_stand_in_steps_back_only_once_the_box_is_ready`,
shrunk to three boxes, one replica). A timer ("trust an endpoint only after the box has been up
for a while") would guess at map latency. Instead each endpoint record carries the publisher's
**incarnation** (gossip's, raised at every boot and persisted), and a node counts a record only
if its incarnation is the one its gossip holds for the box now. Gossip learns a new incarnation
from the same heartbeat that makes the box `up` again, so there is no window. This needed one
additive function in `bramble-gossip`, `Node::incarnation`; the host feeds it to the
reconciler when it changes. A box that learns it booted from older state (gossip raises its
incarnation) publishes its endpoints again.

### At least, not at most

Views lag and splits happen. More replicas than wanted can run for a while: a stand-in that has
not stepped back yet, two boxes whose health views differ, a template change (every box surges),
and on both sides of a split each side runs its own wanted number. The guarantee is **at least
the wanted number once quiet, on the placed boxes**, never at most. An app that must run at most
once (a single writer, a scheduler) needs agreement, which the mesh does not have.

### Change

- **A new template**: every box that owes a replica starts one of the new template beside the
  old one, publishes the new endpoint when it is ready (replacing the old one in one write), and
  then stops the old one. An old replica that is not ready is stopped at once. **What it
  guarantees:** an update never takes an app below the ready replicas it had (each box keeps its
  old replica until its new one is ready), and an update that never becomes ready (a bad image)
  leaves the old version running everywhere. **What it does not:** order between boxes, or a
  limit on the surge: up to twice the wanted number run during the update.
- **A new count** adds or removes boxes at the end of the ranking; removed boxes step back.
- **A deleted app** stops everywhere at once, and endpoints are withdrawn.
- **A failed replica** is started again after a backoff doubling from 1 s to 30 s. After three
  failures in a row the box reports `CannotRun` and keeps trying; the others stand in once it
  has gone without a valid endpoint for the stand-in interval, and step back once it runs the
  app again.

### Nothing to boot from but the map

The machine keeps nothing on disk. After a restart it rebuilds what it owes from the members,
the desired state and the endpoints; its replicas are gone with the box, so it withdraws its own
endpoints from before at first sight.

### What the endpoint record must carry

The record's encoding belongs to the app network rung. The reconciler needs from it, decoded by
the host: the box (the owner of the key), the app's name, the template id of the ready replica,
and the incarnation it was published in; a tombstone for "none". It hands back an opaque address
blob for the router. One record per box and app, under the box's owned keys, so only the box can
write it and a withdrawal is a delete. The simulator uses a stand-in record (protocol document).
*0017:* the node's record is the app network's endpoint, version 2, under `ep/<app>/managed`.

## Not chosen

- **A scheduler on one box.** It needs that box up and reachable to place anything; on the small
  side of a split nothing could be placed, and its state would need a failover.
- **A leader.** Electing one needs agreement, which a split blocks, and the result is the
  scheduler above with extra steps.
- **Stock Kubernetes as the control plane.** One datastore (etcd) is a master, and its quorum
  stops working on the small side of a split. A Kubernetes-shaped facade over this machine is the
  cheap path (below).
- **Placement by health.** Replicas would move whenever a box is `down` for a moment (a flap, a
  nap) instead of after the stand-in interval; the mutation check shows I24 catching it.
- **Per-slot rendezvous** (slot `k` takes the best box not taken by a lower slot). It cascades: a
  box that wins slot 0 frees one that lower slots then move to.

## For app authors

Plainly, what can happen to an app in this cut:

1. **More replicas than you asked for**, for a while: during an update (up to twice), after a box
   returns (until its stand-in steps back), on both sides of a split (each side runs the full
   count). Never rely on being the only replica.
2. **Fewer for a while after a fault**: a box that crashes takes its replicas with it; others
   stand in after the box is `down` (about 15 s) plus the stand-in interval (30 s).
3. **An edit can be lost**: two edits of one app on both sides of a split keep one, the same
   everywhere.
4. **A version runs on one side of a split that the other side does not**, until the heal.
5. **Stale endpoints**: a box that is off cannot withdraw its endpoint; a router must skip
   endpoints of boxes it sees `down`, and of earlier incarnations. *0017:* the layer 7 router
   does (it skips any owner not `up`, and any record not of its owner's current incarnation).
6. **No order in an update**: every box replaces its replica at once, each on its own. *0017:*
   through one box's router a client still sees one version, then the other: the router skips
   older templates once a replica of the wanted one is live.
7. *0017:* **Your environment is your config.** On wasmnet a replica gets no environment
   variables and no arguments: each `env` entry is a config key of the device (`wasi:config`),
   and a template with `args` cannot run.

## In the simulator

`bramble-sim` runs a reconciler beside gossip, the replica and the store on every node, with an
app host: a start takes 20 to 300 ms and is then ready, or fails if the box's starts fail; a
ready replica may crash (a random fault); a box that crashes loses its replicas; a sleeping box's
replicas are frozen with it. The host feeds the reconciler members, the avoid set (owned fact
`intermittent`), gossip's health and incarnations, desired-state and endpoint records as the
replica's map changes, and carries publish, withdraw and apply as map writes. Scenarios gain
`Apply`, `DeleteApp`, `CrashReplicas`, `StartsFail`, `Unplug` (a box off for a while, named by
number or by its rank in an app's placement) and `ExpectReady`, and the expectation `App`; they
stay plain data. Runs without apps keep their trace hashes (the pinned run is unchanged).

| | Invariant | When it is checked |
|---|---|---|
| I20 | App placement: once still for `state bound + down + stand_in + backoff_max + start + 5 s`, every app has exactly its wanted number of ready replicas, of its template, on the placed boxes (computed from the document: the chosen ones, skipping boxes that are off or cannot run it), with one endpoint each from a running box and no others; a box runs nothing else; an app not wanted runs nowhere and has no endpoint; an intermittent box runs nothing | every 100 ms; the end |
| I21 | Availability: a box stops a ready replica only while at least `min(wanted, room)` other ready replicas of the app run on the boxes it can reach (`wanted` by its own desired state; `room` the eligible running boxes there that can run it), unless a fault (a replica crash, a box off, a link down) happened within `state bound + down + start + margin` | every stop |
| I22 | Intermittent boxes: a box whose map says it is not to be counted on starts no replica | every start |
| I23 | Endpoints: a box publishes an endpoint only for a replica its host told it is ready, of that template | every publish |
| I24 | Standing in: a box starts a replica that placement, in its own view (its members, avoid set and desired count), does not give it only once a chosen box has been away from it (off, out of its reach, unable to start replicas, or without a ready replica) for the stand-in interval, now or until lately (within the state bound); replacing a replica it already runs is not a new stand-in. Health alone never moves a replica | every start; away times sampled every 100 ms |
| I6 | Determinism covers the reconcilers and app hosts | as before |

In I20 an endpoint counts only if its incarnation is its box's current one, as in the machine.

Two checks were tightened by the first mutation run. I21 skipped every stop for the stale window
after the "last fault", and that started at time 0, so the first 25 s of every run (every apply
and every update in the scripted scenarios) went unchecked: replacing all replicas at once (M5)
passed. The last fault is now "none" until one happens. And nothing checked that placement
ignores health (M1): once health settles placement is right again, so I20 cannot see it; I24 is
the check that can, at the moment a replica is started. In `its-box-is-unplugged` replicas take
0.5 to 3 s to start (a component compiled at start, say); with 20 to 300 ms the returning box was
often ready before its links were up, and an early step-back (M2) got through four runs in five.

| Scenario | Nodes | What happens |
|---|---|---|
| `an-app-on-two-boxes` | 5 | applied on one box; two replicas ready on the chosen boxes, endpoints published |
| `its-box-is-unplugged` | 5 | the first chosen box is off from 10 s to 70 s; another stands in (checked at 58 s) and steps back when it returns; starts take 0.5 to 3 s |
| `scale-up-and-down` | 5 | 2, then 3, then 1, applied on different boxes |
| `a-new-version` | 5 | the image changes, and changes again 100 ms later |
| `both-sides-edit-the-app` | 6 | each half of a split applies its own image; each half keeps two ready (checked at 60 s); one version everywhere after the heal at 65 s |
| `a-laptop-runs-nothing` | 5 | one box says it is not to be counted on and sleeps three times; four replicas on the others |
| `the-app-is-deleted` | 4 | three replicas, deleted from another box; a second app stays |
| `a-box-that-cannot-run-it` | 5 | every start fails on the first chosen box until 80 s; another stands in (checked at 70 s), then steps back |
| `apps-in-rough-weather` | 7 | three apps applied, updated, scaled and one deleted, under flaps, random partitions, crashes and replica crashes |

## Measures

From 500 RNG seeds per scenario (`bramble-sim NAME --seeds 0..500`), all passing. Times are
p50 / p90 / p99 / max in milliseconds. A modelled start takes 0.5 to 3 s in
`its-box-is-unplugged` and a few hundred milliseconds elsewhere.

| Scenario | Apply to ready | Stand-in after a box is lost | More than wanted ready | Map bytes per run |
|---|---|---|---|---|
| `an-app-on-two-boxes` | 234 / 303 / 327 / 334 | – | 0 | 502 |
| `its-box-is-unplugged` | 2,239 / 2,859 / 3,014 / 3,028 | 46,121 / 47,103 / 47,387 / 47,522 | 0 / 100 / 100 / 100 | 782 |
| `scale-up-and-down` | 143 / 286 / 326 / 334 | – | 0 | 1,316 |
| `a-new-version` | 234 / 305 / 328 / 335 | – | 0 / 0 / 0 / 100 | 1,412 to 1,506 |
| `both-sides-edit-the-app` | 292 / 42,168 / 42,275 / 42,355 | – | 12,900 / 13,200 / 13,300 / 13,400 | 1,699 to 1,793 |
| `a-laptop-runs-nothing` | 279 / 317 / 332 / 337 | – | 0 | 690 |
| `the-app-is-deleted` | 235 / 307 / 325 / 334 | – | 0 | 1,150 |
| `a-box-that-cannot-run-it` | 30,176 / 30,295 / 30,327 / 30,333 | – | 0 / 100 / 100 / 100 | 642 |
| `apps-in-rough-weather` | 224 / 4,809 / 18,712 / 39,696 | 10,879 / 19,673 / 29,497 / 42,730 | 0 / 200 / 6,200 / 11,700 | 7,221 to 8,370 |

- **Standing in** takes the 15 s `down` bound, the 30 s stand-in interval, and a start: about
  46 s after a box is lost.
- **A box that cannot run an app** is stood in for after the same 30 s, so the app reaches its
  wanted number about 30 s after the apply.
- **A split** runs the full count on each side: in `both-sides-edit-the-app` more than the
  wanted number is ready for about 13 s, until the heal settles which edit stands.
- **Idle:** state traffic in every quiet window is 0 bytes per second. The reconciler has no
  messages of its own.
- The 10,000-seed matrix (44 scenarios) takes about 45 s on 24 threads.

## Mutation check

Each mutation is a one-line edit to `bramble-apps`, run over the nine app scenarios at RNG
seeds 0..100 and then reverted. An unmutated baseline passes every scenario at every seed, and
every mutation is caught.

| | Mutation | Caught by | Where |
|---|---|---|---|
| M1 | Placement by health: boxes seen `down` are not ranked | I24 | `its-box-is-unplugged`, `both-sides-edit-the-app`, `apps-in-rough-weather`: every seed |
| M2 | A stand-in steps back before the chosen box is ready (only health asked) | I21 | `its-box-is-unplugged`, every seed |
| M3 | An endpoint published before ready | I23 | all nine, every seed |
| M4 | A deleted app left running | I20; I24 | `the-app-is-deleted` every seed; `apps-in-rough-weather` 92 of 100 |
| M5 | All replicas replaced at once on a new version | I21 | `a-new-version`, every seed |
| M6 | A box's endpoints from before its boot not withdrawn | I20 | `apps-in-rough-weather`, 20 of 100 (first at seed 12) |
| M7 | The avoid set ignored | I22 | `a-laptop-runs-nothing`, 68 of 100 |
| M8 | Endpoints counted whatever their incarnation | I21 | `its-box-is-unplugged`, 53 of 100 |

The first run of this check missed two mutations, which is why two checks changed. M1 was not
caught at all, so I24 was added: a box starts a replica outside its placement only after a
chosen box has been away for the stand-in interval. M5 was not caught because I21 ignored every
stop until the first fault; it now checks from the start.

## Findings

Three seeds of `apps-in-rough-weather` failed its expectations (found in O5's runs, on main as
well; the 10,000-seed spread does not run them).

- **Seeds 1308 and 1862: the simulator's owner.** An app ended one replica short. In both, the
  box the owner applied on (`api:2` on n1 at 100 s; `web:3` on n6 at 75 s) crashed 1 or 2 ms
  later with the reconciler's desired-state write in progress. The write was lost and the
  reconciler never replied `Applied`, which is right: the apply was not in the map. The
  simulator's owner took no answer as done and still expected the new count. The owner now sends
  an apply or delete again when the box it gave it to went down without answering, as a person
  at a console would; both seeds pass.
- **Seed 849: last writer wins, as decided (above), against an owner who expects wall-clock
  order.** Still parked. n0 was off from 74.4 s to 89.7 s. At 76.5 s n5 applied `job:2` (its
  first try at 60 s waited for n5 to come back), and every box n5 could reach took it in. n0
  booted at 89.7 s with no links yet, and at 90 s the owner deleted `job` on it; n0 wrote the
  tombstone with the next counter of its own clock, which had not seen n5's write, and replied
  `Deleted`. 88 ms later n0's first link came up, repair brought n5's apply, and it beat the
  tombstone by its greater counter, on every box. The maps agree; the delete is acknowledged and
  undone. By the map's rules the two writes were concurrent (neither writer had seen the other's),
  so either may win; the owner, who deleted 14 s after the apply, expects the delete. Two ways
  out, for the owner to choose: the node takes an owner's apply or delete only once its map has
  been in touch with a peer since boot (a box that is alone writes as now, so a split still
  works), or versions carry the writer's wall clock in the counter (a hybrid logical clock: the
  bytes stay, the rule for a new counter becomes the greater of the clock plus one and the
  milliseconds now, and real-time order wins whenever clocks are closer than the gap between
  writes). Replay: `cargo run --release -p bramble-sim -- apps-in-rough-weather --seed 849
  --trace`. **Settled 2026-12-01 (decision 0033):** the owner chose the hybrid logical clock;
  the delete now carries 90 s of n0's clock and wins everywhere, and seed 849 passes.

## What a Kubernetes API facade would need

A small server on any box that speaks enough of the API for `kubectl apply`, `get` and `delete`:

- **Object shapes.** `apps/v1` Deployment (the subset, refusing the rest as here), and later
  `v1` Service and ConfigMap. Server-set metadata it would have to make up: `uid`,
  `resourceVersion` (the map version of the key would do), `generation`, `creationTimestamp`
  (needs a wall clock), `managedFields`. Server-side apply's field ownership, or client-side
  apply's `last-applied-configuration` annotation (which this subset keeps as an annotation).
- **Discovery**: `/api`, `/apis`, the resource lists `kubectl` asks for first.
- **Watches**: a stream of changes per resource from a `resourceVersion`, which maps onto the
  map's change events for the `apps/` prefix on that box.
- **Status**: `status.replicas`, `readyReplicas`, `updatedReplicas`, `availableReplicas`,
  `observedGeneration` and conditions, from that box's view (`Reconciler::status`): the
  endpoints in its map. Different boxes may answer differently while views lag.
- **Namespaces** beyond `default` (a prefix in the key), **authentication** (none exists yet).

## What stronger guarantees would need

- **At most one replica.** It needs agreement on who runs it: a lease held by one box and
  renewed, granted by a quorum of members (the `cas` primitive of PLAN), with the runner stopping
  when it cannot renew. On the small side of a split the app stops; that is the price.
- **An ordered rollout** (one box at a time, or `maxSurge`/`maxUnavailable`). Without agreement a
  box can still wait for the boxes ranked above it to have a ready replica of the new template
  (the endpoints carry it), which orders an update when views agree and stalls, not breaks, when
  they do not. It costs a rule per position and a slower update; not needed for the first apps.
- **Readiness the router can trust across boxes**: endpoints withdrawn by others for a box that
  is gone for good, which needs removal (rung 4) or a key the mesh may delete for a dead member.
