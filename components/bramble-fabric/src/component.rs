//! The glue: exports `bramble:node/fabric` over `wasmnet:infra` (world
//! `bramble:node/fabric-adapter`). Compiled for wasm only.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use crate::tunnel::{self, Change, Phase};
use crate::{
    DEVICE_LABEL, FRONT_LABEL, FRONT_NAMED, Front, LABEL, PROBE_DIGEST, Prefix, Replica, Router,
    Wiring, front_named,
};

mod bindings {
    wit_bindgen::generate!({
        world: "bramble:node/fabric-adapter@0.1.0",
        path: "../../wit",
        generate_all,
    });
}

use bindings::exports::bramble::node::fabric;
use bindings::wasi::config::store;
use bindings::wasmnet::infra::{changes, components, devices, events, types};

struct Fabric;

/// The most events one `tunnel-events` call reads.
const READ_MAX: u32 = 64;

/// A tunnel this component added, as it remembers it to add it again to a new router.
#[derive(Clone)]
struct Kept {
    /// The router commands that make it (`tunnel-add`, its filter, its routes).
    commands: Vec<(&'static str, String)>,
    /// Its `tunnel-add` argument and its filter's `allow-add` arguments: what an add of the
    /// same tunnel compares, to change its rules in place.
    add: String,
    rules: Vec<String>,
    /// The `tunnel-peer` arguments given since.
    peers: Vec<String>,
    /// Its routes, kept in every `routes-replace`.
    routes: Vec<Prefix>,
}

thread_local! {
    /// The tunnels this component added to the router, by name. Added again when a new port
    /// address recreates the router.
    static TUNNELS: RefCell<BTreeMap<String, Kept>> = const { RefCell::new(BTreeMap::new()) };
    /// Numbers the `tunnels` commands this instance sent.
    static ASKED: RefCell<u64> = const { RefCell::new(0) };
}

/// Every kept tunnel's routes, as `(destination, tunnel)`.
fn tunnel_routes() -> Vec<(Prefix, String)> {
    TUNNELS.with(|t| {
        t.borrow()
            .iter()
            .flat_map(|(name, k)| k.routes.iter().map(move |r| (*r, name.clone())))
            .collect()
    })
}

fn address(a: fabric::Ipv6Address) -> Ipv6Addr {
    let (a, b, c, d, e, f, g, h) = a;
    Ipv6Addr::new(a, b, c, d, e, f, g, h)
}

fn prefix(p: fabric::Prefix) -> Prefix {
    Prefix {
        address: address(p.address),
        length: p.length,
    }
}

fn to_socket(e: fabric::Endpoint) -> SocketAddr {
    let ip = match e.address {
        fabric::IpAddress::Ipv4((a, b, c, d)) => IpAddr::V4(Ipv4Addr::new(a, b, c, d)),
        fabric::IpAddress::Ipv6(a) => IpAddr::V6(address(a)),
    };
    SocketAddr::new(ip, e.port)
}

fn to_endpoint(s: SocketAddr) -> fabric::Endpoint {
    let address = match s.ip() {
        IpAddr::V4(v4) => {
            let [a, b, c, d] = v4.octets();
            fabric::IpAddress::Ipv4((a, b, c, d))
        }
        IpAddr::V6(v6) => {
            let [a, b, c, d, e, f, g, h] = v6.segments();
            fabric::IpAddress::Ipv6((a, b, c, d, e, f, g, h))
        }
    };
    fabric::Endpoint {
        address,
        port: s.port(),
    }
}

fn error(e: types::Error) -> String {
    match e {
        types::Error::Conflict(m) => format!("conflict: {m}"),
        types::Error::NotFound(m) => format!("not found: {m}"),
        types::Error::Invalid(m) => format!("invalid: {m}"),
        types::Error::Denied(m) => format!("denied: {m}"),
    }
}

/// The box's wiring, from its config.
fn wiring() -> Result<Wiring, String> {
    let pairs = store::get_all().map_err(|e| format!("config: {e:?}"))?;
    Wiring::from_config(pairs)?
        .ok_or_else(|| "this box has no router (config app.bramble-fabric.router)".to_owned())
}

fn router_labels() -> Vec<(String, String)> {
    vec![(LABEL.0.to_owned(), LABEL.1.to_owned())]
}

/// Sends the router `command`, without waiting for its answer.
fn control(router: &str, command: &str, argument: &str) -> Result<(), String> {
    devices::control(None, router, command, argument)
        .map(|_| ())
        .map_err(error)
}

fn kinds() -> Vec<String> {
    tunnel::EVENT_KINDS
        .iter()
        .map(|k| (*k).to_owned())
        .collect()
}

impl fabric::Guest for Fabric {
    fn start_replica(replica: fabric::Replica) -> Result<(), String> {
        let wiring = wiring()?;
        let replica = Replica {
            name: replica.name,
            image: replica.image,
            address: prefix(replica.address),
            gateway: address(replica.gateway),
            port: replica.port,
            env: replica.env,
            args: replica.args,
        };
        let spec = wiring.replica_spec(&replica)?;
        let device = wiring.replica_device(&replica.name);
        devices::apply(None, &device, &wiring.replica_labels(), &spec)
            .map(|_| ())
            .map_err(error)
    }

    fn may_supply() -> bool {
        // The ask (`docs/wasmnet-needs.md`): a question for the caller's own grant. Until wasmnet
        // has one, a release of a digest nobody holds: answered from a device granted `supply`
        // (it held nothing, and nothing is journalled), denied from one that is not.
        components::release(PROBE_DIGEST).is_ok()
    }

    fn supply_image(image: String, content: Vec<u8>) -> Result<(), String> {
        components::supply(Some(&image), &content)
            .map(|_| ())
            .map_err(error)
    }

    fn release_image(image: String) -> Result<(), String> {
        components::release(&image).map(|_| ()).map_err(error)
    }

    fn images() -> Result<Vec<String>, String> {
        Ok(components::list()
            .into_iter()
            .filter(|c| c.held)
            .map(|c| c.digest)
            .collect())
    }

    fn stop_replica(name: String, grace_ms: u32) -> Result<(), String> {
        let wiring = wiring()?;
        let device = wiring.replica_device(&name);
        match devices::stop(None, &device, u64::from(grace_ms) * 1_000_000) {
            Ok(_) | Err(types::Error::NotFound(_)) => {}
            Err(e) => return Err(error(e)),
        }
        devices::remove(None, &device).map(|_| ()).map_err(error)
    }

    fn replicas() -> Result<Vec<fabric::ReplicaState>, String> {
        let wiring = wiring()?;
        let (_, listed) = devices::list(&wiring.replica_labels());
        Ok(listed
            .into_iter()
            .filter(|d| d.target != Some(types::Phase::Removed))
            .filter_map(|d| {
                let name = wiring.replica_name(&d.name)?.to_owned();
                let why = || d.message.clone().unwrap_or_default();
                let phase = match d.phase {
                    types::Phase::Pending => fabric::ReplicaPhase::Starting,
                    types::Phase::Running if d.apps.is_empty() => fabric::ReplicaPhase::Running,
                    types::Phase::Running => {
                        let exits: Vec<String> =
                            d.apps.iter().map(|(a, s)| format!("{a} {s}")).collect();
                        fabric::ReplicaPhase::Failed(format!(
                            "its program returned: {}",
                            exits.join(", ")
                        ))
                    }
                    types::Phase::Stopped => {
                        fabric::ReplicaPhase::Failed(format!("stopped {}", why()))
                    }
                    types::Phase::Crashed => {
                        fabric::ReplicaPhase::Failed(format!("crashed: {}", why()))
                    }
                    types::Phase::Failed => {
                        fabric::ReplicaPhase::Failed(format!("the fabric failed it: {}", why()))
                    }
                    types::Phase::Removed => return None,
                };
                Some(fabric::ReplicaState { name, phase })
            })
            .collect())
    }

    fn program_router(router: fabric::Router) -> Result<(), String> {
        let wiring = wiring()?;
        let router = Router {
            transit: prefix(router.transit),
            segment: router.segment.map(prefix),
            routes: router
                .routes
                .into_iter()
                .map(|r| (prefix(r.destination), address(r.via)))
                .collect(),
            system: router.system.map(address),
            tunnel_routes: router
                .tunnel_routes
                .into_iter()
                .map(|r| {
                    tunnel::check_name(&r.tunnel)?;
                    Ok((prefix(r.destination), r.tunnel))
                })
                .collect::<Result<_, String>>()?,
        };
        // The ports first (a no-op once the router has them), then its tunnels again if that
        // made a new router, then the routes in place: all queued at this position in this
        // order, so each reaches the router this call leaves.
        let applied = devices::apply(
            None,
            &wiring.router,
            &router_labels(),
            &wiring.spec(&router),
        )
        .map_err(error)?;
        if applied.changed {
            // A new router's way out lets nothing out until its rules are added (decision 0067).
            for (command, argument) in wiring.uplink_commands() {
                control(&wiring.router, command, &argument)?;
            }
            let again: Vec<Kept> = TUNNELS.with(|t| t.borrow().values().cloned().collect());
            for kept in again {
                for (command, argument) in &kept.commands {
                    control(&wiring.router, command, argument)?;
                }
                for peer in &kept.peers {
                    control(&wiring.router, "tunnel-peer", peer)?;
                }
            }
        }
        let (command, argument) = wiring.routes_command(&router, &tunnel_routes());
        control(&wiring.router, command, &argument)
    }

    fn add_tunnel(t: fabric::Tunnel) -> Result<(), String> {
        let wiring = wiring()?;
        let t = tunnel::Tunnel {
            name: t.name,
            id: t.id,
            local: prefix(t.local),
            peers: t.peers.into_iter().map(to_socket).collect(),
            routes: t.routes.into_iter().map(prefix).collect(),
            inbound: t
                .inbound
                .into_iter()
                .map(|i| match i {
                    fabric::Allow::TcpTo(t) => tunnel::Allow::TcpTo(prefix(t.destination), t.port),
                    fabric::Allow::AnyTo(p) => tunnel::Allow::AnyTo(prefix(p)),
                })
                .collect(),
            liveness: t.liveness.map(|l| (l.keepalive_ms, l.dead_ms)),
        };
        let commands = t.commands()?;
        let add = t.add_argument()?;
        let rules = t.rules();
        // The same tunnel again: only its rules may change, in place (the router keeps the
        // tunnel, its peer and its flows).
        let kept = TUNNELS.with(|all| all.borrow().get(&t.name).cloned());
        if let Some(kept) = kept
            && kept.add == add
            && kept.routes == t.routes
        {
            for gone in kept.rules.iter().filter(|r| !rules.contains(r)) {
                control(&wiring.router, "allow-remove", gone)?;
            }
            for new in rules.iter().filter(|r| !kept.rules.contains(r)) {
                control(&wiring.router, "allow-add", new)?;
            }
        } else {
            for (command, argument) in &commands {
                control(&wiring.router, command, argument)?;
            }
        }
        TUNNELS.with(|all| {
            let mut all = all.borrow_mut();
            let peers = all
                .get(&t.name)
                .filter(|k| k.add == add)
                .map(|k| k.peers.clone())
                .unwrap_or_default();
            all.insert(
                t.name.clone(),
                Kept {
                    commands,
                    add,
                    rules,
                    peers,
                    routes: t.routes.clone(),
                },
            );
        });
        Ok(())
    }

    fn remove_tunnel(name: String) -> Result<(), String> {
        let wiring = wiring()?;
        tunnel::check_name(&name)?;
        control(&wiring.router, "tunnel-remove", &name)?;
        TUNNELS.with(|all| {
            all.borrow_mut().remove(&name);
        });
        Ok(())
    }

    fn add_tunnel_peer(name: String, peer: fabric::Endpoint) -> Result<(), String> {
        let wiring = wiring()?;
        let argument = tunnel::peer_argument(&name, to_socket(peer))?;
        control(&wiring.router, "tunnel-peer", &argument)?;
        TUNNELS.with(|all| {
            if let Some(kept) = all.borrow_mut().get_mut(&name)
                && !kept.peers.contains(&argument)
            {
                kept.peers.push(argument);
            }
        });
        Ok(())
    }

    async fn tunnel_events(since: u64) -> Result<fabric::TunnelPage, String> {
        let wiring = wiring()?;
        let kinds = kinds();
        let mut since = since;
        loop {
            let follow = events::Follow {
                name: wiring.router.clone(),
                kinds: kinds.clone(),
                since,
            };
            changes::wait_any(None, vec![follow], None)
                .await
                .map_err(error)?;
            let page = events::read(&wiring.router, &kinds, since, READ_MAX).map_err(error)?;
            let parsed: Vec<fabric::TunnelEvent> = page
                .events
                .iter()
                .filter_map(|e| {
                    let parsed = tunnel::parse_event(&e.kind, &e.fields)?;
                    Some(fabric::TunnelEvent {
                        at: e.at,
                        tunnel: parsed.tunnel,
                        change: match parsed.change {
                            Change::Added => fabric::TunnelChange::Added,
                            Change::Removed => fabric::TunnelChange::Removed,
                            Change::Up(p) => fabric::TunnelChange::Up(to_endpoint(p)),
                            Change::Roamed(p) => fabric::TunnelChange::Roamed(to_endpoint(p)),
                            Change::Down => fabric::TunnelChange::Down,
                            Change::Failed => fabric::TunnelChange::Failed,
                            Change::Reflexive(p) => fabric::TunnelChange::Reflexive(to_endpoint(p)),
                            Change::Candidate(p) => fabric::TunnelChange::Candidate(to_endpoint(p)),
                        },
                    })
                })
                .collect();
            if !parsed.is_empty() || page.missed > 0 || page.next == since {
                return Ok(fabric::TunnelPage {
                    events: parsed,
                    next: page.next,
                    missed: page.missed,
                });
            }
            // Only events of these kinds that did not parse: go on after them.
            since = page.next;
        }
    }

    fn set_front(front: Option<fabric::Front>) -> Result<(), String> {
        let wiring = wiring()?;
        let place = wiring
            .front
            .as_ref()
            .ok_or_else(|| "this box has no front (config app.bramble-fabric.front)".to_owned())?;
        let Some(front) = front else {
            match devices::stop(None, &place.device, 0) {
                Ok(_) | Err(types::Error::NotFound(_)) => {}
                Err(e) => return Err(error(e)),
            }
            return match devices::remove(None, &place.device) {
                Ok(_) | Err(types::Error::NotFound(_)) => Ok(()),
                Err(e) => Err(error(e)),
            };
        };
        let (a, b, c, d) = front.address;
        let (m0, m1, m2, m3, m4, m5) = front.mac;
        let front = Front {
            address: Ipv4Addr::new(a, b, c, d),
            length: front.length,
            mac: [m0, m1, m2, m3, m4, m5],
            relay: to_socket(front.relay),
            names: front.names,
        };
        let spec = wiring.front_spec(&front)?;
        let labels = vec![(FRONT_LABEL.0.to_owned(), FRONT_LABEL.1.to_owned())];
        devices::apply(None, &place.device, &labels, &spec)
            .map(|_| ())
            .map_err(error)
    }

    fn start_device(role: String) -> Result<(), String> {
        let wiring = wiring()?;
        let (device, spec) = wiring.device_spec(&role)?;
        let labels = vec![(DEVICE_LABEL.0.to_owned(), DEVICE_LABEL.1.to_owned())];
        devices::apply(None, &device, &labels, &spec)
            .map(|_| ())
            .map_err(error)
    }

    async fn front_events(since: u64) -> Result<fabric::FrontPage, String> {
        let wiring = wiring()?;
        let device = wiring
            .front
            .as_ref()
            .map(|f| f.device.clone())
            .ok_or_else(|| "this box has no front (config app.bramble-fabric.front)".to_owned())?;
        let kinds = vec![FRONT_NAMED.to_owned()];
        let follow = events::Follow {
            name: device.clone(),
            kinds: kinds.clone(),
            since,
        };
        changes::wait_any(None, vec![follow], None)
            .await
            .map_err(error)?;
        let page = events::read(&device, &kinds, since, READ_MAX).map_err(error)?;
        Ok(fabric::FrontPage {
            names: page
                .events
                .iter()
                .filter_map(|e| front_named(&e.fields))
                .map(|(asked, held)| fabric::FrontName { asked, held })
                .collect(),
            next: page.next,
            missed: page.missed,
        })
    }

    async fn tunnels() -> Result<Vec<fabric::TunnelState>, String> {
        let wiring = wiring()?;
        let labels = router_labels();
        let (mut rv, _) = devices::list(&labels);
        let n = ASKED.with(|a| {
            let mut a = a.borrow_mut();
            *a += 1;
            *a
        });
        // The view's version makes the id new after a restart of this box too.
        let id = format!("bramble-tunnels-{rv}-{n}");
        devices::control(Some(&id), &wiring.router, "tunnels", "").map_err(error)?;
        let answer = loop {
            if let Some(answer) = devices::control_answer(&id).map_err(error)? {
                break answer.answer?;
            }
            rv = changes::wait(labels.clone(), rv, None)
                .await
                .map_err(error)?;
        };
        Ok(tunnel::parse_tunnels(&answer)?
            .into_iter()
            .map(|s| fabric::TunnelState {
                name: s.name,
                id: s.id,
                phase: match s.phase {
                    Phase::Idle => fabric::TunnelPhase::Idle,
                    Phase::Probing => fabric::TunnelPhase::Probing,
                    Phase::Up => fabric::TunnelPhase::Up,
                    Phase::Failed => fabric::TunnelPhase::Failed,
                },
                peer: s.peer.map(to_endpoint),
                reflexive: s.reflexive.map(to_endpoint),
            })
            .collect())
    }
}

bindings::export!(Fabric with_types_in bindings);
