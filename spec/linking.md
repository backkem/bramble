# Linking meshes

Status: draft until H1 decides; short on purpose. What is fixed now about principals of another mesh (model.md,
section 11), and what the households ladder's rung H1 decides. No protocol is invented here.

## Fixed now

- **A foreign principal keeps its mesh.** It is written `<its mesh id hex>/<its id hex>` in a
  record ([records.md](records.md), section 3, "Texts"), and `bramble://<its mesh>/…` in a
  reference. It is never stated again under this mesh's id, so it cannot be confused with a
  principal of this mesh.
- **Trust in another mesh is a record of this one.** A mesh link is stated by a statement of kind
  `mesh` (records.md's statement kind, its `stated` naming the other mesh's id and its owner key),
  issued by a principal that holds `manage` on this mesh; taken back as any record. It is what
  lets this mesh's core believe the other mesh's records about **its own** principals and their
  credentials, and nothing else (SPIFFE's rule, as the survey reports it: a name keeps its trust
  domain, and keys are accepted one relationship at a time).
- **What a foreign principal may do** is only what grants of this mesh name it for, as subject.
  It is never a member, holds nothing it was not given, and issues nothing this mesh takes for its
  own resources.
- **Not transitive.** A mesh linked to a mesh linked to this one is nothing to this one.

## For H1 to decide

1. How the other mesh's records about a principal reach this mesh: carried with each request,
   fetched over the link, or kept as a copy of the other mesh's membership closure.
2. How the other mesh's taking back of its principal's credential reaches this mesh, and what
   this mesh's exposure is meanwhile (the same question as [freshness.md](freshness.md)'s, across
   meshes).
3. The adapter `mesh-link`'s evidence ([adapters.md](adapters.md), section 5).
4. Whether the first link lends a service (a principal of one mesh invoking a service of the
   other) or a sealed copy at a second home, in the households ladder's order (question 5).

The statement kind's `stated` gains its `mesh` form, and this document its bytes, when H1 lands.
