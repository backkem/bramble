# 0039. A terminal on the LAN: stock Linux programs as one more device

Status: accepted for the spike of rung O13 ("The opening-up ladder", `PLAN.md`), and for the
first part of its build ("The build, part one", at the end: the device, its image, the build and
a check; the tab is part two). The spike answers its questions and says what a build would be. Builds on 0013 (the store over
HTTP), 0023 and 0030 (a site's front and its LAN name), 0024 and 0027 (the node in a tab, the page
reads a real run), 0032 (the page's way in) and 0037 (the simulator's records bounded).

## Context

The owner asked for "a tiny (wasmshim) console on the same network to let you ping / curl
around", perhaps in the machine room (O12), and whether it could look at the file storage. The
mock-up (`docs/target/playground.html`, the machine room's Terminal tab) acts it out: a laptop at
`10.0.0.160` on the visitor's LAN where `ping 10.0.0.2`, `nslookup noticeboard.local`,
`curl http://noticeboard.local/notes` and `curl http://10.0.0.1:8080/notes/` are typed.

wasmshim (`github.com/backkem/wasmshim`) runs unmodified AArch64 Linux programs inside one
WebAssembly component that speaks WASI 0.3, with no kernel. With its `net` feature its sockets
are `wasi:sockets@0.3`, and what WASI lacks (an ICMP echo socket, TCP abort) it asks of an
embedder through `net::SocketExt`. wasmnet's netstack exports `wasi:sockets@0.3.0` to the apps
composed with it, and `wasmnet:sockets-ext` beside it, ICMP echo sockets among them. So the
question was whether the two meet without a change to either, and what the rest costs.

Revisions: wasmshim `d33fa90` (public `main`), wasmnet `1e390cc` (this tree's pin). Measured on
one Windows workstation (native runs, wasmtime 50.0.1 through `wasmnet-host`, the harness built
unoptimised as `cargo test` builds it) and a Linux guest on it with 24 cores (headless Chromium,
Node 24), where another page's test ran at the same time (load average about 2).

## The device

`spikes/terminal` is the evidence, kept so it can be run again:

- **`terminal.wasm`**, a crate of about a hundred lines: wasmshim's node as a library
  (`wasmshim-linux-node`, `default-features = false`, features `net` and `blob-words`), its
  `NodeExt` saying that it is one app of a composed component (a failure returns from `run`,
  never `exit`s the whole node) and its `SocketExt` handing the node the netstack's
  `wasmnet:sockets-ext/icmp` sockets and `tcp` abort and no-delay, through `wasmnet-app-kit`'s
  bindings. It links an empty ahead-of-time translation object (`build.rs`), so every guest
  instruction is interpreted.
- **An image**, compiled into wasmshim's own provider component (`wasmshim-linux-image`, which
  exports `linux:host/blob` and `blob-words`), built from a recipe by wasmshim's packer.
- **`terminal.wac`**: wasmnet's netstack, the image provider and the terminal, the terminal's
  `wasi:sockets/types`, `sockets-ext/{icmp,tcp}` wired to the netstack and its `linux:host` to the
  provider, the netstack's three device exports and the terminal's `run` as `app-terminal`.
  `build.sh` builds and composes it into the components directory.
- **`scenarios/tests/terminal.rs`**: the front scenarios' world (four boxes at two sites, the
  noticeboard applied and each site's service address set at 9 s) with the terminal at home on
  port 14 of `lan0`, at `10.0.0.160/24` and `fd00:1a::a0/64`, gateway `10.0.0.254`, its node run
  as `--console --console-size 100x40 --hostname laptop [--iface ...] /bin/sh`, and lines typed to
  its console at set times. Its tests are `#[ignore]`d: the tree's build does not build wasmshim.
  `scenarios/src/sites.rs` gained `Sites::hosts`, another host on a site's LAN from any file of
  the components directory, with its config, arguments and typed lines.

## 1. Does it plug in? Yes, with no change to wasmnet or wasmshim

**Observed.** The terminal component imports `wasi:sockets/types@0.3.0`,
`wasmnet:sockets-ext/{tcp,icmp}@0.1.0`, `linux:host/{blob,blob-words}@0.1.1`, `wasi:clocks`
(`monotonic-clock` 0.3 and 0.2.9, `system-clock` 0.3), `wasi:random/random@0.3.0`, `wasi:cli`
0.3 (`environment`, `exit`, `types`, `stdin`) and the 0.2.9 stdio set Rust's `std` brings. The
composition leaves only what `wasmnet-host` links for every device (clocks on virtual time, seeded
random, `wasi:cli` with the device's arguments and stdin, `wasmnet:link`, `wasi:config`): it
composed, validated and ran on the first build. Both sides pin `wit-bindgen 0.61.1` and
`wasip3 0.8.0`, so the socket resource types are the same Rust types on both and in the WIT.

In the run (seed 1), at 1 s of the boxes' clock:

```text
/ # uname -a
Linux laptop 6.6.0 #1 SMP PREEMPT aarch64 Linux
/ # ip addr
1: lo: <LOOPBACK,UP,LOWER_UP> mtu 65536 state UNKNOWN ip: ioctl 0x8942 failed: Not a tty
...
2: eth0: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500 state UP ip: ioctl 0x8942 failed: Not a tty
    link/ether 02:00:00:00:05:01 brd ff:ff:ff:ff:ff:ff
    inet 10.0.0.160/24 brd 10.0.0.255 scope global eth0
    inet6 fd00:1a::a0/64 scope global
```

What it took, observed:

- **A console.** wasmnet serves a device's stdin twice: `wasi:cli/stdin@0.3` (a stream that waits
  for the next `Op::Stdin`) and the 0.2.9 one (what is queued, else end of file at once). The node
  reads lines through `std` (0.2.9) unless `--console` is given, so a plain shell would read end
  of file and exit. With `--console` it reads raw bytes from the 0.3 stream, and its shell has a
  terminal (echo, a prompt, line editing).
- **Arguments** from `DeviceOptions::args`, natively and in the page binding (`args`).
- **What netlink reports** is wasmshim's `--iface` (descriptive): the netstack's addresses are
  given twice, to the netstack in its config and to the node in its arguments.

Not provided by wasmnet's device host, and the reverse: `linux:host/blob` is wasmshim's own and is
served by its composed provider; the netstack's `sockets-ext/{udp,multicast,interfaces}` and
`ip-name-lookup` go unused (the node does not import them).

## 2. TCP by address: yes, with busybox `wget` and `nc` or a static `curl`

**Observed**, with wasmshim's `alpine-busybox` image (Alpine 3.24 minirootfs and busybox):

| Typed | Answered |
|---|---|
| `wget -q -O - 'http://[fd00:1a::1]:8080/board?list-type=2'` | the store's `ListBucketResult` (0 keys; 2 after a note was added) |
| `wget -S --spider 'http://[fd00:1a::1]:8080/board?list-type=2'` | `HTTP/1.1 200 OK`, `Content-Length: 237` |
| `wget -q -O - http://10.0.0.1:8080/board?list-type=2` | `Connection reset by peer` |
| `wget -q -O - http://10.0.0.250/notes` | `HTTP/1.1 404 Not Found` |
| `wget -q -O - --header 'Host: noticeboard.local' http://10.0.0.250/notes` | the board: `{"board":1,"site":"home","notes":[],...}` |
| `wget -q -O - http://10.0.0.1/` | `404 Not Found` |
| `printf 'PUT /notes/abcd1234 ...' \| nc 10.0.0.250 80` | `201 Created`, `x-bramble-ack: safe`, the note |

Two things the mock-up has wrong, observed: **a box's store is on IPv6 only** (it listens on
`[::]:8080`, and every `wasi:sockets` IPv6 socket is `V6ONLY`), so `http://10.0.0.1:8080/...`
is refused with a reset and the address to type is `[fd00:1a::1]:8080`, which needs the terminal
to have an address in the LAN's `fd00:1a::/64`; and **the front and a box's layer 7 router route
by `Host`**, so a request to the service address by number is `404` unless it names the app.
`curl http://noticeboard.local/notes` would send the right `Host`, once the name resolves (4).

With the spike's own image (`spikes/terminal/images/terminal.toml`: wasmshim's toybox recipe and
`curl` 8.11.0, moparisthebest/static-curl's static AArch64 build pinned by its published SHA-256,
the last release with an AArch64 binary), `curl` gives the same answers (the board through the
front with `-H 'Host: noticeboard.local'`, `Connection reset by peer` on IPv4 port 8080,
`--resolve noticeboard.local:80:10.0.0.250` reaching the board by name). Toybox's `wget` has no
`--header`. A `HEAD` of a bucket is `501` (decision 0013 serves `HEAD` on objects).

Images, observed sizes: toybox 913,408 bytes; toybox and curl 4,271,616; Alpine and busybox
10,243,072. The composed node (netstack, terminal, image), stripped of debug sections
(`wasm-tools strip -a`), then `gzip -9`:

| Image | Composed | Stripped | Gzipped |
|---|---|---|---|
| Alpine and busybox | 36,216,987 | 14,005,028 | 5,925,330 |
| toybox and curl | 30,245,530 | 8,033,571 | 3,394,817 |

Images are built by wasmshim's packer from a TOML recipe of pinned, hash-checked downloads
(`cargo xtask image <recipe>` in a wasmshim checkout); its recipes may `include` another, so the
terminal's image is the toybox recipe, the curl binary and a few symlinks.

## 3. Ping: yes, through the netstack's ICMP echo sockets, with no change

**Observed.** The `SocketExt::icmp_create` of the spike creates a `wasmnet:sockets-ext/icmp`
socket; wasmshim's ICMP echo datagram sockets (Linux's unprivileged ping sockets) use it, and the
netstack picks the identifier. Busybox:

```text
/ # ping -c 2 10.0.0.1
PING 10.0.0.1 (10.0.0.1): 56 data bytes
64 bytes from 10.0.0.1: seq=0 ttl=42 time=4.000 ms
64 bytes from 10.0.0.1: seq=1 ttl=42 time=2.000 ms
--- 10.0.0.1 ping statistics ---
2 packets transmitted, 2 packets received, 0% packet loss
/ # ping -c 2 -W 1 10.0.0.99
--- 10.0.0.99 ping statistics ---
2 packets transmitted, 0 packets received, 100% packet loss
```

The capture has TTL 64 on the wire, toybox's `ping` prints `ttl=64`, and busybox's `ping -c 1
fd00:1a::2` prints `ttl=64`; only busybox's IPv4 ping prints 42. Inferred: on a datagram socket
it reads a byte of the ICMP message where a raw socket's IP header would be; not checked against
a Linux host. 4 ms for the first reply (ARP and two cables each way at 0.5 ms), 2 ms after. An address nobody
holds: no reply, 100 % loss, the same with toybox, as a host on a real LAN reports a neighbour
that never answers ARP to these two programs (inferred; iputils' `ping` would also print
"Destination Host Unreachable" from the kernel's neighbour failure, which neither the netstack
nor wasmshim reports). IPv6 `ping` to a box answers the same way.

## 4. Names: stock resolvers do not ask multicast DNS; an `/etc/hosts` line works today

**Observed.** musl's resolver, busybox's `nslookup`, toybox's `host` and curl (static, its own
resolver over musl) all read `/etc/resolv.conf`, which the images do not have; musl then asks
`127.0.0.1:53`, which nothing answers (`nslookup: can't connect to remote host (127.0.0.1):
Connection refused`; `wget: bad address 'noticeboard.local'` after 5 s; `curl: (6) Could not resolve
host`; `host: /etc/resolv.conf: No such file or directory`). Inferred: none of them knows
multicast DNS, and with a `resolv.conf` `.local` would go to its unicast server like any name.
With one line typed,
`echo '10.0.0.250 noticeboard.local' >> /etc/hosts`, `wget http://noticeboard.local/notes` and
`ping noticeboard.local` work (the image's file system is in memory and writable).

**Observed, and a wall for one option:** a connection from the terminal to its own address
(`nc -l -p 9000 &` then `nc 10.0.0.160 9000`) never connects, and the shell waits for good; the
netstack logs both listeners and the client's bind, and nothing after. Inferred: the netstack does
not deliver a packet to its own addresses (wasmnet gap 50 below), so a DNS stub as a
second app in the terminal's node, answering at the node's own address, does not work today.

The options, with what each costs and hides:

| Option | Cost | What it hides or misses |
|---|---|---|
| **An `/etc/hosts` line**, `10.0.0.250 noticeboard.local`, in the image (each place has its own image line, or one line: both places use the same service address) | none: works with every program above | the name always resolves, whether or not a front holds it (then a fetch times out instead of "could not resolve"); a renamed front (`noticeboard-2.local`, decision 0030) is not seen; `nslookup` and `host` still ask a server and fail |
| **The node answers the guest's DNS from `wasi:sockets/ip-name-lookup`** (a stub address such as `127.0.0.53` in `/etc/resolv.conf`, as `systemd-resolved` does on a Linux laptop) | a change in wasmshim (below); the netstack's resolver already asks `.local` names by one-shot mDNS | nothing a laptop with `systemd-resolved` would show differently: every program, `nslookup` included, resolves through the netstack, mDNS on the wire |
| **The netstack answers DNS at a stub address** itself, with `--host-loopback` on the node | a change in wasmnet: a DNS server inside the netstack, and loopback for the node | the same as the row above, but only on wasmnet |
| **A small mDNS lookup program in the image** | an AArch64 Linux binary of ours to build, pin and ship (no stock static one: avahi needs a daemon and D-Bus) | only that program resolves; `curl` and `wget` still need the address |
| **Bramble's front answers unicast DNS** on the service address, and `nameserver 10.0.0.250` | a change to `bramble-front` | names the front holds only; a real LAN's clients do not ask a front so |

## 5. In a tab

**Observed: it starts and works beside the playground's world.** The page, patched in a copy
(`spikes/terminal/page/terminal.patch`: the terminal `t0` made after the visitors, at home, with
lines typed as `stdin` operator events at fixed times of the boxes' clock, its lines kept whole;
`?terminal=0` leaves it out), built with the kit like every other component (13 core modules,
transpiled in 267 ms) from the stripped toybox and curl node, and measured with
`spikes/terminal/page/o13.mjs` in headless Chromium at the page's pace (4 to 1), seed 1. The
arguments reach it through the page binding's `args`, its console reads the page simulator's
`stdin`, and its lines were the native run's: `uname -a`, both pings (`ttl=64`, `time=4 ms` then
`2 ms`; 100 % loss to `10.0.0.99`), the board through the front with `Host`, the store's listing
on IPv6, the board by name with `--resolve`.

| Measure | Without the terminal | With it |
|---|---|---|
| download, distinct files, uncompressed | 14.7 MB | 23.6 MB (the terminal 8.85 MB in 13 core modules) |
| ready to run (the page's `loadMs`; local server, compilation lazy) | 141 ms | 135 ms |
| devices' memory at the start | 137.8 MiB | 148.7 MiB (the terminal 10.9 MiB) |
| the terminal after `ping`, three `curl`s | | 18.6 MiB |
| pace while the terminal is idle or runs those commands | 3.97 to 4.09 | 3.98 to 4.04 |

**A busy guest holds the whole run back, at the node's default CPU.** At 30 s a shell loop of
200,000 iterations was typed (natively, busybox's took 3.05 s of virtual time: the node charges
1 ns per instruction, a 1 GHz guest). In the tab the run's pace fell from 4 to between 0.05 and
0.07 (the guest interprets some 60 million instructions per wall second, and every device of the
run waits for its instants), so the boxes' clock moved 3 s in 50 s of wall time. With
`--ns-per-insn 60 --quantum 1000000` (a guest of about 17 MHz, quanta of a million instructions)
the same loop kept the run at 3.1 to 3.3 times wall time throughout (90 s of wall time), and the
commands before it took longer in the boxes' time, as on a slow laptop (the first `curl` 200 ms
instead of 33; toybox's shell, slower than busybox's, had not finished the loop by 296 s of the
boxes' clock). Inferred: a value near 80 would keep the page's 4 to 1 on this machine; a slower
machine needs more, and the run's own slow-step report is what would tell.

*Corrected in "The build, part one": the growth is the guest shell's own, toybox's, natively
too; the native run named below was busybox's shell. Nothing of the tab or of jco is in it.*

**In the tab the terminal's memory grows while its guest runs, and natively it does not.**
Observed: with the default CPU the terminal's memory went from 18.6 MiB to 222.8 MiB over 60,000
polls of the busy loop (about 3.5 KiB per quantum of 100,000 instructions); with quanta ten times
larger, 35 KiB per quantum, so about 35 bytes per thousand instructions either way (322.6 MiB after
90 s). The same loop natively (`a_third_look`) ended at 22.1 MiB. Not root-caused: the same
component's bytes, so inferred to be in how the tab runs it (jco's runtime or the host kit), and
asked below. Until it is found, a terminal must not run a long busy program in the tab; at rest
and for the commands above it stays at 18.6 MiB.

**Determinism holds.** Observed: two replays of the run with the terminal (seed 1, unpaced, to 70 s
of the boxes' clock, the same typed lines) gave the same journal: 987 entries, digest
`23033a48c33c6d5a` both times (natively, `the_same_lines_give_the_same_run`: identical journals,
captures and disks twice at seeds 1 and 2). A replay without the terminal took 5.8 s; with it,
230 s, all but a few seconds the busy loop at the default CPU with its memory growing. Typed lines
are operator events at a step, so a tab that records them as actions (as O12's node console does)
replays them exactly.

Not measured: a phone, a slower machine, the first load over a network (the files were served
locally; 3.4 MB gzipped is the terminal's share on a real connection).

## 6. What it must not do: today, anything any host on the LAN may

**Observed.** From the terminal, with stock programs, a stranger on the LAN adds a note through the
front (`PUT /notes/<id>`, `201`, as the visitor's page does) and **deletes it through a box's
store**, bypassing the app: `DELETE /board/notes/abcd1234` to `[fd00:1a::1]:8080` with `nc`
(busybox) and with `curl -X DELETE` (toybox and curl) answered `204`, `x-bramble-existed: yes`; the store's listing then held only the
app's `copied/abcd1234` mark, and the board showed no note. Any `PUT` or `DELETE` on any bucket is
the same: the store interface has no authentication, by v0's stated limit (decision 0013, "the
interface is off by default ... since it has no authentication"; the boxes of the scenarios and
the page turn it on).

What could make the tab read-only, and what each costs:

- **By its programs**: an image whose tools send only `GET` (toybox `wget`, no `nc`, no `curl`).
  It loses `curl`, which the mock-up and the owner asked for, and any shell can still write bytes
  to a socket some other way (toybox has `nc`; a `printf` to `/dev/tcp` needs bash, which is not
  there). Not by construction.
- **By a filter on its cable**: a router between the terminal and the LAN, with an allow list
  (wasmnet's router has one). It can let through TCP 80 and ICMP and keep 8080 out, but it cannot
  tell a `GET` from a `DELETE`: the store's listing goes with the writes.
- **Not at all**: the run in a tab is the visitor's own, in their browser. A note they delete is
  gone from their run only, and the page could say why it could be deleted: that is v0's limit,
  shown honestly.

Inferred recommendation: not read-only. The terminal shows what a stranger's laptop on the LAN can
do today, which is part of what the page is for, and nothing it does leaves the visitor's tab. The
build should say so in the tab, and the store's authentication stays the fix (a later rung).

## What a build would be

Recommended, for the tab in O12's drawer:

- **The device**: the spike's composition (netstack, the embedder, the image provider), built by
  `xtask` from the wasmshim revision pinned like wasmnet's, with the image of toybox and curl.
  One laptop per place, `t<s>` at `10.0.0.160/24` and `fd00:1a::a0/64` on a free port of the
  place's LAN, as the mock-up has it at the place the visitor stands at; the same address at the
  other place reaches the other place's boxes, which is what the rung's check asks to show.
- **Made when the tab is first opened**, as an action of the run at its step (as the page adds a
  box), so that a visitor who never opens it downloads and runs nothing more, and a replay makes it
  at the same instant. Its component is fetched then (3.4 MB gzipped, 8.0 MB stripped).
- **Its console**: what the visitor types goes in as `stdin` at the step's end, recorded as an
  action like O12's node console; what it prints is read from the device's whole output
  (`Network::output`, the page binding's `output`), not from journalled lines, since a prompt
  ends in no newline. A small terminal renderer that understands the few escapes the programs
  send (curl's bold headers, busybox's cursor query) is enough; toybox's shell sends none.
- **Names**: `10.0.0.250 noticeboard.local` in the image's `/etc/hosts` (both places use the
  same service address), and the tab saying that the laptop knows the name from its hosts file;
  then, once wasmshim answers DNS from `ip-name-lookup` (below), an `/etc/resolv.conf` naming the
  stub, and the line goes.
- **Its CPU**: the node's `--ns-per-insn` set so that the guest's virtual CPU is no faster than
  the tab runs it (60 to 80 ns per instruction at the measured rate, a guest of 12 to 17 million
  instructions per virtual second) and quanta of a million instructions, so that a busy guest
  slows only itself and the run keeps its pace; at the default of 1 ns a busy loop holds every
  device of the run back (5).
- **Until the tab's memory growth is found** (5), a guard: the tab stops a program that has run
  for more than a few seconds of its own CPU (the shell's `ulimit -t`, or the page sending `^C`).
- **Allowed**: everything a host on the LAN may do (6), said in the tab.
- **Help in the tab** with what to type: `ping 10.0.0.2`, `curl http://noticeboard.local/notes`,
  `curl 'http://[fd00:1a::1]:8080/board?list-type=2'` (the store's listing, on IPv6), and why
  `http://10.0.0.1:8080` is refused.

Inferred cost to a visitor who opens the tab: 3.4 MB gzipped more, the device made within one
step, about 20 MiB more memory for the run, and nothing for one who does not.

## Not chosen

- **A terminal acted out in the page** (the mock-up's script): the page's rule is that nothing in
  the page decides what a device does (decisions 0027, 0032), and the real one works.
- **The plain node, `wasmshim-linux-node` with `net`, composed directly**: it would work for TCP
  and UDP, but a ping socket would be `EACCES` without an embedder's `SocketExt`, and a failure
  would `exit` the whole composed node.
- **The Alpine image** for the tab: 2.5 MB more to download (gzipped) for busybox's `ip`,
  `nslookup` and a `wget` with `--header`, where toybox and curl cover what the tab types.
- **`--host-loopback` and a DNS stub app in the terminal's node**: needs the netstack to loop
  packets back to its own addresses, which it does not (gap 50).

## Asked of wasmnet

In `docs/wasmnet-needs.md` (gaps 50 and 51): a node's packets to its own addresses (and
`127.0.0.0/8`, `::1`) delivered to its own sockets, as Linux's loopback does; and, optional, a DNS
answer at a stub address from the netstack's resolver. Nothing was changed in wasmnet for the
spike.

## Asked of wasmshim (described, not made)

1. **Answer the guest's DNS from `wasi:sockets/ip-name-lookup`** (`components/linux-node`,
   feature `net`; or a `SocketExt` hook so an embedder decides). A guest datagram to a stub
   address (`127.0.0.53:53`, which the image's `/etc/resolv.conf` names) is parsed as a DNS query
   and answered from `ip-name-lookup.resolve-addresses` (A and AAAA; `NXDOMAIN` on
   `name-unresolvable`), never sent. Why: stock resolvers (musl, busybox, curl) know no mDNS, and
   wasmnet's netstack (like a `systemd-resolved` laptop) resolves `.local` by one-shot mDNS behind
   `ip-name-lookup`. The node does not import `ip-name-lookup` today.
2. **`/proc/net`**: `dev`, `route`, `if_inet6`, and ideally `tcp`, `udp`, `arp`, from the interfaces
   netlink already reports (`crates/linux-personality/src/procfs.rs`). Why: toybox's `ifconfig`
   says `No file /proc/net/dev`, and busybox's and toybox's `ifconfig`, `route` and `netstat` read
   them. Observed: after toybox's `ifconfig` failed, its `route -n` on the same line printed nothing
   and the shell took no more input (not looked into further).
3. **The interface ioctls** (`SIOCGIFTXQLEN`, `0x8942`, and the `SIOCGIF*` family): busybox `ip
   addr` prints `ioctl 0x8942 failed: Not a tty` on every interface.
4. **The interfaces from the provider** (`SocketExt::interfaces`, through
   `wasmnet:sockets-ext/interfaces`), so that an embedder does not repeat the netstack's addresses
   in `--iface`.
5. **The node's memory grows in a tab while it interprets** (5): about 35 bytes per thousand
   guest instructions, in the page simulator through the host kit (jco), and not under wasmtime.
   A question to look into with the kit, not a known fault of the node: wasmshim's own page runs
   short commands, where it would not show. To see it: `spikes/terminal/page`, the shell loop at
   30 s, the terminal's memory in `o13.log`.

## The build, part one (2026-12-02)

What the build of rung O13 needs outside the page (`web/src`, `web/page` and `web/test` are part
two): the device as a member of the tree, its image, `xtask` building both, a check, and the CPU.
The spike's code (`spikes/terminal`) is removed; it is in the tree's history.

### The device: `components/bramble-terminal`

**Where and what name.** It is neither a part of a box (a system or core component) nor an app
of the mesh (`bramble-app-<name>`, run by the boxes from desired state): it is a device of the
playground, a visitor's machine on a site's LAN. The tree already has one: `bramble-client`, the
visitor's client, `components/bramble-client`, composed with the netstack by
`compositions/bramble-client.wac`. The terminal is the same kind of thing and takes the same
place and form: `components/bramble-terminal` (package `bramble-terminal`, `bramble:terminal`
in compositions), `compositions/bramble-terminal.wac`, `node-bramble-terminal.wasm`. Not chosen:
a new top-level directory for the playground's devices (one more place for two members, and
`bramble-client` would have to move with it), and `bramble-app-terminal` (an app is what the
boxes run; nothing of the mesh runs this).

**What it is.** The spike's embedder, kept small: wasmshim's node as a library
(`wasmshim-linux-node`, features `net` and `blob-words`, no `export`), its `SocketExt` the
netstack's ICMP echo sockets and TCP abort and no-delay, composed (a failure returns from `run`).
New: its `NodeExt::config` sets

- **the CPU** (below), unless the node's arguments set it before the program (`src/lib.rs`, with
  a property test: an option given is the node's, whatever else is there);
- **the interfaces netlink reports**, from the netstack's own list
  (`wasmnet:sockets-ext/interfaces`), unless `--iface` is given. This was asked of wasmshim in
  the spike (its item 4); the node's `Config` already takes them, so the embedder does it and the
  ask is withdrawn.

wasmshim is a set of git dependencies at one revision of the public repository (`d33fa90`), the
node's only on `wasm32` (`[target.'cfg(target_arch = "wasm32")'.dependencies]`): the native
workspace checks build none of it but the packer `xtask` uses.

**The image**, `components/bramble-terminal/image/terminal.toml`, a recipe for wasmshim's packer:
toybox 0.8.15 (from landley.net) and curl 8.11.0 (moparisthebest/static-curl, from github.com),
each pinned by URL and the SHA-256 its release publishes, links for the commands a person types,
and `/etc/hosts` with `10.0.0.250 noticeboard.local`. The manifest names it:
`[package.metadata.wasmshim] image = "image/terminal.toml"`. 4,274,176 bytes packed.

### `xtask build` builds it, always

`xtask/src/wasmshim.rs`, called from `build` as one step of its own (and from `web` for the
staging), as wasmnet's components are found and built:

1. `cargo metadata` names the member that asks for an image and where cargo checked out the
   wasmshim revision (`wasmshim-linux-node`'s package).
2. The image is packed by that revision's packer (`wasmshim-image-pack`, a dependency of
   `xtask`): downloads once into `<target>/wasmshim-images/downloads/`, each checked by SHA-256
   before every use; the tar is rewritten only when its bytes change, so the provider is not
   rebuilt for nothing.
3. wasmshim's image provider (`wasmshim-linux-image`) is built in the checkout with
   `LINUX_IMAGE` naming the tar, `--locked`, into `<target>/wasmshim-<commit>/`, a directory per
   revision as `wasmnet_target` does for wasmnet; it goes into wac's dependencies as
   `wasmshim:linux-image`, and `compositions/bramble-terminal.wac` is composed with the others.
4. `xtask web` stages a stripped copy (`wasm-tools strip -a`) and its import names in
   `web/inputs/on-demand/bramble-terminal.{wasm,imports.json}`, apart from the components the
   page loads at once, for the page to fetch when a visitor opens the terminal (part two).

**Always, not behind a flag**: the check below runs with the other scenarios and needs the node,
and the warm cost is nothing. The costs, measured on this workstation:

| What | Cost |
|---|---|
| downloads, once | the wasmshim revision through cargo (its checkout 5.7 MB, its git database 1.4 MB), toybox 0.9 MB and curl 3.3 MB over https into `<target>/wasmshim-images/downloads/` |
| the terminal's own build, cold (its dependencies alone, a fresh target directory) | 38 s, an upper bound of what it adds to a cold `xtask build` |
| `xtask` itself, cold, with the packer | 57 s in a fresh target directory |
| the image step, cold (packing, the provider's first build), the rest warm | 18.4 s of a 20 s `xtask build` |
| the whole public tree, cold (export, then `xtask build` there: wasmnet's and every component) | 178 s wall (xtask's clock 130 s; the image step 20 s of it) |
| `xtask build`, warm | 2.3 s, of which the image step 0.5 s |
| the node | 11,583,889 bytes (4,101,672 gzipped); stripped for the page 8,040,678 (3,396,305 gzipped) |

Measured while other builds ran on the same machine, so the cold times are high.

The public tree carries it: the export includes the component, the composition and the recipe,
its lockfile may name the public wasmshim (`LOCK_SOURCES`), and its scan is clean. The `ci` and
`pages` workflows run `xtask build` (or `web`), so they fetch the wasmshim revision through cargo
and the two programs over https (landley.net, github.com) with the runner's `curl`; the runner's
`target/` cache keeps the downloads. `ci` lints and tests `bramble-terminal` for wasm with the
other components. Checked: the exported tree, built on its own with `cargo run -p xtask -- build`
in a fresh directory, fetched both programs, packed the same image (4,274,176 bytes, the same
SHA-256) and composed `node-bramble-terminal.wasm`.

### The check: `scenarios/tests/terminal.rs`

Not ignored any more: it runs with the scenarios, and like them it fails with a message saying
how to build the components when `node-bramble-terminal.wasm` is missing. The front scenarios'
world with a laptop at each place (`t0` at home, `t1` at the cabin, both `10.0.0.160` and
`fd00:1a::a0` on port 14 of their LAN, `--console --hostname laptop /bin/sh`), the same lines
typed to both at the same times, at RNG seeds 1 and 2, each run twice with identical journals,
captures and disks (`sites::replay`). Each laptop:

- `ping -c 2 10.0.0.1`: two replies; `ping -c 2 -W 1 10.0.0.99`: 100 % loss;
- `curl -sS http://noticeboard.local/notes`: its own place's board (`"site":"home"` at home,
  `"site":"cabin"` at the cabin), by name through the way in;
- `curl -sS 'http://[fd00:1a::1]:8080/board?list-type=2'`: a `ListBucketResult` of `board`;
- `curl -sS http://10.0.0.1:8080/...`: refused (`curl: (7) Failed to connect to 10.0.0.1 port
  8080`; the check also takes a reset, which busybox's `wget` saw in the spike);
- `10.0.0.1` resolved by ARP to its own place's first box (`02:00:00:00:00:01` at home,
  `02:00:00:00:00:03` at the cabin): the same address at the other place is another box.

6.4 s for the four runs. The harness keeps `Sites::hosts` (another host on a site's LAN, from a
file of the components directory) from the spike.

### The CPU: 80 ns per instruction, quanta of a million

The terminal's default (`bramble_terminal::NS_PER_INSN`, `QUANTUM`), from the measures:

| CPU | Pace of the run in the tab while the guest is busy | Measure |
|---|---|---|
| wasmshim's default: 1 ns, quanta of 100,000 | 0.05 to 0.07 | the spike (5) |
| 60 ns, quanta of 1,000,000 | 3.1 to 3.3 | the spike (5), with another page's test running beside it |
| **80 ns, quanta of 1,000,000** (the default) | **3.8 to 4.1** for the whole 60 s, as without the terminal (3.97 to 4.09) | below |

The last row: the page copied and patched as in the spike, the terminal from `xtask web`'s
on-demand copy at its own defaults, headless Chromium in the Linux guest, seed 1, the shell loop
typed at 30 s and still running at the end (60 s of wall time, 246 s of the run's clock). At
80 ns the guest is a 12.5 MHz machine in the run's time, and the tab interpreted it fast enough
to keep the run at four to one. A slower machine than this one falls behind with a busy guest,
and only then (the run's slow-step report says so). Natively (`measure_terminal`, ignored): 2,000
turns of toybox's shell loop take 10.2 s of the run's clock at the default CPU (1.33 s for 20,000
at wasmshim's), the whole 105 s world 8.1 s of wall time, peak fuel per instant 0.3 billion (the
guard is 4 billion). The commands of the check take longer in the run's time than at 1 ns (the
first `ping` reply 8 ms, not 4: the guest's own work counts), as on a slow laptop.

### The memory growth in the tab: toybox's shell, natively too

Found within the time box: **the growth is the guest's own memory**, and it happens natively as
in the tab. Observed natively (`measure_terminal` with `LOOP=20000` and wasmshim's CPU,
`--ns-per-insn 1 --quantum 100000`), with a temporary probe of the node module's linear memory
every 200 kernel runs (not kept): the memory rose steadily from 22 MiB to 102 MiB over the loop,
about 7.4 KiB per run of 100,000 instructions, and the shell itself, asked at the end of its
loop, said `VmPeak: 106356 kB`, `VmRSS: 106356 kB` (wasmshim's `/proc/self/status`): about 4.8 KiB
per turn of `i=$((i+1))`. A second shell running the same loop afterwards ended at the same
106,356 kB while the module grew by 1.5 MiB only: wasmshim reuses what the first shell freed, and
a wasm memory never shrinks. With 2,000 turns: `VmRSS: 18860 kB`. The spike's "natively it does
not" compared toybox's shell in the tab with busybox's shell natively (Alpine's `ash`, 22 MiB
after 200,000 turns).

Inferred, not checked: toybox's shell (`toysh`) keeps memory for each turn of this loop. Running toybox's x86_64 build on a Linux kernel with the same
loop would confirm it; that was not done here. So nothing is asked of wasmnet, the host kit or
jco, and the spike's ask to wasmshim (its item 5) is withdrawn. What remains for the tab (part
two): a guest that keeps memory keeps it in the visitor's tab; a memory limit on the device
(`DeviceOptions::memory`, crashing the terminal alone) or a fresh shell per session bounds it.

### The owner's decision on question 6 (2026-12-02)

The owner decided, in their words: "Yes, terminal is allowed to make changes." The tab is not
read-only, as recommended above: it says plainly that the run is the visitor's own and that a
laptop on the LAN may do whatever any host there may, the store having no authentication yet
(`PLAN.md`, the owner's decision 19).

### Asked, changed

Of wasmnet: nothing new (gaps 50 and 51 stand). Of wasmshim: items 1 to 3 stand; item 4 is done
by the embedder; item 5 is withdrawn (above).

## Names by multicast DNS (2026-12-02)

The `/etc/hosts` line is gone. The owner approved changes to wasmshim, and its item 1 (the guest's
DNS answered from the embedder's name lookup) is in its public main at `bb6144a`, which this tree
now pins.

**In wasmshim** (its `docs/design/node.md`, "The DNS stub"), in three parts, each the kind its
notes argue for:

- **An extension point in its personality**: a provider may serve an address of this host
  (`Network::serves`); a datagram to such a port that no guest socket holds goes to the
  provider, as if to another host. The personality knows no DNS: on Linux the thing at
  `127.0.0.53` is a userspace daemon, not the kernel.
- **A baked feature of its node, off unless asked for**: `--dns-stub ADDR` makes the node play
  that daemon. A pure stub reads each query and builds the answer (A and AAAA; NODATA,
  NXDOMAIN, SERVFAIL and the other codes; TC past 512 bytes), and nothing leaves the node.
- **An extension point for the embedder**: the answer comes from `SocketExt::resolve(name)`.

Not chosen there: the stub in the personality (a protocol codec in the layer that models the
kernel), and the node importing `wasi:sockets/ip-name-lookup` itself, which would give every
`net` node a working resolver on stock wasmtime for a new import of every `net` node, and is
the owner's to decide (asked).

**Here**: the terminal's `SocketExt::resolve` asks the netstack's `wasi:sockets/ip-name-lookup`
(wired in `compositions/bramble-terminal.wac`), which answers a `.local` name by one-shot multicast
DNS on the LAN (the journal shows the netstack's `dns-query` to `224.0.0.251`). The image's
`/etc/resolv.conf` says `nameserver 127.0.0.53`; the terminal runs with `--dns-stub 127.0.0.53`.
`host` and `curl` were checked; toybox's `wget` and `ping` use the same resolver (inferred).

**What the hosts line hid, now seen** (`--test terminal`, both places, seeds 1 and 2, identical
twice): before any front holds the name (the owner sets the service address at 9 s), `host
noticeboard.local` at 1 s answers `Host not found: Non-existant domain` at 4 s, and `curl
http://noticeboard.local/notes` at 6 s gives `Could not resolve host` at 9.17 s: the netstack asks
three times, a second apart, and nobody answers. Once a front holds it, `host` answers
`noticeboard.local has address 10.0.0.250` in 8 ms, and `curl` has the place's own board 268 ms
after it was typed (most of it the guest's own work at 80 ns an instruction). Inferred, not run
here: a name a front renames on a conflict (`noticeboard-2.local`, decision 0030) resolves under
its new name, as on a real LAN, since the netstack asks the LAN each time.

The build used the pinned revision: `xtask build` names it (`wasmshim: git+https://github.com/
backkem/wasmshim?rev=bb6144ae...`) and built the provider into `target/wasmshim-bb6144ae65c1/`,
with no local override in place.

## The tools that read interfaces (2026-12-02)

The pin moves to wasmshim `bae894a` (its main, with the rest of what the spike asked of it, items
2 to 4; `bb6144a`'s own CI failed on a doc link, fixed in `f729a49`). Built into its personality,
as Linux has them: the netlink route dump, `/proc/net/{dev,route,if_inet6}` and the `SIOCGIF*`
ioctls. The spike's hang had one cause: toybox's `route` asks netlink for the routes, wasmshim
answered `EOPNOTSUPP`, and `route` waits for the dump's end, so the shell that ran it took no more
input. The node now asks its embedder for the interfaces (`SocketExt::interfaces`, an extension
point): the terminal answers from `wasmnet:sockets-ext/interfaces`, where part one filled the
node's configuration itself.

`--test terminal` types `ifconfig` (each laptop's `eth0` with its MAC, `10.0.0.160`, its
broadcast and mask, and `lo`), `route -n` (`10.0.0.0  *  255.255.255.0  U ... eth0`; no default
route, since the netstack lists no gateway) and then `echo done`, which the shell runs. The build
used `target/wasmshim-bae894af1057/`.

## The tab (2026-12-02)

The Terminal is the machine room's first tab (decision 0038), so the drawer opens on it.

**The device.** One laptop at each place, `t0` and `t1`, at `10.0.0.160/24` and `fd00:1a::a0/64`
on the first free port of the place's LAN (as a box the person adds takes its ports), made the
first time the tab is opened, as an action of the run at its step (`terminal`), so a replay
makes them at the same instant. The tab shows the laptop at the place the visitor stands at and
follows "You are at"; the Wiring draws both, each with its detail and, for the one shown,
"Open the terminal".

**On demand.** The terminal's component is the page's one input it fetches only when asked:
`xtask web` stages it in `inputs/on-demand/` with its interface, composition and the wasmshim
commit; the build transpiles it like the others and lists it apart (`assets.json`'s
`onDemand`); the page fetches and compiles it when the tab is first opened, saying so ("fetching
the terminal: 8.9 MB of code, less over the wire where the server compresses it") and, if a
fetch fails, why, with "Try again". The page binding takes components only when the network is
made, so the run adds it to the binding's table (wasmnet gap 52). Once loaded the Components list
it with its SHA-256, interface and plugs, and the tab says what went over the wire as the browser
measured it (Resource Timing): the page does not assume a compression it cannot see. A run that
never opens the tab fetches none of it: the page's main check asserts so on its requests.

**Typing and the screen.** A line typed is an action (`term`, naming the place), as are the
tab's Ctrl-C (`interrupt`) and the laptops' making, so a replay types the same lines at the same
steps. The screen is the laptop's console output, read by offset at each step's end while the tab
is on screen (`output(device)` sliced from the offset the page has: wasmnet gap 53, where the
recording work's `Keep` would bound it), and drawn by a small renderer (`web/src/term.ts`: CR,
LF, backspace, tabs, erasing a line; other escapes dropped; the node's reading hint taken as
"the shell waits"). It keeps 1,000 lines. A laptop's output is not journalled line by line, as
the boxes' is: `yes` interrupted after 1 MiB, journalled, took the simulator from about 20 to
570 MiB. So a replay's journal digest covers everything but the laptops' output, and the check
compares that output itself, byte for byte, between the live run and its replay.

**Allowed to change things** (the owner's decision 19). The tab says that the run is the
visitor's own and that a laptop on the LAN may do whatever any host there may; its check deletes
a note through a box's store from the laptop and sees it gone from the board.

**The guard.** A busy or runaway program cannot hold the run or grow without bound:

- *The CPU*: 80 ns an instruction, quanta of a million (part one): a busy guest slows only
  itself.
- *A stop, by the run*: after a line is typed the shell is busy until the node says it reads its
  console again (`--console-hints`). Busy 30 s of the boxes' clock, or having printed 1 MiB since
  the line, the program is interrupted (Ctrl-C, on its console). Still busy 30 s after that, the
  laptop is started again (stop and start, the same device on the same cable). The run decides
  it from the device's output at each step's end, whatever is on screen, so a replay does the
  same. The restart is needed: toybox's shell does not leave a loop of its own
  (`while :; do :; done`) on SIGINT, while it does end a program it runs (`sleep`, `yes`).
- *Memory*: 192 MiB of linear memory, past which the laptop crashes alone (wasmnet's
  `crashAlone`) and the run starts it again.
- *The console's line speed*: 256 KiB a second of the boxes' clock (wasmshim's
  `--console-rate`, below). Without it the guard could not act: the console took any write
  whole at once, toybox's `yes` writes with large `writev`s, and one step of the run moved
  gigabytes and never ended (seen in the tab: the boxes' clock stopped at 5.9 s, Chromium at
  2.9 GB). The CPU's pace bounds instructions, not bytes, and the bytes left inside one quantum,
  before the embedder could look. At 256 KiB a second a step of 50 ms carries at most about
  13 KB of a laptop's output, `yes` reaches the 1 MiB bound in about four seconds of the boxes'
  clock, and a store listing or `seq 1 20000` still answers within half a second.

**What a visitor sees when the guard acts.** The output stops where the program was cut, the
console echoes `^C`, and above the shell's next prompt the screen has a line of the page's own,
`[the page] at 103.4 s the run interrupted this (Ctrl-C): it printed 1 MiB` (or `… ran 30 s of
the boxes' clock`); when Ctrl-C did not end it, a second line, `… the run started the laptop
again: Ctrl-C did not stop it in 30 s`, and a fresh shell's prompt. The line under the tab's
examples says the same, beside what the guard is. The prompt reads again: the next line typed is
taken.

**Asked of wasmshim, and made** (the owner's approval for wasmshim changes stands). A hook in
its personality: the console's output may be a bounded queue the embedder drains
(`set_console_output_capacity`, `drain_console`), a writer blocking while it is full and a
signal ending the wait, `poll` and `tcdrain` honest about it; by default unbounded and drained
at once, as before. A baked option of its node, off by default: `--console-rate BYTES`, a token
bucket on the node's clock, what a serial console's line speed is. Who else would use it: any
embedder whose console host is slower than its guest (a browser terminal, a recorded run).

**Checked.** `--test terminal` natively (`a_printer_keeps_to_its_line`: 262,554, 262,100 and
262,100 bytes in the three seconds `yes` ran, Ctrl-C ending it, the other devices' journals equal
to a run without it), and `web/test/terminal.mjs` in headless Chromium: the fetch and its failure,
the laptops, the Components and the Wiring, each line above answered, the note deleted, the
cabin's box at the same address (by the MAC the cabin's laptop resolved), the guard (interrupted
at 30 s, started again 30 s later, `yes` interrupted after 1 MiB, each said on the screen above
the next prompt), the rest (the page's heap 3.9 to 4.2 MiB over 20 s, the laptop 10.6 MiB, the
simulator flat at 21.5 MiB after the printer) and a replay with the same journal and the
laptops' output byte for byte: 44 checks, 21 runs in a row without a failure. The page's main
check never opens the tab and asserts that nothing of the terminal was fetched (156 requests,
none of the 12 on-demand files): 89 checks, passed.
