# 0096. The workbench: a device a box's owner brings to work at

Status: accepted and built, 2026-12-25 (rung Z1 of the workshop ladder). Builds on 0067 (the way out),
0081 (the access core), 0091 (a device beside the box) and 0092 (the page's door).

## Question

An owner wants to work inside a box: a Linux system with a terminal, tools of their own choice, a
home that lasts, and the Internet. How does a box take such a device in, who opens its screen, what
may it reach, and how is a new version of it put in the place of an old one? The box must know nothing
of what the owner runs there.

## Answer

`brambled --workbench <dir>` with `--way-out` and `--localhost <port>`. The directory is the
owner's: `workbench.wasm`, a component in wasmnet's app shape composed with its netstack, and
`files/`. The box gives it the name `w<i>`, `169.254.1.6` on the system segment, and two disks.
`bramble-workbench` is the general one, wasmshim's Linux with a terminal page; its settings, a file
among `files/`, say what it runs.

### 1. The way out: the Internet, not the LAN

The owner's rule: the filter on the way out is not to be too restrictive, but keep the device from
looking around the LAN. So no list of hosts:

- **The rule is a kind of the access core's**, `internet` (`spec/model.md`, section 4), whose resources
  are public addresses and ports. The node's local grant to the workbench is `connect` on all of it.
  The ranges are in the core and nowhere else, and its refusal names the kind of address.
- **The address judged is the address connected to.** The device resolves a name first and connects to an
  address; that address goes to the node (`CONNECT 203.0.113.9:443`), the node asks the core, and
  the edge device connects to those very bytes. A public name that leads to a private address, or
  comes to between two connections, gains nothing. A name in a `CONNECT` is refused.
- **Any TCP program works, with no setting.** `bramble-tcp-out`, a component between the device's program and
  its netstack, is the program's `wasi:sockets`: a connect to any address is a `CONNECT` to the
  node. So the device has no route past its node, its own segment included, and `ssh`, `git` and
  package tools need no proxy variables. The cost is one more copy of each byte.
- **UDP goes nowhere.** Names are looked up through the uplink's name service, the one egress rule the
  device has at the router (`WORKBENCH_NAMES_RULE`). QUIC falls back to TCP.
- **IPv4 only, today**: the box's uplink has no IPv6. The device gives its programs a name's IPv4
  addresses alone, so that nothing is tried in vain. The core judges both.
- **The machine's own networks**: the host states them (`networks`), from `/proc/net` on Linux. They
  matter for IPv6, where a home's addresses look public. Elsewhere they are not known, and the
  core then lets no IPv6 address.
- **What is not known**: the public address a home's router has on the Internet. The machine cannot see it, so
  a connect to it is let, and reaches what that router itself answers or forwards to anyone.
- `--way-out` stays the host's ceiling and only narrows. That it names a LAN, or the loopback, for
  something else in the box opens neither to the workbench.

**A tunnel lasts as long as the core says yes.** The other tunnels end after 120 s idle and 300 s in
all, which a page that streams, an SSH session or a tool that waits for its owner does not bear. Here
the point says that the thing lasts (`Fact::Lasts`): a yes is good for ten seconds, the node asks again
then, and a no closes both ends. So a grant taken back ends an open tunnel within ten seconds, which is
what the two bounds were for. 256 at once, counted apart from the box's other devices; past that the
one quiet the longest is closed. A line is written when a tunnel opens and ends, not at each asking.

What it costs, said plainly: a program misled inside the workbench can send out whatever it finds there,
as on any machine. The workbench holds nothing else of the owner's.

### 2. The page

The box's layer 7 router serves it at the loopback's door alone (0092): `http://workbench.localhost:<port>/`,
and `http://127.0.0.1:<port>/` and `localhost`, since not every system resolves names under
`.localhost` and a port forwarded from another machine keeps its number, not a name.

- Each request is asked of the core: `invoke` on `system/service/workbench` by `anyone`, `via`
  the loopback, under the condition `page` every grant has. Another site's page open in the same
  browser is refused `403` in the core's words, by `Sec-Fetch-Site` or, without it, by `Origin` against `Host`.
  A `Host` that is neither the workbench's name nor the machine itself reaches an app or nobody,
  so a stranger's name made to resolve to `127.0.0.1` does not open it.
- The local grant to whoever is at the machine is the one kind of local grant whose subject is no
  service (`LocalGrants::at_this_machine`).
- On such a box the name `workbench` at that door is the device's; an app of that name is not reached
  there.
- The device itself checks no caller: it answers whoever is on its segment. Those are the box's own
  devices, none of which runs a stranger's code; an app's replicas are on another network.
- The protocol is plain requests: the screen is one answer that does not end, keys and sizes are
  posts. No WebSocket, so the router needs nothing new.

### 3. What lasts

The paths its settings name (`keep`) are on the device's disk, `<box>/workbench/`: pieces under the hash
of their bytes, then an index of the whole, then the pieces nobody names removed. The pieces are flushed to the
disk together, 64 at a time, before the index that names them is: one after the other each waits for the disk, and the box's one
thread with it (2,560 small files took 35 s so). A file of a home's disk takes its name only once it is flushed, so no power loss leaves the name `index` on
bytes that are not there: it leads to the index before or to the new one. The running system is
looked at every second. For a home whose look takes long the wait is longer, ten times the look, and ten seconds at
most. It is looked at once more when its program ends, and when the box stops.

- **Killed**, it comes back with the home as it was at the last look that was written: a second or so before
  for a small home, for a large one up to ten seconds and what the look itself took. Always one whole index.
- **Stopped**, it loses nothing: `host quit` tells the workbench and the devices beside it `leave`, as it tells the
  node, and waits until each has said that its home is saved, for three minutes at most. Past that it says how many
  bytes were left (`host stopped-unsaved`). A second stop does not wait. What is written in the last half second, after it was
  told and while the box says goodbye, may not be there: the program runs on until the box ends.
- **A home holds 2 GB.** It is in the device's memory while the device runs, as every file the guest writes is, and the guest's
  filesystem takes no more. Each path costs a start some work too: 120,000 were shown to start again. From three
  quarters of either on, the page and a line say that it is getting full.
- **It is put back before the program starts, in slices**: a device that computes for long without a pause is
  ended by the host, and a home of a few hundred megabytes checked and copied in one go was such. The page says how far it is.
  Nothing looks at the home until all of it is there, and one that cannot be put back whole starts nothing: what a
  program ran without would be taken for deleted.
- **When the device fails**, or cannot be made at all (0119, section 5), the box runs on without it, and its node answers for the page: that the workbench
  stopped, and that the home is still on the disk.
- **For the box's user alone**: on Unix the directory is `0700` and its files `0600`.
- **Everything else is the image's**, new at each start, so a new version is new.
- Hard links become files of their own; sockets and devices are not kept.
- A damaged index starts nothing and says so on the screen; a damaged piece leaves one file out, said in a line.

**Another version is another directory over the same box.** The home is the box's and the rest is the
version's, so stopping `brambled` and starting it with another `--workbench` changes both the box's program and the device
and keeps the work.

**The guest has the time zone of the machine the box is on** (`TZ`, and the zone's file as `/etc/localtime`), unless
the settings name another. A box in an app of an Android is told its name by the app (0124).

### 4. Pace

The device computes for as long as it likes, and the box's one thread must still serve its links, its pages and its other
apps. They take turns by the machine's clock (`pace`, wasmnet's `Network::set_turn_clock`): in each step of the box's loop
every device that has something to do has one turn, whatever the step makes up for. A turn is what the device computes
without a pause, for an emulated machine wasmshim's `--quantum` in the settings. The step after it begins at once.

So nothing holds back a device that could compute, and its clock is the machine's. That asks for a charge per instruction
(`--ns-per-insn`) *below* what the fastest machine needs for one: the charge is only there so that a turn ends. Until
2026-12-27 there were no turns, the charge was 3 ns, and that one number was three things at once: how much the guest was
held back on a machine that needs less, how many turns it had before anybody else, and, on a machine that needs more, how
much too slow the box's clock went.

**How long a turn is** decides what everybody else waits. A page is several exchanges with a device, and each waits for one
turn of every device that computes. 100,000 instructions take 0.2 ms of a PC where they were translated ahead and 2 ms
where they are interpreted, as a shell's are; a phone takes several times that (not measured). Measured in a Linux guest on
a PC, Claude Code's start against the stand-in, three times by the old pace and three, two and one by turns:

| | 3 ns, 1,000,000 | turns of 250,000 | turns of 100,000 | turns of 1,000,000 |
|---|---|---|---|---|
| its first screen, s | 16.3, 25.5, 14.4 | 15.0, 10.6, 9.1 | 12.3, 10.0 | 10.1 |
| from there to signed in, s | 45.7, 46.6, 39.3 | 33.9, 32.8, 33.1 | 33.2, 33.6 | 30.9 |
| its first turn, s | 55.1, 93.2, 42.5 | 21.8, 21.7, 22.2 | 24.7, 20.7 | 21.6 |

What else is asked of the box meanwhile, every 100 or 200 ms for 15 s, in ms (the middle, and the worst):

| | 3 ns, 1,000,000 | turns of 1,000,000 | turns of 250,000 | turns of 100,000 |
|---|---|---|---|---|
| a shell's loop without end: a key's echo | 52, 118 | 146, 378 | 42, 85 | 19, 27 |
| the workbench's page | 15, 36 | 159, 301 | 34, 93 | 17, 23 |
| an app's page | 19, 41 | 87, 320 | 21, 39 | 11, 14 |
| and a compiler beside it (section 5): a key's echo | 53, 405 | 186, 982 | 69, 443 | 52, 202 |
| the workbench's page | 10, 68 | 204, 935 | 57, 400 | 44, 259 |
| an app's page | 14, 72 | 122, 697 | 32, 415 | 27, 186 |

So 100,000, for the workbench and for what is beside it. The starts lose nothing that can be seen.

What got slower: with two devices flat out the workbench's page takes 44 ms in the middle and an app's 27, where the old pace,
whose clock went slow meanwhile, had 10 and 14. And with three programs that compute at once, two in the workbench and the
compiler beside it, a loop took 69 s in place of 54 (59 at 250,000). How much of that is a longer or shorter share for
the compiler, and how much is lost at the end of each turn, was not taken apart. If it is the latter, turns
would have to be longer while only devices that compute have something to do.

One answer of the page took a second (1,018 and 1,006 ms) in one start by the old pace and in one by turns. That is
not explained.

A guest whose clock goes as it should also does more: up to the sign-in it computes 350 G of fuel, where the charge of 0.1 ns
without turns, whose guest's clock had gone 5 s and not 46, took 275 G and was there 3 to 7 s sooner. It asks for the time
and gives memory back about four times as often. Why is not known; its allocator's delayed purge is not it
(`MIMALLOC_PURGE_DELAY=-1` changed nothing).

### 5. A device beside it

What an owner works with is not always to sit in the workbench itself: a compiler of their own choice, say,
too large or not trusted next to a sign-in. `brambled --workbench <dir> --beside <name>=<dir>`, up to
eight times, gives the workbench such a device to use, and nobody else.

- **Brought as the workbench is**: a directory of `device.wasm`, `files/` and `port`, one line, the port it
  serves. Not a hash from the store: it is changed as often as the workbench is, by the same hand. The
  component is the workbench's own with no page (`cargo run --release -p xtask -- workbench` makes one from
  profiles), or any in the app shape.
- **The workbench calls it by its name**, `http://<name>:<port>/`: a line of its `/etc/hosts`, for a device at
  `169.254.1.16` and up. The tunnel is the one everything else of the workbench takes (section 1), but its
  far end is the node's own: the node connects to the device, not the edge.
- **The access core says who may**: the device is the service `system/service/beside-<name>`, the workbench has
  a local grant to `connect` to it, for the one port, asked again while the tunnel lasts. The device has no grant at
  all: whatever it asks its node is refused in the core's words. It has no gateway, no name service, no
  key of the mesh and no disk of it.
- **The switch keeps the devices apart.** The box's system segment is one LAN, and none of its devices
  checks who calls. So the switch carries no frame between a device beside the workbench and any port but
  the node's (`bramble_box::Wiring::system_blocks`). That is wiring, the same for every such device, and
  says nothing about who may; the core alone says who is let through the node. Neither rests on the other:
  `scenarios/tests/beside.rs` takes the switch's part out and the core still refuses what goes through the
  node, and puts it back and a frame straight from another device does not arrive.
- **What lasts of it** is on a disk of its own, `<box>/beside-<name>/`, for the box's user alone, under any
  version of it. For what is only a cache its settings give a bound (`keep-most <MiB>`): past it what was
  changed longest ago is not kept.
- **It may fail alone.** Its program's end is said with its last words and started again; the device's own failure is
  said, the box runs on, and the device is started again after a pause that grows from a second to two minutes (0117).
- **As one file**, installed so that it needs no flag, and with what it says of itself: a development environment (0117).
  The workbench itself may be one file too (0119).

### 6. What it puts on the box

Apps of its own, by requests to its node at `http://box:8080/`, under the app grant a box with a workbench has:
decision 0104.

### 7. Shut

Its owner takes back what the workbench may connect to while the box runs: `workbench shut` on the console
(`brambled ctl <dir>`), `workbench open` to give it again, `workbench` to ask. A box started with `--shut`
begins shut.

- **Shut is a workbench without its grants to `connect`**: the node states its local grants to the core anew, the
  page's alone. So nothing new is let, in the core's words: the Internet, a device beside it, the box's store. What is
  open is asked about again when its yes runs out, and ends within ten seconds.
- **Its page stays**, and its programs run on: who works there sees the refusals. What it has put on the box
  runs on too; `ctl <dir> made` lists and removes that (0104).
- **Names are still looked up**: the router lets the workbench's lookups through (section 1), shut or not, and a
  name asked for is a few bytes that leave. To stop those too, stop the box.
- **It lasts until the box stops**: the node keeps no note of it. `--shut` is what a start is told.

## Later

- **The home read from the disk when it is asked for**, not held in memory: then its size is the disk's, and a
  start does not grow with it.
- **The workbench before a device beside it.** They share the box's one thread evenly: while a large device makes its first start,
  who works at the bench waits for minutes. A device beside it could have what the bench leaves. Less pressing since the builder, the
  one such device there is, does nothing at its start (0095, section 4).

## Addendum, 2026-12-29: the page, for its owner alone

Section 2 let in whoever is at the machine. That is every user of it, and on a phone every app. The page now answers who shows what the box's key makes
(0127), by the name `workbench.localhost` alone: the bare addresses are closed. What runs in the workbench has no part in it, and a workbench made before works as it is.

## Not chosen

- **A route between the two devices**, with a rule at the switch or in `bramble-tcp-out`: a second place that
  decides who reaches whom, and no words when it refuses.
- **The compiler in the workbench's own image**: the sign-in and what was fetched from the Internet would be next
  to it.

- **A list of hosts** (built first, then dropped by the owner's word): every tool needs another.
- **Proxy variables**: only programs that know them get out, and a proxy given a name resolves it after the
  decision, or needs a second decision where it dials.
- **The router's uplink, with a rule per device**: it judges the address dialled and copies less, but its rules are a
  format of its own, its refusal has no words and an open flow is not asked about again. The
  model moves onto it with rung W8; the workbench can follow.
- **A hook in wasmshim for a connect**: less code than a component between, but wasmshim's alone; the
  component serves any program in the app shape.
- **The image by its hash from the store**, as the sign-in device's (0091): right for a device many boxes
  run. This one is changed many times a day on one box, and its half gigabyte would go through the store
  each time.
