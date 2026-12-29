//! What Bramble's box needs of the phone: where it lies in the app's directory, what makes its components machine code, and
//! what it may reach. All else of the box is `home`'s, on a computer as here.

#![forbid(unsafe_code)]
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bramble_native_host::EngineSettings;
use home::bench::Files;
use home::{Place, Reach};
use screens::Here;
use wasmtime::Config;

use crate::machine::{FILES, Phones};

/// The port of the phone's own address that its browser opens the mesh's apps at.
pub(crate) const PORT: u16 = 47080;

/// Where machine code is kept that was made on the phone.
pub(crate) fn cache(files: &Path) -> PathBuf {
    files.join("cache")
}

/// The app's own box, whose app has the directory `files`.
pub(crate) fn place(files: &Path) -> Place {
    let cache = cache(files);
    Place {
        here: Here::Phone,
        dir: files.join("box"),
        components: files.join("components"),
        built: FILES,
        machine: Arc::new(move || Arc::new(Phones::keeps_in(cache.clone()))),
        engine: Some(engine()),
        port: PORT,
        // The owner's, or the phone's own: `home` finds it.
        name: None,
        // Its mesh gives a phone as much as any box: it runs while its owner has it run.
        low_power: false,
        reach: reach(),
        zone: zone(),
        workbench: Files::at(files).is(),
    }
}

/// The time zone the phone tells its apps, by its name. One that is changed counts from the app's next start.
fn zone() -> Option<String> {
    #[cfg(target_os = "android")]
    let said = oxidroid_activity::property(c"persist.sys.timezone");
    #[cfg(not(target_os = "android"))]
    let said: Option<String> = None;
    said.filter(|zone| !zone.is_empty())
}

/// The engine's settings of the app (`../make` compiles with the same): on Android no native unwind information, which the
/// library registers none of, and no address maps (a trap says its function and not its offset in the component: an
/// eighth less machine code, decision 0089).
fn engine() -> EngineSettings {
    Arc::new(|config: &mut Config| {
        if cfg!(target_os = "android") {
            config.native_unwind_info(false);
            config.generate_address_map(false);
        }
        #[cfg(target_os = "android")]
        crate::in_place::runs(config, crate::machine::held);
    })
}

/// What the box reaches beyond its own segments when it meets: every public address and names, and the private IPv4 ranges
/// a home's Wi-Fi uses, where the owner's computer is. The phone cannot say its Wi-Fi's prefix, as `brambled --way-out
/// any,<prefix>` is told it, and Android's own permission stands before those ranges (decision 0089; refused, each such
/// datagram fails alone).
fn reach() -> Reach {
    Reach::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An app put over an earlier one has the box that is there.
    #[test]
    fn the_box_lies_where_it_always_did() {
        let place = place(Path::new("files"));
        assert_eq!(place.dir, Path::new("files").join("box"));
        assert_eq!(place.components, Path::new("files").join("components"));
        assert_eq!((place.port, place.workbench), (47080, None));
    }
}
