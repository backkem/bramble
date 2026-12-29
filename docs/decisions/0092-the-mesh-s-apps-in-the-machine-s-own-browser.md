# 0092. The mesh's apps in the browser of a box's own machine

Status: accepted and built, 2026-12-23 (rung E2a of the Android app's plan). Builds on 0015 (the
layer 7 router), 0030 (the front and LAN names), 0067 (the uplink), 0081 (the access core) and
0086 (the native host as a library).

## Question

A phone that joined the published page is a box of the mesh, and showed only that. Its person
wants the mesh's apps: a list of them, and each open in the phone's own browser. How does a
browser on a box's machine reach the apps, by what name, who else gets in that way, and how does
the program around the box know what to list?

## Answer

`http://noticeboard.localhost:<port>/`, on a port of the machine's loopback that the box's own router
leads to its node's layer 7 router. Off unless asked for: `Settings::localhost` in
`bramble-native-host`, `brambled --localhost <port>` (0: any free port).

### 1. The port is the uplink's

wasmnet's `router-uplink` has ways in (`uplink.forwards`): it listens on a host address and opens
each connection inside the fabric. The box's router is given two, `127.0.0.1:<port>` and
`[::1]:<port>`, both to `169.254.1.1:81`, and the host grants the router those two listeners and
nothing else (`HostSockets`, deny by default; wasmnet takes a connection at a loopback listener from
the loopback only). So the host has no relay and no line of HTTP of its own: a flag, a grant, a line
of wiring.

- **No way out comes with it.** A box without `--way-out` gets a router with an uplink whose grant
  holds those listeners alone; what a device sends out is refused as before.
- **A listener of its own at the node** (`ingress-loopback`, port 81 beside the LAN's 80), so that the
  node knows by which door a visitor came, not by an address it would have to compare.
- **Bounds.** 32 of the router's 64 connections may be the loopback's, so a program of the machine
  leaves the LAN its half; the router's bounds of time hold for both. New for both doors: a visitor
  that stops reading its answer is let go after the relay's idle bound.
- **The uplink's bounds.** The port holds at most 64 of the uplink's 256 flows
  (`uplink.max-forwarded`), and a connection whose inside has closed ends once it moved no byte for
  30 s: a program that connects and never reads or closes cannot use up the box's way out.
- **`127.0.0.1` and `::1`, one port.** Chromium asks `::1` first for a `.localhost` name and
  `127.0.0.1` when nothing answers there: with `127.0.0.1` alone, a program listening at the same
  port of `::1` was shown in the app's place (measured in `test:meeting-box`), and would be told
  what a person types there. So the box listens at both, and when another program has the port at
  either, **the port is refused as a whole**: no app is given an address, since the name could lead to
  the other program. The listener that did open stays; it leads to the same place, and is of use
  once the other opens.
- **A machine without `::1`** (IPv6 turned off) has `127.0.0.1` alone, and the port is open. It is told
  from `::1` taken by the system's own word for the refusal: `address-not-bindable` (no such address
  here) or `not-supported` (no IPv6 at all) on the one hand, `address-in-use` on the other. Any
  other word, and any refusal at `127.0.0.1`, refuses the port.
- **A refused port is tried again** by the uplink, 2 s later, then 4 s, doubling to a minute, for as
  long as it is refused. `Browser::Refused` says why; `Browser::Open` follows without a restart.
- **`--localhost 0`**: the host picks one port that is free at both addresses, lets it go and names
  it to the uplink. Asked for port 0 twice, the system would give two ports.
- **When.** The router comes with the mesh, so a box in no mesh and without a way out opens the port
  when it joins.

`bramble-localhost` (0085) is not used here: it gives one fixed address a name, for a device
without a node. The node's router finds an app's replicas wherever they are.

### 2. The name

**Under `.localhost` a name is an app's LAN name, else the app's own name.** One rule, in the node's
router, for every host. The LAN name (the annotation `bramble/lan-name`, 0030) is the one an app
states for people: the published page's app is `board`, and `noticeboard` to people, so it is
`noticeboard.local` on a LAN and `noticeboard.localhost` here. The app's own name still leads to it
(`board.localhost`), as it did (0015), unless another app states that name for people: the stated
name wins, as it does under `.local`. Two apps that state one name: the first by its own name has
it. An app whose two names are both another's has no name here, and the host is told so.

### 3. Who may do what through the port

A loopback port is reached by every program of the machine, and by every web page open in its
browser: a page of any site can post a form there, or fetch without reading the answer. Android
does not tell the app which program connects.

**On the LAN today** a visitor may do anything an app offers, unsigned: the router asks nothing (the
built-in grant G6 lets `anyone` `invoke` every app `via` the LAN; the question itself waits for the
access ladder's W8), and a web page open in a visitor's browser may too.

**Through the loopback the same, less other sites' pages.** The router asks the access core for each
request: `invoke` on the app's service, `via` the loopback, with what the request says of the page
that made it. G6 lets it, and the core's new condition `page`, which no grant states and every
answer needs, refuses a request that a browser says another site's page made. The table is in the
core's `page` module: `Sec-Fetch-Site`, which no page can write; `Origin` for a browser that sends
none; and neither for a program, which is let. A followed link is let: a `GET` that opens a page of
its own, in no other's frame. A refusal is `403` in the core's words and a line in the journal.

This is the narrower choice, made without the owner, who may want either of two others:

- a page of another site let in, as on the LAN (the condition dropped; no reason for it was found);
- other programs of the machine kept out as well. A loopback port cannot tell them apart; it takes
  a credential the browser holds (a link that carries one once, and a cookie after), which is
  people signing in to an app, for every door and not this port's.

The LAN's door has the same hole towards web pages, and it is not closed here: the same question
asked at that door closes it with W8.

A record cannot name `loopback` in its `via` yet: a box of an earlier release would refuse such a
record, and two boxes of one mesh would hold different rules. It is a fact only.

### 4. What the host tells its embedder

`Settings::overview` on, `Console::overview` is given an `Overview`, whole, each time it changed: the
apps (name, the name a browser opens it by, replicas wanted, the boxes one is ready on, the boxes
it is placed on, why this box does not run its own), the boxes (health, since when, whether it
comes and goes, how it is reached, the apps it runs), the objects of this box, the port, and
whether the box left its mesh. `brambled --localhost` says each app it opens as a line.

It is what this box's node knows. The node had no answer that said it all, and got one command,
`overview`, answered from its own memory: nothing is sent to another box and no record is new. Two
counts were added to the answer of `objects`: `unsafe`, the objects put through this box since it
started that no second box confirmed, and `owed`, those it should hold and lacks. The host asks
after a line of the node that may have changed an answer, at most three times a second, and every
5 s while a box is to run an app and does not.

### 5. What the node does not know

Asked for by the app's screens, and left out rather than guessed:

| Asked | What is there | What it would take |
|---|---|---|
| how many of the mesh's objects are short of their copies | this box's own part: `unsafe`, `owed`. A box hears who holds an object while it is copied, and forgets it with the link | each box to state its counts in a record of its own in the map; small, and a new field on every box |
| since when a box is up or down | the host stamps a change it sees; what was already so when the run started has no time | the time in the member's own record, or kept in this box's state; small |
| why another box does not run an app | its placement, and its health. Its failures are lines on its own console | a field in that box's record of its replicas; small, with vectors |
| a box's name ("Pixel 10a") | built since: the box states it in its facts, `Peer::name` (decision 0093) | |

### 6. Leaving, and joining again

A box that left for good (`leave for-good`, 0081) or was removed can never be a member under its
key. `Handle::leave_for_good` types the line; once the node said `removed` and the run has ended,
`forget(<dir>)` removes what the box kept: its key and state, its copies, its signaller root, its
secrets, leases and sign-in, its ground and its system address. The next run over the directory is
a new box, which joins by a new code. The secrets go too: they were given to a box of a mesh it is
no longer in. The box's own record of leaving reaches the others only over a link: a box that
leaves with no link is, to them, one that is down, and the owner removes it.

**Addendum, 2026-12-27** (0115): a workbench's home and what the devices beside it kept (0096) stay. A person made them on this machine; nothing
of them came from the mesh.

**Addendum, 2026-12-29** (0127): "whoever is at this machine" is every user of it, and on a phone every app. The workbench's page now opens to its owner alone. The
mesh's apps are still open to all of them; the same for those is what 0127 leaves.

## What was not chosen

- **A relay in the native host** (a listener of its own, its bytes to a device of the fabric): more
  host code beside a way in that wasmnet has.
- **`bramble-localhost` in front of the node's router**: a second place that reads a `Host` and
  knows names.
- **The app's own name before its LAN name**: then `noticeboard.localhost` could be one app and
  `noticeboard.local` another.
- **A cross-site check in the router**: whose page may ask is a decision about access.
- **An overview polled by the embedder, or put together by it from the console's lines**: each
  embedder would read the node's words its own way, and the lines do not say it all.

## Open

- A box whose admitter left for good can admit no one, and nothing says so: found by this rung's
  test, not made by it, and only where a member's invite is used (not the join by a code).
- The LAN's door asks nothing yet (W8), and so lets another site's page in.
