# 0089. A phone enters a mesh and meets: the meeting line, machine code alone, a split mended, a drawn system address

Status: accepted for rung E2 (a member of a mesh by the meeting, on a phone), 2026-12-22. Builds on
decisions 0064 (the owner's tool holds the key), 0067 (the meeting), 0086 (the node app's enter
line) and 0088 (the meeting's wait by the wall).

## Context

The node app (`spikes/android`, private) runs one box on a phone. At E1 it entered a mesh from
the line `brambled admit <key file> <node id>` prints, pasted from the clipboard, and met nobody:
it had no way out and no meeting. E2 makes it a member that meets its key's other places over the
Wi-Fi, as `brambled --meet` does. Three things had to be settled: how the meeting's secret reaches
the phone without the owner's key, how the meeting's three components fit an APK the owner can
take from a chat (30 MiB), and what the phone does when its network goes and comes back.

## Decision

### 1. The meeting line

`brambled admit --meet <relay URL> <key file> <node id>` prints, after `enter <admission>`, the
**meeting line** `meet <signaller root text> relay=<https URL>` (`bramble_owner::encode_meet_line`;
one form, decoded only as written, refused in words that never repeat the root). The two lines are
one block on standard output, copied at once. The app's one button, "Enter from clipboard", takes
the block in either order (`node::owner_lines`), types the `enter` line, and only once the node
says it is in a mesh keeps the root on the meeting device's disk and the relay in the box's
directory (each written whole, readable by the app alone) and starts the box again to meet, as
`brambled --meet` does: way out `any`, the relay the node's one rule.

- **Why the line carries the relay.** The phone has no command line and no configuration of its
  own; the relay is where the owner's other places meet, which only the owner knows. Carried by
  the line, a test relay (the testing ground's on the loopback) and the published one are the same
  path. The URL is no secret.
- **What a holder of the root can do.** Derive every room of the key's places and meet them at the
  relay: be called at the door, call in, read the owner lines over a link. **What it cannot.**
  Enter the mesh, read or write a value, or be taken for a member: the admission names one node,
  and the access core checks it at every link; the root gives no way to the owner secret (HKDF is
  one-way, decision 0064). The relay is trusted with nothing either: what passes it is sealed.
- **The clipboard.** The root sits there from the owner's copy until the tap, and the app clears
  it at once after reading, whatever it held: a clip of empty text in its place (Android's
  `clearPrimaryClip` is not bound; a clip replaced is as good). Meanwhile Android may show the clip
  (the paste's notice, the keyboard's suggestion strip) and, where the owner turned it on, sync it
  to their other devices; a clipboard history the keyboard keeps is beyond the app. `brambled`
  says on standard error that the second line is a secret to clear from wherever it passed.
- **Later, the QR code** replaces the paste: the block shown on the PC's screen and read by the
  phone's camera, never on a clipboard.

### 2. Machine code alone on the phone

The meeting's three components (the meeting image with its peers, the HTTP edge device with its
TLS client and Mozilla's roots, the router's uplink) are built in as machine code, as the box's
others are: what is tested is what the owner gets, and compiling on the testing ground would take
hours. To fit the chat's 30 MiB:

| step | APK | compressed |
|---|---|---|
| 0.2.0 (E1) | 75.3 MB | 23.5 MB (gzip -9) |
| with the meeting's three as they come (estimated from their files) | about 121 MB | about 39.1 MB |
| address maps left out (`generate_address_map(false)`, in `prep` and the app's engine alike) | 12 % less machine code | about 3.0 MB less |
| the components' bytes left out on Android | 29 MB less | about 7.9 MB less |
| 0.3.0, measured | 83.8 MB | 28.2 MB zipped, 26.9 MiB |

Neither step costs the box's start anything: address maps are read only to name a trap's offset
(a trap still names its function), and leaving the bytes out takes 29 MB of reading and hashing
out of every start. Not taken: Cranelift's `SpeedAndSize` (the same bytes here); stripping the
components' names (about 1.7 MB more, a trap would name no function, and the app reports its own
crashes); the compiler out of the library (12 MB uncompressed, but wasmnet's host forces Cranelift
in: ask 75).

**What vouches for the machine code.** On Android the box's components directory holds, in each
component's place, a reference: `nodeapp built-in sha256:<hex>`. The machine finds the machine
code the reference names among the library's own constants and never anything else: no file,
download or other source is deserialized. Those constants were made by `prep` on the build machine
from the very bytes whose SHA-256 it wrote beside each (`index.txt`, read by the build), and are
part of the library, which the APK's signature covers as it covers the library's own code;
Wasmtime refuses machine code made for another engine before it maps it. So nothing on the phone
hashes a component any more, and nothing needs to: a reference to a hash the build does not hold
is refused in words, and a reference written by anyone else can only choose among what the signed
library holds. Where the bytes are given instead (the build machine's tests, or a component the
store supplies), they are hashed as before. A directory of an older build, holding bytes, is
rewritten at the first start: each file whose content differs is written again, the bytes replaced
by references.

### 3. When the network goes and comes back

Timeouts alone, for E2: the fabric's pings see a link go within about 2 s, the members see the
place suspect and then down, ICE consent and the doorbell's keepalive find the rest. Android's own
notice of a network change (a callback through binder, host code) is E3's, with the change to
mobile data.

The check found the door's fault: a keeper checked for another keeper only when it first took the
door, so two places apart a minute each kept a door alone afterwards and never met again (900 s
played). Now a link's closing that leaves a keeper alone gives it its first two checks again, and
a keeper alone goes on checking: 30 s after the last, each wait twice the one before, at most
5 min, each moment between half and one and a half times it (`bramble-door`; `docs/protocol.md`,
"The door's rules"). A keeper alone for good makes about 12 calls of 4 s an hour at the relay.

The checks (`--test meeting`): place 1 cut off for 60 s, as a phone whose Wi-Fi went, linked again
11.8 s and 5.3 s after the return, each node seeing the other down and then up; the keeper cut off
150 s, past the relay's idle bound, its listen of before closed by the return and a new one
opened, linked again in 73.1 s and 1.5 s; both within the backoff's worst of 90 s. The door's own
simulator: a split of 10 s to 3 min among 2 to 4 places mended within 6 minutes.

### 4. A box's system address, drawn when its directory is new

Two places of one mesh whose boxes were each a `--box 1` (every home's first box, the phone's
always) shared `fd62:7261:6d00::1`: the door linked them and the contact tunnel came up, but the
nodes never linked, the tunnel routing the place's own address. Decision 0058 had said a real
host's address is drawn at install, and named what was missing. Now `bramble_box::Place::drawn`
holds three groups after the system prefix, then `1:<index + 1>`, the page's form: each group
`1000 + w mod f000` of two random bytes the caller gives (`draw_system`), never 0, four hex digits;
`wiring` refuses a group below `1000`. The native host keeps it in the box's directory
(`system-address`, `bramble-system 1` and `drawn=<a>:<b>:<c>`, one form only), drawn from the
operating system's random bytes and written whole before the box's first start: `brambled` for a
new box only (`Draw::IfNew`), so that a running box's address never changes under its mesh, and the
node app whenever none is kept (`Draw::IfAbsent`), since no 0.2.0 box is in a mesh at its owner's.
`--box N` keeps its other uses: the box's ports, its LAN host number, its home router's. Nothing in
the mesh reads a box's number out of its address. Two boxes drawing the same address: about 1 in
10^14 a pair; the node says `system-conflict`. A directory copied to another machine (decision 0053's moved
box) takes its address with it, as a move should; a copy that runs beside its original already
shared its node id, so the shared address adds nothing new that goes wrong.

### 5. The checks on the build machine, and what they found

`brambled`'s meeting check (`tests/meet.rs`) now has both boxes `--box 1`, each with its own drawn
address. The node app's `tests/meets.rs` (spikes/android, private) runs the app's box code as the
app does, in real time, against a real `brambled` of one made-up key and the checks' relay as a
program (`brambled`'s example `relay-standin`, the code of `tests/relay/mod.rs`): the block
`brambled admit --meet` prints goes through `owner_lines` and `take`, what the Paste button calls;
the box enters, starts again, links, each counts the other up, a value crosses each way, and after
`brambled` is quit for a minute and started again they link again (about 80 s). It found, besides
the shared address: the app handing its edge PEM text where the HTTP client's `roots` takes each
certificate's base64 (every TLS connection `ConfigurationError`; `way_out::pem_roots`), and the
manifest without `INTERNET`. The APK's build now holds its permissions to a list, both ways.

### 6. The phone's own network: `ACCESS_LOCAL_NETWORK`

Android 17 holds an app of target level 37 to a run-time permission for its local network (the
nearby devices group; Android's page on local network permission): without it, TCP to an address
of the Wi-Fi's own range times out and UDP to one fails `EPERM`; the Internet is not affected and
DNS at port 53 is exempt. The PC on the same Wi-Fi is exactly such an address. The app declares it
and asks in `take`, once the meeting line is kept and before the box starts again to meet (never at
the first start); the answer is one line, and a refusal says the box meets through the relay only
and where Settings allows it. Refused, the meeting goes on: the router's uplink drops a datagram
the system refuses and keeps its socket (`let _ = socket.send(...)`), so a candidate on the local
network costs that candidate alone. `brambled`'s way-out check holds it: a datagram from the
probe's one socket to an address the host does not grant (wasmtime gives a grant's refusal and the
system's `EPERM` as the same `access-denied`), then the echo, answered through the same host
socket. Not known from the page: which ranges count, whether loopback does, and whether an answer to
a datagram sent out counts as incoming.

The app's way out is every public address and the three private IPv4 ranges (`10/8`, `172.16/12`,
`192.168/16`), where `brambled` asks its owner to name the LAN's prefix (`any,<prefix>`). With
public addresses alone, the grant both refusing and not hearing the rest, the phone's box could not
link with a PC on its own Wi-Fi, the case the owner's first try is. The phone may have the wider
grant for three reasons. It cannot name its Wi-Fi's prefix as an owner types one. Android's
permission is the owner's yes to exactly those ranges, asked in words, and refusing it leaves the
Internet. And the phone runs no app's replicas: what reaches the uplink is the box's own devices
(the meeting's peers, the HTTP edge client under the node's one rule). Otherwise a device of the
box could make the uplink send to any address of the home's network that the node's rules let
it. This is looked at again before the phone runs apps.

### 7. A native box's inside ranges, out of a home's

A box routes two IPv4 ranges as its own inside: its LAN, `10.0.0.0/24` (its node, its router at
`.<200 + h>`, its home router at `.254`), and its router's transit to the uplink, `10.255.255.0/30`.
A datagram to an address in either never reaches the uplink. On a home's network of `10.0.0.0/24`,
common, the PC's and the phone's addresses are such addresses: their peers' candidates and a relay
on the LAN were sent into the box and lost. The LAN check (below) saw it as 232 drops of
`neighbor-unreachable dst=10.0.0.3` at `brambled`'s router, the relay unreached, nothing linked.
`bramble_box::Place::inner` now names both ranges (`Inner`). The scenarios and the page keep
`Inner::SHARED`, as ever, and their vectors their bytes: a tab's peers are the browser's own and
never meet that route. A native host gives every box `Inner::NATIVE`: `203.0.113.0/24` and
`192.0.2.252/30` (the uplink at `.254`). Those are ranges for documentation (RFC 5737) that no
machine has. They are apart from `HOST_LOOPBACK` (`198.51.100.1`) and from the uplink's own probe
of the default route (`192.0.2.1`). The fabric takes the transit as `way-out.transit`, its default
the old one. The rest of a box's IPv4 is a home's neither: the system segment (`169.254.1.0/24`,
link-local, which ICE refuses) and the key's shared Internet behind the home router
(`198.18.0.0/15`). Its IPv6 ranges are all unique local (`fd00:1a::/64`, `fd62:7261:6d00::/48`,
`fd00::/8` with apps). No grant reaches those (`any` is `2000::/3`), so a home's unique local
candidates are refused by the grant, not shadowed. A law of `bramble-box` holds it: a native box's
config names no address of RFC 1918.

All the boxes of one machine run one release, so a restart moves them together. An older box at
`10.0.0.<N>` and a newer one at `203.0.113.<N>` do not reach each other on that LAN until both are
new (the release's `UPGRADING.md`). `--dial 10.0.0.<M>:7000` is refused naming the new form.

**The LAN check** (the node app's `tests/meets.rs` on a network of its own, in the build machine's
Linux guest): three podman containers on a network of their own, all output past it dropped.
`brambled` runs with `--way-out any,<prefix>`, the relay stand-in on the network, and the app's box
with `node::HOME`; loopback is granted on neither. The run links, puts a value each way, is cut a
minute (the app's container disconnected and connected again) and links again. Before this section
it passed on `192.168.77.0/24` (linked at 12.9 s, again 10.6 s after the heal) and failed on
`10.0.0.0/24` as above. The uplink names in its STUN answers the source address of the host's
default route (wasmnet's uplink: a socket connected to `192.0.2.1`, nothing sent). Without a
default route (a network with no way out at all) it names `127.0.0.1`, and the boxes do not link.
Refused the LAN (the app's datagrams to `brambled` dropped by the network as Android drops them,
`EPERM` to the sender), the app says `LAN_REFUSED`, never links, and goes on calling the door, each
link from a new socket given up. The uplink loses such a datagram without a word: the app knows
from Android whether the permission is there and says so, which suffices for 0.3.0.

## Not chosen

- **The relay built into the app**: a second configuration to keep in step with the owner's
  boxes, and a test relay a second build.
- **The owner's key on the phone**, to make its own admission and root as the page does: the
  owner's rule (decision 0064) keeps the key with the owner's tool.
- **The meeting's three compiled on the phone** from bytes in the APK (about 14 MB more instead
  of 32): what the owner runs would not be what the ground ran, and the ground compiles for hours.
- **Android's network notice at E2**: host code for a gain of seconds; the timeouts and the door's
  checks bound it.
- **Box numbers kept apart by the owner** (`--box 2` at the second home): a rule every owner
  must know and keep, and the phone has no number to choose.
- **The door checking forever at a fixed pace**: a lone keeper (most owners' first box) would ring
  the relay every half minute for as long as it lives.

## Open

- The page's `web/src/door.ts`, the door's other implementation, keeps the first two checks only;
  it follows when the page is next built (Node runs in the guest only).
- A keeper alone whose doorbell listens are held back by its limit after a split (parking lot,
  2026-12-22); and one device's sleep on wasmnet (parking lot).
