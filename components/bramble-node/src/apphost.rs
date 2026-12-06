//! The app host (decision 0017): the box's app replicas as devices on its app segment, started
//! and stopped as the reconciler asks, and watched until they serve. No I/O: the host hands this
//! what the fabric and the probes answered, and carries out the [`Effect`]s it returns.
//!
//! ```text
//!  reconciler ──start (app, template)──▶ app host ──ReplicaStart (name, image, address, …)──▶ fabric
//!            ◀── started · ready · failed ──        ◀── created, or why not; phases when polled ──
//!                                                    ──probe: a TCP connect to the first port──▶ replica
//! ```
//!
//! - **Addresses.** Each replica gets an address of the box's subnet that no replica of this box
//!   holds, from a range of [`HOSTS`] hosts starting at [`FIRST_HOST`] (hosts below it are left to
//!   devices placed by hand), handed out in turn so that an address freed is not given again
//!   until the range comes round. Its gateway is the box's router, host 1.
//! - **Names.** `<app>-<incarnation>-<replica>`: unique on the box across boots (the incarnation
//!   is raised at every boot), so a replica left from before a crash is never mistaken for a new
//!   one. The fabric puts the segment's name in front for the device's name.
//! - **Readiness.** A replica is `started` once the fabric took it, and `ready` once a TCP
//!   connection to its first port, from this node through the box's router, is accepted: probed
//!   every [`PROBE_EVERY`] ms, each connect given [`PROBE_TIME`] ms. A replica not ready within
//!   [`READY_TIME`] ms is `failed` and removed. A first port that is UDP cannot be probed: the
//!   replica is ready once the fabric says it runs. A template without ports is refused: there is
//!   nothing to tell it serves.
//! - **Liveness.** The fabric is asked for the box's replicas every [`POLL_EVERY`] ms while it
//!   has any: a replica the fabric no longer runs (it trapped, its program returned, it was
//!   stopped from outside, it is gone) is `failed`. A device the fabric lists that this host does
//!   not know (one left from before a crash of this box) is removed at once.
//! - **At boot** the host asks the fabric what it runs before it starts anything, and removes
//!   whatever is there: replicas are gone with the box, as the reconciler assumes.
//! - **What a replica is told** (decision 0018). After the template's environment, the host adds
//!   the replica's own facts under [`FACTS`], as Kubernetes tells a pod its name and its node:
//!   `app.bramble.app` (the app), `app.bramble.replica` (its name on this box),
//!   `app.bramble.node` (this box's node id), if the node's config names it,
//!   `app.bramble.store` (where it reaches this box's store interface), and if the box states
//!   one, `app.bramble.site` (its site label, decision 0026; the noticeboard records it, 0028),
//!   and its **key** (decision 0052): `app.bramble.access-key-id` (its name) and
//!   `app.bramble.secret-access-key` (32 bytes of the box's random source, in hex), which this
//!   box's store interface takes for the bucket named as the app, to read and write, while the
//!   replica runs, and from no one else. A template whose
//!   environment sets a key under [`FACTS`] is refused: the facts are the host's to tell.
//! - **Bounds.** At most [`MAX_REPLICAS`] replicas at once; a start past that is `failed`.

use std::collections::BTreeMap;
use std::net::{Ipv6Addr, SocketAddr};

use bramble_appnet::{Kind, Prefix};
use bramble_apps::{Protocol, ReplicaEvent, Template};
use bramble_gossip::Time;
use bramble_membership::NodeId;

use crate::clients::ClientId;
use crate::host::Effect;
use crate::lines::event_line;

/// The bit that marks the probes' connection ids apart from the store interface's and the
/// layer 7 router's.
pub const PROBE_BIT: ClientId = 1 << 61;
/// The most replicas a box runs at once.
pub const MAX_REPLICAS: usize = 8;
/// The first host number of the box's subnet handed to replicas.
pub const FIRST_HOST: u32 = 0x1_0000;
/// How many host numbers, from [`FIRST_HOST`], replicas are given.
pub const HOSTS: u32 = 0x1_0000;
/// How often a replica that is not ready yet is probed, in ms.
pub const PROBE_EVERY: u64 = 200;
/// How long one probe's connect may take, in ms.
pub const PROBE_TIME: u64 = 300;
/// How long a replica may take to become ready, in ms; then it is `failed`.
pub const READY_TIME: u64 = 30_000;
/// How often the fabric is asked what it runs, while the box has replicas, in ms.
pub const POLL_EVERY: u64 = 1_000;
/// How long a replica that is stopped keeps running, so that requests already sent to it are
/// answered, in ms. A replica left from before a crash is removed at once.
pub const DRAIN: u32 = 1_000;
/// The prefix of the config keys the host sets for every replica: its facts.
pub const FACTS: &str = "app.bramble.";

/// What the fabric is asked to make: one replica, a device on the box's app segment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplicaSpec {
    /// Its name on this box (`<app>-<incarnation>-<replica>`).
    pub name: String,
    /// The image: a name the fabric resolves to a component and its settings.
    pub image: String,
    /// Its address, and the length of the box's subnet.
    pub address: (Ipv6Addr, u8),
    /// Its gateway: the box's router on the segment.
    pub gateway: Ipv6Addr,
    /// The first port the template lists, for the image's settings.
    pub port: u16,
    /// The template's environment, in order, then the replica's facts (under [`FACTS`]): the
    /// fabric's settings for the replica.
    pub env: Vec<(String, String)>,
    /// The template's arguments.
    pub args: Vec<String>,
}

/// A replica's phase as the fabric reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Phase {
    /// Asked for; not created yet.
    Starting,
    /// It runs.
    Running,
    /// It does not run any more, and why.
    Failed(String),
}

/// What the app host asks of the node in one call: effects for the glue, and what became of
/// replicas, for the reconciler.
pub(crate) struct Ctx {
    pub(crate) now: Time,
    /// The box's subnet, once it knows its mesh.
    pub(crate) subnet: Option<Prefix>,
    pub(crate) effects: Vec<Effect>,
    pub(crate) reports: Vec<(u64, ReplicaEvent)>,
}

impl Ctx {
    pub(crate) fn new(now: Time, subnet: Option<Prefix>) -> Ctx {
        Ctx {
            now,
            subnet,
            effects: Vec::new(),
            reports: Vec::new(),
        }
    }

    fn line(&mut self, kind: &str, fields: &[(&str, String)]) {
        self.effects.push(Effect::Print(event_line(kind, fields)));
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    /// Waiting for the box's first answer from the fabric, before which nothing is started.
    Held,
    /// Asked of the fabric, not answered yet.
    Asked,
    /// The fabric took it; probed until it serves.
    Starting {
        /// The probe in flight, and when it gives up.
        probe: Option<(ClientId, u64)>,
        /// When the next probe goes.
        next: u64,
    },
    Ready,
}

struct Replica {
    app: String,
    /// Its key's secret, 64 hex digits; the key's id is its name.
    secret: String,
    name: String,
    template: Template,
    address: Ipv6Addr,
    port: u16,
    kind: Kind,
    state: State,
    /// When it was asked for.
    since: u64,
}

/// The box's replicas.
pub(crate) struct AppHost {
    /// The box has an app network: replicas can be started.
    on: bool,
    /// The fabric answered once: what it listed then is removed, and starts may go.
    cleared: bool,
    replicas: BTreeMap<u64, Replica>,
    /// The next host number to try, counted from [`FIRST_HOST`].
    next_host: u32,
    next_probe: u64,
    /// When the fabric is asked next; `None` while a poll is out or nothing needs one.
    poll_at: Option<u64>,
    polling: bool,
    /// Where replicas reach this box's store interface, if they are told.
    store: Option<SocketAddr>,
    /// This box's node id.
    node: NodeId,
    /// The site label this box states, if it states one.
    site: Option<String>,
}

impl AppHost {
    /// The app host of a box; `on` if the box has an app network. One that is on asks the
    /// fabric at once what it runs. Its replicas are told `store` and `node`.
    pub(crate) fn new(on: bool, store: Option<SocketAddr>, node: NodeId, now: Time) -> AppHost {
        AppHost {
            store,
            node,
            site: None,
            on,
            cleared: !on,
            replicas: BTreeMap::new(),
            next_host: 0,
            next_probe: 0,
            poll_at: on.then_some(now.as_millis()),
            polling: false,
        }
    }

    /// Its replicas are also told the site label this box states, if it states one.
    pub(crate) fn with_site(mut self, site: Option<String>) -> AppHost {
        self.site = site;
        self
    }

    /// The keys of the replicas this box runs now (decision 0052), by id: each one's secret and
    /// the bucket it is for, the bucket named as its app. A replica that stops, fails or is
    /// removed takes its key with it.
    pub(crate) fn keys(&self) -> BTreeMap<String, (String, String)> {
        self.replicas
            .values()
            .map(|r| (r.name.clone(), (r.secret.clone(), r.app.clone())))
            .collect()
    }

    /// Whether `id` is a probe's connection.
    pub(crate) fn owns(id: ClientId) -> bool {
        id & PROBE_BIT != 0
    }

    /// Starts replica `id` of `app`, running `template`; `incarnation` names it apart from
    /// those of earlier boots, and `secret` is its key's (decision 0052).
    pub(crate) fn start(
        &mut self,
        cx: &mut Ctx,
        id: u64,
        app: &str,
        template: Template,
        (incarnation, secret): (u64, [u8; 32]),
    ) {
        let name = format!("{app}-{incarnation}-{id}");
        let refuse = |cx: &mut Ctx, why: String| {
            cx.line(
                "replica-failed",
                &[
                    ("app", app.to_owned()),
                    ("replica", name.clone()),
                    ("reason", why),
                ],
            );
            cx.reports.push((id, ReplicaEvent::Failed));
        };
        if !self.on {
            return refuse(cx, "this box has no app network".to_owned());
        }
        let Some(subnet) = cx.subnet else {
            return refuse(cx, "this box knows no mesh yet".to_owned());
        };
        if self.replicas.len() >= MAX_REPLICAS {
            return refuse(cx, format!("this box runs {MAX_REPLICAS} replicas already"));
        }
        if let Some((key, _)) = template.env().iter().find(|(k, _)| k.starts_with(FACTS)) {
            return refuse(
                cx,
                format!("the environment sets {key}: keys under {FACTS} are the host's to tell"),
            );
        }
        let Some(first) = template.ports().first() else {
            return refuse(
                cx,
                "the template lists no port: nothing tells it serves".to_owned(),
            );
        };
        let (port, kind) = (
            first.number,
            match first.protocol {
                Protocol::Udp => Kind::Socket,
                _ => Kind::Http,
            },
        );
        let Some(address) = self.address(subnet) else {
            return refuse(cx, "no free address".to_owned());
        };
        let now = cx.now.as_millis();
        let replica = Replica {
            app: app.to_owned(),
            secret: secret.iter().map(|b| format!("{b:02x}")).collect(),
            name,
            template,
            address,
            port,
            kind,
            state: State::Held,
            since: now,
        };
        self.replicas.insert(id, replica);
        if self.cleared {
            self.ask(cx, id);
        }
    }

    /// The next free address of the range, in turn.
    fn address(&mut self, subnet: Prefix) -> Option<Ipv6Addr> {
        for _ in 0..HOSTS {
            let host = FIRST_HOST.checked_add(self.next_host)?;
            self.next_host = (self.next_host + 1) % HOSTS;
            let address = subnet.host(host)?;
            if self.replicas.values().all(|r| r.address != address) {
                return Some(address);
            }
        }
        None
    }

    /// Asks the fabric for replica `id`.
    fn ask(&mut self, cx: &mut Ctx, id: u64) {
        let Some(r) = self.replicas.get_mut(&id) else {
            return;
        };
        let Some(gateway) = cx.subnet.and_then(|s| s.host(1)) else {
            return;
        };
        r.state = State::Asked;
        let mut env = r.template.env().to_vec();
        env.push((format!("{FACTS}app"), r.app.clone()));
        env.push((format!("{FACTS}replica"), r.name.clone()));
        env.push((format!("{FACTS}node"), self.node.to_string()));
        if let Some(store) = self.store {
            env.push((format!("{FACTS}store"), store.to_string()));
        }
        if let Some(site) = &self.site {
            env.push((format!("{FACTS}site"), site.clone()));
        }
        env.push((format!("{FACTS}access-key-id"), r.name.clone()));
        env.push((format!("{FACTS}secret-access-key"), r.secret.clone()));
        cx.line(
            "replica-start",
            &[
                ("app", r.app.clone()),
                ("replica", r.name.clone()),
                ("image", r.template.image().to_owned()),
                (
                    "address",
                    SocketAddr::new(r.address.into(), r.port).to_string(),
                ),
            ],
        );
        cx.effects.push(Effect::ReplicaStart(ReplicaSpec {
            name: r.name.clone(),
            image: r.template.image().to_owned(),
            address: (r.address, bramble_appnet::SUBNET_LEN),
            gateway,
            port: r.port,
            env,
            args: r.template.args().to_vec(),
        }));
        if self.poll_at.is_none() && !self.polling {
            self.poll_at = Some(cx.now.as_millis().saturating_add(POLL_EVERY));
        }
    }

    /// Stops replica `id`: the fabric removes it after [`DRAIN`].
    pub(crate) fn stop(&mut self, cx: &mut Ctx, id: u64) {
        let Some(r) = self.replicas.remove(&id) else {
            return;
        };
        if let State::Starting {
            probe: Some((probe, _)),
            ..
        } = r.state
        {
            cx.effects.push(Effect::ClientDrop { client: probe });
        }
        cx.line(
            "replica-stop",
            &[("app", r.app.clone()), ("replica", r.name.clone())],
        );
        if r.state != State::Held {
            cx.effects.push(Effect::ReplicaStop {
                name: r.name,
                grace: DRAIN,
            });
        }
    }

    /// The fabric answered a start.
    pub(crate) fn started(&mut self, cx: &mut Ctx, name: &str, result: Result<(), String>) {
        let Some((&id, r)) = self.replicas.iter_mut().find(|(_, r)| r.name == name) else {
            return;
        };
        if r.state != State::Asked {
            return;
        }
        match result {
            Ok(()) => {
                let now = cx.now.as_millis();
                r.state = State::Starting {
                    probe: None,
                    next: now.saturating_add(PROBE_EVERY),
                };
                cx.reports.push((id, ReplicaEvent::Started));
            }
            Err(why) => self.fail(cx, id, &why, false),
        }
    }

    /// The fabric's replicas on this box, by name, and their phases.
    pub(crate) fn polled(&mut self, cx: &mut Ctx, listed: Result<Vec<(String, Phase)>, String>) {
        self.polling = false;
        let listed = match listed {
            Ok(listed) => listed,
            Err(why) => {
                // Nothing is known of what runs. The first time, starts go ahead all the same
                // (a fabric that cannot list cannot hold anything from before either).
                cx.line("replica-poll-failed", &[("reason", why)]);
                if !self.cleared {
                    self.cleared = true;
                    self.ask_held(cx);
                }
                self.schedule(cx);
                return;
            }
        };
        let now = cx.now.as_millis();
        // What the fabric runs that this host does not know: left from before.
        for (name, _) in &listed {
            if !self.replicas.values().any(|r| r.name == *name) {
                cx.line("replica-orphan", &[("replica", name.clone())]);
                cx.effects.push(Effect::ReplicaStop {
                    name: name.clone(),
                    grace: 0,
                });
            }
        }
        if !self.cleared {
            self.cleared = true;
            self.ask_held(cx);
        }
        let ids: Vec<u64> = self.replicas.keys().copied().collect();
        for id in ids {
            let Some(r) = self.replicas.get_mut(&id) else {
                continue;
            };
            if matches!(r.state, State::Held | State::Asked) {
                continue;
            }
            let phase = listed.iter().find(|(n, _)| *n == r.name).map(|(_, p)| p);
            match phase {
                None => self.fail(cx, id, "the fabric no longer runs it", false),
                Some(Phase::Failed(why)) => {
                    let why = why.clone();
                    self.fail(cx, id, &why, true);
                }
                Some(Phase::Running) if r.kind == Kind::Socket => {
                    if matches!(r.state, State::Starting { .. }) {
                        r.state = State::Ready;
                        let (address, port, name, app) =
                            (r.address, r.port, r.name.clone(), r.app.clone());
                        ready_line(cx, &app, &name, address, port, now.saturating_sub(r.since));
                        cx.reports.push((
                            id,
                            ReplicaEvent::Ready {
                                address: address_bytes(Kind::Socket, address, port),
                            },
                        ));
                    }
                }
                _ => {}
            }
        }
        self.schedule(cx);
    }

    /// Asks the fabric for every replica held until its first answer.
    fn ask_held(&mut self, cx: &mut Ctx) {
        let held: Vec<u64> = self
            .replicas
            .iter()
            .filter(|(_, r)| r.state == State::Held)
            .map(|(id, _)| *id)
            .collect();
        for id in held {
            self.ask(cx, id);
        }
    }

    /// Asks the fabric again in [`POLL_EVERY`], while there is anything to watch.
    fn schedule(&mut self, cx: &Ctx) {
        self.poll_at = (!self.replicas.is_empty() || !self.cleared)
            .then(|| cx.now.as_millis().saturating_add(POLL_EVERY));
    }

    /// A probe connected: the replica serves.
    pub(crate) fn connected(&mut self, cx: &mut Ctx, probe: ClientId) {
        cx.effects.push(Effect::ClientDrop { client: probe });
        let Some((&id, r)) = self.replicas.iter_mut().find(
            |(_, r)| matches!(r.state, State::Starting { probe: Some((p, _)), .. } if p == probe),
        ) else {
            return;
        };
        r.state = State::Ready;
        let now = cx.now.as_millis();
        let (address, port, kind) = (r.address, r.port, r.kind);
        let (name, app) = (r.name.clone(), r.app.clone());
        ready_line(cx, &app, &name, address, port, now.saturating_sub(r.since));
        cx.reports.push((
            id,
            ReplicaEvent::Ready {
                address: address_bytes(kind, address, port),
            },
        ));
    }

    /// A probe could not connect: another follows.
    pub(crate) fn connect_failed(&mut self, cx: &mut Ctx, probe: ClientId) {
        cx.effects.push(Effect::ClientDrop { client: probe });
        let now = cx.now.as_millis();
        for r in self.replicas.values_mut() {
            if let State::Starting {
                probe: p @ Some(_),
                next,
            } = &mut r.state
                && p.is_some_and(|(id, _)| id == probe)
            {
                *p = None;
                *next = now.saturating_add(PROBE_EVERY);
            }
        }
    }

    /// Time passed: probes go out or time out, replicas that take too long fail, the fabric is
    /// asked what it runs.
    pub(crate) fn tick(&mut self, cx: &mut Ctx) {
        let now = cx.now.as_millis();
        let ids: Vec<u64> = self.replicas.keys().copied().collect();
        for id in ids {
            let Some(r) = self.replicas.get_mut(&id) else {
                continue;
            };
            let State::Starting { probe, next } = &mut r.state else {
                continue;
            };
            if now >= r.since.saturating_add(READY_TIME) {
                self.fail(cx, id, "not ready in time", true);
                continue;
            }
            if let Some((p, until)) = *probe
                && now >= until
            {
                cx.effects.push(Effect::ClientDrop { client: p });
                *probe = None;
                *next = now.saturating_add(PROBE_EVERY);
            }
            if probe.is_none() && now >= *next && r.kind == Kind::Http {
                self.next_probe = self.next_probe.wrapping_add(1);
                let p = PROBE_BIT | (self.next_probe & (PROBE_BIT - 1));
                *probe = Some((p, now.saturating_add(PROBE_TIME)));
                cx.effects.push(Effect::ClientConnect {
                    client: p,
                    from: None,
                    to: SocketAddr::new(r.address.into(), r.port),
                });
            }
        }
        if self.poll_at.is_some_and(|at| now >= at) {
            self.poll_at = None;
            self.polling = true;
            cx.effects.push(Effect::ReplicaPoll);
        }
    }

    /// When to call [`tick`](Self::tick).
    pub(crate) fn next_deadline(&self) -> Option<Time> {
        let replicas = self.replicas.values().filter_map(|r| match r.state {
            State::Starting { probe, next } => Some(
                probe
                    .map_or(next, |(_, until)| until)
                    .min(r.since.saturating_add(READY_TIME)),
            ),
            _ => None,
        });
        replicas.chain(self.poll_at).min().map(Time::from_millis)
    }

    /// Replica `id` failed: it is removed, and the reconciler told.
    fn fail(&mut self, cx: &mut Ctx, id: u64, why: &str, remove: bool) {
        let Some(r) = self.replicas.remove(&id) else {
            return;
        };
        if let State::Starting {
            probe: Some((p, _)),
            ..
        } = r.state
        {
            cx.effects.push(Effect::ClientDrop { client: p });
        }
        cx.line(
            "replica-failed",
            &[
                ("app", r.app.clone()),
                ("replica", r.name.clone()),
                ("reason", why.to_owned()),
            ],
        );
        if remove {
            cx.effects.push(Effect::ReplicaStop {
                name: r.name,
                grace: 0,
            });
        }
        cx.reports.push((id, ReplicaEvent::Failed));
    }
}

fn ready_line(cx: &mut Ctx, app: &str, name: &str, address: Ipv6Addr, port: u16, took: u64) {
    cx.line(
        "replica-ready",
        &[
            ("app", app.to_owned()),
            ("replica", name.to_owned()),
            ("address", SocketAddr::new(address.into(), port).to_string()),
            ("after-ms", took.to_string()),
        ],
    );
}

/// The address a ready replica hands the reconciler, which puts it in the endpoint unchanged:
/// its kind (1 HTTP, 2 socket), its address and its port, 19 bytes.
pub(crate) fn address_bytes(kind: Kind, address: Ipv6Addr, port: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(19);
    out.push(match kind {
        Kind::Socket => 2,
        _ => 1,
    });
    out.extend_from_slice(&address.octets());
    out.extend_from_slice(&port.to_be_bytes());
    out
}

/// The kind, address and port in [`address_bytes`]' bytes.
pub(crate) fn parse_address(bytes: &[u8]) -> Option<(Kind, Ipv6Addr, u16)> {
    let (kind, rest) = bytes.split_first()?;
    let (address, port) = rest.split_first_chunk::<16>()?;
    let port: [u8; 2] = port.try_into().ok()?;
    let kind = match kind {
        1 => Kind::Http,
        2 => Kind::Socket,
        _ => return None,
    };
    Some((kind, Ipv6Addr::from(*address), u16::from_be_bytes(port)))
}
