# 0002. Membership: grant ids, admissible versus effective, and reused tokens

Status: accepted for rung 1 (`bramble-membership`); the reused-token rule amended 2026-11-21
(below). Rung 4 (removal) builds on it.
The crate is gone since decision 0081's slice 5: its rules are the access core's
(`spec/records.md`).

## Context

Membership is a DAG of signed grants (PLAN D4 to D6). Two nodes holding the same grants must
agree on the members without talking to each other, and the gossip layer above should only have
to spread grants. That needs three things pinned down: what a grant's id covers, what "a grant
counts" means when grants arrive in any order, and what happens when one invite token is
presented twice across a partition.

## Decisions

### A grant id covers the signed body, not the signature

`GrantId = SHA-256("bramble-membership grant id\0" ‖ body)`.

- Ed25519 under strict verification is not malleable by third parties, but the key holder can
  always make a second valid signature over the same body (any signer that does not derive its
  nonce exactly as RFC 8032 does, or one that hedges with randomness). If the id covered the
  signature, one statement could have two ids: two copies in every set, double-counted in
  digests, and two grants competing where there should be one.
- With the id over the body, parents, the mesh id and the grant set digest all name
  *statements*. A digest match means the same statements and therefore the same members, which
  is what gossip compares.
- When a node meets the same id with different signature bytes, it keeps the lexicographically
  lower complete encoding. Merge then stays an exact set union down to the persisted bytes, in
  any order. The digest does not see the difference, which is correct: the members are the same.
  Two nodes may persist different (both valid) signature bytes until they next merge.

Not chosen: an id over body and signature (two ids per statement, as above); an id over the
signature alone (ties identity to a value only the issuer controls).

### Admissible and effective are separate, and only admissible grants enter a set

- **Admissible**: well-formed, correctly signed, parents present and pairwise unrelated, issuer a
  member in the grant's own causal past, and the kind's rule holds there. It is judged by
  resolving only the grant's ancestors. Ancestors never change, so admissibility is permanent and
  insertion order cannot matter. A grant set holds only admissible grants; this is the invariant
  that makes `merge` total (an admissible grant is admissible in any set that holds its
  ancestors) and lets `merge` skip re-validation.
- **Effective**: counts after resolving the whole set. Once removal exists it can change as
  concurrent grants arrive; until then every admissible grant is effective. An admissible
  grant that is not effective stays in the set: it is still needed as a parent, and later
  rules (rung 4) may need to see it.

The parents of a grant must be an antichain (none an ancestor of another), because they are the
issuer's heads. This removes a degree of freedom that carried no meaning.

An `Add` is also inadmissible if its causal past already shows its token admitting a *different*
node. An honest issuer that has seen the token used never issues it again, so such a grant is
evidence of a bug or misbehaviour rather than a race, and refusing it keeps conflicts (below)
about genuine concurrency.

Not chosen: accepting any signed grant and filtering at resolve time (the set would hold
garbage forever and insertion could not tell a node "you are missing parents" from "this is
invalid"); judging admissibility against the receiver's current members (order-dependent, so
two nodes could diverge permanently).

### A token reused across a partition: both nodes stay, and the conflict is reported

A token is `(invite issuer, token id)`. When the `Add`s in a set use one token for two or more
different nodes, every one of them stays effective and every node they admitted stays a
member. Resolution reports the token as a `Conflict` (the token, the `Add`s that used it and
the nodes they admitted), so the caller can raise an event and the owner can remove the node
that should not be there once removal exists (PLAN D6).

- Admissibility still refuses an `Add` whose causal past already shows the token admitting a
  different node (`Error::TokenUsed`). A member that has seen a use refuses a second one, so
  only concurrent uses can both enter, and once every member has learned of a use the token
  is spent.
- Until removal exists (rung 4), every admissible grant is effective and members only grow.
- Several `Add`s admitting the *same* node with the same token (two members admitting a
  newcomer at once) are not a conflict.

**Changed.** Rung 1 first shipped a different rule: the `Add` with the lowest grant id stood,
every `Add` that used the token for another node was overruled, and everything that relied on
an overruled node's membership fell with it. The owner replaced it (PLAN D6, 2026-11-21) for
two reasons:

- Lowest id picked the loser arbitrarily: a node that had been a member for days, and
  everything it had admitted since, could vanish when a partition healed.
- It let any member evict a node. Every `Add` publishes its invite, token included, so a
  member could sign a concurrent-looking `Add` reusing an admitted node's token for some
  other key and, if its id came out lower, overrule the admitted node and its dependents.

A member can admit any node it likes with its own invites anyway, so reusing a token gains a
member nothing once nobody is evicted. What remains is a token in two hands (by mistake, or
stolen out of band) used on both sides of a partition, and the owner settles that.

Not chosen: lowest grant id stands (above); first-seen wins (order-dependent, so nodes could
disagree forever); lowest subject node id (a newcomer could grind keys to win).

### Small departures from the brief

- The seed constructor is `GrantSet::claim`, matching the glossary's command, rather than
  "found".
- Authoring refuses to admit a node that is already a member (`Error::AlreadyMember`), although
  such an `Add` would be harmless if it arrived from elsewhere.
- `Members` also exposes which grants are effective (`Members::is_effective`), so that the
  simulator can check "every member has a chain of effective grants" (PLAN I2) from outside.

## Consequences for later rungs

- **Gossip (rung 2)** compares `GrantSet::digest` and, on mismatch, exchanges grant ids and then
  grants parents-first; `GrantSet::insert` answers a grant with missing parents by naming them.
  Merging is cheap and cannot fail within one mesh.
- **Removal (rung 4)** gets two clear homes: the `Remove` arm of admissibility in
  `GrantSet::insert` (who may remove whom, judged on the causal past) and the `Remove` arm of the
  causal pass in resolution (which grants a removal cancels). Remove-wins cascades (PLAN D5) are
  the first thing in the causal pass to make an admissible grant stop counting.
