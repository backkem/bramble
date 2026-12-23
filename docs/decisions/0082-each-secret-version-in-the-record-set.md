# 0082. Each version of a secret named in the record set

Status: accepted, 2026-12-15, on the owner's answer of 2026-12-14 (night): "Ok on name each secret
version in the record set". It changes `spec/records.md` (kind 11), `spec/delivery.md` (section
4), `spec/secrets.md` (section 6), `spec/hook.md` (section 1) and the access core
(`bramble-access`). The secret manager that carries it out is rung W7's.

## Context

A sealed value (kind 16) is kept outside the record set, in the store. Before this record, the core
opened one value at a time and asked its writer `write` now; where that was no, it asked again of
the view the box would hold without the takings back that had seen the value, a taking back having
"seen" a value when every parent of the value was in its past (seen stays). That left a gap: a
writer whose key was stolen and taken back could seal a value on parents older than the taking
back, and nothing told it from one sealed before. It opened, over the owner's rewrite too, and
carried the higher version number. The rule proposed to close it (`spec/secrets.md`, section 6, as
it stood: a version that opens only by seen stays must have seen the version before it) closed it
only after a rewrite had seen the taking back, needed a mark per box handed to the core, and left
two honest writers of one number colliding under one store name.

## Decision

1. **A record of kind 11, the secret version**, in the record set: its writer's, on its heads; its
   `target` the secret, its claim `version` (−65551) the number and the sealed value's record id.
   About 245 bytes.
2. **Admitted by the model's own rule.** Its issuer holds `write` on the secret in its past, as a
   statement's issuer holds `manage`; its number is one more than the highest of the secret's
   versions in its past (refused `version` if not). No rule of the kind's own on who.
3. **It stands as any record.** Step 2 of resolution decides it: a taking back of its writer's
   `write` or key that saw it leaves it standing; one beside it (any parents its writer chose)
   ends it; one before it leaves it inadmissible. So a stolen key's backdated value does not open
   wherever the taking back is held, before a rewrite or after, in every order of arrival. The
   test that stated the gap, `a_backdated_value_opens_and_a_rewrite_alone_does_not_close_it`, is
   now its opposite, `a_backdated_value_does_not_open_and_the_rewrite_is_current`, and the law
   `a_version_the_taking_back_saw_opens_and_no_other_by_that_key` draws the orders.
4. **A value opens only where its version is held and stands**, and the opener's `read` is asked
   as before. The writer's `write` now, the view without the takings back that saw a value, and
   "saw" by a value's parents are gone from the core.
5. **The opener waits.** A value whose version the box does not hold is refused `incomplete` (the
   box lacks a record), in words that say to ask again once the record set holds it.
6. **Two honest writers of one number** both stand and both open. The current version
   (`Core::version`) is, of those that stand, one no other has in its past; of several, the first
   by issuer's rank, then by record id. The box that holds both writes `access conflict
   version=<secret> records=<a>,<b> current=<c>`: what the loser's box is told. The next seal, on
   both, is one more and current. The store name becomes `_secrets/<secret>/<sealed value's
   record id>`, so nothing collides.
7. **`Core::seal` makes both in one call**: it numbers the version itself (`ToSeal` loses its
   `version`), makes the sealed value and its version on the box's heads, inserts the version and
   returns both (`Sealed`).

## Not chosen

- **The chain rule** of `spec/secrets.md`, section 6, as it stood: a rule of the versions' own, a
  mark per box, and no help before a rewrite.
- **The rule before 2026-12-14**, `write` now: it closes the gap and drops seen stays, so a
  value sealed honestly before a taking back stops opening.
- **The sealed value carrying its version**, so that an opener never waits: the version names the
  value's record id, so the value cannot hold it; and it would be a fourth way into the record set
  (beside gossip, an admission and a join) that still left the opener waiting for the version's
  parents.
- **The writer numbering its version**: two writers unseen may give one number either way; the
  core numbers from what its box holds, and the model orders what collides.

## What it costs

Every member holds every secret's versions, as it holds every record: so every member sees when a
secret is written, how often, by whom and which sealed value is current; never a value. A version
is never deleted. What is not closed stays said: a box that has not heard of a taking back opens
what it holds until the taking back arrives.

## The owner's questions

None open.
