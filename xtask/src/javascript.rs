//! `cargo run --release -p xtask -- javascript <file.wasm>`: JavaScript's development environment (decision 0117), the one
//! file a box with a workbench installs. A `build` first: the netstack is taken from there.
//!
//! What it is made of is `devenvs/javascript`, a workspace of its own. Its app without a folder is composed first, the
//! template (`app.wac`); then the environment (`devenv.wac`), which carries that template and the program that reads
//! an app's text out of it, `bramble-folder`'s `app-source`, for the machine inside a workbench. codelib's engine is
//! checked against its SHA-256 by the crate that writes it.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::Command;

use sha2::{Digest as _, Sha256};

use crate::{Result, TARGET, cargo, check_tools, devenv, program, run, workspace};

/// Its components: the package, and its name in the compositions.
const PARTS: [(&str, &str); 3] = [
    ("bramble-js-wasi", "bramble:js-wasi"),
    ("bramble-js-app", "bramble:js-app"),
    ("bramble-js-devenv", "bramble:js-devenv"),
];
/// codelib's JavaScript engine, in the compositions: the one part that is not built here.
const ENGINE: &str = "codelib:engine";
/// What is only for debuggers. The names of functions stay, and the mark by which the folder's place is found.
const DEBUG: &str = "^(producers|target_features|sourceMappingURL|[.]debug.*)$";

/// Makes the file.
pub(crate) fn make(to: &Path) -> Result<()> {
    check_tools()?;
    let ws = workspace()?;
    let netstack = ws.components().join("netstack.wasm");
    if !netstack.is_file() {
        return Err("no netstack: `cargo run -p xtask -- build` first".into());
    }
    let from = ws.root.join("devenvs").join("javascript");
    let work = ws.target.join("javascript");
    fs::create_dir_all(&work)?;

    let mut build = Command::new(cargo());
    build
        .current_dir(&from)
        .args(["build", "--release", "--locked", "--target", TARGET])
        .arg("--target-dir")
        .arg(&work);
    for (package, _) in PARTS {
        build.args(["-p", package]);
    }
    run(ws.places().name(&mut build), "building its components")?;
    let engine = work.join("engine.wasm");
    run(
        Command::new(cargo())
            .current_dir(&from)
            .args(["run", "--release", "--locked", "-p", "bramble-js-engine"])
            .arg("--target-dir")
            .arg(&work)
            .arg("--")
            .arg(&engine),
        "taking codelib's engine",
    )?;
    let place = ws.root.join("crates/bramble-folder/place.wat");
    let place = fs::read_to_string(&place).map_err(|e| format!("{}: {e}", place.display()))?;
    let (text, site) = (work.join("site.wat"), work.join("site.wasm"));
    fs::write(&text, place.replace("PLACE", "site"))?;
    run(
        Command::new("wasm-tools")
            .arg("parse")
            .arg(&text)
            .arg("-o")
            .arg(&site),
        "the place for a folder",
    )?;

    let mut deps = vec![
        ("wasmnet:netstack", netstack),
        (ENGINE, engine),
        ("bramble:site", site),
    ];
    let built = work.join(TARGET).join("release");
    for (package, name) in PARTS {
        deps.push((
            name,
            built.join(package.replace('-', "_")).with_extension("wasm"),
        ));
    }
    // Read for paths before they are composed: the engine was built elsewhere, says where, and is known by its SHA-256.
    let ours: Vec<_> = deps
        .iter()
        .filter(|(name, _)| *name != ENGINE)
        .map(|(_, file)| file.clone())
        .collect();
    ws.places().check(&ours)?;
    let [app, environment] = ["app", "devenv"].map(|name| work.join(name).with_extension("wasm"));
    for made in [&app, &environment] {
        let mut wac = Command::new("wac");
        wac.arg("compose")
            .arg(from.join(made.with_extension("wac").file_name().unwrap_or_default()));
        for (name, file) in &deps {
            wac.arg("--dep").arg(format!("{name}={}", file.display()));
        }
        let whole = work.join("composed.wasm");
        run(wac.arg("-o").arg(&whole), "composing it")?;
        run(
            Command::new("wasm-tools")
                .args(["strip", "-d", DEBUG])
                .arg(&whole)
                .arg("-o")
                .arg(made),
            "leaving out what is for debuggers",
        )?;
        run(
            Command::new("wasm-tools").arg("validate").arg(made),
            "validating it",
        )?;
    }

    // An app says who made it by the bytes that go around its folder.
    let template = fs::read(&app)?;
    if bramble_folder::held(&template, "site").is_none() {
        return Err("the template has no place for a folder".into());
    }
    let mut maker = "javascript 1, runner sha256:".to_owned();
    for b in Sha256::digest(&template) {
        let _ = write!(maker, "{b:02x}");
    }
    let (said, reader) = (work.join("maker"), work.join("reader"));
    fs::write(&said, maker + "\n")?;
    program(None, "bramble-folder", "app-source", &reader)?;
    let files = [("app.wasm", &app), ("maker", &said), ("reader", &reader)]
        .map(|(name, file)| format!("{name}={}", file.display()));
    let [to, environment, description] =
        [to, &environment, &from.join("description.txt")].map(|p| p.display().to_string());
    let mut args = vec![&to[..], &environment, &description];
    args.extend(files.iter().map(String::as_str));
    devenv::make(&args)
}
