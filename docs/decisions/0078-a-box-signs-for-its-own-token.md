# 0078. A box signs for its own token: the provider's Workload Identity Federation as a lease

Status: accepted by the owner, 2026-12-12 (its six points as recommended; its phase 2 is step 9
of the route to a first agent); written as a proposal for rung C6 of the secrets ladder (`PLAN.md`, "made for the
occasion"), brought forward for the first agent as C0 was brought forward for the key. Written with
a spike (`spikes/federation`) and before anything is built into the tree, so that its choices are
read first. Builds on 0074 (an out rule names a secret, the HTTP edge device puts it on from a disk
of its own, the node never holds it; its section 3 left a seam for "a token that expires"), 0075
(an app asks out; `out-rule 2`), 0076 (the kit, its section 8: a key or a sign-in's token) and 0064
(the owner's tool; key files readable by their owner only). Shares its seam, the **lease**, with
0079 (the sign-in device, written beside it). New words, in the glossary: **lease**, **lease kind**,
**lease text**, **federation key**.

## Context

The owner, 2026-12-12, preparing the first live run of the agent: "I thought we were doing some
kind of OAuth thing?", and when the kit gained a form that takes the token of the provider's `ant`
CLI sign-in: "Wait, we still depend on the CLI for this? Can we not just do the ceremony
ourselves?" Of the provider's four ways in (`PLAN.md`, read 2026-12-11), the one whose ceremony is
ours to do without another program's client identity is Workload Identity Federation: the workload
signs a short JWT with a key of its own and the provider answers with a token. A person's sign-in
needs an OAuth client, and the only ones are the CLI's own or a linked-billing app with a server
between the owner and the provider. The owner has since also chosen to keep the CLI's sign-in, run
as wasm in the fabric (0079); that is the other kind of the same seam, not a rival of this one.

What exists: a box's out rules are its start-up arguments (`brambled --allow`); a rule with
`secret=<name> header=<h>` makes the node ask its HTTP edge device (`bramble-http-edge`, a WASI 0.3
component, built for `wasm32-wasip2` with `wasip3` 0.8 and `wit-bindgen` 0.61.1) to put the value
of `<dir>/secrets/<name>` on, read from the edge's own disk at each request, through
`bramble_out_rules::Source`; the node drops the device's own credential fields; a cap counts
requests an hour. The edge holds nothing between requests.

## What was read (2026-12-12)

The provider's documentation, read through a fetching agent (no request was sent to the provider's
API or token endpoint): `platform.claude.com/docs/en/manage-claude/workload-identity-federation`,
`.../wif-reference`, `.../wif-admin-api`, `.../authentication`, `.../wif-providers/spiffe`,
`.../kubernetes`, `.../github-actions`, `docs/en/api/organization/federation/issuers`,
`.../federation/rules`, `docs/en/api/organization/service_accounts`, `docs/en/api/errors`,
`docs/en/api/overview`, and, for comparison, `.../oauth-apps/endpoints-and-parameters` (Claude
Platform OAuth). No page carries a date or a beta label; the index lists them without one. Where
this differs from `PLAN.md`'s reading of 2026-12-11, it is marked **(corrects the plan)**.

| what | the documentation | relied on |
|---|---|---|
| token request | `POST https://api.anthropic.com/v1/oauth/token`, **a JSON body** (`content-type: application/json`), RFC 7523's grant | yes |
| its fields | `grant_type` = `urn:ietf:params:oauth:grant-type:jwt-bearer`; `assertion` (the JWT); `federation_rule_id` (`fdrl_…`, required); `organization_id` (UUID, required); `service_account_id` (`svac_…`, optional: "the rule, not this field, determines which account"); `workspace_id` (`wrkspc_…`, required when the rule is enabled for more than one workspace). No scope parameter; no header but `content-type` stated | yes |
| JWT header | `kid` required, matching a key of the issuer's JWKS; `alg` one of ES256, ES384, ES512, RS256, RS384, RS512, PS256, PS384, PS512; HS* and `none` refused; `typ` not stated. EdDSA not listed | ES256, `kid` |
| JWT claims | `iss` equal to the issuer's `issuer_url` byte for byte; `sub` required; `iat` required, not in the future; `exp` required, in the future; `nbf` only in the leeway rule; at most 16 KiB | yes |
| `aud` | the reference does not state it; a rule's `match.audience` overrides "Anthropic's expected audience for the issuer", value not given there; the SPIFFE, Kubernetes and GitHub Actions guides configure `https://api.anthropic.com` ("always", says the SPIFFE page) | `https://api.anthropic.com` (inferred from the guides) |
| leeway and lifetime | 30 s on `exp`, `nbf`, `iat`; `exp - iat` at most the issuer's `max_jwt_lifetime_seconds` (default 3,600, 1 to 176,400) | yes |
| `jti` | optional; one with a `jti` "can be exchanged only once for each issuer" when the issuer's `check_jti` (default true); the window is not stated | yes, always sent |
| answer | RFC 6749's: `access_token` (`sk-ant-oat01-…`), `token_type` `Bearer`, `expires_in`, `scope` | yes |
| errors | the API's shape, `{"type":"error","error":{"type":…,"message":…},"request_id":…}`; 400 `invalid_request_error` for a malformed request; **every denied assertion the same 401 `authentication_error` "Authentication failed"**, its reason only in the Console's authentication history (`jti_reused`, `match_subject_prefix`, `workspace_id_required`, …); a 401 with no history line usually an unknown rule id. 429 `rate_limit_error`, `retry-after` when given. The endpoint's own rate limit: not stated | yes |
| token lifetime | "the lesser of the rule's `token_lifetime_seconds` (default 3,600, 60 to 86,400) and twice the remaining lifetime of the JWT", never below 60 s. The Console's wizard prefills 600 and the scope `workspace:developer`. The SDKs renew at 120 s before the end (30 s mandatory) | yes **(corrects the plan: "never much longer than the JWT" is twice its remaining life, so a JWT good for a minute gives a token of at most two)** |
| use | `Authorization: Bearer <token>`, with `anthropic-version`; not `x-api-key` | yes |
| issuer | `name`, `issuer_url`, `jwks` one of `discovery` (`.well-known`), `explicit_url`, `inline` (`{"type":"inline","keys":[…]}`, the `keys` array, at least one, no fetch: "for issuers that are not reachable from the public internet"); an update "replaces the entire JWKS configuration"; inline keys are never refreshed, and stale ones "remain trusted indefinitely"; the public-host rule (https, port 443, public DNS, no IP literal) is stated for URLs the provider fetches | inline |
| JWK fields | not stated on the issuer page (`map[unknown]`); the one example (Kubernetes) has `kty`, `kid`, `n`, `e` | `kty`, `crv`, `x`, `y`, `kid`, `alg`, `use` |
| limits | issuers per organisation, keys per issuer, rules: not stated | — |
| rule | `match`: `subject_prefix` (exact, or a prefix ending in `*`), `claims`, `condition` (CEL), `audience`; at least one of the first three, not `*` alone; target a service account; enabled per workspace; `oauth_scope`: `workspace:developer` ("same access as a workspace API key"), `workspace:inference`, `workspace:manage_tunnels`, `org:admin`, a ceiling intersected with the account's role; no enable flag: archived ("tokens already minted before archive remain valid until they expire") or removed from a workspace | yes |
| service account | a non-human identity of the organisation, role `developer` or `admin`, an implicit member of the default workspace | yes |
| Admin API | issuers, rules and service accounts can be made and changed through it, with **an OAuth token of scope `org:admin`, not an Admin API key** (from `ant auth login --scope org:admin`, or a federation rule of that scope, which only the Console makes); an OAuth caller may only touch rules of `workspace:developer` or `workspace:inference`. (Two examples on those pages send an API key, against their own text.) | not used |
| a browser | the token endpoint's CORS: not stated. The API: "call the Claude API from your own back end"; a browser's request needs `anthropic-dangerous-direct-browser-access: true` | — |

## The answer in brief

- **A lease** is a credential made for the occasion with a short life. An out rule names one in
  place of a secret (`lease=<name> header=authorization`, in `out-rule 3`); the node treats it as a
  secret (drops the device's credential fields, counts the cap, never holds the value) and asks its
  edge with `bramble-lease: <name> <header>`; the edge asks the **lease source** of the lease's
  **kind** for the current value and puts it on. One interface, more than one kind behind it:
  **federation** (this record: the edge signs and exchanges for itself) and the **sign-in device**
  (0079: the edge asks a device on the fabric).
- **Each box signs for itself** with a **federation key**, ECDSA P-256 (ES256), made by the owner's
  tool and written into the box's directory as a **lease text** on the edge's own disk
  (`<dir>/leases/<name>`, `0600` in `0700`), never printed. No box signs or mints for another; no
  token crosses the mesh.
- **One issuer per mesh, one key per box.** The owner registers, once, in the Console: an issuer
  with its keys inline, a service account, a rule (`subject_prefix` `bramble-box:*`, the agent's
  workspace, scope `workspace:inference`, 10 minutes). A box added is its public key added to the
  issuer's keys; a box removed is its key left out. `brambled ctl <dir> lease <name> show` prints a
  box's issuer, subject and JWK; `brambled ctl jwks <dir>…` the `keys` array for the Console.
- **The edge exchanges** over its own `wasi:http/client`, `POST` to the lease's token URL only,
  keeps the token in memory only, renews it two minutes before its end and after a `401`, backs
  off 30 s doubling to 15 minutes after a refusal, and names a wrong clock from the answer's `date`.
- **Shown by the spike**: the JWT, its JWK and key id made in a WASI 0.3 component built as the edge
  is, the same bytes as natively, checked against RFC 6979's and RFC 7515's vectors; the exchange,
  the use, the end, the renewal and a replay refused, against a stand-in that checks what the
  documentation says. **Not shown**: that the real provider takes it (only the owner's live run
  can), a browser's reach to the token endpoint.

## 1. The seam: a lease, and its kinds

0074's seam was one call, `Source::credential(name, field, now) -> value and until | refusal`,
answered from a file at each request. A lease needs more: its value is made by a request of its
own (to the provider, or to a device), lives minutes, is renewed, and its source must remember
between requests. So the seam grows, in `bramble-out-rules`, into a sans-IO machine per lease that
the edge's glue drives, the same loop for every kind:

As built (step 9's first slice, 2026-12-12; `crates/bramble-out-rules/src/lease.rs`):

```rust
/// What one lease gives for a request: the field it fills, its whole value, when it ends.
pub struct Leased { pub header: String, pub value: Vec<u8>, pub until_ms: u64 }

/// A request a lease needs made: to the world through the edge's `wasi:http/client` (an `https:`
/// URL: federation's token endpoint), or to a device on the box's system segment over the edge's
/// TCP (an `http:` URL to that device's address: 0079's sign-in device). The edge makes it as
/// given, waiting at most `wait_ms` (60 s at most) and reading at most 64 KiB of its answer.
pub struct Ask { pub to: AskTo, pub method: String, pub url: String,
                 pub fields: Vec<(String, Vec<u8>)>, pub body: Vec<u8>, pub wait_ms: u64 }
#[non_exhaustive] pub enum AskTo { World, Device(core::net::Ipv4Addr) }

/// An ask's answer, read whole.
pub struct Answered<'a> { pub status: u16, pub fields: &'a [(String, Vec<u8>)], pub body: &'a [u8] }

/// Why a lease has no value, in the edge's word (`no-lease`, `lease-refused`, `lease-unanswered`),
/// the kind's words, and until when (told to the device as `retry-after`).
pub struct LeaseRefusal { pub why: EdgeRefusal, pub words: String, pub until_ms: Option<u64> }

#[non_exhaustive]
pub enum Step {
    /// Put the value on; with `renew`, also make that request meanwhile.
    Use { leased: Leased, renew: Option<Ask> },
    /// Make this request first, then step again.
    Ask(Ask),
    /// Another request's ask is outstanding: step again once it is answered, or at `until_ms`.
    Pending { until_ms: u64 },
    /// No value now.
    Refused(LeaseRefusal),
}

/// One kind of lease (federation, a sign-in device, ...), sans-IO: the caller supplies the time,
/// random bytes and the answers.
pub trait LeaseKind {
    /// The host and port its value may go to: the edge refuses any other (`not-for-host`).
    fn for_host(&self) -> (&str, u16);
    fn step(&mut self, now_ms: u64, random: [u8; 16]) -> Step;
    /// The answer to the last `Ask`, or `None` for no answer.
    fn answered(&mut self, now_ms: u64, answer: Option<&Answered<'_>>);
    /// The server refused `value` (`401`): drop it if it is the one held (a renewal answered
    /// meanwhile is kept), so the next step asks again.
    fn refused_at_use(&mut self, now_ms: u64, value: &[u8]);
}
```

`refused_at_use` names the value refused (the second slice, 2026-12-12): a request goes out with a
value while its renewal is asked beside it, and an API call takes seconds where an exchange takes
milliseconds, so the renewal's value is often held before the request's `401` comes back. A kind
told only "refused" would drop the newer value, and federation's, finding it under a minute old,
would back off and refuse the resend. Told which, it keeps the newer one and the edge sends the
request again with it. The edge lends the value it put on; the kind compares and keeps nothing of
it.

The proposal's one `Wait { until_ms, words }` is two steps as built: `Pending`, which the edge
waits out (another request's ask is outstanding, and its answer will serve this one too), and
`Refused`, which it answers at once with the kind's words and `retry-after`. The host check is the
kind's `for_host`, so that every kind names where its value may go and the edge, not each kind,
refuses the rest.

A **lease text** (the file) names its kind on its first line, `bramble-lease 1 <kind>`, then the
kind's settings, `key=value`, one a line, in the kind's fixed order, each once: canonical, as every
text of the tree (`LeaseText`; vectors in `tests/vectors/lease.txt`). The text's grammar is the
seam's: a kind and a key are named as a secret is, a value is printable ASCII with no space, at most
16 settings and 16 KiB. Which keys a kind reads, and in which order, is the kind's. The edge reads
the text at each request, as 0074 reads a secret (a small file); while it is unchanged the lease
machine and its value stay in memory; a changed text starts a new machine (an answer to the old
one's ask goes nowhere), and a removed one drops the value at once (`no-lease`). A text whose kind
the edge does not make, or whose settings its kind refuses, is `lease-unreadable`, in words that
say which. Kinds: `federation` (here) and `sign-in` (0079). The words both records use: **lease**,
**lease kind**, **lease text**, **lease source** for the edge's table of machines (`Leases`, in
`bramble-http-edge`).

**Which record owns what.** This record owns the seam, for every kind: `out-rule 3` and its
conditions, the node's `bramble-lease` field and its line, the lease text's first line, grammar and
place (the edge's disk `leases`), the `LeaseKind` machine and its steps, the edge's words, and what
the edge does for every kind (the host check, the value in place of the device's field, an echo
withheld, one resend after a `401`, an ask made only as the kind gives it). Each kind's record owns
its settings, its asks and when it renews: federation here (sections 2 to 4), the sign-in device in
0079 (its section 4), and 0079 owns the tunnel rule (`out-rule 4`).

**The rule.** `out-rule 3` is `out-rule 2` with one field added: `lease=<name>` (a secret's name
rules: `a`-`z` first, `a`-`z`, `0`-`9`, `-`, at most 32), in a secret's place, so a rule has a
secret, a lease, or neither. A lease is held to a secret's conditions: `https`, `methods`, `header`,
`cap`, no WebSocket. A rule with a lease is always written `out-rule 3`, whatever its `from`:

```text
out-rule 3 from=app:agent to=https://api.anthropic.com/v1/messages methods=POST lease=anthropic header=authorization cap=60 wait=300 body=256
```

`brambled --allow` puts the version before the fields as today, so the owner never types one.
Vectors beside 0074's and 0075's: each valid version-3 line; refused: a rule with both `secret` and
`lease`, a lease on `http`, a lease without `cap`, a version-1 or -2 rule written as 3, `lease=`
with a bad name. Laws: every version's round trip, one encoding per value across the three.

**The node** changes in three places: it reads `lease=`, sends `bramble-lease: <name> <header>`
(and never `bramble-secret`) to its edge, and its line says `lease=anthropic` where it says
`secret=`. It never sees a token or a token request. `bramble-*` fields from a device are dropped
as before, so no device plants `bramble-lease`. A WebSocket under a lease's rule is refused ("a
lease goes on requests only"), as under a secret's.

**The edge's words**, beside 0074's, each an answer with `bramble-edge: <word>`; for a lease, the
kind's words in `bramble-edge-words` beside it and, while a lease waits, `retry-after`. The node
answers the device with `bramble-refused`: the kind's words when the edge gives them (printable
ASCII, at most 200 bytes), else the word's own; and the edge's `retry-after` when it is a number.

| word | status | the word's own words (the kind's may replace them) |
|---|---|---|
| `no-lease` | 403 | "this box holds no lease anthropic" |
| `lease-unreadable` | 403 | "the lease anthropic cannot be read: write it again with brambled ctl <dir> lease anthropic"; the edge's words say why, e.g. "... a lease of kind federation is not one this box makes" |
| `lease-refused` | 403 | "the lease anthropic has no value to give"; the kind's, e.g. "the provider refused this box's assertion: its key, the issuer, the rule or the clock; the Console's authentication history says which", or "... this box's clock is 95 s ahead of the provider's; set it right" |
| `lease-unanswered` | 502 | "whoever gives the lease anthropic did not answer"; the kind's, e.g. "the provider's token endpoint did not answer" |
| `not-for-host` | 403 | "the lease anthropic is not for this host" |

A kind that gives a value for another field than the rule's is `not-for-field`; one past its end,
one that cannot go in a field, or an ask the edge does not make (a world URL that is not `https:`,
a device URL that is not that device's address), `lease-refused`: the edge makes nothing a kind
gives it unchecked.

## 2. Who signs, and with what

**Each box, with a key of its own: ECDSA over P-256 with SHA-256 (ES256).** The provider takes RSA
and ECDSA and not Ed25519, so a node's key cannot sign. P-256 is in the tree's lock already: p256
0.14 with `ecdsa` 0.17 and `rfc6979` 0.6, brought by `rustls-rustcrypto` (`bramble-http-client`'s
TLS), by str0m's crypto and by `dimpl`. Using it adds no crate to the lock. The edge does not link
it today (it imports `wasi:http/client`; TLS is the client's), so the edge gains p256, `ecdsa`,
`sha2` and their few dependencies: the spike's whole component, the standard library and the JWT
code with them, is 159 KB stripped, an upper bound on what the edge's image grows by. `brambled`
gains them natively for the tool's `new` and `show`. Signing uses RFC 6979's deterministic nonce:
no randomness in signing, the same bytes on every host; the random bytes are the key's (drawn once
by the tool) and each `jti`'s (16 from `wasi:random`).

**New crate** (phase 2): `bramble-federation`, sans-IO, `no_std` with `alloc`: the lease text of
kind `federation`, the key, its JWK and key id (RFC 7638's thumbprint), the assertion, the token
request's body, the answer read, and the `LeaseKind` machine; vectors and laws, run as wasm too. The
spike's `assert` crate is its draft.

**Where the key lies: the edge's own disk, beside `secrets/`.** `<dir>/leases/<name>`, a disk
`leases` that `brambled` serves to the edge alone (as `secrets` and the meeting's disk), `0600` in a
`0700` directory on Unix, refused at start if looser, as 0074's secrets. The node cannot open it. In
the edge's memory: the key, from the read at a request, and the token, for its life; in no journal,
line, argument, environment, store object, map entry or state file.

**Made by whom, and when: the owner's tool, before the box first asks.**
`brambled ctl <dir> lease <name> new federation --issuer <url> [--subject <s>]` draws 32 bytes from
the operating system (`getrandom`, which `brambled` has), drawing again in the one case in 2^32 that
is not a P-256 key, and writes the text; the subject defaults to `bramble-box:<key id>`, so the
Console's history names the box by its key. It prints what `show` prints. The rule's ids are set
once they exist: `brambled ctl <dir> lease <name> set organization=<uuid> rule=<fdrl_…>
[account=<svac_…>] [workspace=<wrkspc_…>]`, which keeps the key. `show` prints the issuer, the
subject, the key id and the JWK, never the private key; `--remove` deletes the file. Not made by the
edge at its first start: the owner must upload the public key before the first exchange, perhaps
before the box ever runs, and a key made inside the box would need the box started and a way to
read its public half out.

The text:

```text
bramble-lease 1 federation
issuer=https://bramble.invalid/owner/0123456789abcdef
subject=bramble-box:OEurnbzOGbRad4qOD9lNK8VYMQGvg5cmLnVKeydAqL4
organization=00000000-0000-4000-8000-000000000000
rule=fdrl_...
account=svac_...
key=<base64url of the 32-byte private scalar>
```

(`account`, `workspace` and `token-url` only when given; `token-url` only when it is not
`https://api.anthropic.com/v1/oauth/token`, as a stand-in's in a check.)

**A copy of the box's directory** carries the key: a box started from the copy, anywhere, mints
tokens until the owner leaves that public key out of the issuer's keys (or archives the rule), and
each token it got lives on to its end, ten minutes at most with the proposed rule. Compared:

| copied | lets the copy | until |
|---|---|---|
| an API key (C0) | spend as the key | the key is deleted in the Console; it never expires; deleting it stops every box that shares it |
| a sign-in's token (0076 §8) | spend as the person's sign-in, in its workspace | the token ends (and its refresh, where one is copied) |
| a federation key (here) | mint tokens for the service account | its public key is left out of the issuer; the other boxes go on, each with its own key |

**Windows** does not check the file's permissions, as for 0074's secrets; the README says to keep a
box's directory in the user's own profile there, and says it plainly.

## 3. One issuer per mesh, a key per box

No node is special (the owner's rule): each box signs for itself, holds only its own key, and asks
for its own token; none mints for another and no token is carried. Whether the boxes share an
issuer is only how the owner registers them:

- **One issuer for the mesh, chosen.** One `issuer_url` (below), `jwks` `inline` with every box's
  public key, `check_jti` on, `max_jwt_lifetime_seconds` left at 3,600; one service account; one
  rule, `subject_prefix` `bramble-box:*`, enabled for the agent's workspace alone, `oauth_scope`
  `workspace:inference` (the narrowest documented; that it covers `/v1/messages` is the live run's
  to confirm, else `workspace:developer`), `token_lifetime_seconds` 600. A box added: its JWK put
  in the keys (the update replaces the whole array, so the tool prints the whole array). A box
  removed: the array without it.
- **An issuer per box, not chosen**: a rule names one issuer, so it would be an issuer and a rule
  per box, three Console forms where one key is enough, for nothing a key per box does not give.

**The issuer string** is never fetched for an inline issuer, so nothing needs serving there. It must
be an `https` URL (the documentation's validation message says `issuer_url: url must use https
scheme`); whether the Console also asks it to be a public name is not stated. Proposed: a URL under
a name the owner holds, with the mesh's owner key id in its path; `https://bramble.invalid/owner/<id>`
when the owner gives none, to be confirmed on the live run (the owner's question 2).

**The Admin API** could replace the Console's forms (issuer keys, rule, account), but only with an
OAuth token of scope `org:admin`, which comes from a person's `ant auth login --scope org:admin` or a
federation rule of that scope. A box never holds either: an organisation's admin credential on a box
would let anything that reaches the box rewrite who may federate. So: **the Console, by hand**; an
owner's workstation tool that updates the keys through the Admin API with the owner's own
`org:admin` sign-in is possible later and not proposed here.

## 4. The exchange, at the edge

**Who makes it**: the edge, through its own `wasi:http/client` (in `brambled`, `bramble-http-client`
over the host's sockets, so only where `--way-out` lets it out; in the scenarios, `bramble-http-out`
to a stand-in). Not through the node's rules: the node never sees the assertion or the token. The
**lease's own fixed rule** in its place: the edge makes, for a lease, only `POST` to that lease's
token URL, which must be `https`, with `content-type: application/json` and the request body the
kind makes (nothing a device sent: no field, no byte of its body), a 30 s wait, an answer read up to
64 KiB, no redirect followed (the client follows none), and the answer never passed to the node. The
token is put on a request only to the host of the token URL (`not-for-host` otherwise): a rule
naming another host for this lease is the owner's mistake, and the edge does not spend a provider's
token on it.

**The assertion**: header `{"alg":"ES256","kid":<key id>,"typ":"JWT"}`; claims, in this order, `iss`
(the issuer), `sub` (the subject), `aud` `https://api.anthropic.com`, `iat` (the box's wall clock,
seconds), `exp` = `iat` + 600, `jti` (base64url of 16 random bytes). Six hundred seconds, not the
plan's one minute: a token lives at most twice the assertion's remaining life, so a 60 s assertion
would cap every token at two minutes; 600 lets the rule's 10 minutes through (and up to 20), within
the issuer's bound. The body: `grant_type`, `assertion`, `federation_rule_id`, `organization_id`,
and `service_account_id` and `workspace_id` when the text has them.

**The machine** (the spike's `Lease`; its laws in `assert/tests/lease.rs`):

- no token: ask; one exchange outstanding at most; others wait for it (30 s, then it is taken as
  unanswered);
- a token is put on until 10 s before its end; from two minutes before its end (or half its life,
  if shorter) it is still put on and one renewal is asked meanwhile;
- an answer that is not a token (a refusal, a `200` without one, none at all) starts a back-off:
  30 s, doubling to 15 minutes, or the answer's `retry-after` if longer; meanwhile a request with a
  live token is served and one without is refused `lease-refused` or `lease-unanswered` with
  `retry-after`; one token got ends the back-off. A box misconfigured for an hour asks 8
  times (the spike's `a_misconfigured_box_backs_off`), then 4 an hour;
- the API answers `401` to a request carrying the token: the token is dropped, a new one asked at
  once (after a back-off if the dropped one was under a minute old, so a provider that refuses what
  it just gave is not asked in a loop), and that one request sent again, once, with the new token
  (its body is held whole already; a `401` was not served);
- the bound on exchanges: on success, two per token life at most (with 10-minute tokens, about 6 an
  hour); on failure, the back-off. The node's cap does not count them: they are not requests of a
  rule's requester.

**Clocks.** The box's wall clock is in the assertion (`brambled` sets the edge's clock from the
machine's at start). The provider allows 30 s: a box whose clock is ahead by more is refused (`iat`
in the future); one behind by up to about ten minutes is taken, with shorter tokens; one further
behind is refused (`exp` past). The provider's `401` does not say which; the answer's `date` does:
when it differs from the box's clock by more than 30 s, the words say so, "this box's clock is 95 s
ahead of the provider's; set it right" (the spike's `clock_named`).

**Lines.** The edge journals `edge-lease name=<n> exchanged expires-in=<s>` and `edge-lease
name=<n> refused status=<s> kind=<error.type> skew=<s> wait=<s>`, each with the box's wall clock and,
when the answer had one, the provider's `date`; never a token, an assertion, a key or a body.

**C8's ledger**: unchanged. A lease's requests are counted where a secret's are.

## 5. A tab

A tab's edge keeps no secrets (0074) and keeps no leases: its page declares no `leases` disk, and a
rule naming a lease given to a tab's node is answered `no-lease`. Could a tab federate? It could sign
(WebCrypto's ECDSA P-256 with SHA-256 gives `r || s`, what ES256 wants, from a non-extractable key),
but two things stand in the way, and the spike shows neither: whether the token endpoint answers a
page at all (CORS: not stated; the documentation tells callers to use a back end, and asks a
browser's API requests for `anthropic-dangerous-direct-browser-access: true`); and that each tab's
public key would have to be registered at the provider, while tabs come and go (a key derived from
the owner secret would let every tab of the owner share one, and would make the owner secret a
provider credential, which a box, holding no owner secret, could not share). So **a tab stays
without a provider credential**, and asks through a box: a tab's request out carried to a box's way
out, a later rung. **C11** ("Sign in with Claude" on the page) needs a signer as well: its OAuth
app's every call to the authorisation server carries a JWT from an identity provider the app
registers, and a box's federation key and `bramble-federation` are such a signer; C11 adds the
OAuth app, a person's consent, and refresh tokens used once.

## 6. What the owner does, start to finish

As the kit would print it (phase 2: `spikes/seed/host/`, `CONSOLE.md`), `AGENT_CREDENTIAL=federation`,
no credential typed or piped at all:

1. `agent-up.sh keys <dir>`: the three boxes' leases made (`ctl … lease anthropic new federation
   --issuer <url>`), and printed: the issuer, the subject prefix `bramble-box:*`, and the `keys`
   array of the three JWKs (`brambled ctl jwks`).
2. In the Console, once: a workspace for the agent with a spend limit (as 0076 §8); a service
   account; an issuer, keys inline, the array pasted; a rule for that account, subject prefix
   `bramble-box:*`, the agent's workspace, scope `workspace:inference`, 600 s. Note the
   organisation id and the rule id.
3. `AGENT_CREDENTIAL=federation ANTHROPIC_ORGANIZATION=<uuid> FEDERATION_RULE=<fdrl_…>
   agent-up.sh live <archive> <runner.wasm> <dir>`: the ids set in each lease (`ctl … lease
   anthropic set …`, nothing secret), the boxes started with the rule `lease=anthropic
   header=authorization`, and the agent run. Tokens are renewed by the boxes; nothing is typed.

**Taking it back**: one box: its JWK left out of the issuer's keys in the Console (`brambled ctl
jwks` with the remaining directories prints the array), and `ctl … lease anthropic --remove` on it;
all boxes: the rule archived. Tokens already given end within their life, ten minutes. The
workspace archived ends everything.

## 7. What is not promised

- **A member box can mint what it can use**: any program that can make its box's edge exchange, or
  read the box's directory, gets a token; the rule and the out rule are what bound where it goes.
- **The provider's rule is the bound on what a token may do**: its scope, intersected with the
  service account's role, in the rule's workspace. A token with `workspace:developer` can do what a
  workspace's API key can; the out rule lets it reach `/v1/messages` alone, and the app never sees
  it.
- **The workspace's spend limit stays the real ceiling**, as 0076 §8 says; the cap and C8's meter are
  the mesh's own.
- **A copy of the directory** mints until its key is left out (section 2).
- **The real provider's acceptance** of this assertion, of the issuer string and of the scope: only
  the owner's live run shows it.

## 8. What the spike shows, and what it does not

`spikes/federation` (its checks in its README; numbers from 2026-12-12 on the Windows host):

- **ES256 in a component of the edge's kind**: `signer`, built for `wasm32-wasip2` with `wasip3`
  0.8 and `wit-bindgen` 0.61.1, exports `wasi:cli/run@0.3.0` and imports 0.3's `environment`,
  `stdout` and `random` (and the standard library's 0.2 imports, as the tree's components do); run
  by wasmtime 50.0.1 with `-W component-model-async=y -S p3=y`, it prints the vector's JWK and
  assertion byte for byte as the native build does, and two assertions with a `jti` from the host's
  random, both exchanged once and the first refused when sent again. It is a command, not
  `wasmnet:app/app`'s world: the world differs, the toolchain, pins and the code linked do not.
- **Vectors**: RFC 6979, A.2.5, both P-256/SHA-256 signatures exactly (the signing call the assertion
  makes), and the key's public point as the JWK writes it; RFC 7515, A.3: its private key gives its
  public key, its JWS verifies under the stand-in's verifier and fails with one character changed;
  the spike's own vector (a made-up key, claims and `jti`) the same natively, as wasm under the test
  runner, and inside the component. The verifier is the verifying half of the same crates, which is
  acceptable for a stand-in and said; RFC 7515's vector is the independent producer.
- **The exchange**: the stand-in checks an assertion as the documentation says (issuer, `kid`,
  algorithm, signature, `iat`/`exp` with 30 s, the issuer's bound, `aud`, subject prefix, `jti`
  once, workspace, service account, an archived rule), answers every denial `401
  authentication_error` "Authentication failed" with the reason in its history, a malformed request
  `400 invalid_request_error`, an unknown rule `401` with no history line, and mints tokens of
  min(rule, 2 x remaining) and at least 60 s. Driven: sign, exchange, use, renew before the end, the
  first token ended and the second serving, a token ended unused and refused, exchanged again, a
  replay refused; a box added and removed by replacing the keys, a token minted before its removal
  good to its end; the rule archived; a box with an unknown key and a clock 95 s ahead backing off
  to 8 asks in an hour, its words naming the clock.
- Laws (proptest): an assertion always verifies and is the same when made again, one bit changed
  does not; base64url round trips and one text per value; the JSON reader never panics; the lease
  never puts a token on past its end less the margin, never has two exchanges outstanding, and never
  asks within 30 s of a refusal.
- **Not shown**: the real provider (no request was made to it, by any means); the Console's
  acceptance of the issuer string, the inline JWK's members and the scope; a browser's reach to the
  token endpoint; the edge's glue (phase 2), the wasmnet scenario and `brambled`'s check.

## As built (step 9, 2026-12-12)

The seam is section 1's. The first kind:

- **`bramble-federation`** (`no_std`, sans-IO): the federation key (`Key`, its JWK and key id,
  `jwks` for the issuer's `keys`), the assertion, the token request and answer, `Settings` and their
  lease text, and `Federation`, the machine of section 4 behind `LeaseKind`. Its settings in the
  text, in this order: `issuer`, `subject`, `organization`, `rule`, `account`, `workspace`,
  `token-url` (written only when not the provider's; the provider's written out is refused, so a
  lease has one text), `key` (base64url of the scalar). Vectors: the spike's assertion, JWK, lease
  text and token request; laws: an assertion verifies, a text round trips, any bytes never panic,
  the machine's laws, and a renewal answered before a refusal kept.
- **The edge** makes the kind `federation` (`kinds()`); any other is `lease-unreadable` in words.
  Its lines are the seam's, not section 4's proposal: `edge-lease name=<n>` with `ask-status=<s>`,
  `ask-failed=<why>`, `refused=<word>` or `refused-at-use=401`; the skew and the provider's words go
  to the device, in the kind's words, and never a token, an assertion or a body to a line.
- **`brambled`**: the disk `leases` served to the edge device alone (`bramble-box` declares it beside
  `secrets`; the node cannot open it); `brambled ctl <dir> lease <name> new federation --issuer <url>
  [--subject <s>]` (the subject `bramble-box:<key id>` if not given; a lease is never overwritten),
  `set key=value...` (an empty value unsets; `token-url=` empty is the provider's), `show` (no
  private key) and `--remove`; `brambled ctl jwks <dir>...` (one array, each key once); a lease
  others can read refused at start, naming `chmod 600`, as a secret is.
- **`bramble-provider-standin`**: the token endpoint of section 8's stand-in, in the tree for the
  checks: `px` in the scenarios (its settings `app.bramble-meeting-probe.federation-*`), the TLS
  responder of `brambled`'s check, and the rehearsal's mock.

**The checks** (no request to the provider by any; a made-up key in each):

- `--test federation` on wasmnet, twice per seed, identical: a device's request and an app's
  answered with a token the stand-in gave for the box's own assertion, the device's own
  `authorization` dropped; renewed before its end; every token revoked and the next request
  answered by one resend with a new token; an echo withheld; a rule for another host refused
  `not-for-host`; a wrong audience and an assertion expired by a clock 700 s behind refused in the
  kind's words (`denial=Audience`, `denial=Expired` at the stand-in); and the race above, a `401`
  held 3 s by the stand-in while the renewal is answered, the request sent again with the new token
  and no third asked. No byte of the key, a token or an assertion on the device's or the node's
  links or in a line.
- `brambled`'s `tests/lease.rs`: the owner's tool end to end and a TLS responder on the loopback
  address standing for the token endpoint and the API: a token asked and put on, used again, every
  token revoked and the next post sent once more, the lease removed and refused in words; the
  tool's refusals; no eight characters of the key or a token in a line or a file but the lease's.
- The kit (`spikes/seed/host`), its third credential form, `AGENT_CREDENTIAL=federation`
  (section 6 as built): `agent-up.sh keys <archive> <dir>` makes the owner key and the three leases
  and prints the issuer, the subject prefix and the keys; `agent-up.sh rehearse|live` with
  `ANTHROPIC_ORGANIZATION` and `FEDERATION_RULE` goes on in that directory, sets the ids, and
  starts the boxes with `lease=anthropic header=authorization`. The rehearsal's mock answers the
  token endpoint by the stand-in (`seed-mock-tls --credential federation`), tokens of three
  minutes, and revokes every token once before the greeting; the search covers each box's key and
  the tokens. `CONSOLE.md` gives the Console's steps. On the Windows host, against the release
  packed for `x86_64-pc-windows-msvc` from this branch: passed in 258 s (the keys made in 1.6 s,
  the agent up in 13.8 s, the six tasks in 62 s); the mock gave 4 tokens for the boxes' assertions
  and refused none; after the revocation, two requests carried a revoked token (the greeting's,
  and later the first of another box), each refused 401 and sent again by its box with a new
  token, the conversation hearing of neither; no eight characters of a box's key, a token or the
  owner's key in any of the 930 files the run wrote but the leases. The key and the `token` forms
  passed on the same archive, as before (198 s and 208 s).

**Not shown**: the real provider's acceptance of the issuer URL, the inline keys and the scope; only
the owner's live run shows them.

## Not chosen

- **The CLI's sign-in as the only way**: not rejected; it is the other lease kind, the sign-in
  device, in its own record (0079), the CLI run as wasm in the fabric. The kit's `token` form (0076
  §8: a token from `ant` on the owner's machine piped to `ctl secret`) stays as a stopgap until a
  lease replaces it.
- **Posing as the CLI's OAuth client in our own code**: another program's client identity; no.
- **A linked-billing OAuth app** (Claude Platform OAuth): it puts a server of ours and our
  organisation between every owner and the provider (`PLAN.md`), and it needs a signer anyway (C11).
- **One mesh key that signs for every box**: a private key carried between boxes (C2 is not built),
  one box removed means a new key everywhere, and a copy of any box carries every box's identity.
- **The node signs**: it would hold the key for its whole life beside its journal and links, and the
  node's composition would gain a credential path every host has (0074 §4's reasons).
- **A token carried between boxes**: a bearer token in the clear on links that are not encrypted
  (R5); each box mints its own for the price of one exchange.
- **`secret=` with the file deciding its kind**: no node change at all, but a reader of the rule or
  the node's line could not tell a stored value from a made one, and a secret's semantics (read at
  each request, nothing kept) would quietly change.
- **The lease's settings in the rule** (`lease=… org=… rule=…`): rules are start arguments and lines;
  the settings belong with the key they go with, in one file per lease, set by `ctl`.
- **An issuer the provider fetches** (`discovery` or `explicit_url`, a JWKS served by a site of the
  owner's or the signaller's worker): no upload per box, but a public site then decides who may
  federate, and a mesh would depend on it; possible later.
- **A JWT good for a minute** (the plan's wording): tokens of two minutes at most; section 4.
- **The key made by the edge at first start**: section 2.
- **A tab that federates**: section 5.

## For the owner

Answered by the owner on 2026-12-12, each as recommended ("Sure"), with "Just build both" of
this record and 0079, and of the live run "Let's do it with one of the new sign-ins".

1. **The seam as a lease, `out-rule 3`'s `lease=`, kinds behind one interface** (section 1),
   shared with 0079. Recommended: yes.
2. **The issuer string** (section 3): a URL under a name the owner holds, with the owner key id in
   its path, or `https://bramble.invalid/owner/<id>` if the Console takes it. Recommended: the
   latter as the kit's default, the owner's own as soon as the Console refuses it.
3. **The rule's scope**: `workspace:inference`, falling back to `workspace:developer` if the live run
   shows inference does not reach `/v1/messages`. Recommended: try inference first.
4. **The Console by hand**, no Admin API (section 3). Recommended: yes, for now.
5. **Retry once after a `401`** with a fresh token (section 4): a model request sent twice if the
   provider refused the first token. Recommended: yes; a `401` is not served.
6. **The edge refuses to put a lease's token on another host than its token URL's** (section 4).
   Recommended: yes.
