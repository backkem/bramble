//! The box: what `bramble-box` says a box is made of, in a wasmnet network with a switch for the
//! box's LAN and one edge port per peer host.
//!
//! ```text
//!   node n<i> (node-bramble-node.wasm), 10.0.0.<N>/24, its disks in the box's directory
//!     │ port 0                              │ port 1, its system interface
//!   ┌─┴─────────────── sw (switch.wasm) ──┐ s<i>, the system segment ── r<i> port 2
//!   │ port 0   port 1: r<i>   ports 2 .. │ a<i>, the app segment ───── r<i> port 1, replicas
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
use wasmnet_host::sim::{CaptureOptions, DeviceId, FrameAction, Instantiate, Keep, Transmit};
use wasmnet_host::wasmtime::component::Component;
use wasmnet_host::{DeviceConfig, DeviceOptions, Error, Guard, Host, Network, PortRef, SimConfig};

use crate::components::Components;
use crate::files::Files;

/// What the node and each replica may spend in one virtual instant: the scenarios' budget.
const FUEL_PER_INSTANT: u64 = 4_000_000_000;

/// The latency of every cable inside the box, in ns.
const LINK_NS: u64 = 1_000;

/// How many journal entries the box keeps: enough for the lines of one paced step.
const JOURNAL_KEEP: u64 = 65_536;

/// The box's LAN switch: the node on port 0, its router on port 1, the edges after.
const LAN: &str = "sw";
const ROUTER_PORT: u32 = 1;
const FIRST_EDGE: usize = 2;

/// What the host is asked to make.
pub(crate) struct Spec {
    /// The box's number, 1 to 99: its index (`N - 1`) and its host number on the hosts' one LAN
    /// (`N`).
    pub(crate) n: u8,
    /// The node's configured peers, as it dials them (`10.0.0.<M>:7000`).
    pub(crate) dial: Vec<String>,
    /// How many peer hosts, so how many edge ports.
    pub(crate) edges: usize,
    /// The box's directory: its disks are directories in it.
    pub(crate) dir: PathBuf,
    /// The network's root seed.
    pub(crate) seed: u64,
    /// The node says itself on its LAN and hears the others (decision 0054).
    pub(crate) discovery: bool,
    /// Images beyond the tree's (`bramble_box::images`), `(image, value)`: `--image`.
    pub(crate) images: Vec<(String, String)>,
}

/// The switch and the node, compiled; the directory the rest is read from.
pub(crate) struct Parts {
    switch: Component,
    node: Component,
    components: Components,
}

/// Frames the switch sent towards an edge port, taken by the transmit hook: (edge port, bytes).
pub(crate) type Outbox = Arc<Mutex<Vec<(usize, Vec<u8>)>>>;

/// Lines of the host's own for the console, from inside a step (the resolver's).
pub(crate) type Notes = Rc<RefCell<Vec<String>>>;

/// The box, built.
pub(crate) struct Fabric<'h> {
    pub(crate) network: Network<'h>,
    /// The node device's name: the console's lines go to it, its lines come from it.
    pub(crate) node: String,
    /// Each edge device's port, by peer.
    pub(crate) edges: Vec<PortRef>,
    pub(crate) outbox: Outbox,
    /// The resolver's lines, said after each step.
    pub(crate) notes: Notes,
    /// What the resolver read: `name=<bytes>`, or `name=none` for a file that is not there.
    pub(crate) catalog: Vec<String>,
}

/// The wasmtime host, with the adapter that links the node's disk imports, and the devices'
/// `wasi:random` from the operating system's generator: the node's key and karyon's nonces are
/// not drawn from the seeded stream (decision 0053; wasmnet ask 54).
pub(crate) fn host() -> Result<Host, String> {
    Host::builder()
        .extension(DiskAdapter)
        .system_random(true)
        .build()
        .map_err(|e| format!("wasmtime host: {e}"))
}

/// Loads the switch and the composed node from the components directory, each read once and
/// checked against its manifest if it has one (decision 0066), then compiled from those bytes.
pub(crate) fn load(host: &Host, components: &Components) -> Result<Parts, String> {
    let one = |name: &str| {
        let bytes = components.require(name)?;
        Component::from_binary(host.engine(), &bytes)
            .map_err(|e| format!("loading {}: {e}", components.dir().join(name).display()))
    };
    Ok(Parts {
        switch: one("switch.wasm")?,
        node: one("node-bramble-node.wasm")?,
        components: components.clone(),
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
        latency: LINK_NS,
    };
    let mut images = bramble_box::images();
    images.extend(spec.images.iter().cloned());
    bramble_box::wiring(
        &place,
        &bramble_box::Parts {
            store: true,
            apps: Some(bramble_box::Apps {
                images,
                replica_fuel: Some(FUEL_PER_INSTANT),
            }),
            discovery: spec.discovery,
            peers: spec.dial.clone(),
            ..bramble_box::Parts::default()
        },
    )
    .map_err(|e| format!("--box {}: {e}", spec.n))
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
    network
        .set_frame_log(Keep::Nothing)
        .map_err(|e| fail("frame log", e))?;
    network
        .set_op_states(Keep::Newest(64))
        .map_err(|e| fail("op states", e))?;
    network.set_capture_defaults(CaptureOptions::default().record(false).log(false));
    network.set_output_defaults(Keep::Newest(64 << 10));
    network.add_extension(Files::new(spec.dir.clone(), wiring.node.clone()));
    let notes = Notes::default();
    let catalog = resolver(
        &mut network,
        host,
        &parts.components,
        &wiring.config,
        &notes,
    )?;

    // The LAN switch, and the box's two segments.
    let switch_ports = FIRST_EDGE + spec.edges;
    let mut switch_config = DeviceConfig::from([("ports".to_owned(), switch_ports.to_string())]);
    if spec.edges > 1 {
        let mut pairs = Vec::new();
        for a in FIRST_EDGE..switch_ports {
            for b in a + 1..switch_ports {
                pairs.push(format!("{a} {b}"));
            }
        }
        switch_config.insert("blocks".to_owned(), pairs.join(", "));
    }
    let switch = network
        .device_with_config(LAN, &parts.switch, switch_config)
        .map_err(|e| fail("switch", e))?;
    let mut made: BTreeMap<String, DeviceId> = BTreeMap::from([(LAN.to_owned(), switch)]);
    for (name, ports) in [
        (&wiring.segment, bramble_box::SEGMENT_PORTS),
        (&wiring.system, bramble_box::SYSTEM_PORTS),
    ] {
        let ports = DeviceConfig::from([("ports".to_owned(), ports.to_string())]);
        let segment = network
            .device_with_config(name, &parts.switch, ports)
            .map_err(|e| fail(name, e))?;
        made.insert(name.clone(), segment);
    }

    // The node, cabled to the LAN and to its system segment.
    let node_options = DeviceOptions::default()
        .journal_stdio(true)
        .fuel_per_instant(FUEL_PER_INSTANT)
        .infra(true);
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

    Ok(Fabric {
        network,
        node: wiring.node,
        edges,
        outbox,
        notes,
        catalog,
    })
}

/// A catalog name's component: its file's bytes as read when the box was built, then compiled.
enum Entry {
    Read(Vec<u8>),
    Compiled(Component),
}

/// Gives the network a resolver for the catalog names the box's config asks for
/// (`bramble_box::catalog`: its router, its images' components). Each name's file
/// (`bramble_box::component_file`) is read from the components directory now, and checked
/// against its manifest if it has one (decision 0066), so that a build that rewrites the
/// directory later changes nothing this box runs, and is compiled when a device first needs it
/// (wasmtime validates it then, and the linker checks its imports when it is instantiated). Any
/// other name, a file that is not there or one that does not compile is refused: that device's
/// start fails, not the box. A file that cannot be read, or that the manifest lists and that is
/// missing or differs, refuses the box. Returns what was read.
fn resolver<'h>(
    network: &mut Network<'h>,
    host: &'h Host,
    components: &Components,
    config: &BTreeMap<String, String>,
    notes: &Notes,
) -> Result<Vec<String>, String> {
    let mut entries = BTreeMap::new();
    let mut found = Vec::new();
    for name in bramble_box::catalog(config) {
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
    let entries = RefCell::new(entries);
    let notes = Rc::clone(notes);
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
                    let c = Component::from_binary(host.engine(), bytes)
                        .map_err(|e| Error::Refused(format!("component `{name}`: {e}")))?;
                    notes.borrow_mut().push(format!(
                        "host compiled component={name} bytes={} ms={}",
                        bytes.len(),
                        started.elapsed().as_millis()
                    ));
                    *entry = Entry::Compiled(c.clone());
                    c
                }
            };
            drop(entries);
            instantiate(&component)
        },
    ));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// A release carries every component a box reads, and nothing else (decision 0066): the
    /// switch and the node, and each catalog name the box's config asks for.
    #[test]
    fn a_release_carries_the_components_a_box_reads() {
        let spec = Spec {
            n: 1,
            dial: Vec::new(),
            edges: 0,
            dir: PathBuf::new(),
            seed: 0,
            discovery: true,
            images: Vec::new(),
        };
        let wiring = wiring(&spec).expect("box 1's wiring");
        let mut read: BTreeSet<String> = ["switch.wasm", "node-bramble-node.wasm"]
            .map(String::from)
            .into();
        read.extend(
            bramble_box::catalog(&wiring.config)
                .iter()
                .filter_map(|name| bramble_box::component_file(name)),
        );
        let listed: BTreeSet<String> = include_str!("../release/components.txt")
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(String::from)
            .collect();
        assert_eq!(listed, read);
    }
}
