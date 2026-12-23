# 0080. One access model, written in `spec/` before it is built

Status: accepted, 2026-12-14, for rung W0 of the access ladder (`PLAN.md`, "The access ladder"),
when the owner answered the questions of `spec/README.md` (its section "Answered"). Writing only:
nothing in the tree's code changes with it.

## Context

Who may do what is decided today in many places, each with its own list and its own words
(`spec/moves.md`, section 1): the membership grants and their resolution (`bramble-membership`),
the store's check of a signature and an owner (`bramble-access`, decision 0052), the out side's
rules read from start-up arguments (`bramble-out-rules`, 0074, 0075, 0078, 0079), the app grant
(0077), the uplink's egress list (0067), the host's wiring of a box's disks and its one hash that
may import one (0079), the tunnels' filters (0025), the door's rooms (0064), the console, which
takes every command, and each app, which decides alone. A first design, "Bramble: unified identity and access model"
(v0.1), proposed one model in their place: principals, scopes, resources, actions, grants,
contexts and delegation, with the mesh as root. Its shape was right and its parts were not yet
tied to the tree's places and bytes; a survey of standards for each seam (`plans/access/`, not
published) then weighed what each would cost and give.

The ladder that moves the tree onto one model has thirteen rungs, W0 to W12. Each needs the same
answers (what a grant is, its bytes, how an ask is made, how a refusal reads), and a rung that
answers them alone answers them twice.

## Decision

1. **One model, in `spec/`, normative.** `spec/` says what the tree is to be: the model
   (`model.md`), secrets under it (`secrets.md`), the seam (`enforcement.md`), what moves
   (`moves.md`), the wire and its consumers (`records.md`, `hook.md`, `adapters.md`,
   `credentials.md`, `delivery.md`, `access-interface.md`, `freshness.md`, `linking.md`), and the
   seams left for what is not built (`later.md`). Where a
   part of the tree that has been moved onto the model differs from it, one of the two is wrong,
   and the decision record that settles it says which; if it is the document, it changes in the
   same commit. A part not yet moved says so, and `spec/` is its target.

2. **The seam and the rule.** One access core, a crate, decides: it holds every record's bytes, the
   verifiers of every credential, resolution and the evaluator. Every place that guards something
   is an enforcement point that asks the core at one hook (an ask of evidence as it arrived,
   facts, an action and a resource) and carries out the answer (a verdict, terms, a refusal in
   one form, a line, a permit that only the core can make). An adapter finds a protocol's evidence
   and verifies nothing. The rule a build checks: nothing outside the core verifies a credential
   or reads a grant, and a guarded operation takes a permit.

3. **Access is decided in system components** (question 10): the core, and everything that
   decides, runs in WebAssembly system components, and a native host holds none of it except
   where the platform leaves no choice, where it carries out and does not decide
   (`spec/enforcement.md`, section 3, lists each such place and why). Under that principle the
   core is a crate linked into the node, one per box; every other point (the app host, the out
   side, the HTTP edge device, an app through `bramble:access`) reaches it through its node. It
   becomes a component of its own when the node is split, or when a decision is found outside it
   that the build's checks missed. Host arguments that state policy today (`--allow`, `--grant`,
   `--sign-in`) become records.

4. **A closed mesh is the end state** (question 8). The standing grants that keep today's
   openness (G5 to G7) are a transition, each taken back when the rungs that replace it have
   landed (`spec/model.md`, section 1); then a new mesh states nothing for anyone, and each app's
   Deployment states the grants it needs.

5. **Records are COSE_Sign1 over a narrowed deterministic CBOR** (question 9, combination A of the
   survey): RFC 9052's envelope with a fixed protected header, CWT's claim keys (RFC 8392) and
   private keys for the rest, Ed25519 by RFC 9864's name, the record id the SHA-256 of the signed
   bytes. Signatures cover the exact bytes carried, and records are stored and forwarded as
   received. A membership grant is a grant and a removal a taking back, in one record set with one
   resolution (question 7). Today's membership bytes are not read: the previews' meshes enter again
   under a new mesh id from the same owner key (question 24). The specification bounds one record
   (its size, its depth, every length by the bytes left), never how many records, principals or
   grants a mesh holds; a box that cannot hold a record it was given is incomplete and refuses
   rather than drop it.

6. **Standards where they fit**, each named by section in the document that takes it, and what
   exactly is taken (bytes, an exchange, or names): RFC 9421 and RFC 9530 for signed requests that
   are not S3's; Signature Version 4 as decision 0052 has it; RFC 9457 for a refusal over HTTP;
   RFC 8693's `act` and `may_act` and RFC 8747's `cnf` for contexts and keys; HPKE (RFC 9180) to
   seal values; Kubernetes RBAC's names for a grant's fields; JWT only where an outside party
   demands it (0078). Taking back and its resolution have no standard that fits; the rule is ours,
   written after Matrix's state resolution, p2panda-auth and Keyhive, each cited where it was read.

7. **Seams for later are reserved now** (`spec/later.md`): a root key no one place holds whole
   (a FROST(Ed25519, SHA-512) signature verifies as an ordinary Ed25519 one, so signing stays
   behind one seam and nothing is derived from the owner secret that a threshold could not make),
   another algorithm as a numbered profile, encryption at rest and sealed copies through one
   `seal` term, a box not trusted, and a home NAS's shares and streams. Each reservation is a key,
   a word or a term a decoder refuses until the rung that builds it, so adding it changes no
   record already written.

## Not chosen

- **Each rung deciding its own part.** Thirteen rungs, each with its grant, its bytes and its
  refusal: today's many places again.
- **JWS records** (combination B): a JSON codec in the core, and one encoding per value only by
  checking JCS at every decode; tools read it everywhere.
- **The tree's own hand-written bytes** (combination C): nothing new to learn for the tree's
  readers, but a layout a stranger reads only from our text, and a second envelope beside COSE for
  anything an outside party must read.
- **A reader of today's grant sets** beside the new records: a second codec in the one crate where
  access is decided, for meshes that exist only as previews.
- **The core in every component that guards something**: each component a copy of the record set
  to keep in step, and wiring outside the composition to feed each.
- **The core as a component of its own, now**: a boundary between the node and itself while the
  node is the only part of the composition that asks, with a copy of every record and ask across
  it, for a seam the crate's types and the build's checks already hold. Kept as the shape to move
  to (`spec/hook.md`, section 5).
- **A cap on a mesh's records** (65,536 in a draft): a small limit a household could meet in
  years, where memory and disk are the real bound.
- **p2panda-auth's strong removal** for two takings back that end each other's ground (both
  apply): taken instead, the one nearer the owner applies (question 22).

## For the owner

All 26 questions of `spec/README.md` were answered on 2026-12-14, and its section "Answered" gives
each answer in one line. For every question but 8 and 10, the documents' own answer was taken. For
8 and 10 the owner gave a principle: a closed mesh as the end state (item 4), and access decided in
system components (item 3).
