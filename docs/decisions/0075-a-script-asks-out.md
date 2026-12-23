# 0075. A script asks out: a replica as the requester, a rule's own wait and body

Status: proposed, 2026-12-12, read and amended the same day (the listener only when a rule names an
app; the scheme signed in `host`), for step 4 of the route to a first agent (`PLAN.md`: "A request out
from a script, one a run"; rung A4 of the programs ladder, and of V2 only a script's way to its
node's out side). Written before the code, so that its choices are checked first. Builds on 0042
and 0046 (the script runtime; a read it has no answer for ends the run), 0052 (an app's key, who
may write), 0067 (the node's out side, its bounds and lines, the HTTP edge device), 0073 (the
runner on a release) and above all 0074, whose sections 11 and 12 said what this step needs and
did not build. New words, in the glossary in the commit that first uses them: **requester** (of a
request out), **out miss**. Decision 0076 is the spike that stands on this one.

## Context

A script app's replica cannot ask anything outside its box today, for three reasons that 0074
wrote down:

- **It cannot reach the out side.** The node's out side listens on its system segment's
  link-local address (`169.254.1.1:3128`) and takes only sources on that segment; a replica is on
  the app segment, behind the box's router.
- **A rule cannot name it.** `out-rule 1`'s `from` is a device's address on the system segment.
  An app's image brings its own netstack, so on the app segment an address proves nothing.
- **A model call does not fit the bounds.** An answer must come within 30 s of the request's end
  at the node (`ANSWER_TIME`) and 40 s in `bramble-http-exports` (`REQUEST_NS`, in the edge's
  client); a request's body is at most 64 KiB (`bramble-http-wire`'s `REQUEST_BODY`, at the node,
  the edge and the client). A request to a model that is not streamed can take minutes, and an
  agent's request grows with what it keeps in its context.

And inside the replica, the script's `fetch` reaches nothing: the engine is a WASI 0.2 component
whose every call is a synchronous task, which may not wait for the netstack (0042, 0046). The
store's reads already live with that: a read the run was not given ends the run, the HTTP side
reads it, and the handler runs again with it. The route asks the same of a request out: one a run,
at the price of a run that must be the same up to it, and no new engine.

## The answer in brief

- **`out-rule 2`**: `from` may name an app (`from=app:<name>`, every replica of that app on this
  box), and any rule may carry its own wait (`wait=<seconds>`, 1 to 600, default 30) and request
  body bound (`body=<KiB>`, 1 to 1,024, default 64). A rule that `out-rule 1` can say is written
  as `out-rule 1`; every version-1 line stays valid as written.
- **A second listener of the out side**, on the node's address on the LAN, port 3128, taking only
  sources in this box's own app subnet, and open only while some rule names an app. A request there
  must be **signed with the replica's key** (0052's, which the node made for it), in Signature
  Version 4's shape over the request's method, origin (scheme and authority), path and query, body
  and date; the node knows the app by the key, takes each signature once, and refuses an unsigned
  or wrongly signed request before any rule is read.
- **The wait and the body bound follow the rule** through the node, the edge and the edge's
  client: the node holds the exchange for the rule's wait and reads at most its body bound; it
  tells the edge the wait in a field of its own (`bramble-wait`), the edge passes it to its
  client as `wasi:http`'s request options, and `bramble-http-exports` honours them. The ceilings
  that only the node's traffic meets (the edge's read of a request, the client's body) rise to the
  largest a rule may give.
- **The script runtime makes the request for the script, one a run** (an **out miss**): the
  script's `fetch` of something it has not been given ends the run; the HTTP side makes that one
  request, signed, to its node's second listener; the handler runs again and is given the answer.
  A run that asks for a different request than the one answered is refused, so a run that is not
  the same up to its request never makes a second one. The request's turn is let go while it
  waits, so other visitors are served meanwhile.
- **Checked without the spike** by a probe that runs as an app replica (`bramble-way-out-probe`,
  check-only), on wasmnet in `--test one_key`; and **with the spike** by a script on wasmnet
  (`app_script`'s scenarios, ignored as every spike's) and on `brambled` boxes in decision 0076's
  rehearsal.

## 1. The rule's second version, and its bytes

`out-rule 2` is `out-rule 1` with one field changed and two added, in this order:

| field | value | needed |
|---|---|---|
| `from` | as in version 1 (a device's IPv4 address on the system segment), **or** `app:<name>`, an app's name as a Deployment gives it (a DNS label: 1 to 63 of `a`-`z`, `0`-`9` and `-`, a letter or digit at each end: `bramble-apps`'s rule for a Deployment's name) | always |
| `to`, `methods`, `secret`, `header`, `cap` | as in version 1 | as in version 1 |
| `wait` | whole seconds the node waits for the answer from the end of the request, decimal with no leading zero, 1 to 600 | never; 30 when absent |
| `body` | the largest request body, in KiB, decimal with no leading zero, 1 to 1,024 | never; 64 when absent |

```text
out-rule 2 from=app:agent to=https://api.anthropic.com/v1/messages methods=POST secret=anthropic header=x-api-key cap=60 wait=300 body=256
```

**One encoding per value.** A rule `out-rule 1` can say (a device address, no `wait`, no `body`)
is written `out-rule 1`; decoding `out-rule 2` refuses it (`version`: "this rule is written
`out-rule 1`"). `wait=30` and `body=64` are never written: decoding refuses them as defaults
written out. Everything else is version 1's rule: canonical, at most 1,024 bytes, fields once
and in order, refused naming the field. `brambled --allow '<fields>'` puts the lowest version that
can say the fields before them, so the owner never types a version.

**A requester** (`bramble_out_rules::Requester`, `#[non_exhaustive]`) gains its second variant,
`App(name)`. Matching takes it (a rule's `from` matches a requester of the same kind and value, and
nothing else: `from=app:agent` never matches a device, `from=169.254.1.2` never an app); a line
prints `app=agent` where it prints `device=169.254.1.2`. The cap stays per rule: a rule for an
app caps all its replicas on the box together (0074, 11).

Vectors, in `crates/bramble-out-rules/tests/vectors/rules.txt` beside version 1's: each valid
version-2 line, and each refused one with its reason (a version-1 rule written as 2, a default
written out, `wait=601`, `body=0`, `body=1025`, `from=app:` with a bad name, `from=app:x` written
in version 1). Laws: a round trip of every valid rule of either version; one encoding per value
across the two versions; a rule's requester kind is the only kind it matches; a rule's `wait` and
`body` are what it says or the defaults.

## 2. The second listener: who may ask, and how the node knows

**Where.** The node's address on the box's LAN, port 3128, beside the store interface's 8080; the
replica is told it as a fact, `app.bramble.out` (`[<address>]:3128`), as it is told
`app.bramble.store`.

**Only when a rule names an app.** The listener is opened when the node starts with at least one
rule whose `from` is `app:<name>`, and not otherwise; no fact `app.bramble.out` is given then. A
box with no such rule (every box today, and the page's tabs, whose rules are the meeting's) runs
exactly as before: a connection to port 3128 on its LAN address is refused, as to any port nothing
listens on. The rules are the node's start-up arguments, so the listener does not come and go
while the node runs.

A connection from an address outside this box's own app subnet
(`Net::subnet`) is refused before a byte is read and journalled (`http-out from=<a>
refused=not\x20this\x20box's\x20apps`), as the system segment's listener refuses one from off its
segment. The box's router already carries a replica's packets to the node's LAN address (that is
how it reaches the store interface); nothing on another box's app subnet or on the LAN gets in.

**Who asked: the key, not the address.** A request at the second listener carries the
`authorization`, `x-amz-date` and `x-amz-content-sha256` fields of a Signature Version 4
signature made with the replica's key (0052: `app.bramble.access-key-id` and its secret, which the
node made for the replica and holds beside it). What is signed:

- the method; the canonical path is the target's path and query; and the signed `host` is the
  target's **origin**, its scheme with its authority (`https://api.anthropic.com`, with a port only
  when not the scheme's default), so that a signature holds for one destination only. The node
  verifies against the origin it reads from the request line in absolute form, never against a
  field the request sends, so no field carries the scheme: no `x-bramble-scheme` and no
  `bramble-scheme`. This needs nothing new of `bramble-access`, whose signing and verification
  treat `host`'s value as bytes; a signed field of its own would have needed a second signing
  function there, and a field more to drop;
- the body's SHA-256 (the node reads the body whole, within the rule's bound, and checks it);
- the date, within `bramble-access`'s `SKEW` of the node's clock.

The node checks it with `bramble-access`'s own verification against the keys its app host gave it
(the same table the store interface uses), so it knows the app (`Who::App { bucket }`, the bucket
named as the app); takes each signature once (`Seen`, as for a store write), so a request seen on
the app segment cannot be sent again; and refuses before any rule is read, `403` with
`bramble-refused` in words: "a request out from an app must carry its replica's signature",
"this signature is not one this box made", "this signature was used before", "this signature's
date is too far from this box's clock". A replica of another box has no key here; the owner's
signature is refused here too (the owner does not ask out through a box). Then the request is held
to the rules with `Requester::App(name)`, and the signature's three fields (`authorization`,
`x-amz-date`, `x-amz-content-sha256`) of an app's request are dropped under every rule, and not
named in the line's `dropped=`. A device's fields stay as 0074 has them: an `authorization` a
device sends under a rule without a secret is the device's own (the code showed that dropping it
there would change what the meeting's rule and 0074's rules pass, for no gain); `host` is the
destination's, as for every request out. The destination never sees the
replica's key id or signature.

**What C1 will change.** An actor is what the fabric knows a device to be (the secrets ladder's
C1); the signature is what this step can prove without it, with what the box already holds.

## 3. A rule's wait and body, through three components

| where | today | with a rule's `wait` and `body` |
|---|---|---|
| the node's out side | an answer within 30 s of the request's end (`504`); a body of at most 64 KiB (`413` before it is read) | the exchange's deadline is the rule's wait; its body bound is the rule's; the meeting's rule and every rule without the fields keep 30 s and 64 KiB |
| the node to the edge | the request in absolute form, `bramble-secret` when a secret is named | and `bramble-wait: <ms>` when the rule's wait is not the default; the edge takes it out, as it takes out `bramble-secret` |
| the edge's read of a request | `bramble-http-wire`'s 64 KiB | the codec's request body bound for the edge's own read becomes 1 MiB (the most a rule may give): only the node reaches the edge (0074, 13) |
| the edge to its client | `wasi:http/client`, no request options | with a wait: request options with `first-byte-timeout` and `between-bytes-timeout` at the wait; a host whose binding refuses options (`not-supported`: the page's) keeps its own bound, and the edge goes on |
| `bramble-http-exports` (in `bramble-http-client` and `bramble-http-out`) | options refused (`not-supported`); the whole exchange within 40 s; a request body of at most 64 KiB | the two timeout setters accepted up to 600 s, the exchange's deadline `max(40 s, first byte + 10 s)`, so the node's `504` still comes first; the request body bound 1 MiB |
| the requester | `bramble-http-out` (system devices) unchanged | the script runtime's HTTP side waits for its node's answer for its own setting, `fetch-wait-ms` (default 610 s), longer than any rule's wait |

**Past the wait.** The node answers `504` (`bramble-refused: no answer within 300 s`), journals it,
and drops the edge's connection; the edge's request ends when its client's deadline passes. The
provider may still have done the work and may bill it: a wait is the box's bound, not a
cancellation the provider sees. Decision 0076 chooses the agent's `max_tokens` so that an answer
comes well inside its rule's wait, and says what the harness does with a `504`.

**Memory.** The node and the edge read a request and an answer whole, as today. Sixteen exchanges at
once (`MAX_AT_ONCE`) of a 1 MiB request and a 1 MiB answer is 32 MiB at the node at most; a rule
that names neither field keeps today's 1 MiB and 64 KiB per exchange.

**Streaming** an answer as it comes stays V2's: a wait long enough for a whole answer is the cheap
half, and a harness that reads the answer whole loses nothing by it.

## 4. An out miss: the script runtime asks for the script

In `spikes/script` (decision 0046's runtime; spike code, its package rules apply only to what it
puts outside `spikes/`):

1. **`wasi02`** answers the engine's `wasi:http/outgoing-handler.handle` instead of denying it. It
   holds the request it was given (method, URL, fields, and the body the engine writes to it,
   finished before the engine waits on the answer), and its `future-incoming-response` is ready once
   that body is finished (its pollable is not ready before; a `poll` with nothing else ready wakes
   the engine to write it):
   - if the HTTP side **provided an answer** for this run's first request out and the request is the
     one answered, byte for byte (method, URL, the fields the script set, the body), the future
     gives that answer: status, fields and body as a `wasi:io` stream;
   - if nothing was provided, it notes the request as the run's **out miss** and the future gives an
     error (`HTTP-request-denied`, a code with no words in WASI 0.2); the script's `fetch` throws,
     and whatever the run does after it is dropped, as after a store miss;
   - a second request out in a run that already missed one is refused the same way and not noted:
     one request a run;
   - a request that differs from the one answered is refused (`HTTP-request-denied`, "not the
     request this run was answered for") and noted as a **mismatch**: the HTTP side answers the
     visitor `500` and says so, and makes no request. A run that builds its request from a clock or
     a random number taken before it can therefore never spend twice.
2. **`http`**, after a run, reads the misses as today and the out miss beside them. It makes the out
   miss as one HTTP request in absolute form to `app.bramble.out`, signed with the replica's key
   (section 2), waits for it within `fetch-wait-ms`, gives the whole answer to `wasi02` for the
   next run (the node's refusal is an answer like any other: `403`, `429`, `504` with
   `bramble-refused`, which the script reads), and runs the handler again. A request's answers out
   accumulate: the second run's first request is answered, and its second, if it asks one, is its
   miss. At most 32 runs a request (8 today, when only store reads ended a run); a request that
   needs more is answered `500` ("more than 32 runs").
3. **A request's turn is held during a run, not during its reads or its request out.** Today one
   visitor's request holds the engine from its first run to its last write (0046, decision 4,
   because `wasi02` holds one request's reads). With a model call that is minutes. So `http` keeps
   each request's reads and answers out itself and, at the start of each run, hands `wasi02` the
   request's whole set (`reset`, then every `provide`); between runs the next request's run may
   take the engine. `overlapping_visitors_each_get_their_own_reads` keeps holding, with the turns
   now around runs.
4. **What it writes.** Every request out is one line of the replica's
   (`script-out method=<m> target=<scheme>://<host>:<port> status=<n> bytes=<in>/<out> ms=<n>`),
   never a path, a field or a body; the node's own line says the same and more.

**What the script's author is told** (the app place's `CLAUDE.md` text of 0046, one paragraph
more): `fetch` reaches what the box's owner allowed this app, through its node, and nothing else;
each request out ends the run and the next run gets the answer, so a handler that asks out must
do the same things up to that request every time it runs (no time, no random id before it), and
asks one request a run; the answer is read whole, so a request out takes as long as the slowest
answer.

## 5. What is checked, and where

**`bramble-out-rules`**: section 1's laws and vectors, natively and as wasm.

**The node's out side** (`components/bramble-node/src/forward/tests.rs`): no second listener and no
`app.bramble.out` fact without a rule that names an app; the second listener refuses a source off
this box's app subnet; an unsigned request, a signature by a key the box did
not make, one used twice and one dated outside the skew, each refused `403` in words before any
rule; a signed request held to `from=app:<name>`; the signature's fields never reach the edge; a
rule's wait (a `504` after it and not before), and its body bound (`413` past it, the request read
under it); the edge told `bramble-wait`.

**`bramble-http-edge`**: `bramble-wait` taken out and passed as request options; a client that
refuses options is used without them.

**`bramble-http-exports`**: the two setters taken up to 600 s and refused past it; the exchange's
deadline from them.

**On wasmnet, twice per seed, identical** (`scenarios/tests/one_key.rs`, not ignored):
`bramble-way-out-probe` gains a mode in which it runs as an app replica (its image declared to the
box as any app's, check-only, in no release) and signs its posts with its replica's key. Box 0 of
the meeting's run, with the stand-in provider of 0074's scenario:

- a rule `from=app:probe ... secret=provider ... cap=3 wait=120 body=256`: the probe's post is
  answered; the provider got the made-up key and none of the probe's credential or signature
  fields; the probe's request and answer hold no byte of the key;
- the stand-in answering after 65 s of the run's clock: answered (it would be `504` at 30 s), and
  under a second rule with `wait=60`, `504` with the reason;
- a body of 200 KiB answered, one of 300 KiB `413` and never sent;
- an unsigned post from the probe, a post signed by a made-up key, and the same signed post sent
  twice: each refused `403` in words, journalled, never reaching the provider;
- a second app's replica (a probe applied under another name) refused `403 not allowed`;
- the fourth post in the hour `429` with `retry-after`;
- on a box started with no rule that names an app (a run of its own, the probe its replica), the
  probe's connection to port 3128 of its node's LAN address refused, and no `app.bramble.out`
  among its facts;
- every line of 0074's scenario unchanged.

**The spike** (ignored, as every spike's): `app_script`'s four scenarios unchanged, and one more,
`a_script_asks_out`: a script whose handler posts to the stand-in provider through a rule
`from=app:asker`, uses the answer in its own, and is answered; the provider got the made-up key;
the script's request and every run's output hold no byte of it; a run that builds its request from
`Date.now()` before it is refused as a mismatch, with one request made in all; another visitor of
the same replica answered while the request out waits (5 s: a visitor's request, its runs and its
request out included, is answered within the layer 7 router's 10 s for an answer head, or `504`;
a model call belongs in a step, 0076, which no router waits on). `brambled`'s side for a script is decision
0076's rehearsal.

**`brambled`**: `--allow` takes version-2 fields and writes the version each needs; its refusals
name the field (its unit test of `--allow`). `bramble-box` carries rule texts as
it does; its vectors gain a version-2 rule.

## Not chosen

- **The node makes the request for the replica from a description** (the replica posts "please ask
  this" as data): a second encoding of an HTTP request, and the replica's request would no longer
  be a request the rules read as they read a device's.
- **A replica known by its address on the app segment**: an app's image brings its own netstack and
  can claim another replica's address (0074, 11).
- **A capability token per replica in place of the signature**: a new secret to hand out and keep,
  where the key 0052 gave every replica already proves the app to this box.
- **The out side on the app segment itself** (a listener at an app-segment address): the router
  would have to carry a second kind of traffic to the node; the LAN address is where replicas
  already reach their node.
- **One wait for every rule raised to minutes**: the meeting's rule and every device's would then
  hold an exchange for minutes on a dead host.
- **Streaming the answer through**: V2's; a wait for the whole answer is enough for a harness that
  reads it whole.
- **A request out kept by the runtime and given back after its replica restarts**: a model's answer
  would then be in the store; decision 0076 decides what a step that did not finish becomes.

## For the owner

1. **`out-rule 2`** as above: `from=app:<name>`, `wait` up to 600 s, `body` up to 1 MiB; a rule
   version 1 can say stays version 1.
2. **The replica proves its app by its key's signature**, taken once, at a second listener on the
   node's LAN address that only this box's app subnet reaches, opened only when a rule names an
   app. The signed `host` is the destination's origin, so no new field carries the scheme.
3. **The ceilings only the node's traffic meets rise to 1 MiB** (the edge's read, the client's
   body); every rule without the fields keeps 30 s and 64 KiB.
4. **The probe's app mode** (`bramble-way-out-probe`, check-only) carries the non-ignored check of
   the app requester, since the script runtime is a spike the tree's checks do not build.
5. **A script request's turn is held only while it runs**, so a visitor is not held behind
   another's model call. A change to 0046's decision 4, in the spike.
