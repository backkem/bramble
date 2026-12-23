# 0074. One key at the way out: a secret a rule names, put on at the edge

Status: accepted, 2026-12-11, by the orchestrator on the owner's stated aim (its four points
below, as proposed; sections 11 to 13 added at its word before the code), for step 3 of the route to a first agent (`PLAN.md`) and rung C0 of
the secrets ladder ("One key, by hand, at the way out"). Written before the code, so that its
choices are checked first. Builds on 0048 (the agent spike's edge: an allow-list, the credential
put on behind it, a device's own credential fields dropped and named, a cap), 0052 (who may
write), 0053 (a box's directory, and a copy of it), 0063 (the one module of hand-written unsafe
code; none is added), 0064 (the owner's tool, key files readable by their owner only), 0067 (the
node's out side, its rules and lines, the HTTP edge device, `--way-out`, `--relay`, `--roots`, the
signaller root on the meeting device's own disk) and 0070 (how a check shows a secret is in
nothing a box or a tool wrote or printed). New words, in the glossary: **out rule**, **secret**
(of a box), **secret text**, **cap** (of an out rule).

## Context

The route's first agent is a script app on three `brambled` boxes that asks Anthropic's API with
a key of the owner's. The owner, 2026-12-04 to 2026-12-11: "Do the absolute minimal we need to get
auth sorted now (but with decent security)", and "we still need to treat the resulting credential
reasonably though". The secrets ladder (`PLAN.md`) is the full answer, a manager modelled on a
broker the owner already runs (sealed values, sets, grants, a yes from the owner); C0 is the least
that is decent, and must be built so that C2 to C4 replace its inside and not its shape.

What exists: the node's out side holds an allow-list (a device by its address on the system
segment, a scheme, host and port, a path prefix) with one rule, the meeting device's to its relay
(0067, 13.5); an allowed request goes, in absolute form and in the clear on the box's system
segment, to the HTTP edge device `x<i>`, which makes it through `wasi:http/client`
(`bramble-http-client` in `brambled`: TLS by rustls, Mozilla's roots and `--roots`; the page's
`fetch` in a tab; `bramble-http-out` towards a stand-in in the scenarios). The signaller root
reaches a box as a file the owner's tool writes into the box's directory, `<dir>/meeting/`, which
is the meeting device's own disk: `brambled` serves that directory to that device alone, never to
the node (`files.rs`), and the device reads it at need.

## The answer in brief

- **A rule may name a secret and the field it fills.** The node decides and counts; the **HTTP
  edge device puts the value on**, after the node let the request through, reading it from a disk
  of its own. The node never holds the value; nothing carries it in the clear on the system
  segment; the device that asked never holds it.
- **The rules are the owner's start-up arguments** (`brambled --allow '<rule>'`, repeatable), as
  `--relay` is. **The value is a file** the owner's tool writes into the box's directory
  (`brambled ctl <dir> secret <name> <file>|-`), from a file or standard input, never an argument,
  readable by its user only: `<dir>/secrets/<name>`, which is the edge device's own disk and no
  other device's.
- **One seam**: asked for a secret by name and the field it is to fill, a source answers the
  field's value and when it stops being good, or a refusal. C0's source is that file, read at each
  request; C3's manager, C6's tokens and a sealed form (C2) replace the source and nothing else.
- **A cap of requests an hour per rule**, counted by the node, in its memory; the request over it
  refused `429` with the reason.
- **What the device sent that could carry a credential is dropped** and named in the node's line;
  every field named `bramble-*` is dropped from every request under any rule.
- New crate `bramble-out-rules` (sans-IO, `no_std`): the rule's text, its matching, the cap's
  count, the fields dropped, the words between the node and the edge, and the secret text; vectors
  and laws, run as wasm too.

## 1. The rule's new form, and its bytes

An **out rule** is one line of text, versioned and canonical. In the node's config each is a key
`app.bramble-node.out-rule.<n>` (`n` from 1, in the order given, at most 16), after the meeting's
rule (config `meeting`, unchanged):

```text
out-rule 1 from=169.254.1.2 to=https://api.anthropic.com/v1/messages methods=POST secret=anthropic header=x-api-key cap=60
```

Fields, each at most once, in this order, separated by one space:

| field | value | needed |
|---|---|---|
| `from` | the requesting device's IPv4 address on the system segment (`169.254.0.0/16`), as Rust writes it | always |
| `to` | `https` or `http`, `://`, a host in lower case (a name of letters, digits, `-` and `.`, or an IPv4 address, or `[IPv6]` as RFC 5952 writes it), `:<port>` only when it is not the scheme's default, and a path: `/` and segments of letters, digits and `-._~!$&'()*+,;=:@`, no `%`, no `.` or `..` segment, no empty segment but a last one. A path that ends in `/` is every path under it; any other is that path alone. A query is allowed and not read | always |
| `methods` | upper-case tokens, comma-separated, strictly ascending, at most 8 | with a secret |
| `secret` | the secret's name: `a`-`z` first, then `a`-`z`, `0`-`9` and `-`, at most 32, not ending in `-` | with `header` |
| `header` | the field the secret fills, in lower case, a token; not a field that belongs to one connection (`host`, `content-length`, `connection` and the rest of `bramble-http-wire`'s list), not `cookie`, not `bramble-*` | with `secret` |
| `cap` | requests an hour, decimal with no leading zero, 1 to 10,000 | with a secret |

A rule with a secret must say `https`, its methods and its cap; a WebSocket under it is refused
(`403`, "a secret goes on requests only"). The whole line is at most 1,024 bytes. Decoding refuses
anything that is not exactly what encoding writes: an unknown, repeated or misplaced field, a
default port written out, a host in upper case, a method twice. A later version (`out-rule 2`)
is how `from` comes to name an app rather than an address (V2, V3) or a set rather than one
secret (C3): the version is the first thing read. Vectors: `crates/bramble-out-rules/tests/
vectors/rules.txt`, each valid line and each refused one with the reason.

**Matching.** A request is held to the rules in order; the first that matches it decides. It
matches when its device, scheme, host, port and method (when the rule names methods) are the
rule's and its path (before any `?`) is the rule's or, for a rule that ends in `/`, under it.
Under any out rule, with a secret or without, a path with a `%`, a `\`, a `.` or `..` segment or
an empty segment before its end never matches: such a path could be read otherwise by the server,
and the agent's API needs none. The meeting's rule keeps its meaning (every path of the relay).

**Who may set it, and how it reaches the node.** The owner, as arguments of the box's start:
`brambled --allow '<rule>'`, the fields without `out-rule 1` before them, which `brambled` adds;
`brambled` decodes each with the crate and refuses a start with one that does not decode, saying
which field and what it should be, before anything runs. `bramble-box`'s `WayOut` carries them to
the node's config. A change is a restart (under a second with the compile cache, 0069). Not typed
through `ctl`, for three reasons:

- the node's commands have one way in from a device: the out side's `POST /contact` becomes the
  node's `contact` command (0067, 11.5). Rules outside the command language mean nothing a device
  says can ever become a rule;
- a rule given at start lives where the box's start is written (a service's unit, a script); a
  typed one would need a place in the node's state, and a copy of the directory would then carry
  rules as well as the value;
- rules are to be the owner's signed desired state (S9, V3); a typed form would be a third way to
  take out again.

No rule is in the shared map, in the store or in any other box. A tab writes none (it has no
`--allow`; section 6).

## 2. Where the value lives, and for how long

| where | what | for how long |
|---|---|---|
| the owner's input: a file, or standard input | the provider's key | the owner's; the tool deletes nothing of theirs |
| the tool's memory | read, checked, written | until written; its copies overwritten after, best effort, as `ctl enter`'s |
| `<dir>/secrets/<name>` | the **secret text** (below), mode `0600` in a directory of mode `0700` on Unix; on Windows the folder's access, not checked | until the owner removes it (`ctl <dir> secret <name> --remove`), or the directory goes |
| `brambled`'s process | the file's bytes in the buffer of one disk read, when the edge device asks for them (`files.rs`, which reads no byte of what it serves) | that call |
| the edge device's memory (the same process) | the value, in the request it makes: its fields, then `bramble-http-client`'s TLS buffers | from the read at a request to the end of that request's answer; freed, not wiped |
| the wire | inside TLS only, between the edge and the rule's host | — |

The value is in no journal, no console line, no `ctl` stream (the tool never sends it to the box:
it writes the file, as `ctl enter` writes the signaller root), no argument, no environment, no
compile cache (it keeps compiled components only), no store object, no shared map entry and no
state file of the node: the node cannot open the `secrets` disk, which `files.rs` serves to the
edge device alone (beside the meeting's, which the node cannot open either).

**`host quit`**: nothing to do. The edge holds the value only during a request, and a request in
flight ends with the process. The file stays.

**A copy of the box's directory** (0053) carries the file, and with it the key: the box started
from the copy, anywhere, puts it on requests its rules name. The README says so, beside the
signaller root's sentence.

**Taken away**: `brambled ctl <dir> secret <name> --remove` deletes the file; the next request
under a rule that names it is refused (`403`, "this box holds no secret anthropic"). Deleting a
file does not wipe its blocks, nor a copy made before, nor a backup; the only real taking back is
deleting the key in the provider's Console, and the README says that first.

**The secret text**, the file's whole content, versioned so that a sealed form (C2) can take the
same place:

```text
bramble-secret 1 LF value LF
```

The value: 16 to 4,096 bytes of printable ASCII (`0x20` to `0x7e`), no space first or last: a
field value, whole (`sk-ant-…` for `x-api-key`). The tool takes from its input exactly one such
value and one line break after it, or none, and refuses anything else, in words, without
repeating the input. Read from a file it refuses, on Unix, a file others can read (`chmod 600`,
as `ctl enter` does). From standard input it refuses a terminal ("pipe it in: typed, it would be
on the screen"), so that `op read … | brambled ctl box secret anthropic -` works and typing does
not. At a box's start `brambled` refuses, on Unix, a file in `<dir>/secrets/` that others can read,
naming it and saying `chmod 600` (it reads the names and modes, not the bytes). Windows does not
check any of these; the README says to keep a box's directory in the user's own profile there.

**Fingerprint: none.** No line says the value, its length or a hash of it. A fingerprint would be
for telling which of two keys a box holds after a change; the Console's last-used time of each
key says that already, and C9's `list` can add one if it is missed.

## 3. The seam

The edge device asks one **source**, by name and field, at each request:

```rust
/// One source of the values a box's out rules name.
pub trait Source {
    /// The value for `field`, for the secret `name`, and when it stops being good.
    fn credential(&mut self, name: &str, field: &str, now_ms: u64) -> Result<Credential, Refusal>;
}
pub struct Credential { pub value: Vec<u8>, pub until_ms: Option<u64> }
#[non_exhaustive]
pub enum Refusal { NoSuchSecret, NoSecretsHere, Unreadable, NotForField, Expired }
```

C0's source is the file on the edge's disk, read at each request (`wasi:keyvalue`'s `get` on the
disk `secrets`), never kept between requests; `until_ms` is `None`. An expired credential is
refused before anything is sent; the edge's clock is its wall clock (`brambled` sets it to the
machine's at start, 0067, 11.7). What replaces it later, behind the same three things:

- **C6** (a token that expires): a source that exchanges a signed assertion for a token, returns
  `Bearer <token>` for `authorization` and the token's end as `until_ms`, refuses `x-api-key`
  (`NotForField`), and exchanges again shortly before the end.
- **C2 and C3**: a source that asks the box's manager; the file goes. The rule's `secret=` names
  what the manager is asked for; a set comes with `out-rule 2`.

The trait lives in `bramble-out-rules`; the file source in the edge's glue. Not a WIT interface
plugged into the edge's images: every composition of the edge (`-client`, `-trial`, `-page`)
would need a plug, and the page's would change for nothing it uses.

## 4. Which side puts it on, and the words between them

**The edge device, not the node.** The edge must hold the value at the moment of TLS whichever side
puts it on; if the node put it on, the node would hold it too, for as long as it runs, beside its
journal, its state and its links, the value would cross the system segment in the clear (readable
in a scenario's capture), and the node's composition would need a way in for it that every host
then has. Put on at the edge, one component holds it, briefly, and the hand-over is the one the
signaller root already uses (a device's own disk, filled by the host from the box's directory).
The cost: the edge reads its disk, and the edge must know that what asks it is the node.

**What the node sends the edge**: the request as today, its device's fields minus what is dropped
(section 5), and one field of its own, `bramble-secret: <name> <header>`. **What the edge does**:

1. It serves the node alone: given `app.bramble-http-edge.node` (`bramble-box` sets
   `169.254.1.1`), it refuses a connection from any other address, and journals
   `edge-refused reason=not-from-node`. This also closes a gap of today, in which a device on the
   system segment could reach the edge directly and pass by the node's rules and lines.
2. It takes `bramble-secret` out, refuses unless the URL is `https:` (`not-https`), asks the
   source, removes any field named `<header>`, and puts `<header>: <value>` on.
3. With the whole answer read (it is read whole already, at most 1 MiB), it looks for the value's
   bytes in the answer's fields and body; found, the answer is withheld (`echoed`). An encoded echo
   (base64, say) is not caught.
4. It passes back no field named `bramble-*` from outside, so that only its own reach the node.

**Its refusals** are answers with `bramble-edge: <word>` and no body, the words `not-from-node`,
`not-https`, `no-secret`, `no-secrets-here`, `unreadable`, `not-for-field`, `expired`, `echoed`.
The node reads the field, strips it as it strips `bramble-refused`, and answers the device `403`
(`502` for `echoed`) with `bramble-refused` in words: "this box holds no secret anthropic", "this
host keeps no secrets", "the secret anthropic cannot be read: write it again with brambled ctl",
"the answer carried the secret anthropic: withheld". Both directions are written down in
`docs/protocol.md` and are the crate's.

## 5. What is dropped, and what the lines say

From **every** request under any rule: every field whose name begins `bramble-` (so no device can
plant `bramble-secret`, nor anything of the box's later). The fields that belong to one connection,
`host` and `proxy-authorization` among them, are never passed on today (`bramble-http-wire`'s
list); the URL's authority is the only host.

From a request under a rule **with a secret**: `authorization`, `cookie`, `x-api-key`, `api-key`,
and the rule's own `header`. Each one dropped is named in the line. Not an allow-list of fields as
0048's edge had: that list was one provider's, and a rule here names any host; C4 can add one per
rule if it is missed.

**The node's lines** (13.5's, with three fields more, never a path, a field's value or a body):

```text
http-out device=169.254.1.2 method=POST target=https://api.anthropic.com:443 secret=anthropic dropped=x-api-key status=200 bytes=1234/567 ms=812
http-out device=169.254.1.2 method=POST target=https://api.anthropic.com:443 secret=anthropic refused=over\x20the\x20cap\x20of\x2060\x20an\x20hour
http-out device=169.254.1.2 method=POST target=https://api.anthropic.com:443 secret=anthropic refused=this\x20box\x20holds\x20no\x20secret\x20anthropic
```

`secret=` names it, `dropped=` the fields taken off, in the order they came; a reason's spaces are
written `\x20` in the line. The edge journals
only its refusals and failures (`edge-refused reason=<word>`), never a URL, a field or the value.

## 6. The cap

Per rule that has one, the node keeps the times of the requests that rule let through to the edge
in the last hour of its clock (at most `cap` of them). A request that matches the rule when there
are `cap` already is refused `429`, with `bramble-refused: over the cap of 60 an hour` and
`retry-after` (whole seconds until the oldest leaves the hour), and journalled. What counts: every
request the rule let through, whatever came back; a refused one does not. In memory only: a
restart begins a new count, so a box restarted in a loop passes it. The cap is a guard against a
program in a loop, not a budget: the provider's spend limit on the agent's workspace is the bound
on money, and C8's meter the mesh's own.

## 7. Threats, and which rung answers each

| threat | in C0 |
|---|---|
| a device asks the provider's host with a method or a path the rule does not name | refused `403`, nothing sent (the first rule that matches decides; an out rule matches no `%`, `\` or dot segment) |
| a device sends its own credential, or plants `bramble-secret` | dropped and named; `bramble-*` dropped under every rule |
| a device names another host in `Host` | `host` is never passed; the edge makes the request to the URL's authority, and TLS checks that name |
| a redirect | not followed: `bramble-http-client` follows none, so a `3xx` goes back to the device as an answer; a request to its `Location` is a new request, held to the rules, and carries a secret only if a rule for that host and path names it |
| a device connects to the edge itself | refused by the edge (`not-from-node`); before C0, it could pass by every rule |
| the answer echoes the field | withheld when the value's bytes are in the answer (`502`); an encoded echo is not caught: the rule names a host the owner trusts with the key |
| a rule that names a host the device controls | not answerable by the box: a rule is the owner's statement of where the key may go. The README says to name the provider's host alone |
| over TLS where the rule says `https` | a rule with a secret must say `https`, and the edge refuses to put a secret on anything else; certificates are checked against Mozilla's roots and `--roots`, which the owner gives (a root added there can see the key) |
| a stopped box's directory read by another user | Unix: `0600` and `0700`, refused at start if looser; Windows: the folder's access, not checked. Not answered: root, the box's own user and any program it runs, a backup, a stolen disk. Sealing (C2) does not change a box's need to open it; C6 (no key on a box at all) does |
| another member of the mesh | reaches nothing: the value never leaves the box, rules are this box's own arguments, the out side listens on the system segment only. When secrets are carried by the mesh (C1, C2), every member can open them, by the owner's word of 2026-12-11 |
| a device that claims another's address on the system segment | not answered: a device is known by its address (13.5), and only the release's own images sit on that segment (apps are on the app segment and cannot reach the out side). C1: an actor is what the fabric knows a device to be |
| a program that spends the key in a loop | the cap, and the workspace's spend and rate limits; C8 the meter |
| a hostile model writing the program | A8, before anything runs unattended |

## 8. A tab

A tab does nothing with a secret, and says so: its page writes no out rule (it has no `--allow`),
and its edge device has no `secrets` disk (`web/src/world.ts` declares none). Were a rule naming a
secret given to a tab's node, its edge would answer `no-secrets-here` and the device would get
`403` "this host keeps no secrets". The tab's own way to a provider, a key pasted and held in the
page (the owner, 2026-12-05), is not built here.

## 9. The provider's side, in the README

What the owner does in the Console before a key reaches a box, in the README the release ships
with (`crates/brambled/release/README.md`) and in `crates/brambled/README.md`: a workspace made for
the agent; a monthly spend limit and rate limits on that workspace, small at first; a key of that
workspace alone, never one of the organisation's; deleting that key is how it is taken back, from
every copy at once. And that a copy of the box's directory carries the key, and that Windows does
not check the file's permissions.

## 10. What is built, and checked

- `crates/bramble-out-rules` (new): section 1's text and matching, section 5's fields, section 6's
  count, section 4's words, section 2's secret text, the seam's trait. Laws (a round trip of every
  valid rule and secret text, one encoding per value, a request let through matches the rule's host
  and port, an out rule matches no unsafe path, never more than `cap` let through in any hour,
  `bramble-*` never passed) and vectors, natively and as wasm.
- `bramble-node`, its out side only: rules from `out-rule.<n>`, the cap, the fields dropped, the
  field to the edge, the edge's words read back, the lines.
- `bramble-http-edge`: the node alone, the field put on from the source, the echo, `bramble-*`
  from outside stripped.
- `bramble-box`: `WayOut.rules`; the edge device declared with `@disk=secrets` and its node's
  address.
- `brambled`: `--allow`; `ctl <dir> secret`; `secrets` served to the edge alone; the start's check
  of modes; the READMEs.
- Stand-ins, check-only and in no release: `bramble-meeting-probe` answers as a provider for a
  host its settings name (`200` when `x-api-key` is the made-up key it was given, `401` otherwise,
  journalling which credential fields came and whether the key was right; with a field `x-echo` it
  puts the request's fields in its answer); `bramble-way-out-probe` takes `post=` and a `field=` of
  its own to send.

**On wasmnet** (`scenarios/tests/one_key.rs`, twice per seed, identical): box 0 of the meeting's
run with a rule for `q0` to `https://provider.example/v1/messages`, `POST`, secret `provider` in
`x-api-key`, cap 3, and a second rule naming a secret the box does not hold; the made-up key put
on `x0`'s disk once the node started it. `q0`, sending `x-api-key: device-own`: the provider got
the made-up key and not the device's; `q0`'s request and answer hold no byte of it; the node's
line says `dropped=x-api-key`; `GET`, another path, a dot segment and another host refused `403`
and not reaching the provider; the echo withheld; `q0` straight to the edge refused; the absent
secret refused in words; the fourth request in the hour `429` with the reason; the provider
answering `302` to another host, the device getting that answer, and its request there (a rule
without a secret names it) reaching the provider with no key on it. And an edge declared as the
page declares its own (no `secrets` disk, no node's address), on the same simulator the page runs:
it starts and answers `no-secrets-here`, and the device is told "this host keeps no secrets"
(section 13).

**`brambled`** also: the key changed through `ctl` while the box runs, the next request carrying
the new one with no restart; and a rule given to a box started with `--way-out none`, where nothing
leaves (the uplink journals `host-denied`) and the device is told `502`, the edge's own answer to a
request it could not make, without words (the edge read the value; the host's grant stopped the
connection before any byte of it left).

**The page** (the edge's image changes for every host): its build and checks in the guest on the
`BRAMBLE_MEETING=device` build (`test:meeting`, `pnpm test`, `test:tabs`, `test:passkey`,
`test:images`) and `test:meeting-box`, unchanged.

**`brambled`** (`tests/one_key.rs`, with the feature `probe`): the TLS responder on the loopback
address with the made-up authority, a box with `--way-out loopback --roots … --allow …`, the
made-up key put by `ctl <dir> secret` from a file, and from standard input; the responder got it
and not the probe's own; the fourth request in the hour under a cap of 3 refused with the reason;
a key file others can read refused, and a box started with a secret others can read (Unix); a secret
removed refused in words; then, as `tests/image.rs` does, no line the box printed, no line a
`ctl <dir> secret` printed, no file of the box's
directory but the secret's, no file of the compile cache the run added, and the box's command line
and environment as given (and on Linux as `/proc/<pid>/cmdline` and `environ` show them) hold
eight consecutive bytes of the key.

## 11. What step 4 needs of the rule: a replica as the requester

Step 4 is a script app's `fetch` answered through a rule. A replica is on the app segment and
cannot reach the out side, which listens on the system segment's link-local range only. How its
request will arrive under C0's shape (design only; nothing of it is built here):

- **Nobody makes it for the replica.** The replica (the script runner, whose script cannot touch
  its netstack) sends its request itself, through its image's `bramble-http-out`, to its node, the
  way it already reaches its node's store interface (`apps-store`, the node's address on the LAN,
  through the box's router). The out side gains a second listener there, which takes only sources
  in this box's app subnet.
- **Who asked is proved by the replica's key, not its address.** An app's image is the owner's
  but not the release's, and it brings its own netstack, so on the app segment an address can be
  claimed by another replica. Each replica already holds a key the node made for it (0052:
  `app.bramble.access-key-id` and its secret, which this box's store interface takes for the
  app's bucket and from no one else). The replica signs its request out as it signs a store
  request; the node checks the signature against the keys its app host gave, and so knows the
  app, and from the app host's table the Deployment and replica. The signature is in
  `authorization`, which a secret's rule drops anyway, and a request without a valid one is
  refused before any rule is read.
- **The rule's form.** `out-rule 1`'s `from` names an address on the system segment and nothing
  else; step 4 brings `out-rule 2`, whose `from` may also be `app:<name>` (an app, every replica
  of it on this box), every version-1 line staying valid as written. The version is read first,
  so the second is an addition, not a change.
- **What C0 assumes of a device address, and does not.** In the code the requester is a type of
  its own (`bramble_out_rules::Requester`, `#[non_exhaustive]`, with one variant today, a device
  on the system segment), which the matching takes, the lines print (`device=<a>` today, `app=<n>`
  then) and nothing else reads. The cap is per rule, not per requester: a rule for an app caps all
  its replicas on the box together. The edge's check is of the node (every request reaches the edge
  from the node, whoever asked it), so it does not change. The fields dropped are the same.

## 12. What a model request needs that the way out does not give

Bounds today on a request under any rule, a secret's included (0067, 13.4, and the client's own):

| what | bound | past it |
|---|---|---|
| a request's body | 64 KiB (`bramble-http-wire`, at the requester's adapter, the node and the edge) | `413`, before it is read |
| a request's head | 8 KiB, 64 fields | `400` |
| an answer's body | 1 MiB, read whole by the edge, then by the node | `502` |
| an answer, from the request's end | 30 s at the node (`ANSWER_TIME`); 40 s in `bramble-http-exports`'s exchange (`REQUEST_NS`), both in the edge's client and in the requester's `bramble-http-out`; a connection 10 s | `504` from the node |
| a streamed answer | none: an event stream is read to its end before any of it is passed back | — |

A call to a model that is not streamed can take minutes, so **30 s is what step 4 meets first**,
then 64 KiB of request once a step's context grows. A rule's own bound (`wait=<seconds>`, at most
600) is not a few lines in the node alone: the node's deadline would take it in a few, but the
edge's client and the requester's adapter would still give up at 40 s, a constant of
`bramble-http-exports` that the `wasi:http` request options (first byte, between bytes) would have
to carry, in three components. So it is not built here; it is written for step 4, with the
request body's bound for that rule's requests (the node and the edge read it whole already, so
the bound is memory, not a protocol limit). Asking the provider for a stream and passing it on as
it comes is V2's.

## 13. The edge that serves the node alone, on every host

What connects to the edge today, read in the tree at `e40d42b`:

| host | what connects to `169.254.1.3:3128` | from |
|---|---|---|
| `brambled` | the node's out side (`forward.rs`, `ClientConnect` to `http-edge`) | `169.254.1.1` |
| `brambled` | `host probe`'s `p0` and the meeting device `m<i>`: their `bramble-http-out` is told the node (`app.bramble-http-out.proxy=169.254.1.1:3128`), never the edge | — |
| the scenarios | the node; `m0`, `q0` and the places' `m<i>` speak to the node (`meeting.rs`, `meet.rs`); `px` and the stand-in relay are what the edge connects to | `169.254.1.1` |
| a tab | the node; the page's meeting device is told the node (`web/src/world.ts`); `web/src/meet.ts` serves the edge's imports, the edge's way to the world, not a way in | `169.254.1.1` |
| the trial composition | nothing new: its `bramble-http-out` carries the edge's requests out to `px` | — |

So `not-from-node` refuses only a bypass. The edge checks a peer only when it is told its node's
address (`app.bramble-http-edge.node`), which `bramble-box` sets for `brambled` and the scenarios;
the page declares its edge itself and sets none, so a tab's edge takes connections as before and,
with no `secrets` disk, puts no secret on anything. A tab's edge with no disk opens its `secrets`
bucket and is told `no-such-store` by wasmnet's disk server (every device of the simulator gets
one), which it answers as `no-secrets-here`: shown in the scenario of section 10 with the edge
declared as the page declares it, and its loading in a tab by the page's own checks.

## Not chosen

- **The node puts the value on** (the brief's first reading): section 4.
- **The value sent through `ctl`'s connection** to the running box: the box's process would read it,
  it would be in the console's input, and it would need a durable place for the next start anyway.
- **The value in the box's environment or an argument** (0048's host side): readable in the
  process list, inherited by children, and in shell histories.
- **A rule typed through `ctl`**, in the node's state, or in the shared map: section 1.
- **The value kept in the edge's memory between requests**: a read per request costs a file read;
  kept, it would be in memory for the box's whole life and taking it away would need the box told.
- **The secret text armoured** (a prefix and base32 with a check, as the signaller root's): the
  value is read from a file by a tool, not typed; armour would only make a search for the raw key
  in the box's files miss it.
- **An allow-list of fields per rule** (0048's): section 5.
- **A WIT interface for the source**: section 3.
- **A token bucket for the cap**: a sliding hour says exactly what the README says, "60 an hour",
  and its count is a list of at most `cap` times.

## For the owner

Answered by the orchestrator on 2026-12-11, on the owner's stated aim, each as proposed; it
reports them to the owner, and a change from the owner comes back here.

1. **The rule as a start-up argument**, not typed through `ctl` (section 1): yes.
2. **The edge puts it on**, not the node, and serves the node alone (section 4): yes. The edge's
   image changes for every host, the page's included: the page's checks run again (section 10).
3. **A new crate**, `bramble-out-rules`, and the two stand-ins (`bramble-meeting-probe`,
   `bramble-way-out-probe`) touched beyond the brief's list of files, both check-only: yes.
4. **A box that will not start** while a secret's file is readable by others (Unix), saying which
   file and `chmod 600`: yes.
