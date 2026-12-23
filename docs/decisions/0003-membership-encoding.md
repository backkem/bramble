# 0003. Membership encoding: fixed widths, domain prefixes, canonical set order

Status: accepted for rung 1 (`bramble-membership`). The formats are in `docs/protocol.md`.
The crate and its vectors are gone since decision 0081's slice 5; what is left of the formats is
`docs/protocol.md`'s "The old release's stored blob", with the crossing's vectors.

## Context

PLAN D12 asks for hand-written, versioned, length-prefixed binary that is identical at 32 and
64 bit, with signatures over the exact bytes carried and no re-encoding. D13 asks for one blob
to persist. Each encoding needs exactly one valid form so that "decode then encode" is the
identity and a hash of the bytes means one thing.

## Decisions

- **Fixed-width big-endian integers** (`u8`, `u16`, `u32`) for every count and length. A fixed
  width has one encoding per value, so canonical form needs no minimality checks. A grant's
  parent count and an add's invite length are `u16`; a grant set's grant count and each grant's
  length are `u32`. Not chosen: LEB128 varints, which need extra rules to reject over-long forms
  and save a byte or two on messages that are already small.
- **Self-delimiting grants.** A grant's layout is fixed by its kind, so it carries no overall
  length; the grant set frames each grant with a `u32` length. An unknown version or kind is an
  error before anything else is read; a future kind comes with a new decoder. Not chosen: a
  length-prefixed payload so that old decoders could skip unknown kinds. They would still have
  to reject a set holding one, so skipping buys nothing.
- **A seed has no mesh field** but keeps its (zero) parent count. The mesh id is the seed's own
  id and cannot be inside it. The zero count keeps the layout uniform across kinds.
- **Domain prefixes** are ASCII followed by a zero byte (`bramble-membership grant signature\0`
  and so on), one per use: grant signature, grant id, invite signature, grant set digest. No
  prefix is a prefix of another, so no bytes signed or hashed for one use can be read as
  another. Plain Ed25519 with a prefix, rather than Ed25519ctx, because WebCrypto offers only
  plain Ed25519 (PLAN D3).
- **Strict verification and strict keys.** Signatures are checked with `verify_strict`
  (canonical `s`, canonical `R` not of small order, key not of small order). A node id must also
  be a canonical point encoding (y < p), which `ed25519-dalek` does not check by itself: it
  reduces y modulo p, so 19 encodings would otherwise name points that also have a canonical
  name.
- **Invites are 145 bytes** with a 16-byte token id. Sixteen random bytes are ample for a
  one-time token and keep a future text form short. The seed nonce is 32 bytes because nothing
  reads it by eye.
- **Canonical grant set order** is by depth (longest parent chain to the seed), then grant id.
  It is a function of the grants alone, so equal sets have equal bytes; it is parents-first, so
  decoding can insert grant by grant with full re-validation. Decoding rejects repeats and any
  other order. Not chosen: order by id alone (not parents-first, so decoding would have to sort
  topologically, and a reader could not stream).
- **The digest covers grant ids in ascending order**, not the encoded set. Ids are what gossip
  exchanges, and signature bytes do not change the members (see ADR 0002).

## Golden vectors

`crates/bramble-membership/tests/vectors/` holds a seed, an invite, an add, a remove and a
two-grant set, with their ids and the set's digest. A test fails on any drift; regenerating
on purpose is one command, documented in `tests/vectors.rs`.
