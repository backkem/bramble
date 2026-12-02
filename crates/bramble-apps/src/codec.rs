//! Hashing and the domain prefixes, as `docs/protocol.md` ("Apps") lays them out.

use core::fmt;

use sha2::{Digest as _, Sha256};

/// The domain prefix of a template id: ASCII and one zero byte.
pub(crate) const TEMPLATE: &[u8] = b"bramble-apps template\0";
/// The domain prefix of a placement score.
pub(crate) const PLACE: &[u8] = b"bramble-apps place\0";

/// SHA-256 over `parts`, in order.
pub(crate) fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for part in parts {
        h.update(part);
    }
    h.finalize().into()
}

/// Writes bytes as lowercase hex.
pub(crate) fn write_hex(f: &mut fmt::Formatter<'_>, bytes: &[u8]) -> fmt::Result {
    for b in bytes {
        write!(f, "{b:02x}")?;
    }
    Ok(())
}
