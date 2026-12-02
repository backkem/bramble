//! Tunnels on the box's router (decision 0019): the router's commands that make and change them,
//! and what its events and its `tunnels` answer say, parsed.
//!
//! The router is wasmnet's; a tunnel is one of its ports, without a cable, whose packets cross
//! the network in UDP (Geneve for data, STUN for its checks). Its commands and their syntax are
//! wasmnet's (`wasmnet:router`, "Tunnels"); this module only writes and reads them.

use std::net::SocketAddr;

use crate::Prefix;

/// The longest tunnel name the router takes.
pub const MAX_NAME: usize = 32;

/// The most candidate endpoints the router keeps for one tunnel.
pub const MAX_PEERS: usize = 8;

/// The largest tunnel id (a Geneve VNI: 24 bits).
pub const MAX_ID: u32 = 0x00ff_ffff;

/// The kinds of the router's events this module reads: what a follower waits for.
pub const EVENT_KINDS: [&str; 8] = [
    "tunnel-added",
    "tunnel-removed",
    "tunnel-up",
    "tunnel-roamed",
    "tunnel-down",
    "tunnel-failed",
    "tunnel-reflexive",
    "tunnel-candidate",
];

/// What a tunnel lets in (`bramble:node/fabric`, `allow`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Allow {
    /// TCP to a destination prefix and port.
    TcpTo(Prefix, u16),
    /// Any packet to a destination prefix.
    AnyTo(Prefix),
}

/// A keyless tunnel as the node asks for it (`bramble:node/fabric`, `tunnel`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tunnel {
    /// Its name on the router: `a-z`, `0-9` and `-`, 1 to 32, starting with a letter.
    pub name: String,
    /// Its id: 1 to 2^24 - 1, the same at both ends.
    pub id: u32,
    /// Its transit address and length: this end's address inside the tunnel.
    pub local: Prefix,
    /// Where the other end may be, in order; none for a tunnel that waits to be found.
    pub peers: Vec<SocketAddr>,
    /// What the router sends over the tunnel.
    pub routes: Vec<Prefix>,
    /// If any, packets that arrive through the tunnel pass only as one of these, and as
    /// answers of flows that left through it.
    pub inbound: Vec<Allow>,
    /// How often it checks its peer once up and how long a silence takes it down, in ms; the
    /// router's defaults (25 s, 80 s) if none.
    pub liveness: Option<(u32, u32)>,
}

impl Tunnel {
    /// The router's `tunnel-add` argument for this tunnel: `<name> id <id> local <prefix>
    /// [peer <endpoint>,...] [keepalive <n>ms dead <n>ms]`. Fails, saying why, for a name, id,
    /// peer list or liveness the router would refuse.
    pub fn add_argument(&self) -> Result<String, String> {
        check_name(&self.name)?;
        if self.id == 0 || self.id > MAX_ID {
            return Err(format!("tunnel id {}: expected 1 to {MAX_ID}", self.id));
        }
        if self.peers.len() > MAX_PEERS {
            return Err(format!("at most {MAX_PEERS} peers for a tunnel"));
        }
        let mut text = format!("{} id {} local {}", self.name, self.id, self.local);
        if !self.peers.is_empty() {
            let peers: Vec<String> = self.peers.iter().map(SocketAddr::to_string).collect();
            text.push_str(" peer ");
            text.push_str(&peers.join(","));
        }
        if let Some((keepalive, dead)) = self.liveness {
            if keepalive == 0 || dead <= keepalive {
                return Err(format!(
                    "liveness {keepalive} ms, {dead} ms: expected a keepalive above 0 and a \
                     longer silence"
                ));
            }
            text.push_str(&format!(" keepalive {keepalive}ms dead {dead}ms"));
        }
        Ok(text)
    }

    /// The router's `allow-add` arguments for the tunnel's inbound rules, in order:
    /// `<name> tcp to <prefix> dport <port>` or `<name> any to <prefix>`.
    pub fn rules(&self) -> Vec<String> {
        self.inbound
            .iter()
            .map(|allow| match allow {
                Allow::TcpTo(to, port) => format!("{} tcp to {to} dport {port}", self.name),
                Allow::AnyTo(to) => format!("{} any to {to}", self.name),
            })
            .collect()
    }

    /// The router commands that make this tunnel what it says, in order, as `(command,
    /// argument)` for `devices.control`: `tunnel-add`, then `allow-add` for each inbound rule,
    /// then `route-replace` for each of its routes. Fails as [`Tunnel::add_argument`] does.
    pub fn commands(&self) -> Result<Vec<(&'static str, String)>, String> {
        let mut out = vec![("tunnel-add", self.add_argument()?)];
        for rule in self.rules() {
            out.push(("allow-add", rule));
        }
        for route in &self.routes {
            out.push(("route-replace", format!("{route} tunnel {}", self.name)));
        }
        Ok(out)
    }
}

/// The router's `tunnel-peer` argument: one more candidate for the tunnel `name`.
pub fn peer_argument(name: &str, peer: SocketAddr) -> Result<String, String> {
    check_name(name)?;
    Ok(format!("{name} {peer}"))
}

/// Fails unless `name` is a tunnel name the router takes.
pub fn check_name(name: &str) -> Result<(), String> {
    let ok = (1..=MAX_NAME).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if ok {
        Ok(())
    } else {
        Err(format!(
            "tunnel name {name:?}: expected a-z, 0-9 and -, 1 to {MAX_NAME}, starting with a letter"
        ))
    }
}

/// What one of the router's tunnel events says.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Change {
    /// The tunnel was added (`tunnel-added`).
    Added,
    /// The tunnel was removed, with the routes over it (`tunnel-removed`).
    Removed,
    /// It came up with this peer (`tunnel-up`).
    Up(SocketAddr),
    /// Its peer moved to this endpoint (`tunnel-roamed`).
    Roamed(SocketAddr),
    /// Nothing was heard from its peer for too long (`tunnel-down`): it probes again.
    Down,
    /// It probed every candidate for its rounds without an answer (`tunnel-failed`).
    Failed,
    /// Its outer endpoint as the other end or a reflector saw it (`tunnel-reflexive`).
    Reflexive(SocketAddr),
    /// One more candidate endpoint of its peer (`tunnel-candidate`).
    Candidate(SocketAddr),
}

/// One of the router's tunnel events, parsed: the tunnel's name and what changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// The tunnel.
    pub tunnel: String,
    /// What changed.
    pub change: Change,
}

/// The event `kind` with `fields` (as `wasmnet:infra/events.read` gives them), if it is a
/// tunnel event this module reads and is well formed; `None` otherwise (another kind, a field
/// missing, an endpoint that does not parse).
pub fn parse_event(kind: &str, fields: &[(String, String)]) -> Option<Event> {
    let field = |key: &str| {
        fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    };
    let endpoint = |key: &str| field(key)?.parse::<SocketAddr>().ok();
    let change = match kind {
        "tunnel-added" => Change::Added,
        "tunnel-removed" => Change::Removed,
        "tunnel-up" => Change::Up(endpoint("peer")?),
        "tunnel-roamed" => Change::Roamed(endpoint("to")?),
        "tunnel-down" => Change::Down,
        "tunnel-failed" => Change::Failed,
        "tunnel-reflexive" => Change::Reflexive(endpoint("endpoint")?),
        "tunnel-candidate" => Change::Candidate(endpoint("endpoint")?),
        _ => return None,
    };
    let tunnel = field("tunnel").filter(|t| check_name(t).is_ok())?;
    Some(Event {
        tunnel: tunnel.to_owned(),
        change,
    })
}

/// A tunnel's state, as the router's `tunnels` answer lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Phase {
    /// Nothing to probe: it waits to be found.
    Idle,
    /// Checking its candidates.
    Probing,
    /// Up with a peer.
    Up,
    /// No candidate answered.
    Failed,
}

/// One line of the router's `tunnels` answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    /// Its name.
    pub name: String,
    /// Its id.
    pub id: u32,
    /// Its state.
    pub phase: Phase,
    /// Its peer, once it has one.
    pub peer: Option<SocketAddr>,
    /// Its outer endpoint as last seen from outside, if known.
    pub reflexive: Option<SocketAddr>,
}

/// The router's `tunnels` answer, parsed: one line per tunnel, the name and then `<key>
/// <value>` pairs in a fixed order, of which later versions may append more. Fails, saying
/// which line, on a line without the name, `id` or `state`, or with a value that does not parse.
pub fn parse_tunnels(answer: &str) -> Result<Vec<State>, String> {
    let mut out = Vec::new();
    for line in answer.lines().filter(|l| !l.trim().is_empty()) {
        let bad = || format!("a `tunnels` line that does not parse: {line:?}");
        let mut words = line.split_whitespace();
        let name = words
            .next()
            .filter(|n| check_name(n).is_ok())
            .ok_or_else(bad)?;
        let rest: Vec<&str> = words.collect();
        if !rest.len().is_multiple_of(2) {
            return Err(bad());
        }
        let pairs: Vec<(&str, &str)> = rest.chunks(2).map(|p| (p[0], p[1])).collect();
        let value = |key: &str| pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
        let endpoint = |key: &str| -> Result<Option<SocketAddr>, String> {
            match value(key) {
                None | Some("-") => Ok(None),
                Some(v) => v.parse().map(Some).map_err(|_| bad()),
            }
        };
        let id = value("id").and_then(|v| v.parse().ok()).ok_or_else(bad)?;
        let phase = match value("state") {
            Some("idle") => Phase::Idle,
            Some("probing") => Phase::Probing,
            Some("up") => Phase::Up,
            Some("failed") => Phase::Failed,
            _ => return Err(bad()),
        };
        out.push(State {
            name: name.to_owned(),
            id,
            phase,
            peer: endpoint("peer")?,
            reflexive: endpoint("reflexive")?,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(p: &[(&str, &str)]) -> Vec<(String, String)> {
        p.iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn local() -> Prefix {
        Prefix {
            address: "fd00:ff::a".parse().unwrap(),
            length: 128,
        }
    }

    #[test]
    fn add_and_peer_arguments_are_the_routers_syntax() {
        let mut t = Tunnel {
            name: "entry".to_owned(),
            id: 7,
            local: local(),
            peers: vec![],
            routes: vec![],
            inbound: vec![],
            liveness: None,
        };
        assert_eq!(
            t.add_argument().as_deref(),
            Ok("entry id 7 local fd00:ff::a/128")
        );
        t.peers = vec![
            "203.0.113.1:6081".parse().unwrap(),
            "[2001:db8::2]:6081".parse().unwrap(),
        ];
        assert_eq!(
            t.add_argument().as_deref(),
            Ok("entry id 7 local fd00:ff::a/128 peer 203.0.113.1:6081,[2001:db8::2]:6081")
        );
        assert_eq!(
            peer_argument("contact", "203.0.113.1:6081".parse().unwrap()).as_deref(),
            Ok("contact 203.0.113.1:6081")
        );
        // What the router refuses is refused here first.
        for (name, id) in [
            ("Entry", 7),
            ("9a", 7),
            ("", 7),
            ("entry", 0),
            ("entry", 1 << 24),
        ] {
            t.name = name.to_owned();
            t.id = id;
            assert!(t.add_argument().is_err(), "{name} {id}");
        }
        t.name = "a".repeat(33);
        t.id = 7;
        assert!(t.add_argument().is_err());
        t.name = "a".repeat(32);
        assert!(t.add_argument().is_ok());
        t.peers = vec!["10.0.0.1:1".parse().unwrap(); 9];
        assert!(t.add_argument().is_err());
        // Liveness in the router's units, and only one it takes.
        t.name = "p-1".to_owned();
        t.peers = vec!["203.0.113.3:6081".parse().unwrap()];
        t.liveness = Some((1_000, 3_000));
        assert_eq!(
            t.add_argument().as_deref(),
            Ok("p-1 id 7 local fd00:ff::a/128 peer 203.0.113.3:6081 keepalive 1000ms dead 3000ms")
        );
        for bad in [(0, 3_000), (1_000, 1_000)] {
            t.liveness = Some(bad);
            assert!(t.add_argument().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_tunnels_commands_add_it_its_filter_and_its_routes_in_that_order() {
        let t = Tunnel {
            name: "entry".to_owned(),
            id: 7,
            local: local(),
            peers: vec![],
            routes: vec![Prefix {
                address: "fd62:7261:6d00::".parse().unwrap(),
                length: 48,
            }],
            inbound: vec![
                Allow::TcpTo(
                    Prefix {
                        address: "fd62:7261:6d00::1".parse().unwrap(),
                        length: 128,
                    },
                    7000,
                ),
                Allow::AnyTo(Prefix {
                    address: "fdaa:bbcc:dd00::".parse().unwrap(),
                    length: 48,
                }),
            ],
            liveness: None,
        };
        assert_eq!(
            t.commands().unwrap(),
            vec![
                ("tunnel-add", "entry id 7 local fd00:ff::a/128".to_owned()),
                (
                    "allow-add",
                    "entry tcp to fd62:7261:6d00::1/128 dport 7000".to_owned()
                ),
                ("allow-add", "entry any to fdaa:bbcc:dd00::/48".to_owned()),
                (
                    "route-replace",
                    "fd62:7261:6d00::/48 tunnel entry".to_owned()
                ),
            ]
        );
    }

    /// The events as wasmnet's router journals them (its `tunnel/mod.rs` and
    /// `router/tunnels.rs` at the pinned revision): kind, then fields in order.
    #[test]
    fn the_routers_events_parse() {
        let cases = [
            (
                "tunnel-added",
                fields(&[
                    ("tunnel", "entry"),
                    ("id", "4911201"),
                    ("udp", "6081"),
                    ("local", "fd00:ff::a/128"),
                    ("mtu", "1464"),
                ]),
                Change::Added,
            ),
            (
                "tunnel-removed",
                fields(&[("tunnel", "entry"), ("routes", "0")]),
                Change::Removed,
            ),
            (
                "tunnel-up",
                fields(&[
                    ("tunnel", "entry"),
                    ("peer", "203.0.113.2:6081"),
                    ("after-ns", "31000000"),
                ]),
                Change::Up("203.0.113.2:6081".parse().unwrap()),
            ),
            (
                "tunnel-roamed",
                fields(&[
                    ("tunnel", "entry"),
                    ("from", "203.0.113.2:6081"),
                    ("to", "203.0.113.2:1024"),
                ]),
                Change::Roamed("203.0.113.2:1024".parse().unwrap()),
            ),
            (
                "tunnel-down",
                fields(&[
                    ("tunnel", "entry"),
                    ("peer", "203.0.113.2:6081"),
                    ("silent-ns", "80000000000"),
                ]),
                Change::Down,
            ),
            (
                "tunnel-failed",
                fields(&[("tunnel", "contact"), ("rounds", "20"), ("candidates", "1")]),
                Change::Failed,
            ),
            (
                "tunnel-reflexive",
                fields(&[
                    ("tunnel", "contact"),
                    ("endpoint", "203.0.113.2:6081"),
                    ("from", "203.0.113.1:6081"),
                ]),
                Change::Reflexive("203.0.113.2:6081".parse().unwrap()),
            ),
            (
                "tunnel-candidate",
                fields(&[
                    ("tunnel", "entry"),
                    ("endpoint", "[2001:db8::2]:6081"),
                    ("source", "peer-reflexive"),
                ]),
                Change::Candidate("[2001:db8::2]:6081".parse().unwrap()),
            ),
        ];
        for (kind, f, change) in cases {
            let e = parse_event(kind, &f).unwrap_or_else(|| panic!("{kind}"));
            assert_eq!(e.change, change, "{kind}");
            assert!(e.tunnel == "entry" || e.tunnel == "contact");
        }
        // Other kinds, missing fields and endpoints that do not parse are not events here.
        assert_eq!(
            parse_event("route-added", &fields(&[("tunnel", "x")])),
            None
        );
        assert_eq!(parse_event("tunnel-up", &fields(&[("tunnel", "x")])), None);
        assert_eq!(
            parse_event("tunnel-up", &fields(&[("tunnel", "x"), ("peer", "-")])),
            None
        );
        assert_eq!(
            parse_event("tunnel-down", &fields(&[("peer", "1.2.3.4:5")])),
            None
        );
        assert_eq!(
            parse_event("tunnel-down", &fields(&[("tunnel", "Bad Name")])),
            None
        );
    }

    /// The answer as wasmnet's router writes it (`Tunnel::listing`) and as its own test of two
    /// homes reads it back.
    #[test]
    fn the_routers_tunnels_answer_parses() {
        let answer = "contact id 4911201 udp 6081 local fd00:ff::b/128 state up \
                      peer 203.0.113.1:6081 reflexive 203.0.113.2:6081 \
                      candidates 203.0.113.1:6081 tx-packets 3 rx-packets 2\n\
                      entry id 7 udp 6081 local fd00:ff::a/128 state idle peer - \
                      reflexive - candidates - tx-packets 0 rx-packets 0 key 1a2b3c4d";
        let states = parse_tunnels(answer).unwrap();
        assert_eq!(
            states,
            vec![
                State {
                    name: "contact".to_owned(),
                    id: 4_911_201,
                    phase: Phase::Up,
                    peer: Some("203.0.113.1:6081".parse().unwrap()),
                    reflexive: Some("203.0.113.2:6081".parse().unwrap()),
                },
                State {
                    name: "entry".to_owned(),
                    id: 7,
                    phase: Phase::Idle,
                    peer: None,
                    reflexive: None,
                },
            ]
        );
        assert_eq!(parse_tunnels(""), Ok(vec![]));
        for bad in [
            "entry id x udp 6081 state up",
            "entry id 7 udp 6081 state sideways",
            "entry id 7 udp",
            "entry udp 6081 state up",
            "entry id 7 state up peer nowhere",
            "Entry id 7 state up",
        ] {
            assert!(parse_tunnels(bad).is_err(), "{bad}");
        }
    }

    /// Arbitrary text never panics either parser.
    #[test]
    fn arbitrary_text_does_not_panic() {
        let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
        let alphabet = b"abcdefghijklmnopqrstuvwxyz0123456789 -.:[]\n";
        for _ in 0..2_000 {
            let len = (x % 120) as usize;
            let text: String = (0..len)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    alphabet[(x % alphabet.len() as u64) as usize] as char
                })
                .collect();
            let _ = parse_tunnels(&text);
            let words: Vec<&str> = text.split(' ').collect();
            let f: Vec<(String, String)> = words
                .chunks(2)
                .map(|p| (p[0].to_owned(), p.get(1).copied().unwrap_or("").to_owned()))
                .collect();
            for kind in EVENT_KINDS {
                let _ = parse_event(kind, &f);
            }
        }
    }
}
