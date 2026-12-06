# 0044. A laptop in a browser: wasmshim under wasmtime, its console through xterm.js

Status: accepted for the spike S5 of "The self-building ladder" (`PLAN.md`). It stands entirely
apart from the mesh: no wasmnet, no Bramble node, no playground. The question is whether
wasmshim's Linux laptop can be served from a machine of its own, on the host's own sockets, and
used from a browser as a real terminal. Claude Code on it is S6 (decision 0045). Builds on 0039
(the terminal on the playground's LAN: wasmshim's node as a library, an image packed from a
recipe, `--console`).

## Context

wasmshim (`github.com/backkem/wasmshim`) runs unmodified AArch64 Linux programs inside one
WebAssembly component on WASI 0.3, with no kernel. 0039 ran it as a device on wasmnet's LAN. Its
console there was read line by line through the simulator. A full-screen program had never been
driven: raw keys, escape sequences, the window's size and its changes.

Revisions: wasmshim `a3a8908`, the tree's pin, used unchanged. wasmtime 50.0.1, wasmshim's pin.
Measured on one Windows 11 workstation (AMD Ryzen 9 5900X, 12 cores, 24 threads), with Chrome
158 headless, while two other pairs were building on the same machine.

## Decision: what the harness is

`spikes/agent`, a workspace of its own: not a member of the tree's, not built by `xtask`, and
nothing of the mesh in it.

- **`laptop-node`**, a WASI 0.3 command component of 84 lines. It is wasmshim's node as a
  library (`wasmshim-linux-node` with `net`, no `export`) with a `SocketExt` whose `resolve` is
  `wasi:sockets/ip-name-lookup`. The node's DNS stub (`--dns-stub 127.0.0.53`, named by the
  image's `/etc/resolv.conf`) then answers from the host's resolver. TCP abort and no-delay have
  no `wasi:sockets` equivalent, so they are left undone, and there are no ICMP sockets (`ping` is
  refused). Its `build.rs` links `$LINUX_AOT_OBJ` when it is set (S6), and otherwise an empty
  translation object.
- **The image**, `image/laptop.toml`, a recipe for wasmshim's packer: Alpine 3.24's aarch64
  minirootfs, pinned by Alpine's own SHA-256, with a `resolv.conf` and a host name. Busybox is
  dynamically linked against musl, and its `sh`, `vi` and `stty` run as they are.
- **`laptop-web`**, a native program of about 1,400 lines with its tests, 560 of them the check.
  - `build` packs the image, builds the node for wasm32-wasip2 and fetches the page's files.
  - `serve` runs the node under wasmtime and serves the page. The node gets the host's clocks
    and entropy, and the host's network through `wasi:sockets` (`inherit_network`, with TCP, UDP
    and name lookup turned on). Its image is served from the tar file (`linux:host/blob`,
    wasmshim's `FileBlobs`). Its options are `--console --console-size CxR --hostname laptop
    --dns-stub 127.0.0.53`, `TERM=xterm-256color`, and `/bin/sh -l`. Compiled components are
    cached under `target/laptop/compiled/`.
  - `check` is the headless check (below).
- **The page**, `laptop-web/page/index.html`, 99 lines. It holds xterm.js 5.5.0 with its fit addon
  0.10.0, and a WebSocket to `/ws`. What xterm.js sends (keys, raw, and its answers to the
  programs' queries) goes out as binary messages, and the console's output comes back the same
  way. The terminal's size goes out as `{"cols":C,"rows":R}` whenever it changes.
- **A resize** becomes `ESC [ 48 ; rows ; cols ; 0 ; 0 t` in the console's input. This is the
  in-band size report of xterm's mode 2048, which wasmshim's console decoder already takes out of
  the input: `TIOCGWINSZ` reports the new size and the foreground group gets `SIGWINCH`. Nothing
  else was needed for the terminal.

There is one laptop per server, started with the server and again whenever its program exits.
Every open page shares its console, and a page that connects first gets the last MiB of output.
The laptop's disk is the image in memory, so a restart starts clean.

**The terminal emulator is xterm.js**, the dependency that carries the weight. It is what VS
Code's terminal and most web terminals use, MIT-licensed, a single 289 KB script with no
dependencies of its own. It implements what the programs send (cursor addressing, the alternate
screen, colours, bracketed paste) and answers their queries, such as busybox vi's cursor position
report. Its two files and the fit addon are fetched by wasmshim's packer from jsDelivr (the npm
packages), pinned by URL and SHA-256, and served by the harness. The hashes were recorded from a
download over https and match the ones jsDelivr publishes for the packages.

## The check: `cargo run --release -p laptop-web -- check`

It builds, starts its own server on a free port of `127.0.0.1`, and starts Chrome, Edge or
Chromium headless with a fresh profile (`--browser`, `$LAPTOP_BROWSER`, or the usual places). It
then talks to the browser over the DevTools protocol. Keys go in as the browser's keyboard input
(`Input.dispatchKeyEvent`), so xterm.js turns them into what a terminal sends. The screen is read
back from xterm.js's buffer, and the window is resized with
`Emulation.setDeviceMetricsOverride`. The steps:

1. the shell's prompt; `stty size` equals the page's rows and columns;
2. a file of three lines is written, and `vi` opens it;
3. Down, Down, Up, Right, Right puts the cursor on row 1, column 2 (read from xterm.js);
4. `a-edited` and Escape change the line, and `:w` writes it;
5. the window grows (1280x860 px, 45x152) and then shrinks (700x420 px, 20x80). Each time, vi's
   screen is checked row by row: the file's lines at the top, `~` on every row below them but
   the last, and the last not `~` (vi's status line). A screenshot is kept in `target/laptop/`;
6. Down still moves the cursor; `:q`; `cat` shows the saved change, and `stty size` the last
   size;
7. with `--net`: `getent hosts example.com` (musl's resolver, the node's stub, the host's
   resolver), then `wget` of `http://example.com/` on the host's sockets.

The check was checked against two broken servers. With no size reports at all, it fails at step
1. With only the first one sent, it fails at step 5, showing vi's screen at the old size.

## Measures

Observed on the workstation named above, with the tester's runs and mine agreeing.

| What | Measure |
|---|---|
| a cold build (`rm -rf target`, then `build`, 8 jobs): the downloads, the harness, the node | 4 min 10 s |
| the node, `laptop-node.wasm` (wasm32-wasip2, release, line tables) | 21,337,671 bytes |
| the image, `laptop.tar` (Alpine minirootfs, 514 members) | 8,985,088 bytes |
| the node compiled by wasmtime, then loaded from the compile cache | 0.31 s, then 0.02 s |
| the laptop's first output (the login shell's prompt) after it starts | 0.005 s |
| the check, built: all steps, browser start included | 2.4 to 2.8 s of the program, 3.1 to 3.5 s wall |
| every step of the check (a key or a resize until the screen shows it) | 0.00 to 0.13 s |
| the server at rest with its laptop's shell (working set, private, peak working set) | 14.9 MiB, 7.7 MiB, 27.1 MiB |
| the same, while the laptop runs a busy shell loop (at 10 s and 30 s) | 13.9 MiB and 13.9 MiB working set, 7.0 to 7.1 MiB private |
| the interpreter's speed: busybox `sh`, a loop of 200,000 iterations (`--stats`) | 3.06 billion instructions in 63.4 s, **48.2 million a second** |

Of these, the speed is what a person feels. A keystroke, vi's redraw or a short command is
instant. A shell loop that takes milliseconds on a laptop takes a minute here. That interpreted
rate is in line with 0039's tab, about 60 million a second. Ahead-of-time translation is S6's
to measure (decision 0045). Busy, the process used more than one core's worth of CPU time
(23.6 s in about 20 s). Inferred: wasmtime-wasi's and tokio's threads, besides the one that
interprets; not looked into. The virtual memory reserved is 8.2 GiB (wasmtime's guard regions),
of which 15 MiB is resident.

## What wasmshim lacked

Nothing for the terminal: raw console input, the line discipline, `TIOCGWINSZ`, `SIGWINCH` and
the in-band size report were all there. For the way out, observed:

1. **The plain node's DNS stub has nothing to ask.** `wasmshim-linux-node` built with `export`
   and `net` imports `wasi:sockets/types` but not `ip-name-lookup`, and its `Plain` extension
   has no `resolve`, so `--dns-stub` answers `SERVFAIL`. An embedder of 84 lines fixes
   this (`laptop-node`). A `resolve` from `ip-name-lookup` in the plain node, under `net`, would
   make the embedder unnecessary.
2. **A write to a connected UDP socket fails with `EDESTADDRREQ`.** busybox `nslookup` prints
   `write to '1.1.1.1': Destination address required` for any server. musl's resolver (`sendto`)
   works: `wget`, `getent` and every name lookup through libc. Inferred, not traced: the
   `write(2)` path of an inet datagram socket connected to a remote address goes through the
   personality's local datagram path (`objects/unix.rs`, the `EDESTADDRREQ` for an unconnected
   datagram socket) instead of `udp_send_remote`.

And of wasmtime: `WasiCtxBuilder::inherit_network` alone allows every address, but TCP and UDP
are off by default in wasmtime-wasi 50. Before `allow_tcp(true)` and `allow_udp(true)`, every
connect and bind was `EACCES` in the guest.

## Not chosen

- **wasmshim's own runner, `wasmshim-run`**. It is deterministic by design: virtual time, seeded
  entropy, stdin handed over a line at a time when nothing else can move, and no sockets. A
  terminal on the real network needs the opposite on every point.
- **`wasmtime run -S p3,inherit-network`** with the plain node. Nothing would serve
  `linux:host/blob` (the image) unless it were composed in, there is no window size channel but
  stdin (that one would work), and there is no page.
- **A terminal emulator of our own.** 0039's tab needed only a few escapes. vi, and later a
  full-screen agent, need the alternate screen, cursor addressing, colours and query answers:
  that is xterm.js's job.
- **A headless check on a Linux guest** (0039 used one for Chromium). Chrome and Edge are on the
  Windows host, and the check finds either one. It runs in about 2.5 s once built.
- **Node.js and Playwright for the check.** There is no Node.js on the host. Twelve DevTools
  calls over a WebSocket the harness already depends on are enough.

## Open

- The spike is exported with the tree as it stands (`spikes/` is not on the export's private
  list); `spikes/terminal` was too, while it existed. Whether it should be is the orchestrator's
  call.
- `serve` puts a root shell with the host's network behind a page with no authentication; it
  listens on `127.0.0.1` unless told otherwise.

## 2026-12-04, later: the page and the server since S6

What S6 (decision 0045) changed in what this record describes:
- **The console goes to the server's own page only.** A browser lets any page open a WebSocket
  to any address, so another site in the same browser could have read the console and typed into
  the laptop's root shell. A request for `/ws` is now refused unless its `Origin` is the server's
  own, and, when the server listens on loopback, unless its `Host` names loopback (a name made to
  resolve to 127.0.0.1 would pass the first test). A client that sends no `Origin` is no
  browser's page and is let in, as any local program can open the port. `serve` warns when it
  listens beyond loopback.
- **The page** also loads xterm.js's WebGL renderer (`@xterm/addon-webgl` 0.18.0, pinned like
  the others), which draws block and box-drawing characters cell to cell where the font's glyphs
  left gaps; without WebGL it keeps the default renderer. It handles OSC 52 (a program setting the
  clipboard: the text goes to the clipboard and is shown at the page's foot), and on a click it
  opens the target of an OSC 8 link, http and https only.
- **The spike is no longer exported**: `spikes/` is on the export's private list.
- The ways to give Claude Code a credential and the switch for its background traffic are
  `live.sh`'s, recorded in 0045.
