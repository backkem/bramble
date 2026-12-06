//! The box's LAN (decision 0054): what the node says of itself there, the boxes it hears, and
//! which of them it dials.
//!
//! With config `discovery` on, the node says its node id, its links' port and its mesh (or that
//! it is unclaimed) through `bramble:node/discovery`, and hears the other boxes that say the
//! same. Every box heard is a line for the owner (`lan-found`, `lan-gone`). The node dials a box
//! heard only when it has a reason to:
//!
//! - **joining** with an invite: every box that says it is of the invite's mesh, so a newcomer
//!   joins without being given an address;
//! - **a member**: every box that says it is of its mesh and is a member it holds no link to, so
//!   a box restarted with no configured peers finds its mesh again;
//! - **a member of a rooted mesh** (decision 0059): also a box that says it is of its mesh and is
//!   not a member it knows, once for what it says: boxes admitted by one owner key that never met
//!   are one mesh before they meet, and learn it on the link. A box that links and is still no
//!   member is not dialed again until it says something new.
//!
//! An unclaimed box, or a box of another mesh, is shown and never dialed. Links prove node ids
//! (decision 0021), and admission is the members' as before: a box that says a mesh it is not a
//! member of gains nothing by it but a dial.

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;

use bramble_membership::{MeshId, NodeId};

use crate::lines::event_line;

/// What this box says of itself on its LAN.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Advert {
    /// Its node id.
    pub node: NodeId,
    /// Its links' port.
    pub port: u16,
    /// Its mesh; `None` while it is unclaimed, joining included.
    pub mesh: Option<MeshId>,
}

/// A box heard on the LAN, as it says of itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heard {
    /// Its node id.
    pub node: NodeId,
    /// Its mesh; `None` if it says it is unclaimed.
    pub mesh: Option<MeshId>,
    /// Where its links listen.
    pub address: SocketAddr,
}

/// A change in the boxes heard, as the provider reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// A box heard, or saying something new.
    Found(Heard),
    /// A box no longer heard.
    Gone(NodeId),
}

/// The boxes heard on the LAN.
#[derive(Clone, Debug, Default)]
pub struct Lan {
    heard: BTreeMap<NodeId, Heard>,
    /// The boxes that are not members dialed as a rooted mesh's, with what they said then.
    strangers: BTreeMap<NodeId, Heard>,
}

impl Lan {
    /// Takes the provider's changes; returns the owner's lines for them, in order. A box that
    /// says what it said before is no change.
    pub fn take(&mut self, changes: Vec<Change>) -> Vec<String> {
        let mut lines = Vec::new();
        for change in changes {
            match change {
                Change::Found(h) => {
                    if self.heard.insert(h.node, h) == Some(h) {
                        continue;
                    }
                    let mesh = h
                        .mesh
                        .map_or_else(|| "unclaimed".to_owned(), |m| m.to_string());
                    lines.push(event_line(
                        "lan-found",
                        &[
                            ("node", h.node.to_string()),
                            ("mesh", mesh),
                            ("address", h.address.to_string()),
                        ],
                    ));
                }
                Change::Gone(node) => {
                    if self.heard.remove(&node).is_some() {
                        lines.push(event_line("lan-gone", &[("node", node.to_string())]));
                    }
                }
            }
        }
        lines
    }

    /// The addresses to dial, in order of node id: while `joining` a mesh, every box heard that
    /// says it is of that mesh; as a member of `mesh`, every box heard that says it is of it and
    /// is one of `members` with no link (`linked`), and if the mesh is `rooted` (decision 0059),
    /// every other box heard that says it is of it with no link, once for what it says;
    /// otherwise none.
    pub fn to_dial(
        &mut self,
        mesh: Option<MeshId>,
        rooted: bool,
        joining: Option<MeshId>,
        members: &BTreeSet<NodeId>,
        linked: impl Fn(&NodeId) -> bool,
    ) -> Vec<SocketAddr> {
        let mut out = Vec::new();
        for h in self.heard.values() {
            let dial = match (mesh, joining) {
                (Some(m), _) if h.mesh == Some(m) && !linked(&h.node) => {
                    if members.contains(&h.node) {
                        true
                    } else if rooted && self.strangers.get(&h.node) != Some(h) {
                        self.strangers.insert(h.node, *h);
                        true
                    } else {
                        false
                    }
                }
                (Some(_), _) => false,
                (None, Some(j)) => h.mesh == Some(j),
                (None, None) => false,
            };
            if dial {
                out.push(h.address);
            }
        }
        out
    }

    /// The boxes heard now.
    pub fn heard(&self) -> impl Iterator<Item = &Heard> {
        self.heard.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(n: u8) -> NodeId {
        bramble_membership::SecretKey::from_bytes(&[n; 32]).node_id()
    }

    fn heard(n: u8, mesh: Option<u8>) -> Heard {
        Heard {
            node: node(n),
            mesh: mesh.map(|m| MeshId::from_bytes([m; 32])),
            address: SocketAddr::from(([10, 0, 0, n], 7000)),
        }
    }

    #[test]
    fn every_box_heard_is_a_line_and_the_same_again_is_none() {
        let mut lan = Lan::default();
        let lines = lan.take(vec![
            Change::Found(heard(1, None)),
            Change::Found(heard(2, Some(9))),
        ]);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("lan-found "), "{}", lines[0]);
        assert!(lines[0].contains("mesh=unclaimed"), "{}", lines[0]);
        assert!(lines[1].contains(&format!("mesh={}", MeshId::from_bytes([9; 32]))));
        assert!(lan.take(vec![Change::Found(heard(1, None))]).is_empty());
        assert_eq!(lan.take(vec![Change::Found(heard(1, Some(9)))]).len(), 1);
        assert_eq!(lan.take(vec![Change::Gone(node(1))]).len(), 1);
        assert!(lan.take(vec![Change::Gone(node(1))]).is_empty());
    }

    #[test]
    fn who_is_dialed() {
        let mut lan = Lan::default();
        lan.take(vec![
            Change::Found(heard(1, None)),
            Change::Found(heard(2, Some(9))),
            Change::Found(heard(3, Some(9))),
            Change::Found(heard(4, Some(8))),
        ]);
        let at = |n: u8| SocketAddr::from(([10, 0, 0, n], 7000));
        let nine = Some(MeshId::from_bytes([9; 32]));
        let none = BTreeSet::new();
        // Unclaimed and not joining: nobody.
        assert!(lan.to_dial(None, false, None, &none, |_| false).is_empty());
        // Joining mesh 9: both boxes that say it, whatever their order.
        let mut joining = lan.to_dial(None, false, nine, &none, |_| false);
        joining.sort();
        assert_eq!(joining, vec![at(2), at(3)]);
        // A member of mesh 9: members only, and only those without a link.
        let members = BTreeSet::from([node(2), node(3)]);
        assert_eq!(
            lan.to_dial(nine, false, None, &members, |n| *n == node(2)),
            vec![at(3)]
        );
        let only_two = BTreeSet::from([node(2)]);
        assert_eq!(
            lan.to_dial(nine, false, None, &only_two, |_| false),
            vec![at(2)]
        );
    }

    /// A member of a rooted mesh (decision 0059) also dials a box that says its mesh and is not a
    /// member it knows, once for what that box says.
    #[test]
    fn a_rooted_mesh_dials_a_stranger_of_its_mesh_once() {
        let mut lan = Lan::default();
        lan.take(vec![
            Change::Found(heard(2, Some(9))),
            Change::Found(heard(3, Some(9))),
            Change::Found(heard(4, Some(8))),
        ]);
        let at = |n: u8| SocketAddr::from(([10, 0, 0, n], 7000));
        let nine = Some(MeshId::from_bytes([9; 32]));
        let members = BTreeSet::from([node(2)]);
        // A claimed mesh: members only, as before.
        assert_eq!(
            lan.to_dial(nine, false, None, &members, |_| false),
            vec![at(2)]
        );
        // A rooted mesh: box 3 too, which is no member here yet; box 4 says another mesh.
        assert_eq!(
            lan.to_dial(nine, true, None, &members, |_| false),
            vec![at(2), at(3)]
        );
        // Box 3 linked, synced and is still no member: not again, until it says something new.
        assert_eq!(
            lan.to_dial(nine, true, None, &members, |_| false),
            vec![at(2)]
        );
        let mut moved = heard(3, Some(9));
        moved.address = SocketAddr::from(([10, 0, 0, 33], 7000));
        lan.take(vec![Change::Found(moved)]);
        assert_eq!(
            lan.to_dial(nine, true, None, &members, |_| false),
            vec![at(2), moved.address]
        );
    }
}
