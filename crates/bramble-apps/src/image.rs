//! An image by its hash (decision 0070): the image reference a Deployment may name, and where
//! its bytes lie in the store.
//!
//! An **image reference** is `sha256:` and the SHA-256 of a component's bytes in 64 lower-case
//! hex digits, the form wasmnet's `components.supply` takes. Its bytes are one object in the
//! store (decision 0072), under the store interface's reserved first segment `_images`:
//!
//! ```text
//!  _images/<hex>      the component's bytes, whose SHA-256 is <hex>
//! ```
//!
//! A node takes nothing else under `_images`, and there only the bytes the key names; a box that
//! runs an image checks the bytes it read against the reference all the same. What bounds an
//! image is what the fabric will supply, which its embedder sets, not this crate.
//!
//! ```
//! use bramble_apps::ImageRef;
//!
//! let image = ImageRef::of(b"abc");
//! assert_eq!(
//!     image.as_str(),
//!     "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
//! );
//! assert_eq!(ImageRef::parse(image.as_str()), Some(image.clone()));
//! assert_eq!(&image.key()[..16], b"_images/ba7816bf");
//! assert_eq!(ImageRef::from_key(&image.key()), Some(image));
//! assert_eq!(ImageRef::from_key(b"_images/ab"), None);
//! ```

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::codec::sha256;

/// The prefix of an image reference.
pub const REFERENCE_PREFIX: &str = "sha256:";
/// The first segment of the object keys images live under: no bucket can have it (decision 0070).
pub const IMAGES_SEGMENT: &str = "_images";

/// An image reference: `sha256:` and 64 lower-case hex digits.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ImageRef(String);

impl ImageRef {
    /// `text` as an image reference, if it is one: `sha256:` and exactly 64 lower-case hex
    /// digits.
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.strip_prefix(REFERENCE_PREFIX)?;
        (hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
            .then(|| Self(String::from(text)))
    }

    /// The reference of `bytes`.
    pub fn of(bytes: &[u8]) -> Self {
        Self::of_digest(&sha256(&[bytes]))
    }

    /// The reference whose hash is `digest`, a SHA-256.
    pub fn of_digest(digest: &[u8; 32]) -> Self {
        let mut text = String::with_capacity(71);
        text.push_str(REFERENCE_PREFIX);
        for b in digest {
            push_hex(&mut text, *b);
        }
        Self(text)
    }

    /// The reference whose object key is `key` (`_images/<hex>`); `None` for any other key,
    /// under `_images` or not.
    pub fn from_key(key: &[u8]) -> Option<Self> {
        let hex = key
            .strip_prefix(IMAGES_SEGMENT.as_bytes())?
            .strip_prefix(b"/")?;
        let hex = core::str::from_utf8(hex).ok()?;
        let mut text = String::with_capacity(71);
        text.push_str(REFERENCE_PREFIX);
        text.push_str(hex);
        Self::parse(&text)
    }

    /// The reference as text: `sha256:<hex>`.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The 64 hex digits.
    pub fn hex(&self) -> &str {
        self.0.get(REFERENCE_PREFIX.len()..).unwrap_or("")
    }

    /// Whether `bytes` are the bytes this reference names.
    pub fn names(&self, bytes: &[u8]) -> bool {
        Self::of(bytes) == *self
    }

    /// The store's object key of the image: `_images/<hex>`.
    pub fn key(&self) -> Vec<u8> {
        let mut key = Vec::with_capacity(72);
        key.extend_from_slice(IMAGES_SEGMENT.as_bytes());
        key.push(b'/');
        key.extend_from_slice(self.hex().as_bytes());
        key
    }
}

impl fmt::Display for ImageRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for ImageRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ImageRef({})", self.0)
    }
}

/// Whether an image name is meant as a reference: it starts with `sha256:`. Such a name that is
/// not a well-formed [`ImageRef`] is refused in a Deployment.
pub fn is_reference(image: &str) -> bool {
    image.starts_with(REFERENCE_PREFIX)
}

fn push_hex(out: &mut String, b: u8) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for nibble in [b >> 4, b & 0x0f] {
        if let Some(c) = HEX.get(usize::from(nibble)) {
            out.push(char::from(*c));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_are_exactly_sha256_and_64_lower_hex() {
        let good = ImageRef::of(b"abc");
        assert!(ImageRef::parse(good.as_str()).is_some());
        for bad in [
            "sha256:",
            "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD",
            "sha256:ba7816bf",
            "sha512:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad0",
        ] {
            assert!(ImageRef::parse(bad).is_none(), "{bad}");
        }
        assert!(good.names(b"abc"));
        assert!(!good.names(b"abd"));
    }

    #[test]
    fn an_image_has_one_key() {
        let good = ImageRef::of(b"abc");
        assert_eq!(good.key().len(), 72);
        assert_eq!(ImageRef::from_key(&good.key()), Some(good.clone()));
        let mut part = good.key();
        part.extend_from_slice(b"/0");
        let upper = good.key().to_ascii_uppercase();
        for bad in [
            &part[..],
            &upper[..],
            b"_images/",
            b"_images",
            b"web/index.html",
        ] {
            assert_eq!(ImageRef::from_key(bad), None);
        }
    }
}
