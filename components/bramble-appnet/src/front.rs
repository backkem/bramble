//! How a visitor on a site's LAN reaches the mesh's apps (decisions 0023 and 0030): each site's
//! **service address** in the shared map, the **front**'s MAC, and the ranking that says which
//! box holds a site's front.
//!
//! ```text
//!  key      "front/" · site label (0 to 63 bytes; empty: the boxes that state no site)
//!  address  = version (u8, 1) · IPv4 address (4 bytes) · prefix length (u8, 1 to 32)
//! ```
//!
//! A **shared** key (any member may write it): the owner sets a site's service address by a
//! command on any box, and every box of the site reads the same one. The address must be one a
//! host on that LAN can have: not unspecified, loopback, multicast or broadcast, and with a
//! prefix of 30 or shorter, neither the network's first nor its last address. Canonical: exactly
//! six bytes; decoding refuses anything else and never panics.
//!
//! The front's **MAC** is the same whichever box holds it, so a visitor's cached link-layer
//! entry stays right when the front moves: `02` (locally administered, unicast) and the first
//! 40 bits of `SHA-256("bramble-appnet front mac" 00 ‖ mesh id ‖ len ‖ site)`, `len` the site
//! label's length as one byte.
//!
//! **Who holds a site's front** ([`front_holder`], decision 0035): the candidates are the members
//! that state that site and say they may hold a front (`bramble-facts`, tag 2). Of those `up` in
//! the deciding box's view (itself counting as `up`), the **tier** is the ones not in reserve if
//! any is up, else the ones in reserve (their facts state low power or ephemeral, decision
//! 0031). In the tier, the one with the **oldest live claim** holds it; if none has a claim, the
//! first in the ranking. The ranking puts boxes in reserve last, and otherwise orders by
//! `SHA-256("bramble-appnet front rank" 00 ‖ mesh id ‖ len ‖ site ‖ node id)`, lowest first: a
//! rendezvous ranking, the same on every box.
//!
//! A **front claim** is what a box writes when it takes its site's front, under its own owned key
//! `front`, and deletes when it lets it go:
//!
//! ```text
//!  key    0x00 · owner's node id · "front"
//!  claim  = version (u8, 1) · the owner's incarnation (u64, big-endian)
//! ```
//!
//! A claim is **live** while its incarnation is the one gossip knows its owner to be in now, so a
//! claim left by a box that crashed dies when the box boots again. Claims are ordered by the
//! version of their entry in the shared map (a hybrid logical clock, decision 0033): lower is
//! older. So a box that holds the front keeps it while it is up, a box that comes back does not
//! take it back, two boxes that both took it while they could not hear each other settle on the
//! one that took it first, and a box in reserve hands it to a box of its site that is not as
//! soon as one is up (the tier changes). Canonical: exactly nine bytes.
//!
//! ```
//! use bramble_appnet::{ServiceAddress, front_key};
//!
//! assert_eq!(front_key(b"home").unwrap(), b"front/home");
//! let home = ServiceAddress::new("10.0.0.250".parse().unwrap(), 24).unwrap();
//! assert_eq!(home.encode(), [1, 10, 0, 0, 250, 24]);
//! assert_eq!(ServiceAddress::decode(&home.encode()), Ok(home));
//! assert!(ServiceAddress::new("10.0.0.255".parse().unwrap(), 24).is_none(), "the broadcast");
//! ```

use alloc::vec::Vec;
use core::net::Ipv4Addr;

use bramble_membership::{MeshId, NodeId};
use sha2::{Digest, Sha256};

use crate::Malformed;

/// The prefix of every service address key in the shared map.
pub const FRONT_PREFIX: &[u8] = b"front/";

/// The only version of the service address record this crate writes and reads.
pub const FRONT_VERSION: u8 = 1;

/// The longest site label, in bytes.
const MAX_SITE: usize = 63;

/// The domain of the hash that draws a front's MAC.
const MAC_DOMAIN: &[u8] = b"bramble-appnet front mac\0";

/// The domain of the hash that ranks a site's boxes for its front.
const RANK_DOMAIN: &[u8] = b"bramble-appnet front rank\0";

/// Whether `site` is a site label as node facts hold it (a DNS label in lower case), or empty:
/// the boxes that state no site.
fn is_site(site: &[u8]) -> bool {
    site.is_empty()
        || (site.len() <= MAX_SITE
            && site
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
            && site.first() != Some(&b'-')
            && site.last() != Some(&b'-'))
}

/// The key of the service address of `site` (a site label's bytes; empty for the boxes that
/// state no site), if `site` is one.
pub fn front_key(site: &[u8]) -> Option<Vec<u8>> {
    if !is_site(site) {
        return None;
    }
    let mut key = Vec::with_capacity(FRONT_PREFIX.len().saturating_add(site.len()));
    key.extend_from_slice(FRONT_PREFIX);
    key.extend_from_slice(site);
    Some(key)
}

/// The site whose service address `key` holds, if it is such a key.
pub fn front_site(key: &[u8]) -> Option<&[u8]> {
    key.strip_prefix(FRONT_PREFIX).filter(|s| is_site(s))
}

/// A site's service address on its LAN: an IPv4 address and the LAN's prefix length.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ServiceAddress {
    address: Ipv4Addr,
    length: u8,
}

impl ServiceAddress {
    /// The address `address` on a LAN of prefix length `length`, if a host there can have it.
    pub fn new(address: Ipv4Addr, length: u8) -> Option<Self> {
        if !(1..=32).contains(&length)
            || address.is_unspecified()
            || address.is_loopback()
            || address.is_multicast()
            || address.is_broadcast()
        {
            return None;
        }
        if length <= 30 {
            let host = u32::MAX.checked_shr(u32::from(length)).unwrap_or(0);
            let bits = address.to_bits() & host;
            if bits == 0 || bits == host {
                return None;
            }
        }
        Some(Self { address, length })
    }

    /// The address.
    pub fn address(&self) -> Ipv4Addr {
        self.address
    }

    /// The LAN's prefix length.
    pub fn length(&self) -> u8 {
        self.length
    }

    /// The record's bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(6);
        out.push(FRONT_VERSION);
        out.extend_from_slice(&self.address.octets());
        out.push(self.length);
        out
    }

    /// Reads a record; refuses another version, another length or an address no host has.
    pub fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        let [FRONT_VERSION, a, b, c, d, length] = bytes else {
            return Err(Malformed);
        };
        Self::new(Ipv4Addr::new(*a, *b, *c, *d), *length).ok_or(Malformed)
    }
}

/// The hash of a domain, the mesh, the site (with its length) and `more`.
fn site_hash(domain: &[u8], mesh: &MeshId, site: &[u8], more: &[u8]) -> [u8; 32] {
    let len = u8::try_from(site.len()).unwrap_or(u8::MAX);
    Sha256::new()
        .chain_update(domain)
        .chain_update(mesh.as_bytes())
        .chain_update([len])
        .chain_update(site)
        .chain_update(more)
        .finalize()
        .into()
}

/// The MAC of `site`'s front in `mesh`: `02` and 40 bits of SHA-256, the same whichever box
/// holds it.
pub fn front_mac(mesh: &MeshId, site: &[u8]) -> [u8; 6] {
    let h = site_hash(MAC_DOMAIN, mesh, site, &[]);
    let [a, b, c, d, e, ..] = h;
    [0x02, a, b, c, d, e]
}

/// `node`'s place in the ranking of `site`'s boxes for its front: lower comes first.
pub fn front_rank(mesh: &MeshId, site: &[u8], node: &NodeId) -> [u8; 32] {
    site_hash(RANK_DOMAIN, mesh, site, node.as_bytes())
}

/// The name of a box's front claim under its owned prefix.
const CLAIM: &[u8] = b"front";

/// The only version of the front claim this crate writes and reads.
pub const CLAIM_VERSION: u8 = 1;

/// The key of `owner`'s front claim in the shared map: `0x00`, its node id, `front`.
pub fn claim_key(owner: &NodeId) -> Vec<u8> {
    crate::owned(owner, CLAIM)
}

/// The node whose front claim lives under `key`, if `key` is a front claim key.
pub fn claim_owner(key: &[u8]) -> Option<NodeId> {
    let (owner, name) = crate::split_owned(key)?;
    (name == CLAIM).then_some(owner)
}

/// A box's claim that it holds its site's front: written when it takes the front, deleted when it
/// lets it go. Live while `incarnation` is the box's incarnation now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FrontClaim {
    incarnation: u64,
}

impl FrontClaim {
    /// The claim of a box in `incarnation`.
    pub const fn new(incarnation: u64) -> Self {
        Self { incarnation }
    }

    /// The incarnation of the box that wrote it.
    pub const fn incarnation(&self) -> u64 {
        self.incarnation
    }

    /// The claim's bytes: version, then the incarnation.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(9);
        out.push(CLAIM_VERSION);
        out.extend_from_slice(&self.incarnation.to_be_bytes());
        out
    }

    /// Reads a claim: exactly nine bytes, version 1.
    pub fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        let (&version, rest) = bytes.split_first().ok_or(Malformed)?;
        let incarnation: [u8; 8] = rest.try_into().map_err(|_| Malformed)?;
        if version != CLAIM_VERSION {
            return Err(Malformed);
        }
        Ok(Self {
            incarnation: u64::from_be_bytes(incarnation),
        })
    }
}

/// A box that may hold a site's front, as a deciding box sees it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Candidate {
    /// Its node id.
    pub node: NodeId,
    /// It is in reserve (its facts state low power or ephemeral, decision 0031): it ranks after
    /// every box that is not.
    pub reserve: bool,
    /// It is `up` in the deciding box's view (the deciding box itself always is).
    pub up: bool,
    /// Its live front claim, if the deciding box's map holds one: the counter of the claim's
    /// version in the map. Lower is older.
    pub claim: Option<u64>,
}

/// The ranking of `candidates` for `site`'s front, first first: those that are not
/// in reserve, then those that are, each by [`front_rank`]. Health plays no part.
pub fn front_ranking(mesh: &MeshId, site: &[u8], candidates: &[Candidate]) -> Vec<Candidate> {
    let mut ranked: Vec<([u8; 32], Candidate)> = candidates
        .iter()
        .map(|c| (front_rank(mesh, site, &c.node), *c))
        .collect();
    ranked.sort_by(|(a, x), (b, y)| (x.reserve, a).cmp(&(y.reserve, b)));
    ranked.dedup_by(|(_, x), (_, y)| x.node == y.node);
    ranked.into_iter().map(|(_, c)| c).collect()
}

/// Who holds `site`'s front (decision 0035): of the candidates that are `up`, the tier (those
/// not in reserve if any is up, else those in reserve); in the tier, the one with the oldest
/// claim, ties going to the first in [`front_ranking`]; if none in the tier has a claim, the
/// first in the ranking. `None` if none is up.
pub fn front_holder(mesh: &MeshId, site: &[u8], candidates: &[Candidate]) -> Option<NodeId> {
    let up: Vec<Candidate> = front_ranking(mesh, site, candidates)
        .into_iter()
        .filter(|c| c.up)
        .collect();
    let reserve_only = up.iter().all(|c| c.reserve);
    let tier: Vec<Candidate> = up
        .into_iter()
        .filter(|c| c.reserve == reserve_only)
        .collect();
    let oldest = tier
        .iter()
        .enumerate()
        .filter_map(|(at, c)| Some(((c.claim?, at), c.node)))
        .min()
        .map(|(_, node)| node);
    oldest.or_else(|| tier.first().map(|c| c.node))
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use alloc::vec;
    use bramble_membership::SecretKey;
    use proptest::prelude::*;

    fn node(n: u8) -> NodeId {
        SecretKey::from_bytes(&[n; 32]).node_id()
    }

    fn mesh() -> MeshId {
        MeshId::from_bytes([7; 32])
    }

    #[test]
    fn golden_vectors() {
        let a = ServiceAddress::new(Ipv4Addr::new(10, 0, 0, 250), 24).unwrap();
        assert_eq!(a.encode(), vec![1, 10, 0, 0, 250, 24]);
        assert_eq!(front_key(b"cabin").unwrap(), b"front/cabin".to_vec());
        assert_eq!(front_key(b"").unwrap(), b"front/".to_vec());
        assert_eq!(front_site(b"front/cabin"), Some(&b"cabin"[..]));
        assert_eq!(front_site(b"front/"), Some(&b""[..]));
        assert_eq!(front_site(b"front/Cabin"), None);
        assert_eq!(front_site(b"apps/web"), None);
        // The MAC and the ranking, pinned: they are what every box must compute alike.
        assert_eq!(
            front_mac(&mesh(), b"home"),
            [0x02, 0xce, 0x0c, 0x1f, 0x90, 0x9b]
        );
        assert_eq!(
            front_rank(&mesh(), b"home", &node(1))[..4],
            [0xf3, 0x5f, 0xb8, 0x71]
        );
    }

    #[test]
    fn what_is_refused() {
        for bad in [
            &[][..],
            &[1, 10, 0, 0, 250],
            &[1, 10, 0, 0, 250, 24, 0],
            &[2, 10, 0, 0, 250, 24],
            &[1, 10, 0, 0, 250, 0],
            &[1, 10, 0, 0, 250, 33],
            &[1, 0, 0, 0, 0, 24],
            &[1, 127, 0, 0, 1, 8],
            &[1, 224, 0, 0, 251, 24],
            &[1, 255, 255, 255, 255, 24],
            &[1, 10, 0, 0, 0, 24],
            &[1, 10, 0, 0, 255, 24],
        ] {
            assert_eq!(ServiceAddress::decode(bad), Err(Malformed), "{bad:?}");
        }
        assert!(ServiceAddress::new(Ipv4Addr::new(10, 0, 0, 0), 32).is_some());
        assert_eq!(front_key(b"-a"), None);
        assert_eq!(front_key(&[b'a'; 64]), None);
    }

    fn candidate(n: u8, reserve: bool, up: bool, claim: Option<u64>) -> Candidate {
        Candidate {
            node: node(n),
            reserve,
            up,
            claim,
        }
    }

    #[test]
    fn a_claim_is_nine_bytes_under_the_owners_key() {
        let claim = FrontClaim::new(0x0102_0304_0506_0708);
        assert_eq!(claim.encode(), vec![1, 1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(FrontClaim::decode(&claim.encode()), Ok(claim));
        for bad in [
            &[][..],
            &[1],
            &[1, 0, 0, 0, 0, 0, 0, 0],
            &[2, 0, 0, 0, 0, 0, 0, 0, 1],
            &[1; 10],
        ] {
            assert_eq!(FrontClaim::decode(bad), Err(Malformed), "{bad:?}");
        }
        let key = claim_key(&node(1));
        assert_eq!(key.len(), 33 + 5);
        assert_eq!(&key[33..], b"front");
        assert_eq!(claim_owner(&key), Some(node(1)));
        assert_eq!(claim_owner(&crate::net_key(&node(1))), None);
    }

    #[test]
    fn the_oldest_claim_holds_it_and_reserve_comes_last() {
        let everyone: Vec<Candidate> = (1..=4).map(|k| candidate(k, false, true, None)).collect();
        let ranking: Vec<NodeId> = front_ranking(&mesh(), b"home", &everyone)
            .iter()
            .map(|c| c.node)
            .collect();
        let index = |id: NodeId| (1..=4u8).find(|k| node(*k) == id).unwrap();
        let (first, second) = (index(ranking[0]), index(ranking[1]));
        // No claims: the first in the ranking.
        assert_eq!(front_holder(&mesh(), b"home", &everyone), Some(ranking[0]));
        // The second holds a claim: it keeps the front though the first is up.
        let held: Vec<Candidate> = (1..=4)
            .map(|k| candidate(k, false, true, (k == second).then_some(10)))
            .collect();
        assert_eq!(front_holder(&mesh(), b"home", &held), Some(ranking[1]));
        // Two claims (a split healed): the older one.
        let two: Vec<Candidate> = (1..=4)
            .map(|k| {
                let claim = match k {
                    k if k == first => Some(20),
                    k if k == second => Some(10),
                    _ => None,
                };
                candidate(k, false, true, claim)
            })
            .collect();
        assert_eq!(front_holder(&mesh(), b"home", &two), Some(ranking[1]));
        // The holder down: its claim does not count; the first up in the ranking.
        let down: Vec<Candidate> = held
            .iter()
            .map(|c| Candidate {
                up: c.node != ranking[1],
                ..*c
            })
            .collect();
        assert_eq!(front_holder(&mesh(), b"home", &down), Some(ranking[0]));
        // A box in reserve holds it only while no box that is not is up, claim or none.
        let phone: Vec<Candidate> = (1..=2)
            .map(|k| candidate(k, k == 1, k == 1, (k == 1).then_some(5)))
            .collect();
        assert_eq!(front_holder(&mesh(), b"home", &phone), Some(node(1)));
        let back: Vec<Candidate> = phone.iter().map(|c| Candidate { up: true, ..*c }).collect();
        assert_eq!(front_holder(&mesh(), b"home", &back), Some(node(2)));
        // Nobody up: nobody holds it.
        let off: Vec<Candidate> = two.iter().map(|c| Candidate { up: false, ..*c }).collect();
        assert_eq!(front_holder(&mesh(), b"home", &off), None);
    }

    /// Candidates from generated parts: up, in reserve, a claim (counter) or none.
    fn candidates(parts: &[(bool, bool, Option<u8>)]) -> Vec<Candidate> {
        parts
            .iter()
            .enumerate()
            .map(|(i, (up, reserve, claim))| {
                candidate(i as u8 + 1, *reserve, *up, claim.map(u64::from))
            })
            .collect()
    }

    proptest! {
        #[test]
        fn decoding_is_canonical_and_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..12)) {
            if let Ok(a) = ServiceAddress::decode(&bytes) {
                prop_assert_eq!(a.encode(), bytes.clone());
            }
            if let Ok(c) = FrontClaim::decode(&bytes) {
                prop_assert_eq!(c.encode(), bytes);
            }
        }

        /// Every box with the same view picks the same holder, in whatever order it lists the
        /// candidates; the holder is up; it is in reserve only if no box that is not is up; and
        /// in its tier it holds the oldest claim (the first in the ranking of those that hold
        /// it), or no box of the tier has a claim and it is the tier's first in the ranking.
        #[test]
        fn the_holder_is_one_and_follows_the_rule(
            parts in proptest::collection::vec((any::<bool>(), any::<bool>(), proptest::option::of(0..4u8)), 1..8),
            order in proptest::collection::vec(any::<u8>(), 1..8),
        ) {
            let all = candidates(&parts);
            let mut shuffled = all.clone();
            for (i, k) in order.iter().enumerate() {
                let n = shuffled.len();
                shuffled.swap(i % n, usize::from(*k) % n);
            }
            let holder = front_holder(&mesh(), b"home", &all);
            prop_assert_eq!(holder, front_holder(&mesh(), b"home", &shuffled));
            let Some(h) = holder else {
                prop_assert!(all.iter().all(|c| !c.up));
                return Ok(());
            };
            let ranking = front_ranking(&mesh(), b"home", &all);
            let me = ranking.iter().find(|c| c.node == h).copied().unwrap();
            prop_assert!(me.up);
            if me.reserve {
                prop_assert!(ranking.iter().all(|c| !c.up || c.reserve));
            }
            let tier: Vec<&Candidate> = ranking
                .iter()
                .filter(|c| c.up && c.reserve == me.reserve)
                .collect();
            match tier.iter().filter_map(|c| c.claim).min() {
                Some(oldest) => {
                    let first = tier.iter().find(|c| c.claim == Some(oldest)).unwrap();
                    prop_assert_eq!(first.node, h);
                }
                None => prop_assert_eq!(tier[0].node, h),
            }
        }

        /// **No trading back and forth.** Boxes come and go, every box seeing the same; the
        /// holder writes a claim when it takes the front and deletes it when it lets go; a box
        /// that goes down loses its claim (it comes back in a new incarnation). The holder changes
        /// only when it went down, or when it is in reserve and a box that is not came up: a box
        /// that comes back never takes the front from a holder that is up and not in reserve.
        #[test]
        fn the_front_moves_only_when_its_holder_fails_or_is_in_reserve(
            reserve in proptest::collection::vec(any::<bool>(), 2..6),
            steps in proptest::collection::vec(any::<u8>(), 1..60),
        ) {
            let n = reserve.len();
            let mut up = vec![true; n];
            let mut claims: Vec<Option<u64>> = vec![None; n];
            let mut clock = 0u64;
            let view = |up: &[bool], claims: &[Option<u64>]| -> Vec<Candidate> {
                (0..n).map(|i| candidate(i as u8 + 1, reserve[i], up[i], claims[i])).collect()
            };
            let mut holder: Option<NodeId> = None;
            for step in steps {
                let i = usize::from(step) % n;
                let was_up = up.clone();
                up[i] = !up[i];
                if !up[i] {
                    claims[i] = None;
                }
                let now = front_holder(&mesh(), b"home", &view(&up, &claims));
                if let Some(before) = holder.filter(|_| now != holder) {
                    let b = (0..n).find(|k| node(*k as u8 + 1) == before).unwrap();
                    let failed = !up[b];
                    let gave_way = reserve[b] && (0..n).any(|k| up[k] && !reserve[k] && !was_up[k]);
                    prop_assert!(failed || gave_way, "n{} lost the front at a step of n{}", b + 1, i + 1);
                }
                // The holder claims it; the others let go of theirs.
                for (k, claim) in claims.iter_mut().enumerate() {
                    let holds = now == Some(node(k as u8 + 1));
                    if holds && claim.is_none() {
                        clock += 1;
                        *claim = Some(clock);
                    } else if !holds {
                        *claim = None;
                    }
                }
                holder = now;
            }
        }
    }
}
