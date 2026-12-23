//! `host probe <key>=<value> ...`: a device that tries the way out from the meeting device's
//! address (`bramble-way-out-probe`), for checks (decision 0067, section 11.7). Built only with
//! the cargo feature `probe`, which a release does not build (`release/pack.sh`); its component is
//! not in a release either.

use wasmnet_host::wasmtime::component::Component;
use wasmnet_host::{DeviceConfig, DeviceOptions, Host};

use crate::compile::Machine;
use crate::components::Components;
use crate::fabric::{FUEL_PER_INSTANT, Fabric, LINK_NS};

/// The file of the device that tries the way out.
const PROBE_FILE: &str = "node-bramble-way-out-probe.wasm";

/// The system segment's port the probe takes: its last.
const PROBE_PORT: u32 = bramble_box::SYSTEM_PORTS - 1;

/// What `host probe` makes: the probe's component and where it goes.
pub(crate) struct Probe {
    pub(crate) component: Component,
    pub(crate) system: wasmnet_host::sim::DeviceId,
    pub(crate) index: u8,
    pub(crate) uplink: bool,
    pub(crate) made: bool,
}

/// The probe's component, if the components directory has it.
pub(crate) fn load(
    host: &Host,
    components: &Components,
    compiler: &dyn Machine,
) -> Result<Option<Component>, String> {
    match components.read(PROBE_FILE)? {
        Some(bytes) => compiler
            .component(host.engine(), &bytes)
            .map(|(c, _)| Some(c))
            .map_err(|e| format!("loading {PROBE_FILE}: {e}")),
        None => Ok(None),
    }
}

impl Fabric<'_> {
    /// Makes the device that tries the way out, `p<i>`, at the meeting device's address on the
    /// system segment, its settings `settings` (`get=<urls> ws=<url> stun=<a> udp=<a>`); once
    /// per box. The console's line for it.
    pub(crate) fn start_probe(&mut self, settings: &str) -> String {
        match self.make_probe(settings) {
            Ok(name) => format!("host probe device={name}"),
            Err(e) => format!("host probe-failed reason={e:?}"),
        }
    }

    fn make_probe(&mut self, settings: &str) -> Result<String, String> {
        let probe = self
            .probe
            .as_mut()
            .ok_or(format!("host probe: no {PROBE_FILE} in the components"))?;
        if probe.made {
            return Err("host probe: made already".to_owned());
        }
        let name = format!("p{}", probe.index);
        let mut config = DeviceConfig::from([
            ("mac".to_owned(), bramble_box::device_mac(probe.index, 2)),
            (
                "ipv4".to_owned(),
                format!("{}/24", bramble_box::MEETING_ON_SEGMENT),
            ),
            // Its requests go to the node's out side, as the meeting image's do.
            (
                "app.bramble-http-out.proxy".to_owned(),
                format!("{}:{}", bramble_box::NODE_ON_SEGMENT, bramble_box::OUT_PORT),
            ),
        ]);
        if probe.uplink {
            config.insert(
                "ipv4-gateway".to_owned(),
                bramble_box::ROUTER_ON_SEGMENT.to_owned(),
            );
        }
        for pair in settings.split_whitespace() {
            let (k, v) = pair
                .split_once('=')
                .ok_or(format!("host probe: {pair:?} is not key=value"))?;
            config.insert(format!("app.bramble-way-out-probe.{k}"), v.to_owned());
        }
        let options = DeviceOptions::default().fuel_per_instant(FUEL_PER_INSTANT);
        let device = self
            .network
            .device_with_options(&name, &probe.component, config, options)
            .map_err(|e| format!("host probe: {e}"))?;
        self.network
            .link(device.port(0), probe.system.port(PROBE_PORT))
            .map_err(|e| format!("host probe: {e}"))?
            .latency(LINK_NS);
        probe.made = true;
        Ok(name)
    }
}
