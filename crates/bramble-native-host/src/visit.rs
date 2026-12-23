//! `host visit <line>`: a visitor of the apps the boxes serve, for the person who runs the box
//! (decision 0068). The first `host visit` makes the device `v<i>` from `bramble-client`'s
//! composed node (`node-bramble-client.wasm`, in a release's components: read and checked
//! when the box starts; compiled at the first `host visit`, through the box's compile cache) on the box's
//! LAN, at `203.0.113.<100 + N>` (box `N`'s), as a laptop there would be; every `host visit` hands
//! the rest of its line to that device's stdin, and the device's lines come back as
//! `host v<i> <line>`. So `host visit get g1 203.0.113.1:80 /a.html host=web body=head` asks the
//! app `web` for `/a.html` through box 1's layer 7 router, and prints the answer. `host
//! visit-frame <k>` (through `ctl`, which reads the `k` bytes after the line) hands it a frame of
//! bytes: the owner's `ctl image` and `ctl put` send a file with it (decisions 0070 and 0072).
//! `host visit owner …` is refused: the owner's key is not for the box.
//!
//! A stopgap: host code that goes when decision 0055's forward (a way in from the machine) exists.
//! Until then it is how one looks at an app served by boxes on this machine.

use wasmnet_host::sim::DeviceId;
use wasmnet_host::wasmtime::Engine;
use wasmnet_host::{DeviceConfig, DeviceOptions};

use crate::components::Components;
use crate::fabric::{FUEL_PER_INSTANT, Fabric, LINK_NS};

/// The file of the visitor's device.
const VISITOR_FILE: &str = "node-bramble-client.wasm";

/// The visitor of a box: its component's bytes, if there are any; where it is cabled; its device
/// once made.
pub(crate) struct Visitor {
    /// The bytes of `node-bramble-client.wasm`, checked against their manifest.
    pub(crate) bytes: Option<Vec<u8>>,
    /// The engine it is compiled for.
    pub(crate) engine: Engine,
    /// The box's LAN switch, and the port kept for the visitor.
    pub(crate) lan: (DeviceId, u32),
    /// The box's number, `N` of `--box`.
    pub(crate) host: u8,
    /// The device's name, once made.
    pub(crate) made: Option<String>,
}

/// The visitor's bytes, if the components have them, checked against their manifest; compiled only when a visitor is asked for.
pub(crate) fn load(components: &Components) -> Result<Option<Vec<u8>>, String> {
    components.read(VISITOR_FILE)
}

impl Fabric<'_> {
    /// The visitor's device name, made first if it is not made yet; `Err` with the console's
    /// line if it cannot be.
    pub(crate) fn visitor(&mut self) -> Result<String, String> {
        if let Some(name) = &self.visitor.made {
            return Ok(name.clone());
        }
        let bytes = self.visitor.bytes.as_ref().ok_or(format!(
            "host visit-failed reason=\"no {VISITOR_FILE} in the components\""
        ))?;
        let (component, _) = self
            .compiler
            .component(&self.visitor.engine, bytes)
            .map_err(|e| format!("host visit-failed reason=\"{VISITOR_FILE}: {e}\""))?;
        let n = self.visitor.host;
        let name = format!("v{}", n.saturating_sub(1));
        let config = DeviceConfig::from([
            ("mac".to_owned(), format!("02:00:00:04:{n:02x}:00")),
            (
                "ipv4".to_owned(),
                format!("{}/24", bramble_box::Inner::NATIVE.host(100 + u16::from(n))),
            ),
            // The store interface listens on IPv6 only (`bramble-box`): the owner's `ctl image`
            // reaches it from here.
            ("ipv6".to_owned(), format!("fd00:1a::100:{n:x}/64")),
        ]);
        // Its lines journalled, so the console can say them.
        let options = DeviceOptions::default()
            .journal_stdio(true)
            .fuel_per_instant(FUEL_PER_INSTANT);
        let device = self
            .network
            .device_with_options(&name, &component, config, options)
            .map_err(|e| format!("host visit-failed reason=\"{e}\""))?;
        let (lan, port) = self.visitor.lan;
        self.network
            .link(device.port(0), lan.port(port))
            .map_err(|e| format!("host visit-failed reason=\"{e}\""))?
            .latency(LINK_NS);
        self.visitor.made = Some(name.clone());
        Ok(name)
    }
}
