//! `cargo run --release -p xtask -- workbench <file.wasm> [--profile <file>]... [--most <n>]
//! [--per-module <n>]`, or `--pages <list> --image <image.tar>` in the place of the profiles: the
//! component of a device a box's owner brings (decision 0096): `bramble-workbench`, composed with its
//! netstack as `compositions/bramble-workbench.wac` says, with the code its programs run translated
//! ahead of time. A `build` first: it takes the other components from there. Without a profile it is
//! what `build` made, and everything the guest runs is interpreted.
//!
//! A profile is what a run of the same programs showed hot, written by wasmshim's node
//! (`--profile-out`). A page of code is found again by its bytes, so a profile serves every image that
//! holds the same release. `--most` keeps that many pages, those that ran the most.
//! A list ([`crate::pages`]) names the pages and holds none of them; they are read from the image.
//!
//! `--per-module` puts the translated code into modules of so many pages each instead of into the component, the ones
//! that ran the most in the first (decision 0119): the component imports each by the SHA-256 of its bytes, and the file
//! carries them behind it. A host compiles one after another, and needs memory for one.

use std::cmp::Reverse;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use wasmshim_aarch64_engine::profile::Profile;
use wasmshim_aarch64_translate::aot::PageProfile;
use wasmshim_aarch64_translate::{Options, aot};
use wasmshim_translate::component;

use crate::{Result, TARGET, cargo, pages, run, workspace};

/// The component's package, and the stem of the artifact cargo writes.
const WORKBENCH: (&str, &str) = ("bramble-workbench", "bramble_workbench");

/// The command's arguments after its name.
#[derive(Debug, Default, PartialEq, Eq)]
struct Asked {
    out: PathBuf,
    profiles: Vec<PathBuf>,
    /// A list of pages, and the image they are in.
    pages: Option<PathBuf>,
    image: Option<PathBuf>,
    most: Option<usize>,
    per_module: Option<usize>,
}

impl Asked {
    fn read(args: &[&str]) -> Option<Self> {
        let (out, mut rest) = args.split_first()?;
        let mut asked = Asked {
            out: PathBuf::from(out),
            ..Asked::default()
        };
        while let [flag, value, more @ ..] = rest {
            match *flag {
                "--profile" => asked.profiles.push(PathBuf::from(value)),
                "--pages" => asked.pages = Some(PathBuf::from(value)),
                "--image" => asked.image = Some(PathBuf::from(value)),
                "--most" => asked.most = Some(value.parse().ok()?),
                "--per-module" => {
                    asked.per_module = Some(value.parse().ok().filter(|n| *n > 0)?);
                }
                _ => return None,
            }
            rest = more;
        }
        (rest.is_empty() && asked.pages.is_some() == asked.image.is_some()).then_some(asked)
    }
}

/// Makes the component.
pub(crate) fn make(args: &[&str]) -> Result<()> {
    let asked = Asked::read(args).ok_or(
        "usage: xtask workbench <file.wasm> [--profile <file>]... [--pages <list> --image <image.tar>] [--most <pages>] [--per-module <pages>]",
    )?;
    let ws = workspace()?;
    let deps = ws.target.join("wac-deps");
    if !deps.join("bramble").join("rootfs.wasm").is_file() {
        return Err("no components: `cargo run -p xtask -- build` first".into());
    }
    if asked.profiles.is_empty() && asked.pages.is_none() {
        let made = ws.components().join("node-bramble-workbench.wasm");
        fs::copy(&made, &asked.out).map_err(|e| format!("{}: {e}", made.display()))?;
        return Ok(());
    }
    let work = ws.target.join("workbench");
    fs::create_dir_all(&work)?;
    let object = work.join("aot.o");
    let modules = translate(&asked, &object)?;

    // A directory of its own: `build` keeps the component without translations in the other.
    let mut build = Command::new(cargo());
    build
        .current_dir(&ws.root)
        .args(["build", "--release", "--locked", "--target", TARGET])
        .args(["-p", WORKBENCH.0, "--target-dir"])
        .arg(&work)
        .env("LINUX_AOT_OBJ", &object);
    if !modules.is_empty() {
        build.env("LINUX_AOT_MODULES", "1");
    }
    run(ws.places().name(&mut build), "building the workbench")?;
    let mut component = work
        .join(TARGET)
        .join("release")
        .join(format!("{}.wasm", WORKBENCH.1));
    if !modules.is_empty() {
        let names: Vec<_> = (modules.iter().map(|m| component::import_name(m))).collect();
        let opened = component::with_modules(&fs::read(&component)?, "linux", &names)?;
        component = work.join("with-modules.wasm");
        fs::write(&component, opened)?;
    }
    let wac = ws
        .root
        .join("compositions")
        .join(format!("{}.wac", WORKBENCH.0));
    run(
        Command::new("wac")
            .arg("compose")
            .arg(wac)
            .arg("--deps-dir")
            .arg(&deps)
            .arg("--dep")
            .arg(format!("bramble:workbench={}", component.display()))
            .arg("-o")
            .arg(&asked.out),
        "composing the workbench",
    )?;
    // Behind all that is compiled, so that who composes a component does not take them for its own.
    let mut file = fs::OpenOptions::new().append(true).open(&asked.out)?;
    for module in &modules {
        let mut section = Vec::new();
        component::carry(&mut section, module);
        file.write_all(&section)?;
    }
    drop(file);
    ws.places().check(std::slice::from_ref(&asked.out))
}

/// The profile's pages, those that ran the most first, at most `most` of them.
pub(crate) fn hottest(profile: &Profile, most: Option<usize>) -> Vec<&PageProfile> {
    let mut pages: Vec<_> = profile.pages.iter().collect();
    pages.sort_by_key(|&(key, _)| Reverse(profile.heat.get(key).copied().unwrap_or(0)));
    pages.truncate(most.unwrap_or(usize::MAX));
    pages.into_iter().map(|(_, page)| page).collect()
}

/// The profiles in these files, as one.
pub(crate) fn merged(files: &[PathBuf]) -> Result<Profile> {
    let mut merged = Profile::default();
    for file in files {
        let bytes = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let profile = Profile::decode(&bytes).map_err(|e| format!("{}: {e:?}", file.display()))?;
        merged.merge(&profile);
    }
    Ok(merged)
}

/// The object of the code pages the profiles show, written to `to`; or, of so many pages each, the modules, and
/// an object of none.
fn translate(asked: &Asked, to: &Path) -> Result<Vec<Vec<u8>>> {
    let mut merged = merged(&asked.profiles)?;
    if let (Some(list), Some(image)) = (&asked.pages, &asked.image) {
        merged.merge(&pages::listed(list, image)?);
    }
    let options = Options::default();
    let translated: Vec<_> = hottest(&merged, asked.most)
        .into_iter()
        .map(|page| aot::translate_page_with(page, options))
        .collect();
    let (mut modules, mut insns) = (Vec::new(), 0);
    let linked = match asked.per_module {
        Some(n) => {
            for pages in translated.chunks(n) {
                let (module, stats) = aot::module_with(pages, options);
                insns += stats.insns;
                modules.push(module);
            }
            &[]
        }
        None => &translated[..],
    };
    let (object, stats) = aot::object_with(linked, options);
    fs::write(to, &object)?;
    let bytes = object.len() + modules.iter().map(Vec::len).sum::<usize>();
    println!(
        "xtask workbench: {} of {} code pages translated, {} instructions, {} MB{}",
        translated.len(),
        merged.pages.len(),
        stats.insns + insns,
        bytes / 1_000_000,
        match modules.len() {
            0 => String::new(),
            n => format!(", in {n} modules"),
        }
    );
    Ok(modules)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arguments_are_read() {
        let asked = Asked::read(&[
            "w.wasm",
            "--profile",
            "a",
            "--most",
            "9",
            "--profile",
            "b",
            "--per-module",
            "3",
        ]);
        let profiles = vec![PathBuf::from("a"), PathBuf::from("b")];
        let out = PathBuf::from("w.wasm");
        let most = Some(9);
        assert_eq!(
            asked,
            Some(Asked {
                out,
                profiles,
                most,
                per_module: Some(3),
                ..Asked::default()
            })
        );
        for wrong in [
            &[][..],
            &["w", "--profile"],
            &["w", "--most", "x"],
            &["w", "--per-module", "0"],
            &["w", "a", "b"],
            &["w", "--pages", "a"],
        ] {
            assert_eq!(Asked::read(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn the_pages_that_ran_the_most_are_kept() {
        let mut profile = Profile::default();
        for (byte, heat) in [(1, 5), (2, 90), (3, 40)] {
            let page = vec![byte; 4096];
            profile.record(&page, 0);
            let key = profile.pages.iter().find(|(_, p)| p.bytes == page);
            let key = *key.expect("recorded").0;
            profile.heat.insert(key, heat);
        }
        let first =
            |most| -> Vec<u8> { hottest(&profile, most).iter().map(|p| p.bytes[0]).collect() };
        assert_eq!(first(None), [2, 3, 1]);
        assert_eq!(first(Some(2)), [2, 3]);
    }
}
