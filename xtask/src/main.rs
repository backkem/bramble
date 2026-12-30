//! Build tasks for this workspace, run from anywhere inside it:
//!
//! ```text
//! cargo run -p xtask -- build       build wasmnet's netstack, switch and router (and any app of
//!                                   wasmnet's a workspace member asks for) from the pinned
//!                                   wasmnet checkout, build our components for wasm32-wasip2,
//!                                   compose every compositions/<node>.wac (and
//!                                   plugins/<name>/<node>.wac) into
//!                                   node-<node>.wasm with wac, and validate all of them with
//!                                   wasm-tools
//! cargo run -p xtask -- view <package>
//!                                   one view alone, the same bytes: a file to give to somebody
//! cargo run -p xtask -- program [--of <directory>] <package> <name> <file>
//!                                   a program of ours for the machine inside a workbench: AArch64 Linux, static
//! cargo run -p xtask -- wit         copy wasmnet's WIT that our components use into wit/deps
//! cargo run -p xtask -- web         build, then build wasmnet's page simulator with disks
//!                                   (`wasmnet-disk-page`, wasm32-unknown-unknown) and stage
//!                                   everything the tab needs into web/ (`web/README.md`)
//! cargo run --release -p xtask -- workbench <file.wasm> [--profile <file>]... [--pages <list> --image <image.tar>]
//!                                   [--most <pages>] [--per-module <pages>]
//!                                   after a build, the component of a device a box's owner brings,
//!                                   the code its programs run translated ahead of time
//! cargo run --release -p xtask -- pages <list> <image.tar> --profile <file>... [--most <pages>]
//!                                   a list of the code pages that ran the most, with no byte of them
//! cargo run --release -p xtask -- devenv <out.wasm> <component.wasm> <description>
//!                                   [<name>=<file>]... [--pack <name>=<image.tar>]...
//!                                   a development environment's or a workbench's one file, its image packed
//! cargo run --release -p xtask -- javascript <file.wasm>
//!                                   after a build, JavaScript's development environment (`devenvs/javascript`), one file
//! cargo run --release -p xtask -- shell <file.wasm>
//!                                   after a build, a workbench whose work is a plain shell, one file
//! cargo run -p xtask -- licences <file> brambled <target>
//!                                   the licences of what others wrote and a release's archive holds (`android`: the APK; `desktop`: the program for a computer; `page`: what the page serves)
//! ```
//!
//! `build --without-image` leaves out the root filesystem images members ask for (the
//! terminal's, and any a plug-in asks for: their programs are downloaded from outside crates.io),
//! wasmshim's providers and the compositions that need them; every other file is the same bytes.
//! A release of `brambled` is built so (decision 0066), so that it hangs on no host but crates.io
//! and GitHub.
//!
//! Everything lands in `<target>/components/`: `netstack.wasm`, `switch.wasm`, `router.wasm`,
//! and `router-uplink.wasm` (wasmnet's router composed with its uplink, from wasmnet's own
//! composition and its two parts, `uplink` and `uplink-port`, which are not published); for each
//! of our components, `<package>.wasm`; and for each composition, `node-<name>.wasm`.
//!
//! **Which components are ours** is said by their manifests, not here: a workspace member with
//! `[package.metadata.component]` is built as a component, and compositions name it by its
//! `package` (`bramble:node`). A member may also ask for apps of wasmnet's, by name, with
//! `[package.metadata.wasmnet] apps = [...]`: each is built from wasmnet's package
//! `wasmnet-<name>` and composed into wasmnet's own node of it (`compositions/<name>.wac` in its
//! tree), for tests that place them on the fabric.
//!
//! A component whose manifest says `imports = "none"` (the page's `bramble-admission` and
//! `bramble-qr-modules`, decisions 0081 and 0090) is a library that asks its host for nothing: it
//! is built for `wasm32-unknown-unknown`, where `std` imports nothing, in a cargo run of its own
//! (so the other components' features do not reach it), made a component by `wasm-tools
//! component new`, and refused if the component imports anything.
//!
//! A component whose manifest says `name = "..."` carries it in its file.
//! A component whose manifest says `view = true` is a view (decision 0098): built by itself with the
//! profile `view`, and refused if it imports what no view is given.
//!
//! **How wasmnet is found.** The root `Cargo.toml` names wasmnet's crates as git dependencies at
//! one revision. `cargo metadata` reports where cargo checked that revision out; the checkout is
//! the whole wasmnet repository, with its own `Cargo.lock` and its patched `smoltcp`. wasmnet's
//! components are built there, as wasmnet's own workspace (`--locked`, its lockfile untouched),
//! into `<target>/wasmnet/`. A local override of the dependency (a `[patch]` in an uncommitted
//! `.cargo/config.toml`) is followed the same way.
//!
//! **wasmshim** is found the same way, for the members that ask for a root filesystem image (the
//! terminal, and any a plug-in asks for): `wasmshim.rs` packs each image and builds a wasmshim
//! image provider with it, for the compositions, and `web` stages the terminal for the page to
//! fetch on demand.
//!
//! **A plug-in** (decision 0091) is kept in a folder of its own, `plugins/<name>/`, which the
//! public tree does not have: its component is a workspace member as any other, and the
//! compositions in that folder are composed with those of `compositions/`.
//!
//! **No path of this machine** is left in what is built (`paths.rs`): cargo's home, this tree, the
//! target directory and the checkouts are written under fixed names, and the build fails if a
//! component still holds one.
//!
//! **Needs** `wac` and `wasm-tools` on `PATH`, and `curl` for the image's downloads; the versions
//! are below and in `AGENTS.md`.

use std::error::Error;
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;

mod android;
mod devenv;
mod javascript;
mod licences;
mod pages;
mod paths;
mod shell;
mod wasmshim;
mod workbench;

use paths::Places;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const TARGET: &str = "wasm32-wasip2";

/// The dependency through which wasmnet is found: its checkout holds the components too. Any of
/// wasmnet's crates would do; this one is a dependency of `components/bramble-fabric`.
const WASMNET_PACKAGE: &str = "wasmnet-det-cbor";

/// A tool `build` runs, the version it was tested with, and how to install that version.
struct Tool {
    command: &'static str,
    version: &'static str,
    install: &'static str,
}

const TOOLS: [Tool; 2] = [
    Tool {
        command: "wac",
        version: "0.12.0",
        install: "cargo install --locked wac-cli@0.12.0",
    },
    Tool {
        command: "wasm-tools",
        version: "1.261.0",
        install: "cargo install --locked wasm-tools@1.261.0",
    },
];

/// One of wasmnet's components we build: its package, the stem of the artifact cargo writes,
/// and its name: `<name>.wasm` in `<target>/components/` for a device, `app:<name>` in a
/// composition for an app.
struct Theirs {
    package: String,
    artifact: String,
    name: String,
    kind: Kind,
}

/// What one of wasmnet's components is to this build.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A device: published as `<name>.wasm`, and a part of compositions as `wasmnet:<name>`.
    Device,
    /// A part of wasmnet's own images only (`wasmnet:<name>`), not published.
    Part,
    /// An app, for compositions as `app:<name>`.
    App,
}

impl Theirs {
    /// One of wasmnet's devices or parts, always built.
    fn device(kind: Kind, package: &str, artifact: &str, name: &str) -> Self {
        Theirs {
            package: package.to_owned(),
            artifact: artifact.to_owned(),
            name: name.to_owned(),
            kind,
        }
    }

    /// One of wasmnet's apps, by its name (`http-server`): package `wasmnet-http-server`,
    /// artifact `http_server`.
    fn app(name: &str) -> Self {
        Theirs {
            package: format!("wasmnet-{name}"),
            artifact: name.replace('-', "_"),
            name: name.to_owned(),
            kind: Kind::App,
        }
    }
}

/// wasmnet's devices every box and the tab need: the netstack (in every composition), the LAN
/// switch, and a box's router on the app network (decision 0015); and the two parts of the
/// router with a way out to the host's sockets (decision 0067, section 12.2a).
fn wasmnet_devices() -> [Theirs; 5] {
    [
        Theirs::device(Kind::Device, "wasmnet-netstack", "netstack", "netstack"),
        Theirs::device(Kind::Device, "wasmnet-switch", "switch", "switch"),
        Theirs::device(Kind::Device, "wasmnet-router", "router", "router"),
        Theirs::device(Kind::Part, "wasmnet-uplink", "uplink", "uplink"),
        Theirs::device(
            Kind::Part,
            "wasmnet-uplink-port",
            "uplink_port",
            "uplink-port",
        ),
    ]
}

/// wasmnet's own images composed from its parts, read from its checkout
/// (`compositions/<name>.wac`) and published as `<name>.wasm`: the router with its uplink, the
/// box's router on a host that gives the box a way out (`brambled --way-out`).
const WASMNET_IMAGES: [&str; 1] = ["router-uplink"];

/// One of our components, from its manifest: its package, the stem of the cdylib cargo writes,
/// and its package name in a composition (`<namespace>:<name>`). Published in
/// `<target>/components/` as `<package>.wasm`.
struct Ours {
    package: String,
    artifact: String,
    wac: (String, String),
    /// `imports = "none"`: a library that imports nothing, built for [`LIBRARY_TARGET`].
    imports_nothing: bool,
    /// `view = true`: a view (decision 0098), built with [`VIEW_PROFILE`].
    view: bool,
    /// `name`: what it is called where a person sees it, put into its file (a view that is added to a page or a phone).
    name: Option<String>,
}

/// The target of a component that imports nothing: no WASI, so `std` asks the host for nothing.
const LIBRARY_TARGET: &str = "wasm32-unknown-unknown";

/// The profile of a view (root `Cargo.toml`): small, since a page fetches it when somebody opens it.
const VIEW_PROFILE: &str = "view";

/// The WIT we copy from wasmnet: our directory, and the directory in wasmnet's tree.
const WIT_COPIES: [(&str, &str); 7] = [
    ("wit/deps/clocks", "wit/deps/clocks"),
    ("wit/deps/sockets", "wit/deps/sockets"),
    ("wit/deps/config", "wit/deps/config"),
    ("wit/deps/sockets-ext", "wit/sockets-ext"),
    // What `components/bramble-fabric` calls to program a box's router (decision 0015).
    ("wit/deps/infra", "wit/infra"),
    // What `components/bramble-disk` calls to serve the node's disks (decision 0020).
    ("wit/deps/keyvalue", "wit/deps/keyvalue"),
    ("wit/deps/keyvalue-ext", "wit/keyvalue-ext"),
];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["build"] => build(Image::Packed).map(|_| ()),
        ["build", "--without-image"] => build(Image::LeftOut).map(|_| ()),
        ["wit"] => wit(),
        ["web"] => web(),
        ["view", package] => view(package),
        ["program", "--of", other, package, name, to] => {
            program(Some(Path::new(other)), package, name, Path::new(to))
        }
        ["program", package, name, to] => program(None, package, name, Path::new(to)),
        ["pages", rest @ ..] => pages::make(rest),
        ["workbench", rest @ ..] => workbench::make(rest),
        ["devenv", rest @ ..] => devenv::make(rest),
        ["javascript", to] => javascript::make(Path::new(to)),
        ["android", to] => android::make(to),
        ["licences", rest @ ..] => licences::make(rest),
        ["shell", to] => shell::make(Path::new(to)),
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask: error: {e}");
            ExitCode::FAILURE
        }
    }
}

const USAGE: &str = "usage: cargo run -p xtask -- build [--without-image] | view <package> | program | wit | web | workbench | pages | devenv | javascript | shell | android | licences
  build      build wasmnet's netstack, switch and router and our components, compose and validate them
             (--without-image: no root filesystem image, so nothing downloaded but crates, and no
             composition that needs one: what a release of brambled holds, decision 0066)
  view       build one view alone, with no path of this machine in it, into target/components/
  program    [--of <directory>] <package> <name> <file>: a program of a member, or of the workspace in that directory, for the machine inside a workbench, a static AArch64 Linux
             (wants `rustup target add aarch64-unknown-linux-musl`), with no path of this machine in it
  wit        copy the wasmnet WIT our components use into wit/deps
  web        build, then stage the tab's inputs in web/ (the page itself needs Node 24)
  workbench  after build: <file.wasm> [--profile <file>]... [--pages <list> --image <image.tar>] [--most <pages>] [--per-module <pages>]: the component
             of a device a box's owner brings, with the code the profiles show translated ahead of time (0096),
             in modules of so many pages if that is said (0119)
  pages      <list> <image.tar> --profile <file>... [--most <pages>]: a list of the code pages that ran the most, with no byte
             of them, which `workbench` takes with the image
  devenv     <out.wasm> <component.wasm> <description> [<name>=<file>]... [--pack <name>=<image.tar>]...:
             a development environment's one file (0117), or a workbench's (0119)
  javascript <file.wasm>: after build, JavaScript's development environment, one file for a box with a workbench (0117; `devenvs/javascript`;
             wants the target `program` does)
  shell      <file.wasm>: after build, a workbench whose work is a plain shell, one file for `brambled --workbench` (0096; the same target)
  android    <file.apk>: after build, Bramble's app for an Android phone, signed with a key of this machine (0114; `app/android`)
             ready: what cargo wants there before it builds, and no more
  licences   <file> brambled <target> | <file> kit | <file> android | <file> desktop | <file> page | <file> of <workspace> <target> <package>...: the licences of all that others wrote and that a release's archive,
             the app kit, the app's APK, its program for a computer or the page holds: one file that goes with it";

/// What `cargo metadata` says about this workspace and the wasmnet checkout.
/// Where wasmnet's own crates are built: a directory per wasmnet source. In one shared directory
/// cargo was seen to take the page simulator built from one source as fresh for another (after a
/// local override was removed), and the page then ran the wrong simulator without a word.
fn wasmnet_target(ws: &Workspace) -> PathBuf {
    let commit: String = match ws.wasmnet_source.rsplit_once('#') {
        Some((_, commit)) => commit
            .chars()
            .filter(char::is_ascii_hexdigit)
            .take(12)
            .collect(),
        None => String::new(),
    };
    if commit.is_empty() {
        ws.target.join("wasmnet-local")
    } else {
        ws.target.join(format!("wasmnet-{commit}"))
    }
}

struct Workspace {
    root: PathBuf,
    target: PathBuf,
    /// The root of the wasmnet repository cargo checked out (or the local override).
    wasmnet: PathBuf,
    /// Where it came from: `git+https://...?rev=...#<commit>`, or a local path.
    wasmnet_source: String,
    /// Our components: the workspace members with `[package.metadata.component]`, by package.
    ours: Vec<Ours>,
    /// The root filesystem images workspace members ask for, and where wasmshim is.
    images: Vec<wasmshim::Image>,
    /// The apps of wasmnet's that workspace members ask for, by name, sorted.
    wasmnet_apps: Vec<String>,
}

impl Workspace {
    fn components(&self) -> PathBuf {
        self.target.join("components")
    }

    /// The machine's places a build of this workspace must not leave in what it builds.
    fn places(&self) -> Places {
        let wasmshim = self.images.first().map(|image| image.wasmshim.as_path());
        Places::new(&self.root, &self.target, &self.wasmnet, wasmshim)
    }
}

/// Runs `cargo metadata` and finds the wasmnet checkout and our components in it.
fn workspace() -> Result<Workspace> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new(cargo())
        .current_dir(here)
        .args(["metadata", "--format-version", "1"])
        .output()
        .map_err(|e| format!("cannot run `cargo metadata`: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "`cargo metadata` failed (it fetches the wasmnet git dependency on first use, so \
             it needs the network once):\n{}",
            String::from_utf8_lossy(&out.stderr).trim()
        )
        .into());
    }
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("cannot read `cargo metadata` output: {e}"))?;
    let path = |key: &str| {
        meta[key]
            .as_str()
            .map(PathBuf::from)
            .ok_or_else(|| format!("`cargo metadata` has no `{key}`"))
    };
    let root = path("workspace_root")?;
    let target = path("target_directory")?;
    let packages = meta["packages"].as_array().map_or(&[][..], Vec::as_slice);
    let package = packages
        .iter()
        .find(|p| p["name"] == WASMNET_PACKAGE)
        .ok_or_else(|| {
            format!(
                "`cargo metadata` lists no `{WASMNET_PACKAGE}`: the workspace should depend on \
                 it (root Cargo.toml, \"Components and hosts\")"
            )
        })?;
    let manifest = package["manifest_path"]
        .as_str()
        .ok_or_else(|| format!("`cargo metadata`: {WASMNET_PACKAGE} has no manifest_path"))?;
    let wasmnet_source = package["source"]
        .as_str()
        .map_or_else(|| format!("local path {manifest}"), str::to_owned);
    let wasmnet = workspace_root_of(Path::new(manifest))?;

    let members: Vec<&str> = meta["workspace_members"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect();
    let mut ours = Vec::new();
    let mut wasmnet_apps = Vec::new();
    for p in packages
        .iter()
        .filter(|p| p["id"].as_str().is_some_and(|id| members.contains(&id)))
    {
        let name = p["name"].as_str().unwrap_or_default();
        if let Some(wac) = p["metadata"]["component"]["package"].as_str() {
            let (namespace, wac_name) = wac.split_once(':').ok_or_else(|| {
                format!("{name}: [package.metadata.component] package `{wac}` is not `<namespace>:<name>`")
            })?;
            let artifact = p["targets"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|t| {
                    t["kind"]
                        .as_array()
                        .is_some_and(|k| k.iter().any(|k| k == "cdylib"))
                })
                .and_then(|t| t["name"].as_str())
                .ok_or_else(|| format!("{name}: a component, but its lib is not a cdylib"))?;
            let imports_nothing = match p["metadata"]["component"]["imports"].as_str() {
                None => false,
                Some("none") => true,
                Some(other) => {
                    return Err(format!(
                        "{name}: [package.metadata.component] imports `{other}`: the one value is `none`"
                    )
                    .into());
                }
            };
            ours.push(Ours {
                package: name.to_owned(),
                artifact: artifact.to_owned(),
                wac: (namespace.to_owned(), wac_name.to_owned()),
                imports_nothing,
                view: p["metadata"]["component"]["view"] == true,
                name: p["metadata"]["component"]["name"]
                    .as_str()
                    .map(str::to_owned),
            });
        }
        for app in p["metadata"]["wasmnet"]["apps"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let app = app.as_str().ok_or_else(|| {
                format!("{name}: [package.metadata.wasmnet] apps lists something not a name")
            })?;
            wasmnet_apps.push(app.to_owned());
        }
    }
    let images = wasmshim::images(&meta)?;
    ours.sort_by(|a, b| a.package.cmp(&b.package));
    wasmnet_apps.sort();
    wasmnet_apps.dedup();
    Ok(Workspace {
        root,
        target,
        wasmnet,
        wasmnet_source,
        ours,
        wasmnet_apps,
        images,
    })
}

/// The nearest directory above `manifest` whose `Cargo.toml` declares a `[workspace]`.
fn workspace_root_of(manifest: &Path) -> Result<PathBuf> {
    let mut dir = manifest.parent();
    while let Some(d) = dir {
        let toml = d.join("Cargo.toml");
        if toml.is_file()
            && fs::read_to_string(&toml)?
                .lines()
                .any(|l| l.trim() == "[workspace]")
        {
            if !d.join("Cargo.lock").is_file() {
                return Err(format!(
                    "the wasmnet workspace at {} has no Cargo.lock; its components are built \
                     with wasmnet's own lockfile",
                    d.display()
                )
                .into());
            }
            return Ok(d.to_path_buf());
        }
        dir = d.parent();
    }
    Err(format!("no wasmnet workspace above {}", manifest.display()).into())
}

fn cargo() -> std::ffi::OsString {
    std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into())
}

/// Runs `cmd`, showing its output; fails with `what` if it fails.
fn run(cmd: &mut Command, what: &str) -> Result<()> {
    let status = cmd
        .status()
        .map_err(|e| format!("{what}: cannot start {:?}: {e}", cmd.get_program()))?;
    if !status.success() {
        return Err(format!("{what} failed ({status}); its output is above").into());
    }
    Ok(())
}

/// One numbered step, timed.
struct Steps {
    total: usize,
    done: usize,
    started: Instant,
}

impl Steps {
    fn new(total: usize) -> Self {
        Steps {
            total,
            done: 0,
            started: Instant::now(),
        }
    }

    fn step(&mut self, what: &str) {
        self.done += 1;
        println!(
            "[{}/{}] {what} ({:.1} s)",
            self.done,
            self.total,
            self.started.elapsed().as_secs_f64()
        );
    }
}

/// Checks that every tool is on `PATH`, and says how to install it if not.
fn check_tools() -> Result<Vec<String>> {
    let mut found = Vec::new();
    for tool in &TOOLS {
        let out = Command::new(tool.command).arg("--version").output();
        let version = match out {
            Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).into_owned(),
            Ok(_) | Err(_) => {
                return Err(format!(
                    "`{}` is not on PATH (or does not run). Install it:\n    {}",
                    tool.command, tool.install
                )
                .into());
            }
        };
        let words: Vec<&str> = version.split_whitespace().collect();
        if !words.contains(&tool.version) {
            println!(
                "      warning: {} is `{}`; this workspace is tested with {} ({})",
                tool.command,
                version.trim(),
                tool.version,
                tool.install
            );
        }
        found.push(format!("{} {}", tool.command, tool.version));
    }
    Ok(found)
}

/// Whether `build` packs the root filesystem images members ask for (the terminal's, and a
/// plug-in's).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Image {
    /// Packed (its programs downloaded once, checked by SHA-256), its provider built, and every
    /// composition made.
    Packed,
    /// Left out (`--without-image`): nothing is downloaded but crates, and a composition that
    /// instantiates the image's provider is not made. A release of `brambled` needs none of them
    /// (decision 0066); every other file is the same bytes as a full build's.
    LeftOut,
}

/// The compositions (`*.wac`) in `dir`.
fn compositions(dir: &Path) -> Result<Vec<PathBuf>> {
    Ok(fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension() == Some(OsStr::new("wac")))
        .collect())
}

fn build(image: Image) -> Result<Workspace> {
    let mut steps = Steps::new(8);
    println!("xtask build: components for {TARGET}");

    let tools = check_tools()?;
    steps.step(&format!("tools: {}", tools.join(", ")));

    let ws = workspace()?;
    steps.step(&format!(
        "wasmnet: {}\n      checkout: {}",
        ws.wasmnet_source,
        ws.wasmnet.display()
    ));

    check_wit(&ws)?;
    steps.step("WIT: the copies in wit/deps match wasmnet's");

    // wasmnet's components, inside wasmnet's own workspace: its `[patch.crates-io]` (smoltcp)
    // and its lockfile apply only there.
    let theirs: Vec<Theirs> = wasmnet_devices()
        .into_iter()
        .chain(ws.wasmnet_apps.iter().map(|name| Theirs::app(name)))
        .collect();
    let wasmnet_target = wasmnet_target(&ws);
    let mut cmd = Command::new(cargo());
    cmd.current_dir(&ws.wasmnet)
        .env_remove("CARGO_TARGET_DIR")
        .args(["build", "--release", "--locked", "--target", TARGET])
        .arg("--target-dir")
        .arg(&wasmnet_target);
    for theirs in &theirs {
        cmd.args(["-p", &theirs.package]);
    }
    println!(
        "      building wasmnet's {} in its checkout (the first build takes a few minutes)",
        theirs
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let places = ws.places();
    run(places.name(&mut cmd), "building wasmnet's components")?;
    let wasmnet_out = wasmnet_target.join(TARGET).join("release");
    steps.step("wasmnet components built");

    let mut cmd = Command::new(cargo());
    cmd.current_dir(&ws.root)
        .args(["build", "--release", "--target", TARGET]);
    for ours in ws.ours.iter().filter(|o| !o.imports_nothing && !o.view) {
        cmd.args(["-p", &ours.package]);
    }
    run(places.name(&mut cmd), "building our components")?;
    let our_out = ws.target.join(TARGET).join("release");
    let library_out = ws.target.join(LIBRARY_TARGET).join("release");
    let view_out = ws.target.join(TARGET).join(VIEW_PROFILE);
    views(&ws)?;
    for ours in ws.ours.iter().filter(|o| o.imports_nothing) {
        library(&ws, ours, &library_out)?;
    }
    steps.step(&format!(
        "our components built: {}",
        ws.ours
            .iter()
            .map(|o| o.package.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    ));

    // Stage everything: the published files, and wac's `--deps-dir` layout
    // (`<namespace>/<name>.wasm` for package `<namespace>:<name>`).
    let components = ws.components();
    let deps = ws.target.join("wac-deps");
    for dir in [&components, &deps] {
        if dir.exists() {
            fs::remove_dir_all(dir)?;
        }
        fs::create_dir_all(dir)?;
    }
    let mut built = Vec::new();
    for theirs in &theirs {
        let from = wasmnet_out.join(format!("{}.wasm", theirs.artifact));
        // Apps go into compositions only; devices and parts are `wasmnet:<name>` in them.
        let namespace = if theirs.kind == Kind::App {
            "app"
        } else {
            "wasmnet"
        };
        fs::create_dir_all(deps.join(namespace))?;
        copy(
            &from,
            &deps.join(namespace).join(format!("{}.wasm", theirs.name)),
        )?;
        if theirs.kind == Kind::Device {
            let to = components.join(format!("{}.wasm", theirs.name));
            copy(&from, &to)?;
            built.push(to);
        }
    }
    // wasmnet's own images, from its compositions as they are in its checkout.
    for image in WASMNET_IMAGES {
        let to = components.join(format!("{image}.wasm"));
        run(
            Command::new("wac")
                .arg("compose")
                .arg(ws.wasmnet.join("compositions").join(format!("{image}.wac")))
                .arg("--deps-dir")
                .arg(&deps)
                .arg("-o")
                .arg(&to),
            &format!("composing wasmnet's compositions/{image}.wac"),
        )?;
        built.push(to);
    }
    for ours in &ws.ours {
        let from = if ours.imports_nothing {
            library_out.join(format!("{}.component.wasm", ours.artifact))
        } else if ours.view {
            view_out.join(format!("{}.wasm", ours.artifact))
        } else {
            our_out.join(format!("{}.wasm", ours.artifact))
        };
        let to = components.join(format!("{}.wasm", ours.package));
        named(ours, &from, &to)?;
        let (namespace, name) = &ours.wac;
        fs::create_dir_all(deps.join(namespace))?;
        copy(&from, &deps.join(namespace).join(format!("{name}.wasm")))?;
        built.push(to);
    }
    let mut wacs = compositions(&ws.root.join("compositions"))?;
    // A plug-in's compositions are in its own folder (decision 0091), if this tree has any.
    if let Ok(plugins) = fs::read_dir(ws.root.join("plugins")) {
        for plugin in plugins.flatten() {
            wacs.extend(compositions(&plugin.path())?);
        }
    }
    wacs.sort();
    if image == Image::Packed {
        wasmshim_image(&ws, &deps, &mut steps)?;
    } else {
        // The compositions that instantiate an image's provider cannot be made without it.
        let provider = format!("new {}:", wasmshim::PROVIDER_NAMESPACE);
        let mut left = Vec::new();
        for wac in std::mem::take(&mut wacs) {
            if fs::read_to_string(&wac)?.contains(&provider) {
                left.push(wac.file_name().map(|n| n.to_string_lossy().into_owned()));
            } else {
                wacs.push(wac);
            }
        }
        let left: Vec<String> = left.into_iter().flatten().collect();
        steps.step(&format!(
            "no root filesystem image (--without-image): nothing downloaded; left out: {}",
            if left.is_empty() {
                "nothing".to_owned()
            } else {
                left.join(", ")
            }
        ));
    }
    // wasmnet's own nodes of the apps asked for, read from its checkout as they are.
    wacs.extend(
        ws.wasmnet_apps
            .iter()
            .map(|name| ws.wasmnet.join("compositions").join(format!("{name}.wac"))),
    );
    for wac in &wacs {
        let stem = wac
            .file_stem()
            .and_then(OsStr::to_str)
            .ok_or_else(|| format!("{}: not a UTF-8 name", wac.display()))?;
        let node = components.join(format!("node-{stem}.wasm"));
        run(
            Command::new("wac")
                .arg("compose")
                .arg(wac)
                .arg("--deps-dir")
                .arg(&deps)
                .arg("-o")
                .arg(&node),
            &format!("composing compositions/{stem}.wac"),
        )?;
        built.push(node);
    }
    steps.step(&format!("composed {} node(s) with wac", wacs.len()));

    let mut invalid = String::new();
    for path in &built {
        let out = Command::new("wasm-tools")
            .arg("validate")
            .arg(path)
            .output()?;
        if !out.status.success() {
            let _ = writeln!(
                invalid,
                "  {}: {}",
                path.display(),
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
    }
    if !invalid.is_empty() {
        return Err(format!("`wasm-tools validate` rejected:\n{invalid}").into());
    }
    places.check(&built)?;
    steps.step(&format!(
        "validated {} component(s) with wasm-tools; no path of this machine in them",
        built.len()
    ));

    println!("xtask build: done; in {}:", components.display());
    for path in &built {
        let bytes = fs::metadata(path)?.len();
        let name = path.file_name().and_then(OsStr::to_str).unwrap_or_default();
        println!("  {name:<28} {:>9} bytes", bytes);
    }
    Ok(ws)
}

/// The components the tab fetches only when a visitor asks for them, by the page's key, and
/// their file in `<target>/components/`: the terminal (decision 0039), and the two devices a tab's
/// node that meets starts through its fabric once the tab expands (decision 0067, section 13.4):
/// its meeting device, whose peers the page serves, and its HTTP edge device, whose `fetch` and
/// WebSocket the page serves.
const WEB_ON_DEMAND: [(&str, &str); 3] = [
    ("bramble-terminal", "node-bramble-terminal.wasm"),
    ("bramble-meeting", "node-bramble-meeting.wasm"),
    ("bramble-http-edge-page", "node-bramble-http-edge-page.wasm"),
];

/// Stages [`WEB_ON_DEMAND`] in `<inputs>/on-demand/`, stripped, with their import names.
fn web_on_demand(ws: &Workspace, inputs: &Path) -> Result<()> {
    let mut files = serde_json::Map::new();
    for (key, file) in WEB_ON_DEMAND {
        let wac = file
            .strip_prefix("node-")
            .and_then(|f| f.strip_suffix(".wasm"))
            .map(|name| ws.root.join("compositions").join(format!("{name}.wac")))
            .filter(|p| p.is_file());
        let bytes =
            wasmshim::stage_on_demand(&ws.components().join(file), inputs, key, wac.as_deref())?;
        files.insert(key.to_owned(), serde_json::Value::from(file));
        println!("xtask web: {key} staged on demand, stripped: {bytes} bytes");
    }
    // Each on-demand key's file name, and the wasmshim commit it was built from.
    let wasmshim = ws
        .images
        .first()
        .map(|i| wasmshim::public_commit(&i.source))
        .unwrap_or_default();
    let stage = serde_json::json!({ "files": files, "wasmshim": wasmshim });
    fs::write(
        inputs.join("on-demand").join("stage.json"),
        format!("{}\n", serde_json::to_string_pretty(&stage)?),
    )?;
    Ok(())
}

/// The views the page has a tab for, by the page's name for each, and their package (decision 0098).
const WEB_VIEWS: [(&str, &str); 2] = [
    ("thicket", "bramble-app-thicket"),
    ("fireflies", "bramble-app-fireflies"),
];

/// The views the checks take, `inputs/test/<package>.wasm`: in no page.
const WEB_TEST_VIEWS: [&str; 2] = ["bramble-screen-probe", "bramble-app-try-it"];

/// Stages [`WEB_VIEWS`] in `<inputs>/views/`, and [`WEB_TEST_VIEWS`] for the checks.
fn web_views(ws: &Workspace, inputs: &Path) -> Result<()> {
    for (dir, name, package) in WEB_VIEWS
        .iter()
        .map(|(name, package)| ("views", *name, *package))
        .chain(WEB_TEST_VIEWS.map(|package| ("test", package, package)))
    {
        let dir = inputs.join(dir);
        fs::create_dir_all(&dir)?;
        copy(
            &ws.components().join(format!("{package}.wasm")),
            &dir.join(format!("{name}.wasm")),
        )?;
    }
    Ok(())
}

/// The images members ask for and wasmshim's provider with each, into wac's `deps` (one step).
fn wasmshim_image(ws: &Workspace, deps: &Path, steps: &mut Steps) -> Result<()> {
    if ws.images.is_empty() {
        steps.step("no wasmshim image asked for");
        return Ok(());
    }
    let mut said = Vec::new();
    for image in &ws.images {
        println!(
            "      wasmshim: {}, the image of {} (downloads once)",
            image.source, image.package
        );
        let (tar, bytes) = wasmshim::provide(image, &ws.target, deps, &ws.places())?;
        said.push(format!("{} ({bytes} bytes)", tar.display()));
    }
    steps.step(&format!(
        "wasmshim's image providers built, with {}",
        said.join(", ")
    ));
    Ok(())
}

/// Builds `ours`, a component that imports nothing, in a cargo run of its own for
/// [`LIBRARY_TARGET`]; makes it a component (`<artifact>.component.wasm` in `out`); and refuses it
/// if it imports anything.
fn library(ws: &Workspace, ours: &Ours, out: &Path) -> Result<()> {
    run(
        ws.places()
            .name(Command::new(cargo()).current_dir(&ws.root).args([
                "build",
                "--release",
                "--target",
                LIBRARY_TARGET,
                "-p",
                &ours.package,
            ])),
        &format!("building {} for {LIBRARY_TARGET}", ours.package),
    )?;
    let core = out.join(format!("{}.wasm", ours.artifact));
    let component = out.join(format!("{}.component.wasm", ours.artifact));
    run(
        Command::new("wasm-tools")
            .args(["component", "new"])
            .arg(&core)
            .arg("-o")
            .arg(&component),
        &format!("making {} a component", ours.package),
    )?;
    let imports = imports(&component)?;
    if !imports.is_empty() {
        return Err(format!(
            "{}: its manifest says it imports nothing, and it imports: {}",
            ours.package,
            imports.join(", ")
        )
        .into());
    }
    Ok(())
}

/// What a view may import (decision 0098): the GPU, its screen, the small store of its own (decision
/// 0107), text, sound and the microphone (decision 0112), the program of a terminal (decision 0116), and WASI's clocks,
/// randomness and standard streams, which `std` brings. No socket, no disk, no fabric.
const VIEW_IMPORTS: [&str; 11] = [
    "bramble:screen/",
    "bramble:text/",
    "bramble:speaker/",
    "bramble:microphone/",
    "bramble:tty/",
    "wasi:keyvalue/store@",
    "wasi:webgpu/",
    "wasi:cli/",
    "wasi:clocks/",
    "wasi:io/",
    "wasi:random/",
];

/// Copies what was built of `ours` to `to`, with the name its manifest gives it.
fn named(ours: &Ours, from: &Path, to: &Path) -> Result<()> {
    match &ours.name {
        Some(name) => run(
            Command::new("wasm-tools")
                .args(["metadata", "add", "--name", name])
                .arg(from)
                .arg("-o")
                .arg(to),
            &format!("naming {}", ours.package),
        ),
        None => copy(from, to),
    }
}

/// `view <package>`: one view alone, the bytes that `build` makes of it, in `<target>/components/`.
fn view(package: &str) -> Result<()> {
    let ws = workspace()?;
    let ours = ws
        .ours
        .iter()
        .find(|ours| ours.view && ours.package == package);
    let ours = ours.ok_or_else(|| format!("{package} is no view of this workspace"))?;
    let built = build_view(&ws, ours)?;
    fs::create_dir_all(ws.components())?;
    let to = ws.components().join(format!("{package}.wasm"));
    named(ours, &built, &to)?;
    ws.places().check(std::slice::from_ref(&to))?;
    let bytes = fs::metadata(&to)?.len();
    println!(
        "xtask view: {}: {bytes} bytes; no path of this machine in it",
        to.display()
    );
    Ok(())
}

/// The machine inside a workbench: an AArch64 Linux, and no C library beside what the program brings.
const INSIDE: &str = "aarch64-unknown-linux-musl";

/// `program <package> <name> <file>`: the program `name` of a member for the machine inside a workbench (decision 0096), as
/// `file`; with `--of`, of the workspace in a directory of this tree's that has one of its own. A page of its code is interpreted there or translated ahead of time, so it is built small, as a view is.
fn program(of: Option<&Path>, package: &str, name: &str, to: &Path) -> Result<()> {
    let ws = workspace()?;
    let mut cmd = Command::new(cargo());
    // The toolchain's own linker: no compiler for another machine is asked for.
    cmd.current_dir(of.unwrap_or(&ws.root))
        .env("CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER", "rust-lld")
        .args(["build", "--profile", VIEW_PROFILE, "--target", INSIDE])
        .args(["-p", package, "--bin", name, "--target-dir"])
        .arg(&ws.target);
    let what = format!("building {name} for the machine inside a workbench");
    run(ws.places().name(&mut cmd), &what)?;
    let built = ws.target.join(INSIDE).join(VIEW_PROFILE).join(name);
    ws.places().check(std::slice::from_ref(&built))?;
    copy(&built, to)?;
    let bytes = fs::metadata(to)?.len();
    println!("xtask program: {}: {bytes} bytes", to.display());
    Ok(())
}

/// Builds each view in a cargo run of its own (their profile is theirs, and no other component's features
/// reach one: a view is the same bytes whatever is built beside it), and refuses one that imports more than a view may.
fn views(ws: &Workspace) -> Result<()> {
    ws.ours
        .iter()
        .filter(|ours| ours.view)
        .try_for_each(|view| build_view(ws, view).map(|_| ()))
}

/// Builds one view. Where it is.
fn build_view(ws: &Workspace, view: &Ours) -> Result<PathBuf> {
    let mut cmd = Command::new(cargo());
    cmd.current_dir(&ws.root)
        .args(["build", "--profile", VIEW_PROFILE, "--target", TARGET])
        .args(["-p", &view.package]);
    run(
        ws.places().name(&mut cmd),
        &format!("building the view {}", view.package),
    )?;
    let built = ws
        .target
        .join(TARGET)
        .join(VIEW_PROFILE)
        .join(format!("{}.wasm", view.artifact));
    let more: Vec<String> = imports(&built)?
        .into_iter()
        .filter(|i| !VIEW_IMPORTS.iter().any(|may| i.starts_with(may)))
        .collect();
    if !more.is_empty() {
        return Err(format!(
            "{}: a view that imports what no view is given: {}",
            view.package,
            more.join(", ")
        )
        .into());
    }
    Ok(built)
}

/// The names of the interfaces the component at `path` imports.
fn imports(path: &Path) -> Result<Vec<String>> {
    let wit = Command::new("wasm-tools")
        .args(["component", "wit"])
        .arg(path)
        .output()?;
    if !wit.status.success() {
        return Err(format!("wasm-tools component wit {} failed", path.display()).into());
    }
    Ok(String::from_utf8_lossy(&wit.stdout)
        .lines()
        .filter_map(|l| l.trim().strip_prefix("import "))
        .map(|l| l.trim_end_matches(';').to_owned())
        .collect())
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    fs::copy(from, to)
        .map(|_| ())
        .map_err(|e| format!("copying {} to {}: {e}", from.display(), to.display()).into())
}

/// The page's library components, each `<package>.wasm` in `<target>/components/`, staged as
/// `inputs/<dir>/<package>.wasm`: the admission component (decision 0081, "The page") and the QR
/// code's (decision 0090). Each imports nothing; the page's main thread instantiates it.
const LIBRARIES: [(&str, &str); 2] = [
    ("bramble-admission", "admission"),
    ("bramble-qr-modules", "qr"),
];

/// The components the tab runs, by the key the page names them with, and their file in
/// `<target>/components/`. The keys `router`, `bramble-app-noticeboard` and `bramble-front` are
/// also what a box's fabric asks the network to create devices from (its catalog): the routers,
/// the noticeboard's replicas (decision 0028) and each site's front (decision 0030). The page
/// runs the noticeboard and not Pages (decision 0032).
const WEB_COMPONENTS: [(&str, &str); 6] = [
    ("switch", "switch.wasm"),
    ("router", "router.wasm"),
    ("bramble-node", "node-bramble-node.wasm"),
    ("bramble-client", "node-bramble-client.wasm"),
    (
        "bramble-app-noticeboard",
        "node-bramble-app-noticeboard.wasm",
    ),
    ("bramble-front", "node-bramble-front.wasm"),
];

/// The tab's inputs (decision 0024): the components as `build` makes them, wasmnet's page
/// simulator with its disks installed, and wasmnet's browser binding and host kit, all from the
/// pinned wasmnet checkout. Staged into `web/` (ignored paths); the page is then built and
/// tested with Node 24 (`web/README.md`).
fn web() -> Result<()> {
    let ws = build(Image::Packed)?;
    let web = ws.root.join("web");
    println!("xtask web: wasmnet's page simulator with disks (wasm32-unknown-unknown)");
    let wasmnet_target = wasmnet_target(&ws);
    run(
        ws.places().name(
            Command::new(cargo())
                .current_dir(&ws.wasmnet)
                .env_remove("CARGO_TARGET_DIR")
                .args(["build", "--release", "--locked", "--target"])
                .arg("wasm32-unknown-unknown")
                .args(["-p", "wasmnet-disk-page", "--target-dir"])
                .arg(&wasmnet_target),
        ),
        "building wasmnet-disk-page",
    )?;
    let simulator = wasmnet_target
        .join("wasm32-unknown-unknown")
        .join("release")
        .join("wasmnet_disk_page.wasm");
    ws.places().check(std::slice::from_ref(&simulator))?;

    let inputs = web.join("inputs");
    if inputs.exists() {
        fs::remove_dir_all(&inputs)?;
    }
    fs::create_dir_all(inputs.join("components"))?;
    fs::create_dir_all(inputs.join("wit"))?;
    fs::create_dir_all(inputs.join("compositions"))?;
    copy(&simulator, &inputs.join("simulator.wasm"))?;
    let mut imports = String::from("{\n");
    let mut files = serde_json::Map::new();
    for (n, (key, file)) in WEB_COMPONENTS.iter().enumerate() {
        let from = ws.components().join(file);
        copy(
            &from,
            &inputs.join("components").join(format!("{key}.wasm")),
        )?;
        files.insert((*key).to_owned(), serde_json::Value::from(*file));
        // The composition it was made from, as `build` composed it (decision 0038: the machine
        // room says what is plugged into what from it).
        if let Some(name) = file
            .strip_prefix("node-")
            .and_then(|f| f.strip_suffix(".wasm"))
        {
            let wac = ws.root.join("compositions").join(format!("{name}.wac"));
            if wac.is_file() {
                copy(
                    &wac,
                    &inputs.join("compositions").join(format!("{key}.wac")),
                )?;
            }
        }
        // Its import names, so the simulator checks the `wasmnet:infra` grant before the page
        // instantiates it, as natively.
        let out = Command::new("wasm-tools")
            .args(["component", "wit"])
            .arg(&from)
            .output()?;
        if !out.status.success() {
            return Err(format!("wasm-tools component wit {file} failed").into());
        }
        let wit = String::from_utf8_lossy(&out.stdout);
        // Its interface as built, for the machine room's Components (decision 0038).
        fs::write(
            inputs.join("wit").join(format!("{key}.wit")),
            wit.as_bytes(),
        )?;
        let names: Vec<String> = wit
            .lines()
            .filter_map(|l| l.trim().strip_prefix("import ")?.strip_suffix(';'))
            .filter(|name| name.contains(':') && !name.contains(' '))
            .map(|name| format!("\"{name}\""))
            .collect();
        let comma = if n + 1 < WEB_COMPONENTS.len() {
            ","
        } else {
            ""
        };
        let _ = writeln!(imports, "  \"{key}\": [{}]{comma}", names.join(", "));
    }
    imports.push_str("}\n");
    fs::write(inputs.join("imports.json"), imports)?;
    // The file each key was staged from, and the wasmnet commit the simulator and wasmnet's
    // components come from: only a public repository's commit, never a local path.
    let commit = ws
        .wasmnet_source
        .strip_prefix("git+https://github.com/")
        .and_then(|s| s.rsplit_once('#'))
        .map(|(_, c)| c.to_owned())
        .filter(|c| c.chars().all(|ch| ch.is_ascii_hexdigit()))
        .unwrap_or_default();
    let stage = serde_json::json!({ "files": files, "wasmnet": commit });
    fs::write(
        inputs.join("stage.json"),
        format!("{}\n", serde_json::to_string_pretty(&stage)?),
    )?;
    web_on_demand(&ws, &inputs)?;
    web_views(&ws, &inputs)?;
    licences::stage(&ws, &inputs)?;
    // The page's library components: the owner key's admission component (decision 0081, "The
    // page") and the QR code's (decision 0090), instantiated by the page's main thread, never
    // handed to the run; with their interfaces, for the machine room's Components.
    for (name, dir) in LIBRARIES {
        fs::create_dir_all(inputs.join(dir))?;
        let wasm = ws.components().join(format!("{name}.wasm"));
        copy(&wasm, &inputs.join(dir).join(format!("{name}.wasm")))?;
        let out = Command::new("wasm-tools")
            .args(["component", "wit"])
            .arg(&wasm)
            .output()?;
        if !out.status.success() {
            return Err(format!("wasm-tools component wit {name}.wasm failed").into());
        }
        fs::write(inputs.join("wit").join(format!("{name}.wit")), &out.stdout)?;
    }
    // `bramble-box`'s golden vectors, which the page's box check reads (`web/test/box.mjs`,
    // decision 0057, way (a)): the page writes its boxes' config itself, and is checked against
    // the crate's description of the same box.
    let vectors = inputs.join("vectors");
    fs::create_dir_all(&vectors)?;
    let from = ws
        .root
        .join("crates")
        .join("bramble-box")
        .join("tests")
        .join("vectors");
    for entry in fs::read_dir(&from)? {
        let path = entry?.path();
        if path.extension() == Some(OsStr::new("txt")) {
            copy(&path, &vectors.join(path.file_name().unwrap_or_default()))?;
        }
    }
    // `bramble-owner`'s, which the page's owner key is checked against (`web/test/owner.mjs`,
    // decision 0064): the page makes its texts, meshes and admissions itself, with WebCrypto.
    let owner = vectors.join("owner");
    fs::create_dir_all(&owner)?;
    let from = ws
        .root
        .join("crates")
        .join("bramble-owner")
        .join("tests")
        .join("vectors");
    for entry in fs::read_dir(&from)? {
        let path = entry?.path();
        if path.extension() == Some(OsStr::new("txt")) {
            copy(&path, &owner.join(path.file_name().unwrap_or_default()))?;
        }
    }
    // `bramble-door`'s, which the page's owner lines are checked against (`web/test/door.mjs`,
    // decision 0067): a tab and a box say the same lines over the owner channel.
    let door = vectors.join("door");
    fs::create_dir_all(&door)?;
    let from = ws
        .root
        .join("crates")
        .join("bramble-door")
        .join("tests")
        .join("vectors");
    for entry in fs::read_dir(&from)? {
        let path = entry?.path();
        if path.extension() == Some(OsStr::new("txt")) {
            copy(&path, &door.join(path.file_name().unwrap_or_default()))?;
        }
    }
    // `bramble-app-thicket`'s rounds, which the page's check plays (`web/test/game.mjs`).
    let thicket = vectors.join("thicket");
    fs::create_dir_all(&thicket)?;
    copy(
        &ws.root.join("apps/thicket/tests/vectors/rounds.json"),
        &thicket.join("rounds.json"),
    )?;
    // The public README and its two installers, whose install lines the page's "Take it home"
    // offers and its check compares with (`web/test/home.mjs`, decision 0066): under `public/`
    // in this tree, at the root of the public one, which the export makes of `public/`.
    let public = inputs.join("public");
    fs::create_dir_all(&public)?;
    for file in ["README.md", "install.sh", "install.ps1"] {
        let here = ws.root.join("public").join(file);
        let from = if here.is_file() {
            here
        } else {
            ws.root.join(file)
        };
        copy(&from, &public.join(file))?;
    }

    // wasmnet's browser binding, compiled with the page's own sources (beside them: it imports
    // the kit by a path relative to itself), and its host kit.
    let binding = web.join("src");
    for file in ["network.ts", "codec.ts"] {
        copy(
            &ws.wasmnet.join("web").join("src").join(file),
            &binding.join(file),
        )?;
    }
    // The kit wasmnet vendors, and only it: a tarball of the kit left from an earlier pin goes, and
    // the one the page installs (`web/package.json`) must be the one staged. The signaller's
    // tarball beside it (decision 0060) is not wasmnet's: `web/scripts/signaller.mjs` makes it,
    // with Node, and it stays.
    let vendor = web.join("vendor");
    fs::create_dir_all(&vendor)?;
    let mut staged = Vec::new();
    for entry in fs::read_dir(ws.wasmnet.join("web").join("vendor"))? {
        let path = entry?.path();
        if path.extension() == Some(OsStr::new("tgz")) {
            let name = path.file_name().unwrap_or_default().to_owned();
            copy(&path, &vendor.join(&name))?;
            staged.push(name);
        }
    }
    for entry in fs::read_dir(&vendor)? {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default();
        let kit = name.to_str().is_some_and(|n| n.starts_with("codelib-web-"));
        if kit && path.extension() == Some(OsStr::new("tgz")) && !staged.iter().any(|s| s == name) {
            fs::remove_file(&path)?;
        }
    }
    let package = fs::read_to_string(web.join("package.json"))?;
    let installs = |name: &OsStr| {
        name.to_str()
            .is_some_and(|n| package.contains(&format!("\"file:vendor/{n}\"")))
    };
    if !staged.iter().any(|n| installs(n)) {
        return Err(format!(
            "web/package.json installs no tarball wasmnet vendors (staged: {}): name the one staged, and its integrity in web/pnpm-lock.yaml",
            staged
                .iter()
                .map(|n| n.to_string_lossy())
                .collect::<Vec<_>>()
                .join(", ")
        )
        .into());
    }
    println!(
        "xtask web: staged in {}\n  next, with Node 24, pnpm and a Chromium: cd web && pnpm install --frozen-lockfile && pnpm run build && pnpm test",
        web.display()
    );
    Ok(())
}

/// The `.wit` files directly in `dir`, by name, with line endings normalised to LF.
fn wit_files(dir: &Path) -> Result<Vec<(String, String)>> {
    let mut files = Vec::new();
    if !dir.is_dir() {
        return Ok(files);
    }
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension() == Some(OsStr::new("wit")) {
            let name = path
                .file_name()
                .and_then(OsStr::to_str)
                .unwrap_or_default()
                .to_owned();
            files.push((name, fs::read_to_string(&path)?.replace("\r\n", "\n")));
        }
    }
    files.sort();
    Ok(files)
}

/// Fails unless every WIT copy equals wasmnet's.
fn check_wit(ws: &Workspace) -> Result<()> {
    let mut stale = Vec::new();
    for (ours, theirs) in &WIT_COPIES {
        let theirs_files = wit_files(&ws.wasmnet.join(theirs))?;
        if theirs_files.is_empty() {
            return Err(format!(
                "wasmnet has no WIT in `{theirs}`; the list of copies in xtask needs updating"
            )
            .into());
        }
        if wit_files(&ws.root.join(ours))? != theirs_files {
            stale.push(*ours);
        }
    }
    if !stale.is_empty() {
        return Err(format!(
            "these WIT copies differ from the pinned wasmnet revision: {}\n  \
             Run `cargo run -p xtask -- wit` to copy them again, and commit the result.",
            stale.join(", ")
        )
        .into());
    }
    Ok(())
}

fn wit() -> Result<()> {
    let ws = workspace()?;
    println!("xtask wit: from {}", ws.wasmnet_source);
    for (ours, theirs) in &WIT_COPIES {
        let dir = ws.root.join(ours);
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        fs::create_dir_all(&dir)?;
        for (name, text) in wit_files(&ws.wasmnet.join(theirs))? {
            fs::write(dir.join(&name), text)?;
            println!("  {ours}/{name}");
        }
    }
    Ok(())
}
