//! The handed context (`spec/credentials.md`, section 3): made by a core at a yes that is
//! forwarded to an instance, signed by its node; taken by the core of the box it is for, from the
//! instance it was handed to, before it ends, if a member made it under records the box holds.

use alloc::borrow::ToOwned as _;
use alloc::string::String;

use crate::evidence::Bad;
use crate::hook::{Millis, Why};
use crate::make::Issuer;
use crate::model::{Caller, Context, MeshId, PrincipalRef, RecordId};
use crate::record::{RecordKind, SubjectText, Who, open};
use crate::resolve::principal;
use crate::set::RecordSet;
use crate::view::{View, node_id};

/// How long a context stands after it is made, in seconds: at most 60 (`spec/credentials.md`).
pub(crate) const CONTEXT_LIFE: u64 = 60;
/// How long an instance statement stands, in seconds: at most 600.
pub(crate) const STATEMENT_LIFE: u64 = 600;

fn refused(why: Why, words: &str) -> Bad {
    Bad {
        why,
        words: words.to_owned(),
    }
}

/// A principal as a record writes it, in `mesh`.
pub(crate) fn who(mesh: MeshId, p: PrincipalRef) -> Who {
    Who {
        mesh: (p.mesh != mesh).then_some(p.mesh),
        id: p.id,
    }
}

/// The context `ctx`, handed by this box's node (`issuer`) to `instance` on the box whose node
/// key is `audience`, at `now`, its `cti` the node's `nonce`; as the field `bramble-context`
/// carries it (base64url, no padding).
pub(crate) fn make(
    issuer: &Issuer<'_>,
    ctx: &Context,
    audience: &[u8; 32],
    instance: &str,
    now: Millis,
    nonce: [u8; 16],
    parents: &[RecordId],
) -> String {
    let mesh = issuer.mesh;
    let caller = match ctx.caller {
        Caller::Anyone => None,
        Caller::Principal(p) => Some(who(mesh, p)),
    };
    let bytes = issuer.context(
        node_id(mesh, audience),
        caller,
        ctx.on_behalf_of.map(|u| who(mesh, u)),
        ctx.delegation,
        instance,
        now / 1_000,
        nonce,
        parents,
    );
    crate::b64::encode_url(&bytes)
}

/// The context a handed field states, if this box may take it from `presenter` (the instance of
/// this box that presented it) at `now`, and when it ends.
pub(crate) fn take(
    field: &[u8],
    view: &View,
    set: &RecordSet,
    node: &[u8; 32],
    presenter: Option<&str>,
    now: Millis,
) -> Result<(Context, Millis), Bad> {
    let mesh = view.mesh;
    let bytes = crate::b64::decode_url(field).ok_or(refused(
        Why::Malformed,
        "bramble-context is not base64url without padding",
    ))?;
    let r = open(&bytes, Some(mesh)).map_err(|_| {
        refused(
            Why::Malformed,
            "bramble-context is not a context of this mesh that checks",
        )
    })?;
    if r.kind != RecordKind::Context {
        return Err(refused(Why::Malformed, "bramble-context is not a context"));
    }
    let c = &r.claims;
    let iss = c
        .iss
        .ok_or(refused(Why::Malformed, "the context names no issuer"))?;
    let member =
        iss.mesh.is_none() && iss.id == node_id(mesh, &r.kid) && view.members.contains(&iss.id);
    if !member {
        return Err(refused(
            Why::UnknownKey,
            "the context is not signed by a member's node",
        ));
    }
    if c.aud.map(|a| a.id) != Some(node_id(mesh, node)) {
        return Err(refused(
            Why::Signature,
            "the context was made for another box",
        ));
    }
    let end = c.exp.unwrap_or(0).saturating_mul(1_000);
    if now >= end {
        return Err(refused(Why::Clock, "the context has ended"));
    }
    let act = c
        .act
        .as_ref()
        .ok_or(refused(Why::Malformed, "the context names no caller"))?;
    if presenter.is_none() || act.instance.as_deref() != presenter {
        return Err(refused(
            Why::Signature,
            "the context was handed to another instance than the one that presents it",
        ));
    }
    if c.parents.iter().flatten().any(|p| set.get(p).is_none()) {
        return Err(refused(
            Why::UnknownKey,
            "the context was made under records this box does not hold yet; try again once gossip brings them",
        ));
    }
    let caller = act.caller.map(|w| principal(mesh, w));
    let user = match c.sub {
        Some(SubjectText::Who(w)) => Some(principal(mesh, w)),
        _ => None,
    };
    let context = Context {
        caller: caller.map_or(Caller::Anyone, Caller::Principal),
        instance: None,
        on_behalf_of: user.filter(|u| Some(*u) != caller),
        delegation: c.under,
    };
    Ok((context, end))
}
