//! wasmshim's part of the build: the root filesystem image a component asks for, and wasmshim's
//! image provider with that image compiled in, for the compositions (decision 0039).
//!
//! **Which images** are said by the components' manifests: `[package.metadata.wasmshim] image =
//! "<recipe>.toml"`, a path relative to the manifest. Each image gets a provider of its own,
//! named in compositions `wasmshim:<recipe>-image` (`wasmshim:terminal-image`); no two members
//! may name recipes of one name.
//!
//! **How wasmshim is found**, as wasmnet is: the root `Cargo.toml` names wasmshim's crates as
//! git dependencies at one revision, and `cargo metadata` says where cargo checked it out. The
//! image is packed with that revision's packer (`wasmshim-image-pack`, a dependency of this
//! crate): its downloads go to `<target>/wasmshim-images/downloads/` (once; each checked against
//! its SHA-256 before every use), the image to `<target>/wasmshim-images/<name>.tar`, written
//! only when its bytes change. The provider (`wasmshim-linux-image`) is built in the checkout,
//! as wasmshim's own workspace (`--locked`), into a directory per revision,
//! `<target>/wasmshim-<commit>/<recipe>/`, one per image (the provider embeds its image when it is
//! compiled), as wasmnet's crates are (`wasmnet_target`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use wasmshim_image_pack::{NoExtension, Packer};

use crate::paths::Places;
use crate::{Result, TARGET, cargo, run};

/// The dependency through which wasmshim is found.
const WASMSHIM_PACKAGE: &str = "wasmshim-linux-node";

/// wasmshim's image provider: its package, and the stem of the artifact cargo writes.
pub(crate) const PROVIDER: (&str, &str) = ("wasmshim-linux-image", "wasmshim_linux_image");

/// The providers' package namespace in compositions: `wasmshim:<recipe>-image`, at
/// `<deps>/wasmshim/<recipe>-image.wasm`.
pub(crate) const PROVIDER_NAMESPACE: &str = "wasmshim";

/// The image a workspace member asks for, and where wasmshim is.
pub(crate) struct Image {
    /// The member that asks for it.
    pub(crate) package: String,
    /// Its recipe.
    pub(crate) recipe: PathBuf,
    /// Its provider's name in compositions, after `wasmshim:`: `<recipe>-image`.
    pub(crate) wac_name: String,
    /// The root of the wasmshim repository cargo checked out (or the local override).
    pub(crate) wasmshim: PathBuf,
    /// Where it came from: `git+https://...?rev=...#<commit>`, or a local path.
    pub(crate) source: String,
}

/// The images workspace members ask for, in the order of their packages; `meta` is `cargo
/// metadata`'s output.
pub(crate) fn images(meta: &serde_json::Value) -> Result<Vec<Image>> {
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
    let Some((first, _)) = asked.first() else {
        return Ok(Vec::new());
    };
    let node = packages
        .iter()
        .find(|p| p["name"] == WASMSHIM_PACKAGE)
        .ok_or_else(|| {
            format!(
                "{first} asks for a wasmshim image, but `cargo metadata` lists no \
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
    let mut images: Vec<Image> = Vec::new();
    for (package, recipe) in asked {
        let stem = recipe
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
            .ok_or_else(|| {
                format!(
                    "{package}: the recipe {} is not named in lower case, digits and `-`",
                    recipe.display()
                )
            })?;
        let wac_name = format!("{stem}-image");
        if let Some(other) = images.iter().find(|i| i.wac_name == wac_name) {
            return Err(format!(
                "{package} and {} both ask for an image named {stem}: its provider would be \
                 one name in the compositions",
                other.package
            )
            .into());
        }
        images.push(Image {
            package,
            recipe,
            wac_name,
            wasmshim: wasmshim.clone(),
            source: source.clone(),
        });
    }
    Ok(images)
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
/// `--deps-dir`) as `wasmshim:<recipe>-image`; answers the image's path and size.
pub(crate) fn provide(
    image: &Image,
    target: &Path,
    deps: &Path,
    places: &Places,
) -> Result<(PathBuf, u64)> {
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

    let out = wasmshim_target(target, &image.source).join(name);
    run(
        places.name(
            Command::new(cargo())
                .current_dir(&image.wasmshim)
                .env_remove("CARGO_TARGET_DIR")
                .env("LINUX_IMAGE", &tar)
                .args(["build", "--release", "--locked", "--target", TARGET])
                .args(["-p", PROVIDER.0, "--target-dir"])
                .arg(&out),
        ),
        "building wasmshim's image provider",
    )?;
    let from = out
        .join(TARGET)
        .join("release")
        .join(format!("{}.wasm", PROVIDER.1));
    let dir = deps.join(PROVIDER_NAMESPACE);
    fs::create_dir_all(&dir)?;
    crate::copy(&from, &dir.join(format!("{}.wasm", image.wac_name)))?;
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
