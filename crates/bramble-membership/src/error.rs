//! The one error type of the crate.

use alloc::vec::Vec;
use core::fmt;

use crate::GrantId;

/// Why bytes were rejected, a grant was refused, or a grant could not be authored.
///
/// The first group is about bytes (decoding), the second about a grant set (insertion and
/// authoring). Nothing in this crate panics on untrusted input; every rejection is one of these.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The bytes ended before the value did.
    Truncated,
    /// Bytes were left over after the value.
    TrailingBytes,
    /// The format version is not one this crate knows.
    UnknownVersion(u8),
    /// The grant kind is not one this crate knows.
    UnknownKind(u8),
    /// The parent list is malformed: not strictly ascending, a seed with parents, or another
    /// grant without any.
    Parents,
    /// 32 bytes that are not a valid node id: not a canonical encoding of a curve point, or a
    /// point of small order (a weak key).
    BadKey,
    /// A signature that does not verify under strict Ed25519 rules.
    BadSignature,
    /// A length or count does not fit its field.
    TooLarge,
    /// A grant set encoding that is valid except for the order of its grants, or that repeats one.
    NotCanonical,

    /// A grant set must start from a seed, and this grant is not one.
    NotSeed,
    /// The grant, invite or grant set belongs to another mesh.
    WrongMesh,
    /// The grant names parents the set does not hold. Insert these first.
    MissingParents(Vec<GrantId>),
    /// One parent is an ancestor of another. Parents are the issuer's heads, which never are.
    RedundantParent,
    /// The issuer was not a member in the grant's causal past (or, when authoring, is not a
    /// member now).
    IssuerNotMember,
    /// The invite's issuer was not a member in the grant's causal past.
    InviterNotMember,
    /// The invite's token has already admitted a different node, in the grant's causal past
    /// (or, when authoring, in the set).
    TokenUsed,
    /// The subject is already a member; admitting it again would change nothing.
    AlreadyMember,
    /// `Remove` grants decode, but a grant set does not accept them yet.
    RemoveNotSupported,
    /// An owner add signed by a key that is not the owner key the mesh's rooted seed names, or
    /// any owner add in a claimed mesh, which has no owner key (decision 0059).
    NotOwner,
    /// A grant that would admit the owner key as a node. The owner is never a node.
    OwnerAsNode,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("truncated"),
            Self::TrailingBytes => f.write_str("trailing bytes"),
            Self::UnknownVersion(v) => write!(f, "unknown version {v}"),
            Self::UnknownKind(k) => write!(f, "unknown grant kind {k}"),
            Self::Parents => f.write_str("malformed parent list"),
            Self::BadKey => f.write_str("invalid node id"),
            Self::BadSignature => f.write_str("invalid signature"),
            Self::TooLarge => f.write_str("length or count too large"),
            Self::NotCanonical => f.write_str("grant set not in canonical order"),
            Self::NotSeed => f.write_str("not a seed grant"),
            Self::WrongMesh => f.write_str("belongs to another mesh"),
            Self::MissingParents(ids) => {
                f.write_str("missing parents:")?;
                for id in ids {
                    write!(f, " {id}")?;
                }
                Ok(())
            }
            Self::RedundantParent => f.write_str("a parent is an ancestor of another parent"),
            Self::IssuerNotMember => f.write_str("issuer is not a member"),
            Self::InviterNotMember => f.write_str("invite issuer is not a member"),
            Self::TokenUsed => f.write_str("invite token already used for another node"),
            Self::AlreadyMember => f.write_str("already a member"),
            Self::RemoveNotSupported => f.write_str("remove grants are not supported yet"),
            Self::NotOwner => f.write_str("not signed by the mesh's owner key"),
            Self::OwnerAsNode => f.write_str("the owner key is never a node"),
        }
    }
}

impl core::error::Error for Error {}
