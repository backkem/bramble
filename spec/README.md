# Specifications

What Bramble's access model is, where it is asked, and the bytes it travels in. `spec/` is
**normative**: it says what the tree is to be. Where a part of the tree that has been moved onto
the model differs from it, one of the two is wrong, and the decision record that settles it says
which (and, if it is the document, changes it in the same commit). A part not yet moved says so in
its own docs, and `spec/` is then its target, not its description. Decision 0080 is the record of
this directory and its rule.

Beside it: `docs/protocol.md` holds the bytes of what is built; `docs/decisions/` why each part is
as it is; `docs/glossary.md` the words, with the model's in its section "Access".

## The documents

The model and its seam:

| Document | Status | What it says |
|---|---|---|
| [model.md](model.md) | settled | The concepts: the mesh as root, principals and credentials, scopes, resources, actions, grants, contexts and delegation, visibility, trusted nodes, partitions, mesh linking, the evaluator's laws; the standing grants as a transition to a closed mesh |
| [secrets.md](secrets.md) | settled | Secrets under the model: a secret, a set, used, read, handed over, a lease, the two clocks, asking a person; the secrets ladder in the model's words |
| [enforcement.md](enforcement.md) | settled | The seam: the hook, adapters, where the core runs (in system components, and what a host keeps), the enforcement points by layer, the one form of a refusal and its line, and how a build checks that access is decided in one place |
| [moves.md](moves.md) | settled | What the tree gives up for the model: the places that decide today, the crates, the glossary's words that clash, today's requests in the model's words |

The wire and the consuming, in the order the rungs need them:

| Document | Status | What it says | First built by |
|---|---|---|---|
| [records.md](records.md) | settled; its golden vectors' bytes and its bounds W1's and W2's to correct | Every record's bytes: COSE_Sign1 over deterministic CBOR, CWT's claims and the private ones, each kind; the record id; the record set, its digest and how it spreads; admissible and effective, taking back and its tie-breaks; what the core is given; the golden vectors W1 makes; today's membership bytes | W1 |
| [hook.md](hook.md) | settled; its names W1's | The core's Rust face (the ask, the answer, the permit, the signer, and who may make each); what crosses a component boundary; a line's exact text; a refusal on HTTP (RFC 9457), S3, a link, a supply | W1, W3 |
| [adapters.md](adapters.md) | settled | Each adapter's evidence, byte for byte, and its verifier: Signature Version 4 as decision 0052 has it, HTTP Message Signatures (RFC 9421), the link proof; the port and the image as facts | W3 |
| [credentials.md](credentials.md) | settled | How the owner, a user, an instance, a box's device and a node prove who asks; a delegation carried; the context a box hands on, as a signed record | W3, W5, W10 |
| [delivery.md](delivery.md) | settled | A secret's value put on a request, handed over at a start, made for the occasion, each as an answer's terms; a value sealed to its recipients with HPKE (RFC 9180) | W7, C2 |
| [access-interface.md](access-interface.md) | settled | `bramble:access` as WIT, the component that serves it and how it proves which replica asks, the script runner's module | W10 |
| [freshness.md](freshness.md) | settled (W2) | A fresh grant: what being in step is, one member enough, the shortest useful bound, what a cut costs, measured | W2 |
| [linking.md](linking.md) | draft: H1 decides | What is fixed about a principal of another mesh, and what H1 decides | H1 |
| [later.md](later.md) | reservations | Seams left for what is not built: a root key no one place holds, another algorithm, encryption at rest, a box not trusted, a second owner, a home NAS's shares and streams; what is reserved for each, and where | — |

Each wire document names the standards it takes, by section, read in their own text, and says
what exactly is taken (bytes, an exchange, or names only). Where one could not be taken whole, it
says why.

## Conventions

- No document here uses BCP 14's keywords. A rule is a sentence in the indicative ("a decoder
  refuses", "a point never asks again with less"), and every such sentence is normative; examples,
  the notes of what is taken from where, and the tables of today's tree are not.
- Bytes are written as hex pairs (`a2 01 32`), CBOR in its diagnostic notation (RFC 8949 §8) or in
  CDDL's shapes; a text in quotes is its ASCII bytes; `‖` is concatenation.
- The words are the glossary's. A word the model takes that the tree already used for another
  thing is listed in [moves.md](moves.md), section 3, with what happens to it.
- A document that rests on an answer below says which, and which of its sections the answer
  touches. A later change of an answer is a decision record, which changes those sections.

## Answered

The owner's answers, each in one line, with its date. The numbers are kept: other documents and
the plan cite them. 1 to 5 were the first design's questions, 6 to 9 the ladder's, 10 to 21 found
while writing the model, 22 to 26 while writing the wire, 27 while building the core.

1. **Every enrolled box is trusted**: yes; private is private from users, services and the LAN, not from a member box (model.md, section 9). 2026-12-14.
2. **A user manages a scope of their own**: yes, within what the owner gave, not before W6. 2026-12-14.
3. **Scopes are flat**: yes. 2026-12-14.
4. **A user need not be a node**: yes; how a browser proves who it is, is W9's. 2026-12-14.
5. **Between meshes**: a service lent and a sealed copy at a second home both stay, in the households ladder's order. 2026-12-14.
6. **The first principal that is not the owner**: the agent's service (W4), then a device of the owner's and a second person (W5). 2026-12-14.
7. **A membership grant is a grant of the model**: yes, one record set and one resolution; new bytes only, a new mesh id (with 24). 2026-12-14.
8. **Reads and visits without a credential**: G5 to G7 stay for now, as a transition; the end state is a closed mesh, in which each app's Deployment states the grants it needs (model.md, section 1, says when each goes). 2026-12-14.
9. **Hand-written bytes, or a standard's**: a standard's; records are COSE_Sign1 over deterministic CBOR with CWT's claims (combination A); JWT only where an outside party demands one. 2026-12-14.
10. **Where the core runs**: as much as possible in system components, in the host only where the platform leaves no choice; under it, a crate in the node (enforcement.md, section 3). 2026-12-14.
11. **Claimed meshes**: retired with the move of the node's membership onto the record set (decision 0081), before W4: every mesh is rooted, every box entered with an owner key, and no owner key is made on a box. 2026-12-14; brought forward the same evening.
12. **Using a secret is `invoke`** on it, `toward` a destination; `read` is having its value. 2026-12-14.
13. **Taking back beats what it had not seen**: what the taker saw stays, what it had not seen falls. 2026-12-14.
14. **Who may take back**: the issuer, or a principal on a chain above it. 2026-12-14. Of a node's membership grant made under an invite, also the invite's issuer and those above it (records.md, section 6, rule 4). 2026-12-15.
15. **Members may admit by invite**: yes, as today. 2026-12-14.
16. **The console and policy**: a line that changes what the mesh shares is a record the owner's tool signed; one that operates is a request it signed (`sigv4`). 2026-12-14.
17. **A host's ceiling is outside the model**: `--way-out` and the operating system's limits name no principal and only narrow. 2026-12-14.
18. **The owner's root credential**: the owner key cannot be taken back without a new mesh; the owner's devices get credentials of their own (W5). 2026-12-14.
19. **Desired state among members**: the shared map stays unsigned and member-trusted, desired state guarded where it enters. 2026-12-14.
20. **A resource's scope never changes**: moving is stating anew. 2026-12-14.
21. **Local grants**: a node states its own fixed devices' grants, held by its core alone. 2026-12-14.
22. **Two takings back that end each other's ground**: the one nearer the owner applies; of one rank, both apply and both takers fall, the owner admitting the honest one again under a new key (records.md, section 7). 2026-12-14; of one rank, the same evening.
23. **The `bramble` URI scheme**: used unregistered; registered as provisional (RFC 7595, section 4) when the tree is public. 2026-12-14.
24. **Today's membership bytes**: new bytes only; the previews' meshes enter again under a new mesh id (records.md, section 10). 2026-12-14.
25. **What a joining box is given**: the membership closure only (records.md, section 5). 2026-12-14.
26. **Bearer tokens**: only over TLS or from inside the box. 2026-12-14.
27. **A secret's writer taken back**: each version of a secret is named in the record set (kind 11), so a version stands or falls by the model's own rule: one the taking back saw opens, one beside it or after it does not (decision 0082; delivery.md, section 4). 2026-12-14, night.
