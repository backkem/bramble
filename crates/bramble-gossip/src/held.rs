//! What the machine keeps of its own (decision 0081, section 3, `gossip/held`): the node's
//! key, its incarnation, the mesh it is in or joining, and a pending invite. The records are the
//! node's to keep, one key each; nothing about membership is kept here.

use alloc::string::String;
use alloc::vec::Vec;

use bramble_access::hook::{Invite, MeshId};
use bramble_keys::SecretKey;

use crate::Error;
use crate::codec::{Reader, put_u16};

/// The only version of the blob this crate reads and writes.
const VERSION: u8 = 1;

pub(crate) struct Held {
    pub(crate) key: SecretKey,
    pub(crate) incarnation: u64,
    pub(crate) mesh: Option<MeshId>,
    pub(crate) invite: Option<Invite>,
}

impl Held {
    pub(crate) fn encode(
        key: &SecretKey,
        incarnation: u64,
        mesh: Option<MeshId>,
        invite: Option<&Invite>,
    ) -> Vec<u8> {
        let mut out = alloc::vec![VERSION];
        out.extend_from_slice(&key.to_bytes());
        out.extend_from_slice(&incarnation.to_be_bytes());
        match mesh {
            None => out.push(0),
            Some(m) => {
                out.push(1);
                out.extend_from_slice(m.as_bytes());
            }
        }
        match invite {
            None => out.push(0),
            Some(invite) => {
                out.push(1);
                let text = invite.text();
                // An invite's text is at most the core's bound for it, far below 64 KiB.
                put_u16(&mut out, text.len());
                out.extend_from_slice(text.as_bytes());
            }
        }
        out
    }

    /// Decodes what [`Held::encode`] writes, and nothing else: an invite of another mesh than
    /// the one named, or an invite with no mesh, is refused.
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut r = Reader::new(bytes);
        let mut read = || -> Result<Held, crate::codec::Malformed> {
            if r.u8()? != VERSION {
                return Err(crate::codec::Malformed);
            }
            let key = SecretKey::from_bytes(&r.array()?);
            let incarnation = r.u64()?;
            let mesh = if r.flag()? {
                Some(MeshId::from_bytes(r.array()?))
            } else {
                None
            };
            let invite = if r.flag()? {
                let text = String::from_utf8(r.bytes_u16()?.to_vec())
                    .map_err(|_| crate::codec::Malformed)?;
                let invite = Invite::from_text(&text).map_err(|_| crate::codec::Malformed)?;
                // One text per invite.
                if invite.text() != text {
                    return Err(crate::codec::Malformed);
                }
                Some(invite)
            } else {
                None
            };
            Ok(Held {
                key,
                incarnation,
                mesh,
                invite,
            })
        };
        let held = read().map_err(|_| Error::Stored)?;
        r.finish().map_err(|_| Error::Stored)?;
        if let Some(invite) = &held.invite
            && held.mesh != Some(invite.mesh())
        {
            return Err(Error::Stored);
        }
        Ok(held)
    }
}
