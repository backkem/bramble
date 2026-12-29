//! `bramble-android-make COMPONENTS APK`: makes the APK of Bramble's app for a phone, as `cargo run -p xtask -- android` asks
//! it to, which makes ready what this workspace is built with.
//!
//! 1. **The components** that the app's box reads ([`BOX`]), of a build's directory `COMPONENTS`, are compiled for the phone
//!    (AArch64 Android) with the engine the box runs on there: wasmnet's host with the disk adapter, as
//!    `bramble-native-host` makes it, and the app's settings of the engine (`phone`'s `place`: no native unwind information,
//!    no address maps). In the directory `BRAMBLE_PRECOMPILED` it writes of each `FILE` (as it is), `FILE.aarch64.cwasm` (its
//!    machine code) and a line of `index.txt`: its SHA-256 and its name.
//! 2. **The views** that the app holds ([`VIEWS`]) are compiled with the engine of `stage`. In the directory `BRAMBLE_VIEWS` it
//!    writes of each `NAME.aarch64.cwasm` and `NAME.sha256`.
//! 3. **The app** is built with both, by oxidroid, which signs it with a key of this machine and checks it. Beside `APK` goes
//!    its library with all its names, by which the trace of a crash is read.
//!
//! The machine code of the box's components is made of them without their names (`names`), and has no list of them: nobody on the
//! phone reads one but a trap's text, which then has numbers. The code is the same.
//!
//! The engines here and the app's must agree; where they do not, Wasmtime refuses the machine code
//! when the app loads it (its `check_compatible`), and the app says so naming the component.

mod names;
#[path = "../../stage/src/engine.rs"]
mod stage;

use std::collections::BTreeSet;
use std::env;
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use oxidroid_build::{App, Settings, key_of_this_machine, updates};
use sha2::{Digest as _, Sha256};
use wasmnet_host::Host;
use wasmnet_host::wasmtime::{self, Config, Engine};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// The phone's target.
const TARGET: &str = "aarch64-linux-android";

/// What a box of the app reads: the switch, the node, its router, and what it meets with: the meeting image, the HTTP edge
/// device and the router's uplink.
const BOX: [&str; 6] = [
    "switch.wasm",
    "node-bramble-node.wasm",
    "router.wasm",
    "node-bramble-meeting-box.wasm",
    "node-bramble-http-edge-client.wasm",
    "router-uplink.wasm",
];

/// The views, each by the id by which Bramble's screens know it: the terminal by which one sits at the box's workbench.
const VIEWS: [(&str, &str); 1] = [("workbench", "node-bramble-tty-view.wasm")];

/// The app's settings of the box's engine, and the phone's target.
struct ForThePhone;

impl wasmnet_host::HostExtension for ForThePhone {
    fn name(&self) -> &str {
        "bramble-android-engine"
    }

    fn add_to_linker(
        &self,
        _: &mut wasmtime::component::Linker<wasmnet_host::HostState>,
    ) -> wasmtime::Result<()> {
        Ok(())
    }

    fn configure_engine(&self, config: &mut Config) {
        config.native_unwind_info(false);
        config.generate_address_map(false);
        // A target Wasmtime does not know fails the engine's build, which says so.
        let _ = config.target(TARGET);
    }
}

fn main() {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    let done = match args.as_slice() {
        [components, apk] => make(components, apk),
        _ => Err("usage: bramble-android-make COMPONENTS APK".into()),
    };
    if let Err(e) = done {
        eprintln!("bramble-android-make: {e}");
        std::process::exit(1);
    }
}

fn make(components: &Path, apk: &Path) -> Result<()> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    manifest(
        &read(&here.join("AndroidManifest.xml"))?,
        &read(&here.join("permissions.txt"))?,
    )?;
    let missing: Vec<&str> = BOX
        .into_iter()
        .chain(VIEWS.map(|(_, file)| file))
        .filter(|file| !components.join(file).is_file())
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "{} has no {}: `cargo run -p xtask -- build --without-image` first",
            components.display(),
            missing.join(", ")
        )
        .into());
    }

    let host = Host::builder()
        .extension(wasmnet_disk::DiskAdapter)
        .extension(ForThePhone)
        .system_random(true)
        .build()
        .map_err(|e| format!("the box's engine: {e}"))?;
    let out = fresh("BRAMBLE_PRECOMPILED")?;
    let mut index = String::new();
    for file in BOX {
        let (bytes, hash) = taken(&components.join(file))?;
        let nameless = names::without(&bytes).ok_or_else(|| format!("{file}: not a component"))?;
        let mut code = compiled(host.engine(), file, &nameless)?;
        names::unlisted(&mut code)
            .ok_or_else(|| format!("{file}: machine code of no known form"))?;
        fs::write(out.join(format!("{file}.aarch64.cwasm")), &code)?;
        fs::write(out.join(file), &bytes)?;
        writeln!(index, "{hash} {file}")?;
    }
    fs::write(out.join("index.txt"), index)?;

    let engine = || {
        let mut config = stage::config();
        config.target(TARGET)?;
        Engine::new(&config)
    };
    let engine = engine().map_err(|e| format!("the views' engine: {e}"))?;
    let out = fresh("BRAMBLE_VIEWS")?;
    for (name, file) in VIEWS {
        let (bytes, hash) = taken(&components.join(file))?;
        let code = compiled(&engine, file, &bytes)?;
        fs::write(out.join(format!("{name}.aarch64.cwasm")), &code)?;
        fs::write(out.join(format!("{name}.sha256")), format!("{hash}\n"))?;
    }
    built(&here, apk)
}

/// Builds the app, and writes the APK and what goes beside it.
fn built(here: &Path, apk: &Path) -> Result<()> {
    let app = App::find(
        &here.join("Cargo.toml"),
        Some("bramble-android"),
        &["--locked"],
    )?;
    let (path, key, _) = key_of_this_machine()?;
    if let Ok(before) = fs::read(apk) {
        updates(&before, &key).map_err(|e| format!("{}: {e}", apk.display()))?;
    }
    let settings = Settings {
        cargo: vec!["--locked".to_owned()],
        ..Settings::default()
    };
    let made = app.build(&settings, &key)?;
    fs::write(apk, &made.apk)?;
    let hash = hex(&made.apk);
    let name = apk.file_name().unwrap_or_default().to_string_lossy();
    // As `sha256sum` writes it, and checks it.
    fs::write(with(apk, "sha256"), format!("{hash}  {name}\n"))?;
    fs::write(apk.with_extension("so"), &made.library)?;
    for (name, size) in &made.checked.entries {
        println!("{size:>10}  {name}");
    }
    println!("signed by {}", made.checked.fingerprint);
    println!(
        "  a key of this machine, {}: `oxidroid-build sign` puts another's in its place",
        path.display()
    );
    println!("{}: {} bytes, sha256:{hash}", apk.display(), made.apk.len());
    Ok(())
}

/// The manifest says this version, and asks the permissions that `list` gives a reason for, no more and no fewer.
fn manifest(manifest: &str, list: &str) -> Result<()> {
    let version = format!("android:versionName=\"{}\"", env!("CARGO_PKG_VERSION"));
    if !manifest.contains(&version) {
        return Err(format!("AndroidManifest.xml does not say {version}").into());
    }
    let asked: BTreeSet<&str> = manifest
        .split("<uses-permission android:name=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    let with_reasons: BTreeSet<&str> = list
        .lines()
        .filter_map(|line| line.split_once('#'))
        .filter(|(_, why)| !why.trim().is_empty())
        .map(|(name, _)| name.trim())
        .filter(|name| !name.is_empty())
        .collect();
    let differ: Vec<&str> = asked.symmetric_difference(&with_reasons).copied().collect();
    if differ.is_empty() {
        return Ok(());
    }
    Err(format!(
        "AndroidManifest.xml and permissions.txt differ: {}",
        differ.join(", ")
    )
    .into())
}

fn compiled(engine: &Engine, file: &str, component: &[u8]) -> Result<Vec<u8>> {
    let since = Instant::now();
    let code = engine
        .precompile_component(component)
        .map_err(|e| format!("{file}: {e:?}"))?;
    println!(
        "{file}: {} bytes, {} of machine code for {TARGET}, {} ms",
        component.len(),
        code.len(),
        since.elapsed().as_millis()
    );
    Ok(code)
}

/// The directory that `variable` names, with nothing in it.
fn fresh(variable: &str) -> Result<PathBuf> {
    let dir = env::var_os(variable).map(PathBuf::from);
    let dir = dir.ok_or_else(|| format!("{variable} names no directory"))?;
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

/// A file, and its SHA-256.
fn taken(path: &Path) -> Result<(Vec<u8>, String)> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let hash = hex(&bytes);
    Ok((bytes, hash))
}

fn read(path: &Path) -> Result<String> {
    Ok(fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?)
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

/// `path` with one ending more.
fn with(path: &Path, ending: &str) -> PathBuf {
    let mut path = path.as_os_str().to_owned();
    path.push(".");
    path.push(ending);
    path.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_permission_has_its_reason_and_the_manifest_this_version() {
        let asks = |names: &[&str]| {
            let version = env!("CARGO_PKG_VERSION");
            let all: String = names
                .iter()
                .map(|name| format!("<uses-permission android:name=\"{name}\" />"))
                .collect();
            format!("<manifest android:versionName=\"{version}\">{all}")
        };
        let list = "# All.\na.CAMERA  # a code\na.INTERNET # the relay\n";
        assert!(manifest(&asks(&["a.INTERNET", "a.CAMERA"]), list).is_ok());
        let why = |text: &str, list| manifest(text, list).unwrap_err().to_string();
        assert!(why(&asks(&["a.CAMERA"]), list).ends_with("a.INTERNET"));
        assert!(why(&asks(&["a.CAMERA"]), "a.CAMERA #\n").ends_with("a.CAMERA"));
        assert!(why("<manifest>", list).contains("versionName"));
    }

    #[test]
    fn the_apps_own_manifest_is_right() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let text = |name: &str| read(&here.join(name)).unwrap();
        manifest(&text("AndroidManifest.xml"), &text("permissions.txt")).unwrap();
    }
}
