//! The stored state: one versioned blob a node boots from.

use alloc::vec::Vec;

use bramble_membership::{GrantSet, Invite, SecretKey};

use crate::Error;
use crate::codec::{Reader, put_u16, put_u32};

/// The only stored-state version this crate reads and writes.
const VERSION: u8 = 1;

/// What survives a restart: the key, the heartbeat incarnation, and the grant set or the
/// pending invite (never both).
pub(crate) struct Stored {
    pub(crate) key: SecretKey,
    pub(crate) incarnation: u64,
    pub(crate) grants: Option<GrantSet>,
    pub(crate) invite: Option<Invite>,
}

impl Stored {
    pub(crate) fn encode(
        key: &SecretKey,
        incarnation: u64,
        grants: Option<&GrantSet>,
        invite: Option<&Invite>,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.push(VERSION);
        out.extend_from_slice(&key.to_bytes());
        out.extend_from_slice(&incarnation.to_be_bytes());
        match grants {
            None => out.push(0),
            Some(set) => {
                out.push(1);
                let bytes = set.to_bytes();
                // At most `MAX_GRANTS` grants of at most 64 KiB each: far below 4 GiB.
                put_u32(&mut out, bytes.len());
                out.extend_from_slice(&bytes);
            }
        }
        match invite {
            None => out.push(0),
            Some(invite) => {
                out.push(1);
                // An invite is 145 bytes.
                put_u16(&mut out, invite.as_bytes().len());
                out.extend_from_slice(invite.as_bytes());
            }
        }
        out
    }

    /// Decodes and re-validates stored state. Rejects anything this crate would not have
    /// written: a grant set together with an invite, or a grant set the key is not a member of.
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut r = Reader::new(bytes);
        if r.u8().map_err(|_| Error::Stored)? != VERSION {
            return Err(Error::Stored);
        }
        let mut read = || -> Result<Self, crate::codec::Malformed> {
            let key = SecretKey::from_bytes(&r.array()?);
            let incarnation = r.u64()?;
            let grants = if r.flag()? {
                Some(GrantSet::decode(r.bytes_u32()?)?)
            } else {
                None
            };
            let invite = if r.flag()? {
                Some(Invite::decode(r.bytes_u16()?)?)
            } else {
                None
            };
            Ok(Self {
                key,
                incarnation,
                grants,
                invite,
            })
        };
        let stored = read().map_err(|_| Error::Stored)?;
        r.finish().map_err(|_| Error::Stored)?;
        if stored.grants.is_some() && stored.invite.is_some() {
            return Err(Error::Stored);
        }
        if let Some(set) = &stored.grants
            && !set.resolve().contains(&stored.key.node_id())
        {
            return Err(Error::Stored);
        }
        Ok(stored)
    }
}
