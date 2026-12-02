//! The link's wire inside karyon: the one protocol a node speaks with its peers, and its frames,
//! which carry `(channel, bytes)`.
//!
//! Links are `karyon_p2p` sessions (decision 0021). karyon's transport is `karyon-wasi`'s
//! `WasiTcp` wrapped in its `auth::Authenticated`, which proves each end's node id before
//! karyon reads a byte; karyon then runs its own handshake (version, protocols, the claimed
//! peer id held to the proven one), its `PING` keep-alive, and one session per peer. Every
//! consumer's messages travel in one karyon protocol, [`PROTOCOL`], one karyon message per
//! frame:
//!
//! ```text
//!  frame   = channel (u8) · payload (0 to 65,536 bytes)
//!  channel 0, control:
//!    reset = 0x01 · channel (u8, not 0)                                          2 bytes
//!  channel 1, gossip: one `bramble-gossip` message
//!  channel 2, state:  one `bramble-state` message
//!  channel 3, store:  one `bramble-store` message
//! ```
//!
//! One protocol, not one per consumer: karyon delivers each protocol's messages to a task of
//! its own, so several protocols would lose the one order per link that the consumers share
//! today (a grant before the map entries it admits, on the same link). Who may speak which
//! channel is the host's rule ([`crate::host`], `Host::frame`): a peer that is not a member
//! speaks only gossip's channel, which for a non-member carries the join exchange.
//!
//! **Reset.** A sender whose queue for a channel overflowed drops what did not fit and sends
//! `reset` for that channel, in that channel's order, once everything queued before it has
//! gone. The receiver's consumer of that channel hears the link go down and come up again, as
//! the sender's did: both start their view of the link afresh, and whatever the dropped
//! messages carried the consumer repairs itself (see the host's docs, "Queues").
//!
//! **What it does not protect.** No encryption and no integrity: see `karyon_wasi::auth`. Grants
//! and invites are signed themselves and stay safe from forgery; gossip's other messages
//! (hellos, digests, heartbeats), the map's and the store's do not.

/// The karyon protocol every consumer's frames travel in.
pub const PROTOCOL: &str = "bramble";

/// The version of [`PROTOCOL`]: a peer with another is not linked (karyon's negotiation).
pub const PROTOCOL_VERSION: &str = "1.0.0";

/// A channel on a link: what a frame's payload is for. Each consumer of links has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Channel(u8);

impl Channel {
    /// The link's own messages: resets.
    pub const CONTROL: Channel = Channel(0);
    /// `bramble-gossip`'s messages: for a peer that is not a member, the join exchange.
    pub const GOSSIP: Channel = Channel(1);
    /// `bramble-state`'s messages: the shared map.
    pub const STATE: Channel = Channel(2);
    /// `bramble-store`'s messages: the object store.
    pub const STORE: Channel = Channel(3);
    /// The app network's consumer (decision 0015). Nothing is sent on it yet: it hears notes
    /// only.
    pub const NET: Channel = Channel(4);
    /// The apps consumer: the reconciler (decisions 0016 and 0017). Nothing is sent on it: boxes
    /// coordinate through the shared map and gossip.
    pub const APPS: Channel = Channel(5);

    /// The channel's byte on the wire.
    pub const fn byte(self) -> u8 {
        self.0
    }
}

/// The largest payload a frame carries: a `bramble-gossip`, `bramble-state` or `bramble-store`
/// message at its largest (all 64 KiB).
pub const MAX_PAYLOAD: usize = 65_536;

/// The largest frame: the channel byte and the largest payload. A longer one closes the link.
pub const MAX_FRAME: usize = 1 + MAX_PAYLOAD;

/// A frame of `payload` on `channel`. `None` if the payload is longer than [`MAX_PAYLOAD`].
pub fn frame(channel: Channel, payload: &[u8]) -> Option<Vec<u8>> {
    if payload.len() > MAX_PAYLOAD {
        return None;
    }
    let mut out = Vec::with_capacity(1 + payload.len());
    out.push(channel.0);
    out.extend_from_slice(payload);
    Some(out)
}

/// A frame's channel and payload. `None` for an empty frame or one longer than [`MAX_FRAME`].
pub fn unframe(frame: &[u8]) -> Option<(Channel, &[u8])> {
    if frame.len() > MAX_FRAME {
        return None;
    }
    let (&channel, payload) = frame.split_first()?;
    Some((Channel(channel), payload))
}

/// A message on the control channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Control {
    /// The sender dropped messages of this channel: its consumer's view of the link starts
    /// afresh, and so must the receiver's.
    Reset(Channel),
}

const RESET: u8 = 0x01;

impl Control {
    /// The payload of this message on the control channel.
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Control::Reset(channel) => vec![RESET, channel.0],
        }
    }

    /// Reads a control payload. Accepts exactly what [`encode`](Self::encode) writes; anything
    /// else is `None`. Never panics.
    pub fn decode(payload: &[u8]) -> Option<Control> {
        match payload {
            [RESET, channel] if *channel != 0 => Some(Control::Reset(Channel(*channel))),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn control_messages_on_the_wire() {
        assert_eq!(Control::Reset(Channel::STATE).encode(), vec![RESET, 2]);
        assert_eq!(
            Control::decode(&[RESET, 2]),
            Some(Control::Reset(Channel::STATE))
        );
        for bad in [
            vec![RESET, 0],
            vec![RESET],
            vec![RESET, 1, 1],
            vec![0x04, 2],
            vec![9],
            vec![],
        ] {
            assert_eq!(Control::decode(&bad), None, "{bad:?}");
        }
    }

    #[test]
    fn frames_carry_a_channel_and_are_bounded() {
        let f = frame(Channel::GOSSIP, b"abc").unwrap();
        assert_eq!(f, vec![1, b'a', b'b', b'c']);
        assert_eq!(unframe(&f), Some((Channel::GOSSIP, &b"abc"[..])));
        assert_eq!(unframe(&[]), None);
        assert!(frame(Channel::GOSSIP, &vec![0; MAX_PAYLOAD]).is_some());
        assert!(frame(Channel::GOSSIP, &vec![0; MAX_PAYLOAD + 1]).is_none());
        assert_eq!(unframe(&vec![1; MAX_FRAME + 1]), None);
    }

    proptest! {
        #[test]
        fn control_decoding_is_canonical_and_never_panics(
            bytes in proptest::collection::vec(any::<u8>(), 0..8),
        ) {
            if let Some(message) = Control::decode(&bytes) {
                prop_assert_eq!(message.encode(), bytes);
            }
        }

        #[test]
        fn frames_round_trip(channel in any::<u8>(), payload in proptest::collection::vec(any::<u8>(), 0..64)) {
            let f = frame(Channel(channel), &payload).unwrap();
            prop_assert_eq!(unframe(&f), Some((Channel(channel), &payload[..])));
        }
    }
}
