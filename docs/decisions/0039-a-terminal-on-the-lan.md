# 0039. A terminal on the LAN: stock Linux programs as one more device

Status: accepted for the spike of rung O13 ("The opening-up ladder", `PLAN.md`). It answers the
spike's questions and says what a build would be; it builds no tab. Builds on 0013 (the store over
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
