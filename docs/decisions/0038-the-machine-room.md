# 0038. The machine room: the run's own wiring, consoles, packets and files, in a drawer

Status: accepted. Builds rung O12 (`PLAN.md`) on the page of decisions 0027, 0029, 0032 and 0037,
to the design in `docs/target/playground.html`. Changes no component's bytes; adds no node
command.

## Context

Once published, the page read to its owner as "so fancy that it feels like a mirage". A visitor
who doubts it should be able to look under it and see that it is real: how the devices are
wired and at which addresses, what each box prints and how it answers its own command line, the
frames on the cables down to their bytes, and the files that run, with hashes anyone can check.
The mock-up acts all of that out; the page may not.

## Decision

A drawer, the **machine room**, docked to the bottom of the window, opened by a small dark chip
beside Pause, the speed and Start over. The shelf and the visitor's pane stay usable above it:
pull a plug and watch it below. Its tabs come from one list (`TABS` in `web/src/drawer.ts`) and it
opens on the first: Wiring, Node console, Packets, Components, and "What happened", the story
whole, which was the "Everything that happened" disclosure under the shelf. The terminal on the
LAN (rung O13) goes in front of them when it exists, as one more entry; until then there is no
placeholder. The drawer is monospace and dark in both themes, as a terminal is; it closes with
its button or Escape, and its tabs, the things in its picture and its rows are reachable by
keyboard. It draws only the tab on screen, at most four times a second.

Nothing in it is acted out. Each thing it shows comes from one of four places:

| Shown | From |
|---|---|
| Addresses, ports, MACs, a device's config, latencies, the home routers' translation and forward | `web/src/world.ts`: the functions the run builds the network with (`boxConfig`, `homeConfig`, `visitorConfig`); shown as the config the page gives the device |
| Which devices exist, and whether each is on | the simulator's journal: `device-added` (with its component) for what a box's fabric makes, `device-stopped`, `device-started`, `device-removed`; the run's own devices from the world |
| A box's app subnet, what it listens on, its links to other nodes, its router's tunnels, its path to each member at the other place, its replicas and their addresses, its way in and its address | the box's own lines: `appnet-net`, `listening`, `link-up` / `link-down`, `tunnel-add` / `tunnel` / `tunnel-state` / `tunnel-remove`, `path`, `replica-start` / `-ready` / `-stop` / `-failed`, `front-take` / `-change` / `-release`; who holds each way in and each box's health from the reader, as the shelf (`front-holder`, `health`) |
| Each device's memory | the simulator's count (`Network.costs`), as the run already reports it every second of the boxes' clock |
| A box's console | every line it printed (stdout and stderr), and every line typed to it, by the page playing the owner or by the visitor, with the instant |
| The frames listed | the captures the page already reads for the tail (decision 0037: 160 bytes of each, the newest 4,096 packets a link), while the Packets are on screen |
| A frame's layers and bytes; a saved capture | read from the link's capture on demand, between two steps of the run; nothing kept |
| The files, sizes, SHA-256, interfaces, compositions | the files `cargo run -p xtask -- web` staged: hashed from their bytes by the page's build, their interface as `wasm-tools component wit` printed it at stage time, their composition the `.wac` file `build` composed them from, copied as it is |

`web/src/room.ts` folds what the run reports into these records, bounded: 400 console lines a
box, the last 200 frames listed, 64 devices, and per box at most one entry per member, tunnel and
replica. Everything else is the reader's, as before.

### Wiring

Both places as LANs, each with its home router (masquerade, its outside address; home forwarding
UDP 6081 to box 0's router), the simulated Internet between them, a visitor's device at each
place, and each box opened into the devices it is: its node, its own router (once the fabric has
made it), each replica its node says it runs, and the way in while it holds it. A dashed line
joins two nodes on a LAN that one of them says it is linked to; a curve joins two boxes at
different places where one's `path` line says it reaches the other directly or through it as a
relay. Toggles hide the addresses and the links. Anything clicked says what it is, its config as
the page gives it, what it said of itself, the component file it runs (a link into Components),
its memory, and for a composed file what is plugged into what; a box also lists the devices it is
and how it reaches each other box (link, path, tunnel, health, from its own lines), with "Open its
console" and "Its frames".

### Node console

The node's own command line, not a shell: the pane says so. A line typed there is an action of
the run (`type`), carried out at the end of a step and recorded with it, so `bramble.replay`
types it again at the same step and the journal matches. The commands that only read are passed
on (`map`, `get`, `objects`, `object-list`, `object-get`, `appnet`, `front`, `app-status`,
`stats`, `memory`), and so is a word the node does not know, which it answers with its own list
of commands. The owner's commands, which change the mesh, the map, the store or the apps (`claim`,
`invite`, `join`, `put`, `delete`, `fill`, `object-put`, `object-make`, `object-delete`,
`endpoint-put`, `endpoint-delete`, `front-set`, `front-delete`, `app-apply`, `app-delete`), are
refused by the page with the reason: the page plays the owner, and the run stays the one it
tells. A box that is off takes nothing (the prompt is disabled). A line typed to a box started
again before it says `booted` is held and typed then (decision 0032, finding 8), and the console
says it was held. Lines are shown as the node printed them, `\xNN` escapes and all. The page asks
every member `map` every 2 s; those lines and their answers are hidden unless asked for, and a
button says so.

### Packets

The frames on the shelf's cables, newest first, from the captures the page already reads, read
while the Packets are on screen as the tail is while it is (once per second of the boxes' clock
and per wall second); filtered to a box's cables (its own, its router's, its way in's). A frame
clicked is asked of the run by its link and its number in the capture: its layers, decoded field
by field, and a hex dump of the bytes kept, which the pane says are the first 160. A frame the
ring has since dropped says so. Any link's capture can be saved as a `.pcapng` file: the
simulator's capture as it is, a section, the link's two interfaces, the statistics block that
says how many packets the ring dropped, then the packets kept.

### Components

The six files the tab runs and the simulator: name, size, SHA-256, what each is, a link to
download it and check, its source in the public trees (our parts by package, wasmnet at its
commit), how the tab runs it (the core modules the host kit's transpiler took out of it, named by
their own hashes, and the kit's patches by name and count), what is plugged into what (from its
composition), and its interface as `wasm-tools component wit` printed it. For the simulator, a
core module, its exports as this tab compiled it.

### For the terminal (decision 0039)

Its tab is one more entry at the front of `TABS`, which makes it the default; its device is made
by an action of the run the first time the tab is opened; what is typed to it is an action like
the console's `type` (which names a box today; the terminal names its own device), and its pane
renders the device's whole output rather than the journalled lines, since a prompt ends in no
newline.

## What the mock-up shows that the page does not, or shows otherwise

- **No `members` command.** The node has none, and this rung adds none. Typed, it is answered by
  the node's `command-error` and its list of commands. What a box knows of the members is in its
  console's `member-added` and `health` lines, and in the Wiring's "how it reaches the others".
  The mock-up's `help` is the same: not a command.
- **Memory per device** is the simulator's count of each device's linear memory, not a made-up
  figure; **app subnets**, **tunnel ids** and **how a box reaches the others** are the boxes' own
  lines. A tunnel is named as the node names it (`p-<peer id>`), with the id its `tunnel-add`
  gave.
- **The parts of a composed file** (`bramble-node.wasm`, `bramble-disk.wasm`, `netstack.wasm`,
  ...) are not listed as files: the tab never loads them as such. They are the instances of the
  composition, each linked to its source.
- **No terminal** (rung O13), and no line of frames beside the opener (the owner dropped it).
- **Frames' bytes** are the capture's, so a frame is cut at 160 bytes and a long one says so.

## Found on the way

1. The page's capture reader read every interface as unnamed since decision 0029: it looked for
   an Interface Description Block's options eight bytes past where they start. A frame's sender,
   when its address names nobody, is now the device that sent it.
2. The routers speak STUN on the tunnel port, and the tail read those packets as Geneve, with the
   STUN header's bytes taken for a tunnel id (the tail's `tunnel 2167460, 24 bytes`). They are
   now `STUN binding request` or `response`.

## Checks and measures

The page's test (`web/test/run.mjs`) opens the drawer on the live run and checks each tab against
the run, 31 checks more (88 in all at this base): the Wiring's ways in, their addresses and the
replicas against the boxes' `front-holder`, `front-take`, `replica-start` and `replica-ready`
lines, at the start, after a pulled plug (the box drawn off, holding nothing, its console taking
nothing), with the cabin cut off (its uplink drawn cut, no tunnel once the boxes' `path` lines say
none) and after the join; a box's app subnet against its `appnet-net`, its tunnels against its
`path` lines, how it reaches the others against its `link-up` lines; `members` and `map` typed to
shed and answered by the node, `claim` refused by the page, each typed line an action of the run;
`objects` typed to a box as it starts again, answered after it booted, and in a replay typed in the
very step the box starts: held, then typed and answered; a frame's layers and bytes; the
visitor's cable saved as pcap-ng, read by a strict reader of the format written apart from the
page's (`readPcapng`), holding the followed request's frames at their packet numbers and instants
(and `capinfos`, where installed, reads it); every file's size and SHA-256 equal to those of the
bytes `xtask` staged and of the file the page serves; the composed node's interface and plugs as
staged; and the replay typing the same lines at the same steps, answered the same.

Measured in a Linux guest with Chromium (2026-12-02), shared with another pair's runs:

- The default test, twenty runs in a row: 20 of 20 passing, 88 checks each, 120 to 356 s each
  (the longer ones while the other pair's runs loaded the machine).
- At rest for 600 s at the default pace with the drawer open (on Wiring for the first half, on
  Packets, which has the run read the captures every wall second, for the second): the page's
  heap 5.0 to 6.6 MiB and its DOM 6,716 to 6,827 nodes, flat; the simulator 27.2 to 50.0 MiB,
  11.3 MiB in the 0.30 h of the boxes' clock after the fifth minute (about 10 KiB/s, decision
  0037's journal and output; the check allows 64 MiB an hour); 1,646 s of the boxes' clock in the
  600 s, and the last 30 requests answered.
- What the drawer keeps: 400 console lines a box, 200 frames, 64 devices. A frame's bytes cost
  one read of its link's capture (at most 4,096 packets of 160 bytes and their blocks, about
  0.8 MB), only when clicked.
- `dist/` grows from 15.1 to 28.5 MB, the staged files copied to download; a visitor downloads
  none of it unless they click.
- Captures saved after their rings wrapped read cleanly by the strict reader: home's uplink kept
  4,096 packets after 11,636 dropped, the statistics block first. No third-party reader was run
  here (none was installed); `capinfos` or Wireshark should read the files, and the test runs
  `capinfos` where it is installed.

wasmnet was asked for nothing: per-device memory is `Network.costs`, a capture's bytes
`Network.pcap`, read on demand, and device and link state the journal. Reading one packet asks for
a link's whole ring; a call for one packet by its number would be the smallest hook, and is not
needed at this size.

## Not chosen

- **A shell, or the owner's commands to a visitor.** The node's command line is what is real
  here; a write typed by a visitor would change the run the page tells, and the store's interface
  has no authentication to protect it.
- **Unescaping the node's lines.** They are shown as printed.
- **Every link in Packets.** The list reads the drawn cables, as the tail does, so having it on
  screen costs what the tail costs; any link's capture can still be saved whole.
- **Hashing in the page.** The build hashes the staged bytes, the page serves the same files, and
  the test checks both against `inputs/`; a visitor can download a file and hash it.
- **A placeholder Terminal tab.**
