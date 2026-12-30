# brambled

The native host of a Bramble box: one process per box, with wasmnet's fabric and the composed
node in it, paced by the wall clock, the node's disks kept as files, its edge a tunnel of frames
to other `brambled` processes over UDP (decisions 0051 and 0053). It holds no protocol logic: it
reads no byte of a frame or of a file, and no word of a line it routes.

## Install it

A release (decision 0066) is an archive per platform on the repository's GitHub Releases:
`brambled` and, beside it, `components/`, the components a box reads, with `SHA256SUMS`, their
manifest. The installers at the repository's root put it in `~/.bramble/bin` (the README's "Take
it home" has the one-liners and the first five minutes). `brambled --version` prints the release, its
commit and the manifest's SHA-256:

```text
brambled v0.1.0-preview.1 commit=<40 hex> components=<64 hex>
```

A release's binary reads `components/` beside itself unless `--components` names another
directory, and refuses to start unless that `SHA256SUMS` is the one it was released with and each
component it reads hashes to its line there; each file is read once, and the bytes checked are the
bytes compiled. A directory named by `--components` is checked against its own `SHA256SUMS` if it
has one, and read unchecked if it has none; `host ready` ends with `manifest=<64 hex>` or
`manifest=none` to say which. A build tree's binary (`brambled 0.0.0-dev ...`) reads
`target/components` by default. A directory read unchecked is as trusted as the program itself.

`crates/brambled/release/` holds what makes a release: `pack.sh` (the components and their
manifest; the build, with the tag, the commit and the manifest's hash compiled in; the archive and
its `.sha256`), `components.txt` (which components, checked against `bramble-box` by a unit test),
`first-five.sh` (the first five minutes, with checks, run against every archive on its own
platform), the archive's `README.md`, and for apps (decision 0068) `pack.sh kit` and the
kit's `kit-README.md`. The workflow is `.github/workflows/release.yml` in the public
repository.

## Run a box

From a build tree, build the components first (`cargo run -p xtask -- build`, see `AGENTS.md`),
then:

```sh
cargo run --release -p brambled -- --components target/components --dir boxes/one --box 1
```

A new box is in no mesh, and says what its owner types (`host new-box`): a key, once per mesh,
and the box entered with it (decision 0081):

```sh
brambled key new owner.key
brambled ctl boxes/one enter owner.key
```

The owner removes a box with `brambled ctl <box dir> remove <node id> owner.key`, typed through
any other box; a box removes one it admitted or invited, or one admitted or invited by a box it
admitted, and so on down (not what a box it only invited admits later), with `brambled ctl <its
dir> remove <node id>`, and takes itself out for good with `brambled ctl <its dir> leave
--for-good`. A box removed, or gone for good, says `removed` with the record that took it back
and who issued it, at once and at every start; it can never be a member again under its key:
started with a new directory and entered, it is a new node.

Type to the node on stdin: `invite`, `join <invite>`, `enter <admission>`, `contact <node
id>@[<address>]:<port> via <address>` (a box at another place), `leave`, `leave for-good`,
`remove <node id>`, `map`, `put <key> <value>`, `id`; and, for the owner's tool, `membership <node
id>` (the records that bind a node, and the heads a taking back is signed on), `records <text>`
(records the tool made off the box) and `old-members` (what a box of the old release read, for
`ctl cross`). A stop asked of the host (`host quit`, Ctrl-C, or on Unix SIGINT, SIGTERM or
SIGHUP; a signal the process was started with ignored stays ignored, as `nohup` does SIGHUP) has
the node say `leave` first, so the other boxes see it `down` at once, and `close` its links at the
end (decision 0063). On Windows a closed console, a log-off or a shutdown is not held for that: the
box vanishes, and the others see it `down` 15 s after its last beat.

The node's lines come back as they are; `host stats` and `host quit` speak to the host. `host
stats` also says, for the node and each of the box's own devices, `host cost device=<name>
fuel=<spent> peak=<most in one instant> per-instant=<its budget>`.

What an app on the box writes comes out too, one line for one, after the host's own words (decision 0101):
`host app-line box=<N> app=<name> replica=<name> text=<what it wrote>`. Everyone who sees this console sees
it, so an app should write nothing they may not read. A line is cut at 1,024 bytes, and an app is held to 100
lines at once and 10 a second; `host app-lines-dropped` says how many more there were.

Several boxes on one machine find each other with nothing typed but their numbers (decision
0054): each host says hello on a multicast group on the loopback interface (`--hello`, port 7099
by default) and takes every other host that does as a peer of its tunnel, and each node says its
node id and its mesh, or that it is in no mesh (`unclaimed`, in its words), by mDNS over the
tunnels:

```sh
brambled --components target/components --dir boxes/one --box 1   # ctl enter; type: invite
brambled --components target/components --dir boxes/two --box 2   # prints lan-found ...;
                                                                   # type: join <invite>
```

A box shows every box it hears (`lan-found node=... mesh=... address=...`, `lan-gone`) and dials
only the boxes of the mesh it is joining, or members of its own mesh it has no link to; a
box in no mesh is never dialed. The hello and the tunnel stay on the loopback address (`--lan`
takes nothing else): neither is authenticated yet, and any process that can send to the group
becomes a peer and can put frames on the box's switch. Peers can still be given (`--peer
127.0.0.1:47002`, `--dial 203.0.113.2:7000`); `--hello off` turns the hello off, and `--discovery
off` the node's mDNS.

`--box N` gives the box its address on the boxes' shared virtual LAN, `203.0.113.<N>`: two boxes on
one tunnel take two numbers. That LAN, and the router's way to its uplink (`192.0.2.252/30`), are
in ranges for documentation that no machine has, so that a peer on a home's network (`10.0.0.x`,
`192.168.x.x`) is never taken for a box inside (decision 0089; before it, `10.0.0.<N>`, which a
home on `10.0.0.0/24` shadowed). All the boxes of one machine run one release: a box of an older
one, at `10.0.0.<N>`, and one of this, at `203.0.113.<N>`, do not reach each other on that LAN
until both are of this; `--dial 10.0.0.<M>:7000` is refused naming the new form. Its address in the mesh is its own: a new box draws it once and
keeps it in its directory (`system-address`), so the first box of every home may be `--box 1`
(decision 0089). A box made before it keeps `fd62:7261:6d00::<N>`; two such boxes of one number at
two homes do not link: start a new directory at one of them.

## An app of your own, by its hash

An app the release does not hold reaches the boxes through their store, by the SHA-256 of its
component (decision 0070). Built against the release's **app kit** (`bramble-app-kit-<tag>.tar.gz`:
the WIT, wasmnet's netstack and the apps' recipes; its README has the commands; nothing of the
system is compiled), it is put and applied by the owner's tool:

```sh
brambled ctl boxes/one image owner.key node-bramble-app-mine.wasm --apply mine.json
```

The tool reads the key file as `ctl enter` does, names the file by its SHA-256 (reading it as a
stream), signs the one `PUT /_images/<hex>` itself, and hands the box's visitor one line
(`image <id> <store> sha256:<hex> bytes=<n> ... date=... auth=...`) and then the file's bytes in
frames of 1 MiB, never more than 32 MiB ahead of what the visitor took; the visitor's
`bramble-client` does the rest: a `HEAD`, then, unless the image is there, one `PUT` of the
bytes as they come, `wait=safe`, which the store takes only if they are the name's (decision
0072). No size of ours bounds the file. The tool prints the device's answer (`response ...
status=200 ack=safe ...`) and fails unless the image is in the store. With `--apply <file>`, the Deployment in the file, `{image}` in it replaced by
`sha256:<hex>`, is then applied on the box's console:

```json
{"apiVersion": "apps/v1", "kind": "Deployment",
 "metadata": {"name": "mine", "labels": {"app": "mine"}},
 "spec": {"replicas": 2, "selector": {"matchLabels": {"app": "mine"}},
  "template": {"metadata": {"labels": {"app": "mine"}},
   "spec": {"containers": [{"name": "mine", "image": "{image}",
    "env": [{"name": "app.bramble-app-pages.listen", "value": "[::]:8080"}],
    "ports": [{"containerPort": 8080}]}]}}}}
```

`--name sha256:<hex>` states the name instead of the file's own: a file whose bytes are not it is
refused in words (`... is not sha256:...: its bytes are sha256:...`) and leaves no image; so does
a tool cut off half way. Each box
asked to run a replica reads the image from the store, from any box that holds a copy, checks it
against its name and has it supplied; no box restarts, and a changed app is a new hash and a new
apply. A box refuses a signature dated in the second it started or before: the tool is for a box
that has been up a second.

The owner's key never reaches the box, as `ctl enter`'s does not (decision 0072, part B): the
tool signs its one request in its own process, and what the box gets is that signature, good for
that request only; the box refuses `host visit owner`. `tests/image.rs` looks for the key in
every form in every byte between the tool and the box (through a relay that records them), in
every line printed or typed, in every file of the boxes and in their command lines and
environments. The visitor is a stopgap: with decision 0055's forward the tool would speak to the
store's interface itself.

`brambled ctl <box dir> put <key file> <file> <bucket>/<key> [--type <content type>]` writes one
file at one key as the owner, through the same visitor and the same way (signed by the tool,
sent in frames, of any size), and exits 0 only once the store says the object is safe (decision
0073: what a script app's build and deploy write; `tests/put.rs`).

`host visit <line>` on a box's console looks at its apps: the first makes the visitor device
(`node-bramble-client.wasm`, in the release's components) on the box's LAN at
`203.0.113.<100 + N>` and `fd00:1a::100:<N>`; each line is a request of `bramble-client`'s, as
`get g1 203.0.113.1:80 / host=web body=head` (box 1's layer 7 router, the app by its Deployment's
name), and the answer comes back as `host v<i> response id=g1 ... status=200 ...`.

## The mesh's apps in this machine's browser

```sh
brambled --dir boxes/one --box 1 --localhost 47080
```

opens port 47080 of `127.0.0.1` and `::1`, and no other address, onto the box's own layer 7 router (decision
0092). Every app of the mesh is then at `http://<name>.localhost:47080/` in a browser on this
machine, whichever box runs it: `<name>` is the name the app states for people (its LAN name), or
its own. The box says each: `host app name=board url=http://noticeboard.localhost:47080/ ready=1
wanted=2`. Port 0 is any free one. A port that another program has, at either
address, is said (`host localhost refused: port 47080 is in use by another program`), and the box
runs on without it and tries again by itself, at most a minute later each time; the lines with the
addresses follow once it is open. A machine without IPv6 has `127.0.0.1` alone. Whoever has an account on this machine can open the
mesh's apps at that port, so do not run a box with it on a machine that others use; a page of another web site open in your browser cannot. It needs no
way out.

## A workbench, and apps made there

A **workbench** is a small Linux in a device of the box, its terminal a page in this machine's browser (decision 0096). You
bring it as a file. This tree makes one whose work is a plain shell, and a development environment to go beside it, JavaScript's
(decision 0117); both are built, not downloaded:

```sh
rustup target add aarch64-unknown-linux-musl                     # once
cargo run -p xtask -- build
cargo run --release -p xtask -- shell shell.wasm
cargo run --release -p xtask -- javascript javascript.wasm

brambled --dir boxes/one --box 1 --localhost 47080 --way-out any --workbench shell.wasm
brambled ctl boxes/one devenv add javascript.wasm                # it counts from the box's next start
```

```sh
brambled ctl boxes/one workbench address
```

prints the address it opens at in this machine's browser, `http://workbench.localhost:47080/?ticket=...`, good once and for ten minutes. That browser is let in from
then on; nobody else on the machine is (decision 0127). What lets them in is in `boxes/one/workbench-key`: delete it, and start the box again, to shut out every browser that
was. The apps made there are open as all the mesh's are, above. At the workbench, in a box that is in a mesh:

```sh
dev guide app      # how an app is written, with the whole of a small one
dev test           # in a folder with an app.json: its tests
deploy             # builds it, puts it on the box, and says the address it opens at
apps               # what was put there from here; `remove <name>` takes one away
```

The plain shell has no editor: paste a file into `cat > server.js`, Ctrl-D ends it. An app put there runs on the mesh as any other does, its name beginning with `lab-`, at most twenty of them (decision 0104). The
workbench reaches the Internet, by `--way-out`, and nothing of the networks this machine is on; `--shut` starts it with no way out at all. What is
kept is under `/me`, in the box's directory; another version of the file finds it there. `devenv` alone lists what is installed, `devenv
remove <name>` takes one away. What the file with JavaScript holds of others' work is in
[`devenvs/javascript`](../../devenvs/javascript/README.md); what the shell's holds, and what giving it to others asks of you, in
[its recipe](../../components/bramble-workbench/image/shell.toml).

## The box's name

```sh
brambled --dir boxes/one --box 1 --name "the attic"
```

gives the box a name for people to read: every box of the mesh, the page and the phone's app show it
beside the box's id (decision 0093). It is 1 to 32 characters of plain text. A box has none until
you give it one, and keeps it without `--name` at the next start. On the console, `name
the%20kitchen` changes it, `name ""` takes it away, `name` says it, and `named node=<id>
name=<text>` says each box's when it is another. Nobody checks a name and two boxes may have one, so
tell boxes apart by their ids.

## A way out

A box reaches nothing beyond its fabric unless it is given a way out (decision 0067):

```sh
brambled --dir boxes/one --box 1 --way-out any --relay https://relay.example
```

`--way-out` grants the host's own sockets to the box's router, and to no other device, for the
destinations it names, comma-separated: `any` (every public address, and names), `loopback` (the
machine's own `127.0.0.1` and `::1`, which services often trust because only the machine reaches
them: name it only when you mean it), an address and a length (`192.168.1.0/24`), or `none`.
Inside, the node decides who may go out (the HTTP edge device may open TCP and ask names, the
meeting device may send UDP); a flow leaves only when both allow it. `--relay <URL>` lets the
meeting device's requests reach that relay; `--roots <PEM file>` adds certificate authorities the
box's HTTP client trusts besides Mozilla's (a private relay's). Without `--way-out`, every request
out is answered `502` by the node.

### One key for a provider

A box can keep one key of a model provider and put it on the requests you allow, so that the
program asking never holds it (decision 0074). **Before a key reaches a box, in the provider's
console:** make a workspace for the agent alone; give that workspace a monthly spend limit and
rate limits, small at first; make a key of that workspace, never one of the organisation's.
Deleting that key in the console is how it is taken back, from every copy at once, and the only
way that is sure.

```sh
chmod 600 provider.key                               # on Unix: refused otherwise
brambled ctl boxes/one secret provider provider.key  # or: <your password manager> | brambled ctl boxes/one secret provider -
brambled --dir boxes/one --box 1 --way-out any \
  --allow 'from=169.254.1.2 to=https://api.example/v1/messages methods=POST secret=provider header=x-api-key cap=60'
```

`ctl <dir> secret <name> <file>` writes the key to `<dir>/secrets/<name>`, readable by the box's
user alone on Unix (a file in a directory of mode `0700`); `-` reads it from standard input, piped
(a terminal is refused: typed, it would be on the screen); `--remove` deletes it. The value is one
line of 16 to 4,096 printable characters. Nothing prints it or its length. A running box uses a
changed key on its next request, with no restart.

`--allow '<fields>'`, once per rule (at most 16), is what the owner lets out: from which device
(`from`, its address), to which URL (`to`: `https`, the host, and a path, or every path under one
that ends in `/`), with which `methods`, which `secret` in which `header`, and at most `cap`
requests an hour. A rule with a secret needs all of them; one without names a destination alone. A
start with a rule that does not read is refused, naming the field. Name the provider's host alone:
a rule is the only thing that says where the key may go. Under a rule with a secret the box drops
what a device sent that could carry a credential (`authorization`, `cookie`, `x-api-key`,
`api-key`, the rule's own field), refuses a WebSocket, and withholds an answer that holds the key
(`502`); over the cap the device is told `429` and when to try again. Its lines say the secret's
name and what was dropped, never a path, a value or the key.

**What holds the key:** the file, and a copy of the box's directory, which carries it: a box
started from a copy puts it on what its rules allow. `--remove` deletes the file but not a copy,
a backup or the disk's blocks. A box refuses to start, on Unix, with a secret that its group or
others may read, naming the file and `chmod 600`. **On Windows none of these permissions is
checked**: the file is as private as its folder, so keep a box's directory in your own profile.
A tab keeps none: its edge device has no disk for them, and answers that it keeps no secrets.

### A sign-in in place of a key

A box can hold its owner's sign-in to a provider instead, kept by a **sign-in device**: a
component you bring, run as a device of the box (decision 0091 says what it is given and what it
must answer). The box keeps the sign-in on that device's disk, and the edge device puts its token
on the requests a rule with `lease=<name>` allows; the program asking never holds it. **Sign in
with an account made for the agent**, with its own spend limits, as for a key above. No release
holds a sign-in device.

```sh
brambled ctl boxes/one image owner.key sign-in-device.wasm   # into the store, by its hash
brambled --dir boxes/one --box 1 --way-out any --sign-in sha256:<its SHA-256> \
  --sign-in-host api.example:443 \
  --allow 'from=169.254.1.2 to=https://api.example/v1/messages methods=POST lease=provider header=authorization cap=60'
brambled ctl boxes/one sign-in provider     # prints a URL: open it, sign in, paste the code shown
```

`--sign-in sha256:<hex>` names the device's image; the node reads it from the store and starts it
once the mesh is there, and says so while it is not there yet. It needs a way out, and
`--sign-in-host <host>:<port>`, the one host it reaches: none is assumed. Only that hash may open
a disk: every other image a box is handed is held to what an ordinary device may import. The
device reaches its host through one tunnel rule the node writes itself, at most 60 times an hour.
`ctl <dir> sign-in <lease>` prints the URL the device answers, reads the code you paste, and
writes the lease's text to `<dir>/leases/<lease>`; `--workspace <id>` names a workspace;
`--remove` signs out and removes the lease's text. **Sign in on each box** that should use one: a
sign-in is a box's own and is not copied to the others.

**What holds the sign-in:** the device's disk, `<dir>/sign-in/`, and a copy of the box's
directory, which carries it. Signing out at the provider's site, or `--remove`, is how it is taken
back. On Unix the directory is the box's user's alone (`0700`, its files `0600`); **on Windows
these permissions are not checked**.

## Meeting your other boxes

Boxes of one key find each other through a signalling relay, given nothing but its address and
the key (decision 0067):

```sh
brambled --dir boxes/one --box 1 --meet https://relay.example
brambled ctl boxes/one enter my.key       # once: the box enters the key's mesh, and can meet
```

The box says first, before anything leaves the machine, `host meet relay=<URL> ...: this box talks
beyond this machine, to that relay and to the places of its key`, and while it holds no
signaller root, `host meet waiting for a signaller root: brambled ctl <dir> enter <key file>`.
`ctl enter` then writes the key's **signaller root** (never the key) to
`<dir>/meeting/signaller-root`; the box reads it within a second, and a box that entered before
reads it at every start. With it the box meets the boxes of the key at the relay: one keeps the
door, the others call, each pair links directly over UDP (WebRTC: ICE, DTLS, three data
channels), and the boxes become one mesh across the link: each counts the other `up`, and a value
put on one is read on the other. A box of another key at the same relay never meets them.

What the check shows (`tests/meet.rs`): all of this on one machine, with the relay on its loopback
address over TLS with a made-up certificate authority, each box started with
`--meet https://198.51.100.1:<port> --way-out loopback --roots <its CA>` (`198.51.100.1` is the
inside address of this machine's loopback); one box with `--stun` at a STUN server on the
loopback address that answers (it offers the address that server saw), one with a server that
never answers (it links all the same, and says so). And (the page's `test:meeting-box`) a box and
a browser tab of the same key on one machine, one mesh (below). Not shown by a check: two
machines, a real home router between them, a relay or a STUN server on the Internet, a name given
to `--stun`.

### Meeting your tabs

A tab of the page that holds the same key (imported, or from the same passkey) meets the box at
the same relay, and the tab's three boxes and yours become one mesh: notes written in the tab are
copied to the box, values put on the box are read in the tab, and the box keeps them when every
tab is closed; a tab opened later gets them back from the box. While a tab's only other place is
a box, its replication mark says replicated once the box holds a copy of everything the tab holds
(the box tells its links what its node holds, every 2 s: a stopgap until the store confirms copies
itself), and closing the tab asks nothing; with the box stopped, the tab says starved and asks.

Either may come first. Usually the page is open first: make a key there ("Expand mesh", then
download it), then start the box and give it that file:

```sh
brambled --dir box --box 1 --meet <relay URL> --way-out any,loopback
chmod 600 <downloaded key file>       # Linux and macOS: a browser saves it readable by others
brambled ctl box enter <downloaded key file>
```

`ctl enter` refuses a key file others may read, and says the `chmod 600` line to type. The tab
keeps the door and the box calls it; the other way round (a box running first, a tab importing its
key) works the same.

Which `--way-out` for which browser:

| The browser is | Give | The box offers it |
| --- | --- | --- |
| on this machine | `any,loopback` (`any` for a relay on the Internet; `loopback` alone for one on this machine) | `127.0.0.1`: with the loopback named and no LAN, the box's router names the loopback, which the box reaches at `198.51.100.1` and says as `127.0.0.1`; the browser's address it learns from the browser's checks (checked: `test:meeting-box`, both orders) |
| on another machine of your LAN (and on this one) | `any,<LAN prefix>` (and `loopback` if the relay is here) | its LAN address, which a browser here reaches too. Untried |
| at another home | `--stun <a STUN server>` besides | its public address. Untried |

What naming the loopback lets a peer of your key do: make the box send ICE checks (STUN requests,
nothing else) to ports of this machine's loopback, and hear the browser's answers there. No STUN
server is needed on one machine, and no flag in the browser. A link that finds no pair it can use
gives up after 30 s and says `host m<i> peers-unlinked offered=... heard=...` with why.

What `--meet <URL>` grants, and what it does not:

- It is `--relay <URL>` (the node's one rule: the meeting device's requests to that relay, and no
  other) and, unless you give `--way-out` yourself, `--way-out any`: the host's sockets, given to
  the box's router alone, may reach every public address and ask the host's name lookup.
- Inside, the router's uplink lets out three things only: the HTTP edge device's name lookups and
  TCP (the requests to the relay, through the node's rule), and the meeting device's UDP: STUN to
  the uplink itself and the peer connections. The peers are at addresses nobody knows before the
  meeting, so that UDP may go to any address the grant allows, at any port; what answers is held
  to DTLS with the peer's certificate, whose fingerprint came sealed through the relay.
- Refused unless you name them in `--way-out`: the machine's loopback (`loopback`), private and
  link-local ranges, the shared and benchmarking ranges, multicast. A relay on your LAN needs its
  range (`--way-out any,192.168.1.0/24`); one on this machine, `loopback` and the URL at
  `198.51.100.1`, with `--roots` for its certificate authority. Plain `http:` is refused for a
  relay that is not inside the box.
- The grant decides whom the box hears as well as where it sends: a datagram from an address the
  grant does not allow never reaches the box.

### What the box offers its peers, and `--stun`

A peer connection needs an address of this box that the other side can send to (a candidate).
The box offers each address a STUN server saw its datagrams come from, asking all at once:

- **its router's uplink**, always: the address of this machine's socket as the machine sees it.
  With the loopback named and no LAN (`loopback`, `any,loopback`) that is the loopback, which
  the box reaches at `198.51.100.1` and offers its peers as `127.0.0.1`, where a browser or another box on this machine sends; a
  peer's candidate at `127.0.0.1` it takes as `198.51.100.1` (only when the grant names the
  loopback). Its other face: a peer of the same key can then make the box send ICE checks (STUN
  requests, nothing else) to ports of this machine's loopback. Otherwise the uplink's answer is
  this machine's address on its network, the one its default route leaves from: at home a LAN
  address such as `192.168.1.20`.
- **the server `--stun <host>:<port>` names** (an IPv4 address or a name, and a port; a `stun:`
  URL is taken too): asked through the uplink like any other flow, from the same socket the peers'
  datagrams leave by, so what it sees is the address your home's router gives that socket, the
  one a box or a tab at another home can reach. A name is looked up through the uplink (the host's
  resolver). The grant gets that server's address and port and nothing more of it; a server named
  by name must be at an address the rest of the grant allows (with `any`, a public one).

```sh
brambled --dir boxes/one --box 1 --meet https://relay.example --stun stun.example.org:3478
```

A server that never answers costs nothing but a line: after four requests (7.5 s) the box says
`host m<i> peers-ungathered server=<address> tries=4: no answer; the link does without it`, and
links by what it has. Without `--stun` the box says at start, in one line, that its peers at other
homes will not reach it and to give `--stun`. Each answer is a line too:
`host m<i> peers-gathered server=<address> mapped=<what it saw> candidate=<line or same>`.

**What `--meet` grants for UDP to peers**, and so what a box can use of the candidates both sides
offer: public addresses, yes (`any`, the default); this machine's LAN only when you name its
prefix, as `--way-out any,192.168.1.0/24` (find it with `ip addr` or `ipconfig`: the address and
its prefix length, the host part zeroed); the machine's loopback only by `loopback`. A box and a
phone on one home network are an ordinary case: name the LAN, or they meet only if your router
sends traffic for its own public address back inside (hairpinning), which many do and some do not.

| Where the two sides are | Give | What happens today |
| --- | --- | --- |
| Two boxes on one machine | `--way-out loopback` (and the relay's URL at `198.51.100.1`) | Each offers `127.0.0.1:<port>`, which the other takes as `198.51.100.1`; they link (the check). |
| A box and a tab on one machine | `--way-out loopback`, or `any,loopback` for a relay on the Internet, on the box | The box offers `127.0.0.1:<port>`; the browser offers only an mDNS name, which the box drops, and the box learns the browser's address from its checks; they link, one mesh (the page's `test:meeting-box`). |
| Two boxes on one LAN, two machines | `--way-out any,<LAN prefix>` on both | Each offers its LAN address (the uplink's answer) and, with `--stun`, the public one; the LAN pair works. Untried. |
| A box and the phone's app on one LAN | `--way-out any,<LAN prefix>` on the box; the app grants the private ranges itself once Android's "Nearby devices" is allowed | Each offers its LAN address; they link. Checked on a network of its own on `10.0.0.0/24` and `192.168.77.0/24`, cut for a minute and linked again (decision 0089, section 7); refused the LAN, the app says so and the two never link. |
| A box and a tab on one LAN, two machines | the same on the box | The box offers its LAN address, which the browser reaches; the browser's address the box learns from its checks, which the LAN grant lets in. Untried. |
| Two homes whose routers map by endpoint-independent rules (most home routers) | `--stun <server>` on both | Each offers the public address its router gives; ICE opens both routers. Untried on real routers (the scenario of 11.8 shows it through wasmnet's translations). |
| A home whose router maps per destination (symmetric) | | The address the server saw is not the one the peer sees. With the other end endpoint-independent and filtering by address only, it can still link; at both ends it cannot: a relay server (TURN) is needed, which `brambled` does not have. You see `host m<i> peers-unlinked offered=<a,b> heard=<c,d>: no pair of these candidates worked ...` when the link gives up, and the boxes stay apart. |

To try two homes yourself: on each machine, `brambled --dir <dir> --box 1 --meet <relay URL>
--stun <a STUN server of the Internet>`, then `brambled ctl <dir> enter <key file>` with the same
key file; watch for `peers-gathered` (each side's public address), `door keeping` / `door ...
links=` and the other box `up` in `health` lines; `put x y` on one and `get x` on the other.
For one LAN, add `--way-out any,<prefix>` on both.

A box can also join by the code a tab of the key shows in "Expand this mesh", "Add a device"
(decision 0090), with no key file: start it with `--meet <the code's relay>`, then
`brambled ctl <dir> join` and paste the code (or pipe it in). It prints the short code to compare
with the tab's; once the owner adds it there, it enters and writes the root as `ctl enter` does.
`--name <name>` gives the box the name the owner is shown; without it the box's own is sent, or `a
brambled box`, never the machine's host name. A
box in a mesh already is refused before anything is sent.

Its outer address on the key's shared Internet (in `198.18.0.0/15`) and its home router's MAC are
drawn once and kept in `<dir>/ground`; a damaged file refuses the start, saying to remove it. One
box per LAN meets: the others on that LAN reach the key's other places through it, and stop
reaching them while it is off.

If the box cannot make one of its own devices (its router, its HTTP edge device, its meeting
device or its home router), it says `host failed device=<name> verb=<what> message=<why>: the box
cannot work without it ...`, leaves its mesh and exits with an error: a box that ran on would only
look well. A components directory changed by hand is the usual cause; install it again.

The root is in the box's directory in the clear, readable by you alone: whoever copies the
directory can meet every box and tab of the key, and, until node links are encrypted, read what
crosses between them, until the key is replaced.

## `ctl`

A running box listens on a loopback port and writes `<dir>.ctl` beside its directory (the address
and a token; removed when it stops). `brambled ctl <dir>` speaks to it as stdin does. With
`--daemon` the box reads no stdin, and `ctl` is its console.

## A key file: the owner's mesh

A mesh rooted in an owner key (decisions 0059 and 0064) takes a box with no member inviting it.
The owner's key is one line, `BRAMBLE-OWNER-SECRET:…`, the file the page's "Expand mesh" dialog
downloads (or the line it copies, written into a file), or the file `brambled key new` writes:

```sh
brambled key new owner.key                            # key written file=owner.key mesh=<8 hex>
```

`key new` takes 32 bytes from the operating system's generator, writes the key's text to a file
that must not exist yet (a key is never overwritten), readable by its owner only on Unix (on
Windows the file has its folder's access, and nothing checks it), and prints the mesh's mark,
never the key. A key from elsewhere:

```sh
chmod 600 owner.key                                   # on Unix: refused otherwise, as ssh does
brambled ctl boxes/one enter owner.key                # prints reply command=enter mesh=...
```

`ctl enter` reads the file, asks the box its node id, makes the box's admission and types it:
the box is a member of the key's mesh, the same mesh whichever tab, device or box holds the key,
and boxes of one key on one LAN find each other. **The key is never given to the box's process
or written to its directory**: only the admission, which is no secret, is typed to it. But `ctl`
reaches a box only at the loopback address in `<dir>.ctl`, so `ctl enter` runs, and reads the key
file, on the machine the box runs on. No command yet makes an admission on another machine for a
box's node id (the node's `enter` would take one typed on its console): a person who does not
want the key on the box's machine at all has no way to admit the box there yet. Never pass the
key as an argument.

On Unix a key file that its group or others may read is refused. **On Windows its permissions
are not checked**: there are no such bits, and the file is as private as its folder. A secret
typed to a box's console by mistake (`BRAMBLE-OWNER-SECRET…` anywhere in a line) is refused and
not repeated, but the line may sit in the host's in-memory journal of what was typed, which is
bounded, until newer lines push it out.

Whoever holds that file owns the mesh: they can bring in any box and act as its owner, from
anywhere, with no end in time. It is kept in the clear (keys by hand, decision 0052's addendum).
The box needs it once, and is a member from its own files after that: put the file back in a
password manager and delete it. A key file left beside a box goes with the box if it is stolen.

## Its files

A box is its directory: `state/` and `objects/`, for a box that meets `ground` and
`meeting/signaller-root`, and for one that keeps a key `secrets/<name>`, nothing else, no path or host name inside. The
node's secret key is in `state/`, not encrypted: whoever can read the directory can be the box,
so keep it as you would a private key. Every
name in them is a file name on every system (lower-case letters, digits, `.` and `-`; never a
Windows device name such as `nul` or `com1`, never ending in `.`), so a box's directory moves
between Linux, macOS and Windows. The host refuses any other name.

A write is flushed before it returns: the file's bytes, and on Unix the directory too. On Windows
the directory cannot be flushed; the rename is atomic in NTFS's journal but not known to be on the
disk when the write returns. A power loss on a real disk has not been tried. Temporary files
(`~<name>`) a stop left behind are removed when the box starts.

- `objects/<sha-256>`: one file per object, named by its hash.
- `state/`: each write a new file, `log-<seq>`; logs merged into `run-<first>-<last>`; snapshots,
  `snap-<seq>.<part>` and their manifest `snap-<seq>`. Every file ends with its SHA-256 and is
  never changed after it is written.

**Moving a box**: stop it, copy its directory, start the copy (with the same `--box`). A copy
taken while the box runs starts with a state the box had, no older than the box's newest snapshot
when the copy listed the directory, as long as the box commits fewer than 1,024 writes to its
state while it is copied (the store keeps what a copy needs that long; decision 0053, "Found after
publishing"). That state may be older than the copy, and nothing says what it lacks; a copy that
takes longer may not start at all (`disk-refused`). Stop the box first. Do not start the original
again after a move: the mesh keeps one of the two and nothing tells you which.

**When something has gone wrong** (a write cut off, a file damaged or half copied), the box starts
from the newest snapshot that holds, then each run or log after it in order, up to the first one
missing or damaged; what lies past that point, or is damaged, is moved to `lost-<name>` and the
node's first line says so (`disk-recovered ...`). If no snapshot holds and the writes do not start
at the first, the node refuses to start (`disk-refused ...`) rather than become a new node: move
the files away to start one. `lost-*` files are kept until you remove them.

## What it compiles, kept

wasmtime compiles each component to native code when a box first needs it: the node and the
switch at start, the router and each image's component when the node first makes one. That code
is kept in a **compile cache** (decision 0069) and loaded on the next start instead of compiled
again, named by the SHA-256 of the bytes the box read and checked and by the engine's settings:

- by default the user's own cache directory: `%LOCALAPPDATA%\bramble\compile-cache` on Windows,
  `~/Library/Caches/bramble/compile-cache` on macOS, `$XDG_CACHE_HOME/bramble/compile-cache` (or
  `~/.cache/bramble/compile-cache`) elsewhere;
- `--compile-cache <dir>` for another directory, `--compile-cache off` to keep nothing.

It is never in the box's directory: a box moved to another machine compiles there once. It holds
at most about 2 GiB; the least recently used code goes first. The code of an app's older version goes
before that, five minutes after a later one took its place on this box (`host compiled-dropped`). `host ready` and `host stats` end
with `compile-cache=<dir> compiled=<n> cached=<n>` (or `compile-cache=off compiled=<n>`), and each
image's first replica says `host compiled component=<name> ... cached=yes|no`.

What the directory holds is run as it is, with no check of its own: whoever can write there
chooses what a box runs, whatever its `SHA256SUMS` says. So the host uses a directory only if it
can write it and, on Unix, only if it belongs to the user the box runs as and neither group nor
others may write it; otherwise it prints `host compile-cache-unusable dir=<dir> reason=<why>` and
compiles everything, as without one. On Windows the directory's access list is not read: the
default, in the user's profile, is the user's. Deleting the directory at any time is safe.

## Checks

`cargo test -p brambled` starts native processes with the components in `target/components/`
(or `$BRAMBLE_COMPONENTS`): `restart`, `mesh`, `moved`, `running_copy`, `damage`, `ctl` (with two
boxes entering one mesh from one key file, the key in nothing they wrote), `leave` (a box
stopped with `host quit` seen `down` at once and its copy taken; on Unix one sent SIGTERM, and
SIGHUP stopping a box but not one started under `nohup`), `lan` (boxes given no address that find
each other), `apps` (three boxes with their app spaces), `release` (what a release relies on), `image` (the
owner's tool putting Pages by its hash into two boxes' store and applying it; the same file
again; a wrong file under a stated name refused) and `meet` (two boxes of one key that
meet at a relay on the loopback address, link and share a value; a box of another key that does
not). `way_out` and `one_key` need the cargo feature `probe` (`cargo test -p brambled --features probe
--test way_out --test one_key`), which a release does not build. `one_key` (decision 0074): a made-up
key put by `ctl secret` from a file and from standard input, on what `--allow` names to a TLS
responder on the loopback address and not on anything else; changed while the box runs, removed,
over the cap, under `--way-out none`; on Unix a key file and a secret others can read refused; no
eight characters of a key in a line, a file but the secret's, the compile cache, or the box's
command line and environment.
