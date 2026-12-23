# Secrets under the model

Status: settled. How secrets are kept, used, read and handed over, said entirely in the words of
[model.md](model.md): principals, resources, actions, grants, constraints. Nothing here is a
rule of its own beside the model; a secret manager decides nothing, it asks the access core and
carries out the answer. How a value is sealed, carried and put on a request is
[delivery.md](delivery.md)'s.

## 1. What is decided, and what is not

The access core decides **who may have a secret used, read or handed over, toward what, and for
how long**. It never holds a value: no value is in a record, an ask, an answer or a line. Where a
value lives, how it is sealed and how it reaches a request or a process is **delivery**, which
carries out the core's answer and adds no condition of its own.

## 2. The words

| Secrets word | In the model |
|---|---|
| **secret** | a resource of kind `secret`, stated, in exactly one scope, its name an alias. Its value lives elsewhere (section 5); the resource is what grants name |
| **set** | a resource of kind `set`: the names one consumer is given whole, each from a secret or a plain value that is only configuration |
| **used toward a destination** | `invoke` on the secret, with the condition `toward` (a destination selector) and the term `field` (where the value goes). The asker never holds the value |
| **read** | `read` on the secret: its value given into the asker |
| **handed over at a start** | `read` on a set, asked by the point that starts the consumer; let only with `read` on every secret the set names (whole or not at all) |
| **lease** | a secret whose value is made for the occasion, with a short life, from something kept (a box's federation key, a sign-in): a secret of its own form, used by `invoke` as any secret is |
| **how long a credential is good** | the value's own end (a lease's token, made for minutes); delivery's, carried on the line |
| **how long a yes stands** | a grant's `until`, and an answer's validity, which never passes it |
| **a person may be asked** | no grant lets the ask; the core's refusal names who could give one; the point asks that person; the yes is a grant that person makes at the asking (section 4) |
| **names in every line, never a value** | the line is the core's, and the core has no value to write |
| **who is asking** | the context's caller, as the core made it from what arrived: never a name a consumer gives (the gap a workstation broker has, and a box does not) |

## 3. Used, read, handed over

**Used toward a destination.** A request out that a secret goes on is let by two grants, both
asked at the out side:

1. the caller `invoke` on the destination (its path a subresource), with the conditions a request
   out has today (`methods`, `rate`) and its terms (`wait`, `body`);
2. the caller `invoke` on the secret, `toward` that destination, with the term `field`, and the
   first grant's `methods` (else a secret granted for a `POST` goes on a `GET` another grant
   lets toward the same path).

Only a grant with a `field` puts a secret on: the owner's root authority lets a request that names
no secret and puts none on, and refuses one that names a secret, since nothing says which field
it fills. `toward` reads the destination the first ask names, its path included.

The answer's terms tell the HTTP edge device which secret to put on and in which field, and that
the caller's own credential fields are dropped (decision 0074's rule). The caller never names the
value and never receives it. If two secrets are granted to one caller toward one destination, an
ask that names neither is refused as ambiguous, saying both names; the caller then names the one
it means (the wire documents say how).

**Read.** `read` on a secret gives the value to the asker, who then holds it in memory. It is
granted only where a value cannot be put on a request for the consumer: a program that signs with
it, a tool that needs it in its own process.

**Handed over at a start.** The point that starts a consumer (the app host for a replica, the
fabric for a box's device, the terminal's laptop for one process) asks `read` on the set the
consumer is given. The answer is yes only if the set and every secret it names are let; a set
with one name that cannot be let is refused whole, naming it. The values are then in that
consumer's memory, and nothing takes them back from a running process: the grant's taking back
stops the next start, not this one.

**A lease.** Using a lease is `invoke` on it, as any secret. Its making is the lease's own and
the system's, not the caller's:

- a lease names, when it is stated, what its making reaches (a token endpoint, the box's sign-in
  device);
- the instance that makes it (the box's HTTP edge device) is let reach those by the grants or
  local grants stated with the lease;
- the caller gains none of them: holding `invoke` on a lease toward the provider gives no reach to
  the token endpoint.

**What members hold.** A box can open a secret when the secret is sealed to it, and it is sealed
to the keys whose principals may `read` it ([delivery.md](delivery.md), section 4, "Who is a
recipient"): which boxes hold a secret is decided per secret, by a grant. None of the standing
grants lets a member `read` a secret, so the owner's tool, when it puts a secret, states with it
a grant of `read` on it to `members` unless told otherwise (the owner's answer, 2026-12-14): under
trusted nodes any member may carry a request (model.md, section 9), so by default every member
box can open it. Told otherwise (a secret for one box, or for the boxes of one site), it states
`read` to those alone, and a request for the secret is carried only by a box that holds it. That is
who *can*, by holding the means to open; the grants are who *may*, and a member box that follows
the rule follows them. A box that does not can use what it can open; signed records stop it only
from stating a grant others take.

## 4. Asking a person

A grant may be wanted that nobody has made: the owner wants to say yes each time, for a while.

1. The ask is refused, and the core's refusal names what is missing and who could give it: the
   principals that hold the action with `grant` on a target that covers the ask.
2. A point that may ask a person (a box's console, the page's dialog) asks one of them, showing
   who asks, what, on what, and the choice of how long, from a short list.
3. A yes is a **grant made at the asking**: issued by that person, its subject the caller, its
   actions the one asked, its target the concrete resource asked for (never a pattern), its
   `until` the time chosen. It is a record like any; whether boxes keep it beyond their memory is
   delivery's.
4. Every way of not getting a yes is a no. The asking's outcome (refused, no answer within the
   bound, an answer to another question, the asker gone) is handed to the core as a fact of the
   next ask, and the core words the refusal, each in its own words.

Questions for the same thing are one question: the point asks once while one is open.

## 5. Where a value lives, and what cannot be promised

Where a value lives is delivery's, stated once per secret as its **source** (a box's file, a
sealed copy in the mesh, the provider's sign-in held by a device). Changing a source is `manage`
on the secret; replacing a value is `write`; removing it is `delete`. None of these reads it.

What the model cannot promise, and says:

- a member box can read what it can use (trusted nodes);
- a value handed to a process is in that process, until it ends;
- a destination that echoes what it was sent gives the value back to the asker; the edge withholds
  an answer that carries it (decision 0074) as far as it can see;
- a value that changes by use (a refresh token spent once) must be made by one holder at a time:
  that is the lease's making, not a grant.

The **owner secret** is not a secret of this model. It is the owner's root credential, outside
every box and every record (decisions 0059 and 0064).

## 6. The secrets ladder, and what is built, in the model's words

| Rung or thing | What it is in the model |
|---|---|
| C0, a key at the way out (decision 0074) | the caller `invoke` on the destination (`methods`, `rate` for the cap) and `invoke` on the secret `toward` it (`field` for `header`); today both are one out rule, a start-up argument of each box, and the value a file on the edge's own disk. The rule becomes two grants signed by the owner, stated once for the mesh (rung W7) |
| an app as the caller (decision 0075) | the caller is the app's service, known by the instance credential its box made (the replica's key, checked as Signature Version 4's); `wait` and `body` are terms |
| C1, the manager's record | this document, for what is decided; the wire documents, for where values lie and to whom they are sealed |
| C2, sealed, put and carried | delivery. Its "rule engine as a pure function" is the access core's evaluator, not a second one |
| C3, the manager on a box | a system service (`service:system/secrets`), one instance per box, that holds opened values and hands them over: an enforcement point of `read` on a set, deciding nothing |
| C4, put on a request | `invoke` on a secret `toward` a destination; asked at the out side, carried out by the HTTP edge device |
| C5, handed to one consumer at its start | `read` on a set, with `read` on each secret in it; asked by the point that starts the consumer |
| C6, made for the occasion | a lease: a secret of the form that makes its value. An app's key, which C6 names, is not a lease of this model: it is an instance credential (model.md, section 2), made by the node at the start |
| the federation lease (decision 0078) | `invoke` on the lease `toward` the provider; its making (the box's assertion exchanged at the token endpoint) is let by a grant to `service:system/http-edge` of `invoke` on the token endpoint, stated with the lease. The box's federation key is where the lease's making material lives: delivery's, per box |
| the sign-in lease (decision 0091) | `invoke` on the lease `toward` the provider; its making is the edge's `invoke` on `service:system/sign-in` on its own box, a local grant |
| tunnel rules (decision 0091) | `connect` on a destination (a `CONNECT` to one host and port), with `rate`; today written by the node for its sign-in device, a local grant |
| the sign-in device's image and disk (decision 0091) | `manage` on the device `sign-in` (start it, supply its image) under the condition `image` (the one hash the owner names), and the instance `read` and `write` on its disk `sign-in`; today `--sign-in sha256:<hex>`, a start-up argument |
| C7, the owner is asked | a grant made at the asking (section 4) |
| C8, a meter | a budget is a condition that reads a count kept by the meter, as `count` reads the view; the counting across boxes is C8's, not the evaluator's |
| C9, where a value comes from | a secret's source: `manage` to change it, `write` to put a value; nothing reads one back |
| C10, changed and taken back | `write` (a new value), `delete`, and taking back the grants; a member removed is told as the list of every secret it could open (under trusted nodes: all it held) |
| C11, a sign-in on the page | a lease of another making; nothing new in the model |

**Versions, and what every member sees (the owner's answer, 2026-12-14, night).** Each value
written is named in the record set by its **version** (kind 11 of [records.md](records.md)), signed
by its writer, whom the evaluator lets `write` the secret ([delivery.md](delivery.md), section 4).
Whether a value opens is then the record set's to say, by the model's own rule and none of the
versions' own:

- a version made before a taking back of its writer's `write` or key, and seen by it, opens;
- one made after, or beside it on any parents (a stolen key's value backdated), does not, wherever
  the taking back is held: before the secret is written again or after;
- of the versions that stand, the core names the current one (`Core::version`): the one no other
  has in its past; of two writers' that did not see each other, the first by rank, then by record
  id; both open, and the next version, on both, ends the conflict.

What it costs, said plainly: every member holds every secret's versions, as it holds every record.
So every member sees, of every secret it holds the statement of, **when** a value was written, **how
often**, **by whom** (the version's writer and key) and **which sealed value** is current; never a
value, never who may open one beyond what the grants already say. A secret that changes every
minute is a record every minute, in the set of every box. That is a statement of the secret's life,
not of its value, and it is what lets a taking back close a stolen key's versions by the records
alone.

What stays open: a box that has not yet heard of a taking back opens what it held before it, as it
lets any grant's use, until the taking back reaches it; and a value it opened stays in the memory
of whatever it was handed to (section 5).

**What the secret manager does (W7), and the core does not.** The core numbers, signs and admits
versions, opens a value and names the current one. The manager, an enforcement point, carries out:
it puts each sealed value in the store under `_secrets/<secret id hex>/<sealed value's record id
hex>` (the store's put asking its writer `write`, as any put); it fetches the current version's
value, opens it, and asks again when an open is refused `incomplete` (its version not yet held) and
the record set changes; it says, where its writer's version lost to another's, that it did and
which is current (the core's conflict line); and, with C10, it writes again, sealed to the members
left, every secret a removed member or a removed recipient could open, and removes from the store
the values no version that stands names.
