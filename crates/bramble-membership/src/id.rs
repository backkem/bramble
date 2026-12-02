//! The 32-byte hash values: grant ids, mesh ids and grant set digests.

use core::fmt;

use crate::codec::write_hex;

macro_rules! hash_value {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name([u8; 32]);

        impl $name {
            /// Wraps 32 bytes received from elsewhere, for example from a peer.
            pub const fn from_bytes(bytes: [u8; 32]) -> Self {
                Self(bytes)
            }

            /// The 32 bytes.
            pub const fn as_bytes(&self) -> &[u8; 32] {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write_hex(f, &self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "("))?;
                write_hex(f, &self.0)?;
                f.write_str(")")
            }
        }
    };
}

hash_value! {
    /// The id of a grant: SHA-256 over a domain prefix and the grant's signed body.
    ///
    /// The signature is not covered, so one statement has one id whatever signature bytes
    /// accompany it. Ordered by its bytes. Displays as 64 lowercase hex digits.
    GrantId
}

hash_value! {
    /// The id of a mesh: the [`GrantId`] of its seed grant. Displays as 64 lowercase hex digits.
    MeshId
}

hash_value! {
    /// A digest of a grant set: SHA-256 over a domain prefix and its grant ids in ascending
    /// order. Two grant sets with equal digests hold the same grant ids, and so resolve to the
    /// same members. Displays as 64 lowercase hex digits.
    Digest
}

impl MeshId {
    pub(crate) const fn of_seed(seed: GrantId) -> Self {
        Self(seed.0)
    }
}
