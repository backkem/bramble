# 0091. A sign-in device: the seam a provider's sign-in plugs into

Status: accepted, 2026-12-23. It takes the general parts of decision 0079 (kept in the
development tree with the one sign-in device built so far, which runs a provider's own
command-line tool). The section numbers below are 0079's, so a citation of either reads the same.
Builds on 0067 (the box's own devices, the out side, the edge), 0070 (images by hash), 0074 (out
rules), 0078 (leases) and 0081 (the admission of what imports a disk).

## Context

A box can hold its owner's sign-in to a provider, so that a request a rule lets out carries a
token the provider gave for that sign-in, and never the requester's own. Decision 0079 built this
with one provider's tool inside the device. What the box needs of such a device is narrower than
any one tool, and Bramble's own tree should not carry a provider's tool or default to its host.
The device is now something its owner brings: Bramble states what a device is given and what it
must answer, and nothing of what runs inside it.

## Decision

### 1. The device

- **One per box, by its hash.** `brambled --sign-in sha256:<hex> --sign-in-host <host>:<port>`
  names the device's component, which the owner put into the store (`brambled ctl <dir> image`).
  The node reads it from there once its fabric answered and starts it through the fabric's hooks
  (`start-device sign-in`), a **device by reference**; a read that fails is said and tried again
  after 10 s, doubling to 5 min. It needs a way out whose edge keeps secrets.
- **Where it is.** `i<i>` at `169.254.1.5` on the box's system segment
  (`bramble_box::SIGN_IN_ON_SEGMENT`), taking its callers on port 8080
  (`bramble_sign_in_lease::PORT`).
- **Its shape.** A component in wasmnet's app shape composed with wasmnet's netstack, as the HTTP
  edge device is: it exports the netstack's `wasmnet:link/device`, `lifecycle` and `counters`,
  and its `wasi:cli/run` as `app-bramble-sign-in`. What else it holds (a tool, an emulated
  system, its own code) is its own.
- **What it is told**, by `wasi:config` (`bramble-box` writes them):

  | Key | Value |
  |---|---|
  | `app.bramble-sign-in.listen` | `169.254.1.5:8080`: where it takes its callers |
  | `app.bramble-sign-in.lease-from` | the one address that may ask for a lease: the edge's, `169.254.1.3` |
  | `app.bramble-sign-in.sign-in-from` | the one address that may ask for a sign-in: the node's, `169.254.1.1` |
  | `app.bramble-sign-in.proxy` | `http://169.254.1.1:3128`: the node's out side, its one way to the world |
  | `app.bramble-sign-in.host` | `<host>:<port>`: the host its one tunnel reaches, as `--sign-in-host` named it |
  | `app.bramble-sign-in.roots` | if given (`brambled --roots`): certificates in base64 DER, joined by commas, to trust beside its own |

- **The one that may import a disk.** Of every image a box runs, only the hash `--sign-in` names
  may import `wasi:keyvalue`; an app's image that does is refused where it would run
  (`image-refused`), the access core deciding (0081).

### 2. Its reach

Its one out rule is the node's own, written for it and never by the owner (`brambled --allow`
refuses one): `out-rule 4 from=169.254.1.5 to=tunnel://<host>:<port> cap=60`, the host and port
`--sign-in-host` names. **No host is assumed**: a box given `--sign-in` without `--sign-in-host`
does not start. The device opens a `CONNECT` tunnel to that host through its node's out side; the
node sends its edge its own `CONNECT`, naming the host and port in `bramble-tunnel`, and the edge
opens it through its plug's `bramble:http/tunnel`. The bytes are the device's and that host's
alone (TLS inside). A tunnel ends after 120 s idle or 300 s in all. A tab has no TCP: no tab runs a
sign-in device.

### 3. How the owner signs in

The owner types `brambled ctl <dir> sign-in <lease> [--workspace <id>] [--remove]`; the node calls
its device from `169.254.1.1`, and the device answers (`bramble_sign_in_lease::Call` reads and
writes these calls):

| Call | Body | A `200`'s body |
|---|---|---|
| `POST /sign-in/<profile>` | empty, or `workspace=<id>` and a line break | the URL the owner opens, one line |
| `POST /sign-in/<profile>/code` | the code the owner pasted, a line break | words for the owner; the sign-in is held |
| `DELETE /sign-in/<profile>` | empty | words for the owner; the sign-in is revoked and forgotten |

The profile is the lease's name (`bramble_out_rules::valid_name`). Any other status is a refusal,
its body words of the device's (`node_words`: `no-sign-in-waiting` 409, `not-yours` 403,
`bad-profile`, `bad-code`, `bad-workspace` and `bad-request` 400, `no-such-call` 404, `method`
405). The node passes the words on and never the code. Signed in, the tool writes the lease's text
(section 4) to the edge's disk, `<dir>/leases/<lease>`; it holds no secret.

### 4. How the token reaches a request

A rule names the lease (`lease=<name> header=authorization`). Its text is
`bramble-lease 1 sign-in`, `profile=<name>` and `host=<name>[:<port>]`, the port written only when
it is not 443; a text without its host is refused. The edge asks the device from `169.254.1.3`:
`POST /lease/<profile>`, an empty body, and the device answers (`bramble_sign_in_lease::Answer`):

| Status | Body |
|---|---|
| `200` | `Bearer <token>`, a line break, the token's end in the wall clock's milliseconds, a line break; the token at most 4,096 bytes |
| `404` | `no-sign-in` |
| `410` | `sign-in-ended`: its end passed and it could not be renewed |
| `503` | `busy`: a sign-in waits for its code, or another run is under way |
| `502` | `failed` |

The edge puts the token on only toward the lease's host, asks again shortly before its end, and
asks no more often than its floor and back-off allow (`bramble_sign_in_lease::SignIn`); its
refusals reach the requester in the kind's words. A device keeps its sign-in fresh itself.

### 5. Where the sign-in lies

On the device's own disk, `sign-in` (`<dir>/sign-in/` on a `brambled` box, `0700`, its files
`0600`): one `wasi:keyvalue` store, in whatever form the device writes. The node may not open it,
and no other component is given it. A copy of the box's directory carries the sign-in.

### Writing one

A device is any component of section 1's shape that answers sections 3 and 4 from section 1's
settings and keeps what it must on its disk. `bramble-sign-in-lease` holds the calls' and answers'
bytes for both sides, sans-IO; `bramble-meeting-probe`, given `app.bramble-meeting-probe.sign-in-life`,
answers a lease as a device does with made-up tokens, which is how Bramble's own checks test the
seam (`--test sign_in`).

## Not chosen

- **A provider's tool in Bramble's tree and releases**, as 0079 built it: a third party's
  program fetched into a release's assets, and its host the default of general code. The device
  stays a component its owner brings; the one built so far is kept apart.
- **A plug-in framework** (a registry, a manifest of plug-ins): one seam, stated here, is enough
  for one kind of helper.
- **A default host**: a box would reach a provider it was never told of.
