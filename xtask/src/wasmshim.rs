//! wasmshim's part of the build: the root filesystem image a component asks for, and wasmshim's
//! image provider with that image compiled in, for the compositions (decision 0039).
//!
//! **Which image** is said by the component's manifest: `[package.metadata.wasmshim] image =
//! "<recipe>.toml"`, a path relative to the manifest. At most one workspace member may ask (the
//! compositions name one provider, `wasmshim:linux-image`).
//!
//! **How wasmshim is found**, as wasmnet is: the root `Cargo.toml` names wasmshim's crates as
//! git dependencies at one revision, and `cargo metadata` says where cargo checked it out. The
//! image is packed with that revision's packer (`wasmshim-image-pack`, a dependency of this
//! crate): its downloads go to `<target>/wasmshim-images/downloads/` (once; each checked against
//! its SHA-256 before every use), the image to `<target>/wasmshim-images/<name>.tar`, written
//! only when its bytes change. The provider (`wasmshim-linux-image`) is built in the checkout,
//! as wasmshim's own workspace (`--locked`), into a directory per revision,
//! `<target>/wasmshim-<commit>/`, as wasmnet's crates are (`wasmnet_target`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use wasmshim_image_pack::{NoExtension, Packer};

use crate::{Result, TARGET, cargo, run};

/// The dependency through which wasmshim is found.
const WASMSHIM_PACKAGE: &str = "wasmshim-linux-node";

/// wasmshim's image provider: its package, and the stem of the artifact cargo writes.
const PROVIDER: (&str, &str) = ("wasmshim-linux-image", "wasmshim_linux_image");

/// The provider's name in compositions: `wasmshim:linux-image`, at `<deps>/wasmshim/linux-image.wasm`.
pub(crate) const PROVIDER_WAC: (&str, &str) = ("wasmshim", "linux-image");

/// The image a workspace member asks for, and where wasmshim is.
pub(crate) struct Image {
    /// The member that asks for it.
    pub(crate) package: String,
    /// Its recipe.
    recipe: PathBuf,
    /// The root of the wasmshim repository cargo checked out (or the local override).
    wasmshim: PathBuf,
    /// Where it came from: `git+https://...?rev=...#<commit>`, or a local path.
    pub(crate) source: String,
}

/// The image a workspace member asks for, if one does; `meta` is `cargo metadata`'s output.
pub(crate) fn image(meta: &serde_json::Value) -> Result<Option<Image>> {
    let packages = meta["packages"].as_array().map_or(&[][..], Vec::as_slice);
    let members: Vec<&str> = meta["workspace_members"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect();
    let mut asked = Vec::new();
    for p in packages
        .iter()
        .filter(|p| p["id"].as_str().is_some_and(|id| members.contains(&id)))
    {
        if let Some(recipe) = p["metadata"]["wasmshim"]["image"].as_str() {
            let name = p["name"].as_str().unwrap_or_default().to_owned();
            let manifest = p["manifest_path"]
                .as_str()
                .ok_or_else(|| format!("`cargo metadata`: {name} has no manifest_path"))?;
            let dir = Path::new(manifest).parent().unwrap_or(Path::new("."));
            asked.push((name, dir.join(recipe)));
        }
    }
    let (package, recipe) = match asked.len() {
        0 => return Ok(None),
        1 => asked.remove(0),
        _ => {
            return Err(format!(
                "more than one member asks for a wasmshim image ({}); the compositions name one \
                 provider",
                asked
                    .iter()
                    .map(|(n, _)| n.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
            .into());
        }
    };
    let node = packages
        .iter()
        .find(|p| p["name"] == WASMSHIM_PACKAGE)
        .ok_or_else(|| {
            format!(
                "{package} asks for a wasmshim image, but `cargo metadata` lists no \
                 `{WASMSHIM_PACKAGE}` (root Cargo.toml, \"wasmshim\")"
            )
        })?;
    let manifest = node["manifest_path"]
        .as_str()
        .ok_or_else(|| format!("`cargo metadata`: {WASMSHIM_PACKAGE} has no manifest_path"))?;
    let source = node["source"]
        .as_str()
        .map_or_else(|| format!("local path {manifest}"), str::to_owned);
    let wasmshim = crate::workspace_root_of(Path::new(manifest))?;
    Ok(Some(Image {
        package,
        recipe,
        wasmshim,
        source,
    }))
}

/// Where wasmshim's own crates are built: a directory per wasmshim source.
fn wasmshim_target(target: &Path, source: &str) -> PathBuf {
    let commit: String = match source.rsplit_once('#') {
        Some((_, commit)) => commit
            .chars()
            .filter(char::is_ascii_hexdigit)
            .take(12)
            .collect(),
        None => String::new(),
    };
    if commit.is_empty() {
        target.join("wasmshim-local")
    } else {
        target.join(format!("wasmshim-{commit}"))
    }
}

/// Packs `image`'s recipe and builds wasmshim's provider with it compiled in, into `deps` (wac's
/// `--deps-dir`) as `wasmshim:linux-image`; answers the image's path and size.
pub(crate) fn provide(image: &Image, target: &Path, deps: &Path) -> Result<(PathBuf, u64)> {
    let name = image
        .recipe
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("{}: not a recipe name", image.recipe.display()))?;
    let recipes = image.recipe.parent().unwrap_or(Path::new("."));
    let images = target.join("wasmshim-images");
    let packed = images.join("packed");
    let packer = Packer::new(recipes, images.join("downloads"), &packed);
    let built = packer.build(name, &NoExtension).map_err(|e| {
        format!(
            "packing {} (wasmshim's packer): {e:#}",
            image.recipe.display()
        )
    })?;
    // The image the provider embeds, rewritten only when its bytes change: cargo rebuilds the
    // provider when the file's time changes.
    let tar = images.join(format!("{name}.tar"));
    let bytes = fs::read(&built)?;
    if fs::read(&tar).ok().as_deref() != Some(&bytes[..]) {
        fs::write(&tar, &bytes)?;
    }

    let out = wasmshim_target(target, &image.source);
    run(
        Command::new(cargo())
            .current_dir(&image.wasmshim)
            .env_remove("CARGO_TARGET_DIR")
            .env("LINUX_IMAGE", &tar)
            .args(["build", "--release", "--locked", "--target", TARGET])
            .args(["-p", PROVIDER.0, "--target-dir"])
            .arg(&out),
        "building wasmshim's image provider",
    )?;
    let from = out
        .join(TARGET)
        .join("release")
        .join(format!("{}.wasm", PROVIDER.1));
    let dir = deps.join(PROVIDER_WAC.0);
    fs::create_dir_all(&dir)?;
    crate::copy(&from, &dir.join(format!("{}.wasm", PROVIDER_WAC.1)))?;
    Ok((tar, bytes.len() as u64))
}

/// The terminal for the page, fetched only when a visitor opens it, staged in
/// `<inputs>/on-demand/`: the composed node without its custom sections (names, producers;
/// `wasm-tools strip -a`) as `<key>.wasm`, its import names (`<key>.imports.json`), its interface
/// (`<key>.wit`) and, when given, the composition it was made from (`<key>.wac`), for the machine
/// room's Components (decision 0038). Answers the stripped file's size.
pub(crate) fn stage_on_demand(
    node: &Path,
    inputs: &Path,
    key: &str,
    wac: Option<&Path>,
) -> Result<u64> {
    let dir = inputs.join("on-demand");
    fs::create_dir_all(&dir)?;
    let to = dir.join(format!("{key}.wasm"));
    run(
        Command::new("wasm-tools")
            .args(["strip", "-a"])
            .arg(node)
            .arg("-o")
            .arg(&to),
        "stripping an on-demand component",
    )?;
    let out = Command::new("wasm-tools")
        .args(["component", "wit"])
        .arg(&to)
        .output()?;
    if !out.status.success() {
        return Err(format!("wasm-tools component wit {} failed", to.display()).into());
    }
    let wit = String::from_utf8_lossy(&out.stdout);
    fs::write(dir.join(format!("{key}.wit")), wit.as_bytes())?;
    let names: Vec<String> = wit
        .lines()
        .filter_map(|l| l.trim().strip_prefix("import ")?.strip_suffix(';'))
        .filter(|name| name.contains(':') && !name.contains(' '))
        .map(|name| format!("\"{name}\""))
        .collect();
    fs::write(
        dir.join(format!("{key}.imports.json")),
        format!("[{}]\n", names.join(", ")),
    )?;
    if let Some(wac) = wac {
        crate::copy(wac, &dir.join(format!("{key}.wac")))?;
    }
    Ok(fs::metadata(&to)?.len())
}

/// The commit of a public wasmshim source (`git+https://github.com/...#<commit>`), else empty:
/// never a local path.
pub(crate) fn public_commit(source: &str) -> String {
    source
        .strip_prefix("git+https://github.com/")
        .and_then(|s| s.rsplit_once('#'))
        .map(|(_, c)| c.to_owned())
        .filter(|c| c.chars().all(|ch| ch.is_ascii_hexdigit()))
        .unwrap_or_default()
}
