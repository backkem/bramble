# 0058. Two tabs, one mesh: each tab a ground of its own, joined at the Internet by a data channel

Status: accepted and built for rung T2 ("Two tabs, linked by hand", the tabs ladder in
`PLAN.md`), 2026-12-05. The owner's questions, at the end, were answered at the checkpoint as
recommended. Builds on 0056 (a data channel carries the fabric's frames; the meeting seam), 0057
(a box described once; the page checked against its vectors), 0019 and 0025 (sites, system
addresses, the entry tunnel, pair tunnels), 0026 and 0030 (an app and a front per site), 0024,
0027, 0032 and 0041 (the page, its run, its records). Its words are the glossary's; new:
**ground** (of a tab), **host tab** and **joining tab**.

## Context

A run of the page is seeded (`?seed=`, 1 by default) and every tab is the same world: the same
boxes with the same keys, numbers and addresses. Two tabs linked as they were would be two copies
of one set of boxes. The ladder's goal is one mesh across tabs, first linked by hand, later found
by a passkey (T3 to T5). wasmnet's page binding hands frames out at a port since `bbb5f7f` (ask
62: `Network.setEdge`, `RunOptions.onEdge`; frames go in with `inject`), so a page can carry its
fabric's frames over the browser's own `RTCPeerConnection` (0056, section 2, the page's row).

## The answer in brief

- **Each tab a ground of its own.** A linked tab draws, when it starts, a seed (the boxes' keys)
  and from it the few values another tab must not share: each home router's outside address and
  MAC, each box's system address and each place's site label (`web/src/ground.ts`). The world's
  shape (two places, three boxes and a fourth to add, the visitors, the app) and every LAN's
  addresses stay as they are. A page not linked has no ground and is the page as before.
- **The other tab attaches at the Internet.** Each tab's Internet switch `wan` gets a third
  cable to a one-port stand-in, `far`, whose port is wasmnet's edge (`web/src/edge.ts`). Two
  tabs' Internets become one: four home routers on one segment, two tabs' sites meeting across it
  as the scenarios' two sites do (0019's entry tunnel and contact, 0025's pair tunnels). Nothing in
  the node, the fabric or the scenarios changes.
- **The link** is one `RTCPeerConnection` per tab with two negotiated data channels: `frames`,
  unordered and never retransmitted, one Ethernet frame (at most 1,514 bytes) a message, both
  ways; `owner`, reliable, for the two owners' few lines (an ask for invites, the answer).
- **The meeting** is 0056's seam (`post` an envelope, `listen` for one) with 0056's `bwm1`
  envelope, and two stand-ins: a `BroadcastChannel` named for the room (two tabs of one browser)
  and the person (each envelope as text, copied). The joining tab offers and resends every second;
  the host answers every offer. Checked both ways, the second across two browser contexts that
  share nothing.
- **One mesh by invites carried over the link.** The host tab claims as today. The joining tab
  makes no box until its owner is given, over `owner`, the host's contact and one invite per box;
  then each of its boxes joins the host's mesh through the host's entry tunnel. Membership does not
  change (T5's).
- **Behind a switch.** Only `?tabs=host` or `?tabs=join` makes any of it, and its code is loaded
  on demand: a page without the switch fetches, opens and draws nothing new, and its checks pass
  unchanged.
- **Frames put in are inputs.** A linked run always keeps a SHA-256 over them; asked to
  (`&keep=1`), it keeps the frames too, and then replays from its seed, ground, actions and
  frames, in a network without the edge.
- **Measured** (section 9): the link opens in about a third of a second, every box of both tabs
  sees every other `up` 2.3 to 4.9 s after it; at rest two linked tabs exchange about 300 frames a
  second each way.

## 1. Each tab a ground of its own

What the page's world is made of, and what a second tab joined to it may not share:

| Part | Unlinked | Linked | Why |
|---|---|---|---|
| The simulator's seed | `?seed=`, 1 | **drawn** (or `&seed=`) | the boxes' keys, and so their node ids, come from it |
| Each home router's outside address | `203.0.113.<s+1>/24` | **drawn** in `198.18.0.0/15` | four routers on one Internet segment: ARP and the tunnels' outer addresses must be unique; RFC 2544's /15 holds 131,070 hosts, `203.0.113.0/24` 254 |
| Each home router's MAC | `02:00:00:04:<s+1>:00` | **drawn** | the same segment: a switch learns MACs |
| Each box's system address | `fd62:7261:6d00::<i+1>` | **drawn**: 48 bits in the system /48, then `1:<i+1>`, no group 0 | node links go there (0019); a mesh's boxes must not share one; the glossary says a real host's is drawn at install |
| Each place's site label | `home`, `cabin` | **suffixed**: `home-<4 hex>` | replicas, copies and fronts are spread and held per label (0026, 0030): two tabs' homes must not be one site |
| The places, boxes, visitors, app | two places, 3 + 1 boxes | stay (since decision 0062: one place, its three boxes and the one it may add behind one home router) | the world's shape; another place is a change to `world.ts`, not to the link. Decision 0062 made a linked tab one place, so that the store's two copies are in two tabs |
| Each LAN's addresses (`10.0.0.0/24`, `fd00:1a::/64`), the boxes' and visitors' MACs, ports, devices' names | | stay | each LAN is behind its own home router, as the two places of one tab already are, which share these ranges (0019 chose that on purpose); names are per simulator |
| The Internet's latency | 10 ms a cable | stays | the far side's cable is one more of them |

The ground is a function of the seed (`drawGround`, splitmix64), so a linked run is still decided
by its seed and its inputs. Two tabs at two seeds share an outside address with a chance of about
1 in 16,000, a label likewise, system addresses about 1 in 10^13; nothing checks across tabs (a
collision is a run that does not join; the node says `system-conflict` for a system address).
T4's tabs that find each other would want a check at the meeting.

**`bramble-box`.** The page keeps its one copy of the wiring (`boxConfig`), checked against the
crate's vector (0057, way (a), rung T1) for the page without a ground. The ground's values are
the ones `bramble-box` fixes from a box's index (`system_address`) or leaves to the host (the home
router's outside address): when the controller component (0057, (c)) runs `wiring` in the page,
`Place` would take a drawn system address as well as an index. No crate changes here. (Done by
decision 0089, 2026-12-23: `Place::drawn`, in this form, drawn by the native host when a box's
directory is new and kept there.)

## 2. Where the other tab attaches, and why there

```text
 tab A (host)                                              tab B (joining)
 lan0 ─ gw0 198.19.x ─┐                                 ┌─ gw0 198.19.y ─ lan0
                      wan ─ far ═══ data channel ═══ far ─ wan
 lan1 ─ gw1 198.19.x+1┘   (edge)    `frames`      (edge)  └─ gw1 198.19.y+1 ─ lan1
```

- **At the Internet**, because that is where two sites meet in the scenarios (`wan.rs`,
  `sites.rs`): each site a home router on the Internet switch, translating; boxes linked by
  tunnels between the routers' outside addresses, a newcomer coming in through the reachable
  box's entry tunnel and its port forward (0019), pair tunnels after (0025). A second tab is two
  more sites on the same Internet, and every mechanism the scenarios check applies unchanged: the
  joining tab's boxes are newcomers at other sites, nothing more.
- **The stand-in** is a switch with one port, cabled to `wan`'s port 2 with the Internet's
  latency; its port is the edge (wasmnet's "Edges": the binding copies every frame transmitted
  towards it, with the instant it left at, before virtual time moves on). The far side's latency
  is that cable on the receiving side plus the channel.
- **Not chosen:** a LAN (the other tab's boxes on this tab's LAN would collide on its host
  numbers, cross its multicast DNS and fronts, and not be a site of their own); a box's system
  segment or app segment (no host seam exists there, and the node would see a second network);
  a karyon transport (0056, section 8: node links only, no app space).

## 3. The link, and the size of a frame

- `RTCPeerConnection({ iceServers: [] })`: two tabs of one browser, or one machine, need host
  candidates only; across networks a STUN server goes here (T3). Chromium chose a pair of `host`
  candidates in every run, with no flag (its host candidates are multicast DNS names).
- `frames`: `negotiated: true, id: 0, ordered: false, maxRetransmits: 0`. A message is one frame,
  as the edge hands it out: an Ethernet frame without its check sequence, at most 1,514 bytes at
  the Internet cables' MTU of 1,500. **The two-datagram caution (0056, section 5):** Chrome's SCTP
  fragments a message under its path MTU, so a frame over about 1,150 bytes goes as two datagrams,
  and with no retransmission the loss of either loses the frame. Observed: the largest frame sent
  was 1,514 bytes in every run; 30 of 1,690 frames from the host and 8 of 1,500 from the joining
  tab were over 1,150 bytes in the first minute (the store's object copies and map syncs; the
  rest are tunnel checks, gossip and TCP's small segments). The browser counted 1,691 messages
  against 2,414 datagrams on the pair: the difference is SCTP's acknowledgements and the `owner`
  channel as well as split frames, which its statistics do not separate. **What a lost frame
  costs** is what it costs on a cable: the routers' tunnels carry Geneve in UDP and their checks
  run in rounds of 100 ms; inside, the node's TCP sends again. Between two tabs of one browser no
  frame was lost in any run (section 9). A box's links would take an MTU of about 1,100 where loss
  is common; not done here.
- `owner`: `negotiated: true, id: 1`, ordered and reliable: lines of JSON, `{"want":"invites",
  "boxes":3}` from the joining tab, `{"mesh":{"contact":…,"invites":[…]}}` from the host.
  Negotiated ids, so a carrier at the other end needs no in-band announcement (section 8).
- **Two clocks.** Each tab paces its own run to the wall clock (four to one by default); their
  virtual times do not agree and nothing makes them. A frame that reaches a run mid-step is put
  in at the end of that step, one nanosecond after its deadline: the far side is an Internet whose
  delay is the channel's wall delay times the pace, plus up to one step (50 ms of virtual time).
  A paused tab is a cut: the other's frames wait in its run's queue (4,096 at most, then dropped
  and counted), and its boxes suspect the paused tab's.
- **Back pressure.** A frame handed out while the channel is not open, or has more than 1 MiB
  buffered, is dropped and counted. None was in the checks.
- **The Worker.** The run is a Worker and `RTCPeerConnection` is not offered in one in Chromium:
  the page holds the connection and passes frames to and from the run as messages.

## 4. The meeting

0056's seam, in the page (`web/src/tabs.ts`): `post(envelope)` and `listen(heard)`, a room of
exactly two peers that carries opaque envelopes and keeps none, with 0056's envelope (`bwm1`,
kind, an 8-byte session, the SDP with every candidate: no trickle).

- **The joining tab offers** and posts its offer every second until an answer for its session
  comes; **the host answers** every offer, the same answer for a session it has heard, and a new
  link for a new session while none is open. A meeting that loses everything before the other
  peer arrives fits.
- **Stand-ins:** a `BroadcastChannel` named `bramble-tabs-<room>` (`&room=`, default `bramble`),
  for two tabs of one browser; and the person (`&meet=hand`): each tab shows its envelope as text
  (base64), and takes the other's pasted. The check does the person's part across two browser
  contexts that share no storage and no channel, which is what a signaller will carry.
- **Roles are given** (`?tabs=host`, `?tabs=join`), not found.

## 5. One mesh

- **The host tab** runs as unlinked: its owner claims on box 0, makes its other boxes with box 0
  as their contact and invites them. Asked over `owner` for invites (an action of its run,
  `invites`), it types `invite` on box 0 once box 0 is a member, once per box asked for, and
  answers with box 0's contact (its node id, its system address, its outside address and the
  tunnel port, 0019) and the invites. A joining tab that asks again (reloaded, or another) is
  given new invites.
- **The joining tab** makes no box until its owner has them (an action of its run, `mesh`); then
  makes its boxes of the start at once, each with the host's contact, and types `join <invite>` to
  each once it has booted. Each joins through the host's entry tunnel, as the newcomer of 0019's
  scenarios does; pair tunnels follow (0025). When every box of its own lists every member, its
  owner sets its own places' service address (`front-set <label> 10.0.0.250/24`): a front per
  place, in its own tab. A box the person adds there is made with the host's contact and joins
  with an invite from the joining tab's box 0, a member like any other.
- **The app** is applied by the host once the joining tab's boxes are members, with as many
  replicas as places across both tabs (four); the reconciler, which spreads by site label, ran one
  at each place in every run.

## 6. What a linked run records, and how it replays

- The run makes the stand-in and its cable in a linked tab only, before any box; the edge itself
  changes nothing the network records (wasmnet's "Edges").
- **Frames put in are inputs.** The run always keeps a SHA-256 chained over them (each frame's
  step, instant and bytes, in order; `Done.edge.digest`) and their counts. Asked to (`&keep=1`),
  it keeps the frames themselves, up to 200,000 frames and 64 MiB, after which it stops keeping
  them. Not asked, it keeps none: at rest two linked tabs exchange about 18,000 frames a minute
  each way, which no tab should hold unasked. The two owners' lines reach the run as actions
  (`invites`, `mesh`) and are recorded with their steps, as every action is.
- **A linked run replays** from its seed, its ground, its actions and its frames, at speed 0, in
  a network that has the stand-in but no edge: the frames are put in at the same steps and
  instants, after the step's run and before its actions, as live, and so give the same journal.
  Each frame is put in one nanosecond after the step's deadline, after `now()`, which wasmnet's
  replay needs. The frames handed out are the run's output and are not kept but in the edge
  cable's capture (bounded as every cable's, 0041).
- **The two tabs together are not replayable as one run**: their clocks are coupled by the wall
  clock only. Each tab's run is, when it kept its frames.

## 7. What a person meets

| What | What happens | Done here |
|---|---|---|
| A page without the switch | nothing of the link is fetched (`tabs.js`, `ground.js`, `edge.js` are imported on demand), no line, the labels `home` and `cabin` | checked |
| The joining tab closed | its channels close; the host's line says "The joining tab is gone: its boxes are marked down here as any box that goes away is"; every box of the host says each of its boxes `suspect`, then `down`, as for any box that goes away (in the check at the host's clock 39 s) | checked |
| A joining tab opened again, reloaded, or another | it offers again; the host, whose link closed, answers and gives new invites; its boxes are new boxes (a new seed unless the address gives one) and join; the old ones stay members, `down` | checked |
| The host tab closed or reloaded | the joining tab's boxes say each of the host's boxes `down`; its line says the host is gone and its own boxes stay in a mesh no one hosts: "To join again, reload this tab once the host tab is back" | checked (closed); not handled: a reloaded host is a new mesh, and the joining tab must be loaded again |
| "Start over" in a linked tab | loads the tab again (a new run would be a new mesh, or new boxes, under a link made for the old); the line says so | checked |
| "Add a box" in the joining tab | made with the host's contact, invited by the joining tab's box 0, joins | checked |
| A paused tab | a cut, as above: the other tab's boxes suspect its boxes; frames past 4,096 dropped and counted | not checked |

The line at the top of a linked tab also says how the first member of the tab sees the other
tab's boxes: how many `up`, `suspect`, `down`, and not heard from yet (a box holds a member
`down`, silently, until it first hears it; the line does not call that `up`).

## 8. What the next rungs change, and what R11 can take

- **T3, the signaller.** A third `Meeting`: `post` seals an envelope for the room and sends it,
  `listen` takes what the signaller forwards. The envelope, the offer and answer rules, the
  resending, the link and everything after it stay. `RTCPeerConnection`'s `iceServers` gains a
  STUN server for two networks. `tabsFromQuery` gains the room's secret (pasted, or in the link's
  fragment).
- **T4, a passkey finds the tabs.** The roles stop being given: one tab keeps the door and the
  others call in, so `Role` comes from the meeting rather than the query, and the host answers
  more than one joining tab (today it holds one link at a time). The ground is untouched; a check
  for colliding grounds at the meeting fits here (section 1).
- **T5, a passkey is the mesh.** The invites over `owner` go: every tab's boxes are admitted by
  the owner key. The joining tab's waiting for invites (`mesh`), the host's answering
  (`invites`), and the app's waiting for the joining boxes change; the edge, the ground, the link
  and the meeting do not.
- **R11, a `brambled` box's carrier at the other end.** A box's carrier (0056's str0m component)
  is the answering peer. It can use as they are: the envelope and the meeting's rules (the
  carrier's `webrtc_link::meet` writes the same `bwm1`); the two negotiated channel ids, `frames`
  unordered and unreliable (one frame a message, both ways) and `owner` reliable; the owner's two
  lines, if a box's console answers an ask for invites. What it does not share: the page's run and
  its edge (`edge.ts` is the page's end; a box's end is its frame tunnel's port, ask 56), and the
  ground (a box's addresses are `brambled`'s, 0057). One thing to settle there: a box on a LAN is
  one site, not the page's two places behind home routers, so the page would attach the box's
  frames at its Internet only if the box is reached as a site across a router; the box's LAN is
  the other choice, and R11's record decides it.

## 9. The checks and measures

`web/test/tabs.mjs` (`pnpm run test:tabs`), in headless Chromium in a Linux guest: first two
pages of one browser context, `?tabs=host&seed=1&room=check` and
`?tabs=join&seed=2&room=check&keep=1`; then two pages in two browser contexts at seeds 4 and 5, met
by hand; at the page's pace (four to one).

| What | Result |
|---|---|
| The link opens | 309 to 343 ms after the joining page loaded (its offer, the host's answer, ICE and DTLS); a `host` pair, no flag given to Chromium |
| Grounds | seeds 1 and 2: labels `home-d90b`, `cabin-d90b` and `home-1664`, `cabin-1664`; outside addresses `198.19.194.175`, `.176` and `198.19.15.191`, `.192` |
| **From the link to every box of each tab listing every box of the other and saying it `up`** | **2.3 to 4.9 s of wall time** (6 members; the joining tab's clock at 9.8 to 19.3 s: its boxes are made only when the invites come) |
| One shared map | every box of both tabs the same map digest |
| The app across them | four replicas, `barn` and `attic` in each tab; a note added in each tab is on the board in the other |
| A box added in the joining tab | joins, and every box of both tabs says it `up` |
| Frames lost on the channel | none: host to join 1,690 sent and 1,690 received, join to host 1,500 and 1,500; 0 dropped before sending |
| The replay | the joining tab's run (1,536 journal entries, 1,695 frames put in, kept with `&keep=1`) replayed from its seed, ground, actions and frames, without the edge: the same journal digest |
| The joining tab closed | every box of the host says each of its 4 boxes `down`, and its line says the tab is gone |
| Another joining tab | links to the same host, its 3 boxes join with new invites, every host box says them `up` |
| By hand, two contexts | the envelopes copied both ways; linked; 6 members, every box `up`; the host closed: the joining tab's boxes say its 3 boxes `down`, and its line says to reload once the host is back |
| Repeated | the whole check passed in 7 consecutive runs after the last change to the code it checks (5 in a row in one guest session, 36 to 40 s each without the rest); from the link to every box `up` 2.3 to 4.9 s; at most 1 frame of about 1,650 counted sent and not yet received when the counts were read, none dropped |
| A page without the switch | 74 requests, none of the link's files; no link, no line, labels `home`, `cabin` |
| The page's own checks | unchanged: `pnpm test` 135 passes (134 before T2, plus the box check of T1), no page errors |

**At rest, linked and not.** `REST_S=660 node test/tabs.mjs` and `REST_S=660 node test/run.mjs`
on this tree, one after the other in the guest, the host machine busy with this rung's Rust checks
meanwhile (the linked pair ran at about 2.5 to one of the boxes' clock, not four). Each sampled
every minute as the page check samples a rest: the page's heap and the run's Worker's heap after a
collection, the simulator's memory, the devices' memories. The linked pair rested after the check's
steps (7 boxes, the app, two notes), the machine room closed; the page alone rested as its check
rests (4 boxes, the app, the machine room open on Wiring then Packets, the Terminal used once).

| 11 minutes at rest | page heap, MiB | Worker, MiB | simulator, MiB | devices, MiB | frames out, each way |
|---|---|---|---|---|---|
| Linked, host, frames not kept | 2.97 → 4.53 at 5 min → 4.62 | 19.7 → 22.4 at 5 min → 23.1 | 16.1 → 24.3 at 5 min → 24.4 | 149.5 → 157.1 at 5 min → 157.8 | 185,000 (about 280 a second) |
| Linked, joining tab, `&keep=1` | 3.00 → 4.80 at 5 min → 4.89 | 21.1 → 34.7 at 5 min → **50.0** | 12.1 → 23.4 → 23.4 | 178.2 → 186.0 at 5 min → 187.1 | 183,000 |
| The page alone (`run.mjs`, existing check) | 5.38 → 6.63 at 5 min → 6.75 | 28.8 → 32.3 at 5 min → 32.7 | 26.8 → 32.3 → 32.3 | 200.4 → 200.8 → 200.8 | none |

- **Nothing grows without bound when frames are not kept.** After the first five minutes (the
  page check's warm-up, `WARM_MIN`, as the captures' rings fill) the host's page heap grew 0.09 MiB,
  its Worker 0.7 MiB, its simulator 0.1 MiB and its devices 0.7 MiB in six minutes: inside the page
  check's own ceilings for a rest (decision 0041: simulator 6, devices 4, Worker 8 MiB), and in
  step with the page alone (its Worker 0.4 MiB in the same six minutes). The journal lost no entry
  in either tab.
- **Kept frames grow the Worker**, as they should: about 2.4 MiB a minute at this pace, 185,034
  frames in 11 minutes, to the bound of 200,000 frames or 64 MiB, after which the run stops keeping
  them. Hence `&keep=1` only when asked.
- **The replay after the rest**: the joining tab's 11,481 journal entries and 185,034 frames put in,
  replayed in the guest from its seed, ground, actions and frames: the same journal digest.
- The linked tabs' page heaps sit lower than the page alone's because their machine room stayed
  closed; the comparison that matters is each one's growth after warm-up.

## The switch, and what a person sees

- `?tabs=host` or `?tabs=join`, with `&room=<name>` (letters, digits, `-`, `_`), `&meet=hand`,
  `&keep=1` and `&seed=` (drawn when absent). Without `tabs=` nothing of it runs and nothing of
  it is fetched.
- What it adds to the page: one line at the top saying the role, the room, the seed, the link's
  state, the frames each way, how this tab sees the other tab's boxes, and what is not supported;
  with `&meet=hand`, the envelope to copy, a field for the other's and a button. No other design.

## Not chosen

- **Every tab the same world, linked**: two copies of the same boxes.
- **A LAN or a segment as the attachment point** (section 2).
- **One ordered, reliable channel for frames**: a second reliability under the node's TCP (0056).
- **Trickle ICE through the meeting**: more envelopes for a meeting that keeps nothing.
- **Both tabs claim, then merge**: membership has no merge (T5).
- **The connection in the run's Worker**: not offered there.
- **Keeping the frames put in by default**: a tab at rest would grow by them without end, or stop
  at a bound and lose its replay anyway; asked for instead (`&keep=1`).
- **A new run in place on "Start over"** in a linked tab: the link was made for the old boxes.
- **A signalling service**, even for the check: the stand-ins are enough for this rung.

## The owner's questions (answered at the checkpoint as recommended)

1. **Roles given, not found**: `?tabs=host` and `?tabs=join`; which tab keeps the door is T4's.
2. **Two places per tab**, each tab's labels suffixed with four hex digits of its ground.
3. **The joining tab makes no box until it is invited**, rather than claiming its own mesh and
   merging later.
4. **The drawn ranges**: the linked Internet in `198.18.0.0/15`; system addresses drawn by the
   page; `bramble-box` takes a drawn system address only when the controller component of 0057
   comes. No crate changes in T2.
5. **The app in a linked pair** has a replica per place of both tabs (four), applied by the host
   once the joining tab's boxes are members.
6. **The two-page check** is `pnpm run test:tabs`, apart from `pnpm test` and so from the public
   workflows, until it has run on GitHub.
7. Added at the checkpoint: **the frames put in are kept only when asked** (`&keep=1`), a digest of
   them always; the check that replays the joining tab asks for them.
