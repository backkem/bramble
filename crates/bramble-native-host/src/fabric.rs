//! The box: what `bramble-box` says a box is made of, in a wasmnet network with a switch for the
//! box's LAN and one edge port per peer host.
//!
//! ```text
//!   node n<i> (node-bramble-node.wasm), 203.0.113.<N>/24 (decision 0089), its disks in the box's dir
//!     │ port 0                              │ port 1, its system interface
//!   ┌─┴─────────────── sw (switch.wasm) ──┐ s<i>, the system segment ── r<i> port 2
//!   │ port 0   port 1: r<i>   ports 2 .. │ a<i>, the app segment ───── r<i> port 1, replicas
//!   │          (the edges), and with `--meet` the last: h<i>, the home router
//!   └──────────────────────────┬─────────┘
//!                              │ one link per peer host
//!             edge<k> (switch.wasm with one port: a link end only)
//! ```
//!
//! The host makes the node, its two segments and its cables as `bramble_box::wiring` gives them
//! for `--box N` (index `N - 1`, host `N` on the hosts' one LAN), and the switch and the edge
//! ports. The node makes its router `r<i>` and its replicas itself, through `bramble-fabric`,
//! from the components the resolver finds by name in the box's components directory (decision
//! 0057).
//!
//! A frame the switch sends towards `edge<k>` is taken by the transmit hook before it enters the
//! wire and goes to the outbox for peer `k`; a frame from peer `k` is injected as if `edge<k>`
//! sent it. The edge devices never see a frame: they are there because a link needs two ends.
//! Edge ports are blocked from each other in the switch (split horizon), so a frame from one peer
//! is never flooded to another and a full mesh of hosts has no loop (decision 0051).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use wasmnet_disk::DiskAdapter;
use wasmnet_host::sim::SupplyLimits;
use wasmnet_host::sim::{CaptureOptions, DeviceId, FrameAction, Instantiate, Keep, Transmit};
use wasmnet_host::wasmtime::component::{Component, Linker};
use wasmnet_host::wasmtime::{self, Config};
use wasmnet_host::{
    DeviceConfig, DeviceOptions, Error, Guard, Host, HostExtension, HostState, ImportPolicy,
    Network, PortRef, SimConfig,
};

use crate::compile::{EngineSettings, Machine};
use crate::components::Components;
use crate::devenv::Part;
use crate::files::{Brought, Files};
use crate::host::{Bench, Brings};
use crate::way_out::{Grant, ToRouter};

/// What the node and each replica may spend in one virtual instant: the scenarios' budget.
pub(crate) const FUEL_PER_INSTANT: u64 = 4_000_000_000;

/// The latency of every cable inside the box, in ns.
pub(crate) const LINK_NS: u64 = 1_000;

/// How many journal entries the box keeps: enough for the lines of one paced step.
const JOURNAL_KEEP: u64 = 65_536;

/// The box's LAN switch: the node on port 0, its router on port 1, the edges after.
const LAN: &str = "sw";
const ROUTER_PORT: u32 = 1;
const FIRST_EDGE: usize = 2;

/// What the host is asked to make.
pub(crate) struct Spec {
    /// The drawn part of the box's system address, if it has one (decision 0089).
    pub(crate) system: Option<[u16; 3]>,
    /// The box's number, 1 to 99: its index (`N - 1`) and its host number on the hosts' one LAN
    /// (`N`).
    pub(crate) n: u8,
    /// The node's configured peers, as it dials them (`203.0.113.<M>:7000`).
    pub(crate) dial: Vec<String>,
    /// How many peer hosts, so how many edge ports.
    pub(crate) edges: usize,
    /// The box's directory: its disks are directories in it.
    pub(crate) dir: PathBuf,
    /// The network's root seed.
    pub(crate) seed: u64,
    /// The node says itself on its LAN and hears the others (decision 0054).
    pub(crate) discovery: bool,
    /// The name the box gives itself, if it is given one (`--name`, decision 0093).
    pub(crate) name: Option<String>,
    /// It states that it is short of power (decision 0031).
    pub(crate) low_power: bool,
    /// Images beyond the tree's (`bramble_box::images`), `(image, value)`: `--image`.
    pub(crate) images: Vec<(String, String)>,
    /// The box's way out and what the host grants it (`--way-out`).
    pub(crate) way_out: Option<Grant>,
    /// The out side's one rule: the meeting device to this relay (`--relay`).
    pub(crate) relay: Option<String>,
    /// The owner's out rules, each written whole (`--allow`, decision 0074).
    pub(crate) allow: Vec<String>,
    /// The owner's app grant (`--grant`, decision 0077, a shortcut).
    pub(crate) grant: Option<crate::host::AppGrant>,
    /// Certificate authorities the box's HTTP client trusts besides Mozilla's (`--roots`), as
    /// `app.bramble-http-client.roots` takes them.
    pub(crate) roots: Option<String>,
    /// The time zone, as the workbench takes it.
    pub(crate) zone: Option<String>,
    /// The box meets its key's other places on this ground (`--meet`, decision 0067): its node
    /// starts the meeting device and the home router; `relay` is the meeting's.
    pub(crate) meet: Option<bramble_box::Ground>,
    /// The box's sign-in device (`--sign-in`, decision 0091): its node reads its image from the
    /// store and starts it, and the host serves it its disk `<dir>/sign-in/`.
    pub(crate) sign_in: Option<bramble_box::SignIn>,
    /// The box's workbench (`--workbench`, decision 0096): its component and its files are its
    /// owner's directory, its home the box's (`<dir>/workbench/`).
    /// With what its page is opened by.
    pub(crate) workbench: Option<(crate::host::Workbench, Bench, String)>,
    /// The devices beside it (`--beside`, 0096, section 5): what lasts of each is the box's
    /// (`<dir>/beside-<name>/`).
    pub(crate) beside: Vec<Brings>,
    /// The port of the loopback, not 0, that leads this machine's browser to the box's layer 7 router
    /// (`--localhost`, decision 0092).
    pub(crate) localhost: Option<u16>,
}

impl Spec {
    /// What the box's router is granted of the host's sockets, if it is granted any: what
    /// `--way-out` names; and for a port of the loopback alone, nothing out.
    fn sockets(&self) -> Option<Grant> {
        let grant = self.way_out.clone();
        grant.or_else(|| self.localhost.map(|_| Grant::default()))
    }

    /// The components its owner brought, by catalog name: the workbench's first, then those of the devices
    /// beside it.
    fn components(&self) -> Vec<(String, Part)> {
        let bench = self.workbench.iter();
        let beside = self.beside.iter();
        (bench.map(|(_, b, _)| (bramble_box::WORKBENCH.to_owned(), b.component.clone())))
            .chain(beside.map(|b| (b.device.component(), b.component.clone())))
            .collect()
    }

    /// Their files, by the disk's name.
    fn brought(&self) -> BTreeMap<String, Brought> {
        let bench = self
            .workbench
            .iter()
            .map(|(_, b, _)| (bramble_box::WORKBENCH_FILES.to_owned(), b.files.clone()));
        let beside = self.beside.iter();
        bench
            .chain(beside.map(|b| (b.device.files(), b.files.clone())))
            .collect()
    }
}

/// The switch and the node, compiled; the directory the rest is read from, and the compiler
/// the rest is compiled with.
pub(crate) struct Parts {
    switch: Component,
    node: Component,
    /// The device that tries the way out, if the directory has it (not a release's).
    #[cfg(feature = "probe")]
    probe: Option<Component>,
    /// The bytes of the visitor `host visit` makes, if the components have them.
    visitor: Option<Vec<u8>>,
    components: Components,
    compiler: Arc<dyn Machine>,
}

/// The image of the box's HTTP edge device on a box with a way out.
const EDGE_IMAGE: &str = "bramble-http-edge-client";

/// Frames the switch sent towards an edge port, taken by the transmit hook: (edge port, bytes).
pub(crate) type Outbox = Arc<Mutex<Vec<(usize, Vec<u8>)>>>;

/// Lines of the host's own for the console, from inside a step (the resolver's).
pub(crate) type Notes = Rc<RefCell<Vec<String>>>;

/// The components the resolver finds, by catalog name.
pub(crate) type Entries = Rc<RefCell<BTreeMap<String, Entry>>>;

/// The devices of the box's own that its node makes through the fabric: its router, and its
/// edge device, meeting device and home router when it has them. Not its replicas.
pub(crate) struct OwnDevices {
    /// The node device's name: the fabric's refusals of its requests are journalled on it.
    node: String,
    devices: Vec<String>,
    /// The devices its owner brought, its workbench and those beside it: their lines are said, a
    /// stop has them save what they keep, and the box runs on when one crashes.
    pub(crate) brought: Vec<String>,
    /// The same by their components' catalog names, which the node calls them by.
    pub(crate) called: BTreeMap<String, String>,
}

/// The box, built.
pub(crate) struct Fabric<'h> {
    pub(crate) network: Network<'h>,
    /// The wasmtime host: it compiles what the node supplies (an app's image by its hash), through
    /// its own handle on the compile cache, whose counters are `host stats`' too.
    pub(crate) host: &'h Host,
    /// The node device's name: the console's lines go to it, its lines come from it.
    pub(crate) node: String,
    /// The box's app segment's name, which its replicas' device names begin with, and its number.
    pub(crate) segment: String,
    pub(crate) n: u8,
    /// The box's router's name.
    pub(crate) router: String,
    /// The devices of the box's own ([`OwnDevices`]).
    pub(crate) own: OwnDevices,
    /// Each edge device's port, by peer.
    pub(crate) edges: Vec<PortRef>,
    pub(crate) outbox: Outbox,
    /// What its owner brought is not read by the resolver: it is put here when it is made (`making`).
    pub(crate) entries: Entries,
    /// The workbench and the devices beside it, to be made ready, by catalog name and in this order.
    pub(crate) brought: Vec<(String, Part)>,
    /// The resolver's lines, said after each step.
    pub(crate) notes: Notes,
    /// What the resolver read: `name=<bytes>`, or `name=none` for a file that is not there.
    pub(crate) catalog: Vec<String>,
    /// What compiles the components the resolver finds; its counters are `host stats`'.
    pub(crate) compiler: Arc<dyn Machine>,
    /// The host's sockets are granted to the router: the loop wakes when one answers.
    pub(crate) sockets: bool,
    /// The device `host probe` makes, if the components directory has it.
    #[cfg(feature = "probe")]
    pub(crate) probe: Option<crate::probe::Probe>,
    /// The visitor `host visit` makes (decision 0068).
    pub(crate) visitor: crate::visit::Visitor,
    /// What `host grant` answers: the box's app grant's line (decision 0077), or `host app-grant
    /// none`.
    pub(crate) grant: String,
}

/// The wasmtime host, with the adapter that links the node's disk imports, and the devices'
/// `wasi:random` from the operating system's generator: the node's key and karyon's nonces are
/// not drawn from the seeded stream (decision 0053; wasmnet ask 54). With `sockets`, the host may
/// grant its own sockets, which it does to the box's router alone (`way_out`).
///
/// With a compile cache (`compile`, decision 0069) the host is handed its directory too, for
/// whatever it compiles itself (what the node supplies: wasmnet ask 74); what the box reads, it
/// turns into machine code through its [`Machine`]. `engine`, the embedder's settings of the
/// engine, are applied when wasmnet configures it (`HostExtension::configure_engine`).
pub(crate) fn host(
    sockets: bool,
    compiler: &dyn Machine,
    engine: Option<&EngineSettings>,
) -> Result<Host, String> {
    let mut builder = Host::builder().extension(DiskAdapter);
    if let Some(settings) = engine {
        builder = builder.extension(Settings(Arc::clone(settings)));
    }
    let host = builder
        .system_random(true)
        .host_sockets(sockets)
        .build()
        .map_err(|e| format!("wasmtime host: {e}"))?;
    Ok(match compiler.cache_dir() {
        Some(dir) => host.with_compile_cache(
            wasmnet_host::CompileCache::new(dir).with_budget(crate::compile::BUDGET),
        ),
        None => host,
    })
}

/// The embedder's settings of the engine, as an extension of wasmnet's host that links nothing.
struct Settings(EngineSettings);

impl HostExtension for Settings {
    fn name(&self) -> &str {
        "bramble-native-host-engine"
    }

    fn add_to_linker(&self, _: &mut Linker<HostState>) -> wasmtime::Result<()> {
        Ok(())
    }

    fn configure_engine(&self, config: &mut Config) {
        (self.0)(config);
    }
}

/// Loads the switch and the composed node from the components directory, each read once and
/// checked against its manifest if it has one (decision 0066), then compiled from those bytes
/// (or loaded from the compile cache, by their SHA-256: decision 0069).
pub(crate) fn load(
    host: &Host,
    components: &Components,
    compiler: Arc<dyn Machine>,
) -> Result<Parts, String> {
    let one = |name: &str| {
        let bytes = components.require(name)?;
        compiler
            .component(host.engine(), &bytes)
            .map(|(c, _)| c)
            .map_err(|e| format!("loading {}: {e}", components.dir().join(name).display()))
    };
    Ok(Parts {
        switch: one("switch.wasm")?,
        node: one("node-bramble-node.wasm")?,
        #[cfg(feature = "probe")]
        probe: crate::probe::load(host, components, &*compiler)?,
        visitor: crate::visit::load(components)?,
        components: components.clone(),
        compiler,
    })
}

/// What `bramble-box` says the box of `spec` is made of (decision 0057).
fn wiring(spec: &Spec) -> Result<bramble_box::Wiring, String> {
    let place = bramble_box::Place {
        index: spec.n.saturating_sub(1),
        host: spec.n,
        lan: LAN.to_owned(),
        node_port: 0,
        router_port: Some(ROUTER_PORT),
        // With `--meet`, the switch's last port, after the edges (see `build`).
        home_port: u32::try_from(FIRST_EDGE + spec.edges).ok(),
        latency: LINK_NS,
        drawn: spec.system,
        // Its peers are machines of a home: inside ranges no home uses (decision 0089).
        inner: bramble_box::Inner::NATIVE,
    };
    let beside: Vec<_> = (spec.beside.iter().map(|b| b.device.clone())).collect();
    let mut images = bramble_box::images();
    images.extend(spec.images.iter().cloned());
    bramble_box::wiring(
        &place,
        &bramble_box::Parts {
            store: true,
            apps: Some(bramble_box::Apps {
                images,
                replica_fuel: Some(FUEL_PER_INSTANT),
                grant: spec.grant.as_ref().map(|g| g.text.clone()),
            }),
            discovery: spec.discovery,
            name: spec.name.clone(),
            low_power: spec.low_power,
            peers: spec.dial.clone(),
            // The layer 7 way out (decision 0067): the out side with its rule, and on a box with a
            // way out the edge device, its client the real one; the layer 4 way out under it. The
            // owner's out rules after the meeting's (decision 0074).
            out: (spec.way_out.is_some() || spec.relay.is_some() || !spec.allow.is_empty()).then(
                || bramble_box::WayOut {
                    edge: spec.way_out.as_ref().map(|_| {
                        let roots = spec
                            .roots
                            .iter()
                            .map(|r| ("app.bramble-http-client.roots".to_owned(), r.clone()));
                        (EDGE_IMAGE.to_owned(), roots.collect())
                    }),
                    relay: spec.relay.clone(),
                    rules: spec.allow.clone(),
                    // Its secrets are files of the box's directory, the edge device's disk (0074).
                    keeps_secrets: true,
                    sign_in: spec.sign_in.clone(),
                    workbench: spec
                        .workbench
                        .as_ref()
                        .map(|(w, _, key)| bramble_box::Workbench {
                            key: key.clone(),
                            opened_at: w.opened_at,
                            shut: w.shut,
                            of_an_app: w.of_an_app,
                            made_beside: true,
                            networks: crate::networks::of_this_machine(),
                            settings: spec
                                .roots
                                .iter()
                                .map(|r| ("app.bramble-workbench.roots".to_owned(), r.clone()))
                                .chain(
                                    spec.zone.iter().map(|z| {
                                        ("app.bramble-workbench.zone".to_owned(), z.clone())
                                    }),
                                )
                                // What each development environment says of itself, for who works there (0117).
                                .chain(spec.beside.iter().filter_map(|b| {
                                    let key =
                                        format!("app.bramble-workbench.devenv.{}", b.device.name);
                                    Some((key, b.devenv.as_ref()?.text()))
                                }))
                                .collect(),
                            beside: beside.clone(),
                        }),
                },
            ),
            uplink: spec.sockets().map(|g| bramble_box::Uplink {
                host_loopback: g.host_loopback(),
                peers_at_loopback: g.peers_at_loopback(),
                stun: g.stun.clone(),
                browser: spec.localhost,
            }),
            // The place's two outsides (decision 0067): its node starts the meeting device and the
            // home router, on the switch's last port.
            home_router: spec.meet.is_some(),
            // A box that meets is a place of one box: what it holds is its node's, which the
            // meeting asks its node for (a stopgap, decision 0067, section 11.12).
            meet: spec.meet.map(|g| {
                g.meet(vec![(
                    "app.bramble-meeting.held".to_owned(),
                    "node".to_owned(),
                )])
            }),
            ..bramble_box::Parts::default()
        },
    )
    .map_err(|e| format!("--box {}: {e}", spec.n))
}

/// What the node may supply (decision 0070): an app's image by its hash is admitted as an ordinary
/// device's imports are, no more. The one exception is the image `--sign-in` names (decision
/// 0091), which may import a disk as well: the host serves it its own, `sign-in`, and no other
/// (`files`). An image that imports a disk under any other hash is refused before it is kept.
fn admission(
    sign_in: Option<String>,
) -> impl Fn(&wasmnet_host::sim::Supplied<'_>) -> Result<(), String> + Send + Sync + 'static {
    let ordinary = ImportPolicy::devices();
    let device = ImportPolicy::devices().and(["wasi:keyvalue/*"]);
    move |supplied| {
        if sign_in.as_deref() == Some(supplied.digest) {
            device.check(supplied.bytes)
        } else {
            ordinary.check(supplied.bytes)
        }
    }
}

/// Builds the box.
pub(crate) fn build<'h>(host: &'h Host, parts: &Parts, spec: &Spec) -> Result<Fabric<'h>, String> {
    let fail = |what: &str, e: Error| format!("{what}: {e}");
    let wiring = wiring(spec)?;

    // The devices' wall clock reads the host's: virtual time 0 is now.
    let epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    let config = SimConfig::seeded(spec.seed).wall_epoch(epoch);
    let mut network = Network::with_config(
        host,
        config,
        Guard::default().fuel_per_instant(FUEL_PER_INSTANT),
    );

    // A box runs for days: every record the simulator keeps for a replay is bounded or off,
    // before any link or device is made.
    network
        .set_journal(Keep::Newest(JOURNAL_KEEP))
        .map_err(|e| fail("journal", e))?;
    network.set_supply_admission(admission(spec.sign_in.as_ref().map(|s| s.image.clone())));
    network
        .set_frame_log(Keep::Nothing)
        .map_err(|e| fail("frame log", e))?;
    network
        .set_op_states(Keep::Newest(64))
        .map_err(|e| fail("op states", e))?;
    network.set_capture_defaults(CaptureOptions::default().record(false).log(false));
    network.set_output_defaults(Keep::Newest(64 << 10));
    network.add_extension(
        Files::new(spec.dir.clone(), wiring.node.clone()).with_brought(spec.brought()),
    );
    // The host's sockets, as `--way-out` grants them, to the router the node makes, and to no
    // other device (decision 0067, section 12.2a).
    if let Some(grant) = spec.sockets() {
        network.add_extension(ToRouter {
            router: wiring.router.clone(),
            sockets: grant.sockets(spec.localhost),
        });
    }
    let notes = Notes::default();
    let components = spec.components();
    let (entries, catalog) = resolver(
        &mut network,
        host,
        &parts.components,
        &parts.compiler,
        &wiring.config,
        &components,
        &notes,
    )?;

    // The LAN switch, and the box's two segments.
    // With `--meet` one port more, after the edges: the home router's, which the node cables to it.
    // The last: the visitor's (`visit`), cabled when it is made.
    let visitor_port = FIRST_EDGE + spec.edges + usize::from(spec.meet.is_some());
    let switch_ports = visitor_port + 1;
    let mut switch_config = DeviceConfig::from([("ports".to_owned(), switch_ports.to_string())]);
    if spec.edges > 1 {
        let mut pairs = Vec::new();
        for a in FIRST_EDGE..FIRST_EDGE + spec.edges {
            for b in a + 1..FIRST_EDGE + spec.edges {
                pairs.push(format!("{a} {b}"));
            }
        }
        switch_config.insert("blocks".to_owned(), pairs.join(", "));
    }
    let switch = network
        .device_with_config(LAN, &parts.switch, switch_config)
        .map_err(|e| fail("switch", e))?;
    let mut made: BTreeMap<String, DeviceId> = BTreeMap::from([(LAN.to_owned(), switch)]);
    for (name, ports, blocks) in [
        (&wiring.segment, bramble_box::SEGMENT_PORTS, None),
        (
            &wiring.system,
            wiring.system_ports,
            wiring.system_blocks.clone(),
        ),
    ] {
        let mut config = DeviceConfig::from([("ports".to_owned(), ports.to_string())]);
        config.extend(blocks.map(|b| ("blocks".to_owned(), b)));
        let segment = network
            .device_with_config(name, &parts.switch, config)
            .map_err(|e| fail(name, e))?;
        made.insert(name.clone(), segment);
    }

    // The node, cabled to the LAN and to its system segment; it may supply an app's image it
    // read from the store (decision 0070), 8 at once and of any size: 5 TiB a component and in
    // all, no bound of ours below S3's for one object (decision 0072). What a box can hold is
    // the bound, said by the node in words.
    let node_options = DeviceOptions::default()
        .journal_stdio(true)
        .fuel_per_instant(FUEL_PER_INSTANT)
        .infra(true)
        .infra_supply(
            SupplyLimits::default()
                .max_bytes(5 << 40)
                .max_total(5 << 40),
        );
    let node_config: DeviceConfig = wiring.config.into_iter().collect();
    let node = network
        .device_with_options(&wiring.node, &parts.node, node_config, node_options)
        .map_err(|e| fail("node", e))?;
    for cable in &wiring.cables {
        let to = made
            .get(&cable.to.0)
            .ok_or_else(|| format!("no device {} for the node's cable", cable.to.0))?;
        network
            .link(node.port(cable.from.1), to.port(cable.to.1))
            .map_err(|e| fail("node's cable", e))?
            .latency(LINK_NS);
    }

    let mut edges = Vec::with_capacity(spec.edges);
    for k in 0..spec.edges {
        let edge = network
            .device_with_config(
                &format!("edge{k}"),
                &parts.switch,
                DeviceConfig::from([("ports".to_owned(), "1".to_owned())]),
            )
            .map_err(|e| fail("edge", e))?;
        let port = u32::try_from(FIRST_EDGE + k).map_err(|_| "too many peers".to_owned())?;
        network
            .link(switch.port(port), edge.port(0))
            .map_err(|e| fail("edge's link", e))?
            .latency(LINK_NS);
        edges.push(edge.port(0));
    }

    let outbox: Outbox = Arc::default();
    let taken = Arc::clone(&outbox);
    let ends = edges.clone();
    network.set_transmit_hook(Some(Arc::new(move |t: &Transmit<'_>| {
        let k = ends.iter().position(|e| *e == t.to)?;
        taken
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((k, t.bytes.to_vec()));
        Some(FrameAction::Drop)
    })));

    #[cfg(feature = "probe")]
    let probe = {
        let system = *made
            .get(&wiring.system)
            .ok_or("no system segment for the probe")?;
        parts.probe.clone().map(|component| crate::probe::Probe {
            component,
            system,
            index: spec.n.saturating_sub(1),
            uplink: spec.way_out.is_some(),
            made: false,
        })
    };
    let visitor = crate::visit::Visitor {
        bytes: parts.visitor.clone(),
        engine: host.engine().clone(),
        lan: (
            switch,
            u32::try_from(visitor_port).map_err(|_| "too many peers".to_owned())?,
        ),
        host: spec.n,
        made: None,
    };
    let router = wiring.router;
    let mut devices = vec![router.clone()];
    devices.extend(wiring.edge);
    if let Some((meeting, home)) = wiring.meet {
        devices.extend([meeting, home]);
    }
    // The workbench first, as its component is.
    let mut brought: Vec<String> = wiring.workbench.into_iter().collect();
    brought.extend(wiring.beside);
    let called = (components.iter().map(|(name, _)| name.clone()))
        .zip(brought.iter().cloned())
        .collect();
    let own = OwnDevices {
        node: wiring.node.clone(),
        devices,
        brought,
        called,
    };
    Ok(Fabric {
        router,
        segment: wiring.segment,
        n: spec.n,
        network,
        host,
        node: wiring.node,
        own,
        edges,
        outbox,
        entries,
        brought: components,
        notes,
        catalog,
        compiler: Arc::clone(&parts.compiler),
        sockets: spec.sockets().is_some(),
        #[cfg(feature = "probe")]
        probe,
        visitor,
        grant: spec.grant.as_ref().map_or_else(
            || "host app-grant none".to_owned(),
            crate::host::AppGrant::line,
        ),
    })
}

impl OwnDevices {
    /// Whether `device` is the node or one of the box's own devices.
    pub(crate) fn holds(&self, device: &str) -> bool {
        device == self.node
            || self
                .devices
                .iter()
                .chain(&self.brought)
                .any(|d| d == device)
    }

    /// Whether `device` is one beside the box's workbench.
    pub(crate) fn beside(&self, device: &str) -> bool {
        let workbench = self.called.get(bramble_box::WORKBENCH);
        workbench.is_none_or(|w| w != device) && self.brought.iter().any(|d| d == device)
    }

    /// What to say when wasmnet's event `kind` with `fields`, journalled on `device`, is the
    /// fabric failing a request of the node for one of the box's own devices (`infra-failed`,
    /// naming it), or one of them crashing (`device-crashed`, journalled on it): a box whose
    /// router, edge device, meeting device or home router could not be made or programmed, or
    /// trapped, does not work, and stops (decision 0067, sections 11.9 and 11.13). A replica's
    /// failure is its app's, not the box's: the node's app host sees it and answers for it. A device the box's
    /// owner brought that cannot be made is left out ([`Self::unmade`]), and a crash of it is that owner's: the box runs on, without its workbench until its next
    /// start, which the node says on the workbench's page (decision 0096), and a device beside it starts
    /// again by itself ([`crate::pace`], decision 0117).
    pub(crate) fn failed(
        &self,
        device: &str,
        kind: &str,
        fields: &[(String, String)],
    ) -> Option<String> {
        let get = |key: &str| {
            fields
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };
        // One of them crashed (a trap): the box does not work without it either (section 11.13).
        if kind == "device-crashed" && self.devices.iter().any(|o| o == device) {
            return Some(format!(
                "device={device} crashed message={}: the box cannot work without it. This is \
                 brambled's fault, and worth a report with these lines",
                get("message").unwrap_or("?"),
            ));
        }
        if kind != "infra-failed" || device != self.node {
            return None;
        }
        let name = get("name").filter(|n| self.devices.iter().any(|o| o == n))?;
        Some(format!(
            "device={name} verb={} message={}: the box cannot work without it. If the \
             components directory was changed by hand, install it again; otherwise this is \
             brambled's fault, and worth a report with these lines",
            get("verb").unwrap_or("?"),
            get("message").unwrap_or("?"),
        ))
    }

    /// The same event for a device that its owner brought: its catalog name, and why the fabric could not make it.
    pub(crate) fn unmade(
        &self,
        device: &str,
        kind: &str,
        fields: &[(String, String)],
    ) -> Option<(&str, String)> {
        let get = |key: &str| fields.iter().find(|(k, _)| k == key).map(|(_, v)| v);
        if kind != "infra-failed" || device != self.node {
            return None;
        }
        let name = get("name")?;
        let (called, _) = self.called.iter().find(|(_, device)| *device == name)?;
        Some((called, get("message").cloned().unwrap_or_default()))
    }
}

/// A catalog name's component: its file's bytes as read when the box was built, then compiled. One that its
/// owner brought is here once it was made beside the box.
pub(crate) enum Entry {
    Read(Vec<u8>),
    Compiled(Component),
}

/// Gives the network a resolver for the catalog names the box's config asks for
/// (`bramble_box::catalog`: its router, its images' components). Each name's file
/// (`bramble_box::component_file`) is read from the components directory now, and checked against its
/// manifest if it has one (decision 0066), so that a build that rewrites the directory later
/// changes nothing this box runs, and is compiled when a device first needs it
/// (wasmtime validates it then, and the linker checks its imports when it is instantiated). Any
/// other name, a file that is not there or one that does not compile is refused: that device's
/// start fails, not the box. A file that cannot be read, or that the manifest lists and that is
/// missing or differs, refuses the box. The components `brought`, by name, are the files of the box's
/// owner, not the directory's (decision 0096): each is open since then, and made machine code beside the box
/// (`making`), which puts it among the entries. Returns those, and what was read.
fn resolver<'h>(
    network: &mut Network<'h>,
    host: &'h Host,
    components: &Components,
    compiler: &Arc<dyn Machine>,
    config: &BTreeMap<String, String>,
    brought: &[(String, Part)],
    notes: &Notes,
) -> Result<(Entries, Vec<String>), String> {
    let mut entries = BTreeMap::new();
    let mut found = Vec::new();
    for name in bramble_box::catalog(config) {
        if let Some((_, part)) = brought.iter().find(|(n, _)| *n == name) {
            found.push(format!("{name}={}", part.sizes().0));
            continue;
        }
        let bytes = match bramble_box::component_file(&name) {
            Some(file) => components.read(&file)?,
            None => None,
        };
        match bytes {
            Some(bytes) => {
                found.push(format!("{name}={}", bytes.len()));
                entries.insert(name, Entry::Read(bytes));
            }
            None => found.push(format!("{name}=none")),
        }
    }
    let all = Entries::new(RefCell::new(entries));
    let entries = Rc::clone(&all);
    let notes = Rc::clone(notes);
    let compiler = Arc::clone(compiler);
    network.set_component_resolver(Box::new(
        move |name: &str, instantiate: &mut Instantiate<'_, Host>| {
            let mut entries = entries.borrow_mut();
            let entry = entries
                .get_mut(name)
                .ok_or_else(|| Error::Refused(format!("no component `{name}` on this box")))?;
            let component = match entry {
                Entry::Compiled(c) => c.clone(),
                Entry::Read(bytes) => {
                    let started = Instant::now();
                    let (c, cached) = compiler
                        .component(host.engine(), bytes)
                        .map_err(|e| Error::Refused(format!("component `{name}`: {e}")))?;
                    notes.borrow_mut().push(format!(
                        "host compiled component={name} bytes={} ms={} cached={}",
                        bytes.len(),
                        started.elapsed().as_millis(),
                        if cached { "yes" } else { "no" }
                    ));
                    *entry = Entry::Compiled(c.clone());
                    c
                }
            };
            drop(entries);
            instantiate(&component)
        },
    ));
    Ok((all, found))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// The box stops for a refusal journalled on its node that names one of its own devices,
    /// and for nothing else: not a replica's, not another kind of event, not on another device.
    #[test]
    fn only_a_refusal_of_an_own_device_stops_the_box() {
        let own = OwnDevices {
            node: "n0".into(),
            devices: vec!["r0".into(), "x0".into(), "m0".into(), "h0".into()],
            brought: vec!["w0".into(), "b0-builder".into()],
            called: BTreeMap::from([
                ("workbench".into(), "w0".into()),
                ("beside-builder".into(), "b0-builder".into()),
            ]),
        };
        let fields = |name: &str| {
            vec![
                ("verb".to_owned(), "apply".to_owned()),
                ("name".to_owned(), name.to_owned()),
                (
                    "message".to_owned(),
                    "port sw:1 is already wired".to_owned(),
                ),
            ]
        };
        for device in ["r0", "x0", "m0", "h0"] {
            let said = own.failed("n0", "infra-failed", &fields(device)).unwrap();
            assert!(
                said.starts_with(&format!(
                    "device={device} verb=apply message=port sw:1 is already wired: "
                )),
                "{said}"
            );
        }
        assert_eq!(
            own.failed("n0", "infra-failed", &fields("a0-pages-1")),
            None
        );
        assert_eq!(own.failed("n0", "infra-apply", &fields("r0")), None);
        assert_eq!(own.failed("r0", "infra-failed", &fields("r0")), None);
        assert_eq!(own.failed("n0", "infra-failed", &[]), None);
        // A crash of one of them stops the box too; a replica's is its app's.
        let trap = vec![("message".to_owned(), "wasm trap: unreachable".to_owned())];
        let said = own.failed("m0", "device-crashed", &trap).unwrap();
        assert!(
            said.starts_with("device=m0 crashed message=wasm trap: unreachable: "),
            "{said}"
        );
        assert_eq!(own.failed("a0-pages-1", "device-crashed", &trap), None);
        // The workbench and a device beside it are heard, and a crash of one does not stop the box.
        assert!(own.holds("b0-builder") && own.holds("w0"));
        assert_eq!(own.failed("w0", "device-crashed", &trap), None);
        assert_eq!(own.failed("b0-builder", "device-crashed", &trap), None);
        // Nor does one that cannot be made: it is left out.
        for (called, device) in [("workbench", "w0"), ("beside-builder", "b0-builder")] {
            let refused = fields(device);
            assert_eq!(own.failed("n0", "infra-failed", &refused), None);
            let (left_out, why) = own.unmade("n0", "infra-failed", &refused).unwrap();
            assert_eq!((left_out, &*why), (called, "port sw:1 is already wired"));
            assert_eq!(own.beside(device), device != "w0");
        }
        assert_eq!(own.unmade("n0", "infra-failed", &fields("r0")), None);
        assert!(own.holds("n0") && own.holds("h0") && !own.holds("a0-pages-1"));
    }

    /// A release carries every component a box reads, and nothing else (decision 0066): the
    /// switch and the node, and each catalog name the box's config asks for, with a way out
    /// (`--way-out`: the router with its uplink, the edge device's image) and without, and
    /// meeting (`--meet`: the meeting image, the home router's).
    #[test]
    fn a_release_carries_the_components_a_box_reads() {
        let spec = |way_out: Option<Grant>, meet: bool| Spec {
            n: 1,
            dial: Vec::new(),
            edges: 0,
            dir: PathBuf::new(),
            seed: 0,
            discovery: true,
            name: None,
            low_power: false,
            images: Vec::new(),
            way_out,
            relay: Some("https://relay.example".to_owned()),
            allow: Vec::new(),
            grant: None,
            roots: None,
            zone: None,
            meet: meet.then(|| bramble_box::Ground::draw([7; 8])),
            sign_in: None,
            workbench: None,
            beside: Vec::new(),
            localhost: None,
            system: None,
        };
        // The visitor, which the owner's `ctl image` needs, is read when the box starts.
        let mut read: BTreeSet<String> = [
            "switch.wasm",
            "node-bramble-node.wasm",
            "node-bramble-client.wasm",
        ]
        .map(String::from)
        .into();
        for (way_out, meet) in [
            (None, false),
            (Some(Grant::default()), false),
            (Some(Grant::default()), true),
        ] {
            let wiring = wiring(&spec(way_out, meet)).expect("box 1's wiring");
            read.extend(
                bramble_box::catalog(&wiring.config)
                    .iter()
                    .filter_map(|name| bramble_box::component_file(name)),
            );
        }
        let listed: BTreeSet<String> = include_str!("../../brambled/release/components.txt")
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(String::from)
            .collect();
        assert_eq!(listed, read);
    }

    /// The line a visitor types for a browser on the same machine (decision 0067, section
    /// 11.13), `--meet <relay> --way-out any,loopback`, as the box's wiring says it: the relay the
    /// node's one rule, the loopback reached at its alias and named by the uplink's STUN answers,
    /// and the meeting's peers offering it as `127.0.0.1`.
    #[test]
    fn any_and_loopback_meets_a_browser_on_this_machine() {
        let get = |value: &str| {
            let w = wiring(&Spec {
                n: 1,
                dial: Vec::new(),
                edges: 0,
                dir: PathBuf::new(),
                seed: 0,
                discovery: true,
                name: None,
                low_power: false,
                images: Vec::new(),
                way_out: Some(crate::way_out::grant(value).unwrap()),
                relay: Some("https://relay.example".to_owned()),
                allow: Vec::new(),
                grant: None,
                roots: None,
                zone: None,
                meet: Some(bramble_box::Ground::draw([7; 8])),
                sign_in: None,
                workbench: None,
                beside: Vec::new(),
                localhost: None,
                system: None,
            })
            .expect("box 1's wiring");
            w.config
        };
        let config = get("any,loopback");
        let key = |k: &str| config.get(&format!("app.bramble-fabric.{k}")).cloned();
        assert_eq!(
            key("way-out.loopback").as_deref(),
            Some(bramble_box::HOST_LOOPBACK)
        );
        assert_eq!(
            key("way-out.stun-address").as_deref(),
            Some(bramble_box::HOST_LOOPBACK)
        );
        let meeting = key("device.meeting").unwrap();
        assert!(
            meeting.contains(" app.bramble-meeting.relay=https://relay.example "),
            "{meeting}"
        );
        assert!(
            meeting.contains(" app.bramble-peers.loopback=198.51.100.1"),
            "{meeting}"
        );
        assert!(
            meeting.contains(" app.bramble-meeting.held=node"),
            "{meeting}"
        );
        assert!(
            config.values().any(|v| v.contains("https://relay.example")),
            "the relay's rule"
        );
        // A LAN named too: the uplink names the machine's LAN address, which a browser on this
        // machine reaches as well; the alias stays for the relay on the loopback.
        let config = get("any,loopback,192.168.1.0/24");
        assert!(!config.contains_key("app.bramble-fabric.way-out.stun-address"));
        assert!(config.contains_key("app.bramble-fabric.way-out.loopback"));
    }
}
