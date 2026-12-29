//! `cargo run -p xtask -- licences <file> <what>`: the licences of what others wrote and one of our binaries holds, in one file
//! that goes with it. `<what>` is `brambled <target>`, a release's archive with the components beside the program; `kit`, the app
//! kit's; `android`, the app's APK; `desktop`, the program for a computer (Windows), with the components in it; or `page`, what the
//! page serves of ours and of wasmnet's (`xtask web` stages it, and the page's build adds its npm packages). A permissive licence asks
//! one thing: that its text and the names in it go along.
//! `of <workspace> <target> <package>...` is for what others built of crates and we serve: the crates alone, for `web/licences/`.
//!
//! - **Which crates**: those `cargo tree` has for the binary by its lock file and its target, without what only builds or tests
//!   it (build and dev dependencies, procedural macros), and the same of each component it holds, with the features the
//!   components are built with. A few of them the linker leaves out: the list may say too much, and not too little.
//! - **Their texts**: each crate's own files, from where cargo keeps its source, or for one that carries none
//!   from what `licences/by-hand.txt` says of it. The same text is there once, under the names of all that have it.
//! - **Rust's own library** and the crates in it, from the file that comes with the compiler; and the libraries in C that are
//!   linked with it ([`BELOW`]).
//! - **The programs in an image** that a component holds, each known by the SHA-256 of its recipe ([`PROGRAMS`]).
//!
//! It fails at a crate with no licence, with one that [`ALLOWED`] does not have, or with no text to be found. The same input
//! gives the same bytes, on any system.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{
    LIBRARIES, LIBRARY_TARGET, Result, TARGET, WASMNET_IMAGES, WEB_COMPONENTS, WEB_ON_DEMAND,
    WEB_VIEWS, Workspace, wasmshim, workspace,
};

/// The licences that we take a crate under, by their SPDX names. Each asks no more than that its text goes along.
const ALLOWED: [&str; 11] = [
    "0BSD",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    // The list of the authorities that a browser trusts, which is data.
    "CDLA-Permissive-2.0",
    "ISC",
    "MIT",
    "Unicode-3.0",
    "Zlib",
];

/// What is written in C under Rust's library, by a part of the target's name: what it is called, and its files in `licences/`.
const BELOW: [(&str, &str, &[&str]); 4] = [
    (
        "",
        "Rust's compiler-builtins, with LLVM's compiler-rt",
        &["compiler-builtins.txt"],
    ),
    ("", "LLVM's libunwind", &["llvm.txt"]),
    ("-musl", "musl, the C library", &["musl.txt"]),
    (
        "wasip2",
        "wasi-libc, the C library of a component, with cloudlibc and musl",
        &[
            "wasi-libc.txt",
            "MIT-no-name.txt",
            "cloudlibc.txt",
            "musl.txt",
            "musl-fts.txt",
        ],
    ),
];

/// Crates of Rust's library that are Rust's own, or that no program links: they have no part of their own in the compiler's
/// file.
const RUSTS: [&str; 18] = [
    "alloc",
    "compiler_builtins",
    "core",
    "getopts",
    "panic_abort",
    "panic_unwind",
    "proc_macro",
    "profiler_builtins",
    "rustc_literal_escaper",
    "rustc_std_workspace_alloc",
    "rustc_std_workspace_core",
    "rustc_std_workspace_std",
    "std",
    "std_detect",
    "sysroot",
    "test",
    "unwind",
    "windows_link",
];

/// Its name, its licence and the file of it in `licences/`.
type Part = (&'static str, &'static str, &'static str);

/// A program that an image holds as others built it, by the SHA-256 in the recipe; and all that is linked into it. What is linked in was read in the file itself, which names the versions.
const PROGRAMS: [(&str, &[Part]); 2] = [
    (
        "be360e78774c9ad599f2c0a606a2a7579840f9957ffccdc9898b0dd8e3f87e88",
        &[
            ("toybox 0.8.15", "0BSD", "toybox.txt"),
            ("musl, the C library in toybox", "MIT", "musl.txt"),
        ],
    ),
    (
        "1b050abd1669f9a2ac29b34eb022cdeafb271dce5a4fb57d8ef8fadff6d7be1f",
        &[
            ("curl 8.11.0", "curl", "curl.txt"),
            ("OpenSSL 1.1.1t in curl", "OpenSSL", "openssl-1.1.1.txt"),
            ("libssh2 1.9.0 in curl", "BSD-3-Clause", "libssh2.txt"),
            ("nghttp2 1.43.0 in curl", "MIT", "nghttp2.txt"),
            ("zlib 1.2.12 in curl", "Zlib", "zlib.txt"),
            ("musl, the C library in curl", "MIT", "musl.txt"),
        ],
    ),
];

/// The licences that we take one program under and no other, and what they want said wherever it goes, beside their text.
/// (GCC's start files and libgcc, in both programs, are under the GPL with an exception that asks nothing of who uses them so.)
const FOR_ONE: [(&str, &str, &[&str]); 2] = [
    // MIT's words but for a name.
    ("curl 8.11.0", "curl", &[]),
    (
        "OpenSSL 1.1.1t in curl",
        "OpenSSL",
        &[
            "This product includes software developed by the OpenSSL Project for use in the OpenSSL Toolkit (http://www.openssl.org/)",
            "This product includes cryptographic software written by Eric Young (eay@cryptsoft.com)",
            "This product includes software written by Tim Hudson (tjh@cryptsoft.com)",
        ],
    ),
];

/// The components of the app for a phone (`app/android/make`), beside what is in its library.
const PHONES: [&str; 7] = [
    "switch.wasm",
    "node-bramble-node.wasm",
    "router.wasm",
    "node-bramble-meeting-box.wasm",
    "node-bramble-http-edge-client.wasm",
    "router-uplink.wasm",
    "node-bramble-tty-view.wasm",
];

/// The components in the program for a computer (`app/desktop/build.rs`).
const COMPUTERS: [&str; 8] = [
    "switch.wasm",
    "node-bramble-node.wasm",
    "router.wasm",
    "router-uplink.wasm",
    "node-bramble-meeting-box.wasm",
    "node-bramble-http-edge-client.wasm",
    "node-bramble-client.wasm",
    "node-bramble-tty-view.wasm",
];

/// Those of the app for a phone.
pub(crate) fn of_the_phones_app(ws: &Workspace) -> Result<String> {
    let app = ws.root.join("app").join("android");
    let program = Some((&*app, "bramble-android", "aarch64-linux-android"));
    text(ws, program, &PHONES)
}

/// Those of what the page serves, but for its npm packages, which its own build knows: the page's simulator, which is wasmnet's, and
/// each component, those that are fetched only when asked for too.
fn of_the_page(ws: &Workspace) -> Result<String> {
    let nodes = WEB_COMPONENTS.iter().chain(&WEB_ON_DEMAND);
    let nodes = nodes.map(|(_, file)| (*file).to_owned());
    let others = WEB_VIEWS.iter().map(|(_, package)| *package);
    let others = others.chain(LIBRARIES.iter().map(|(package, _)| *package));
    let files: Vec<String> = nodes
        .chain(others.map(|name| format!("{name}.wasm")))
        .collect();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let simulator = Some((&*ws.wasmnet, "wasmnet-disk-page", LIBRARY_TARGET));
    text(ws, simulator, &files)
}

/// Stages the page's in `<inputs>/licences/`: `built.txt`, and `allowed.json` for the npm packages that the page's build adds.
pub(crate) fn stage(ws: &Workspace, inputs: &Path) -> Result<()> {
    let dir = inputs.join("licences");
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("built.txt"), of_the_page(ws)?)?;
    let allowed = serde_json::to_string_pretty(&ALLOWED)?;
    fs::write(dir.join("allowed.json"), format!("{allowed}\n"))?;
    Ok(())
}

/// `licences <file> <what>`.
pub(crate) fn make(args: &[&str]) -> Result<()> {
    let ws = workspace()?;
    let (to, text) = match args {
        [to, "brambled", target] => {
            let list = ws.root.join("crates/brambled/release/components.txt");
            let list = fs::read_to_string(&list).map_err(|e| at(&list, e))?;
            let files = list
                .lines()
                .filter(|l| !l.is_empty() && !l.starts_with('#'));
            let files: Vec<&str> = files.collect();
            let program = Some((&*ws.root, "brambled", *target));
            (to, text(&ws, program, &files)?)
        }
        // What `pack.sh kit` puts in it that is built: wasmnet's netstack.
        [to, "kit"] => (to, text(&ws, None, &["netstack.wasm"])?),
        [to, "android"] => {
            crate::android::ready_in(&ws)?;
            (to, of_the_phones_app(&ws)?)
        }
        [to, "desktop"] => {
            let app = ws.root.join("app");
            let program = Some((&*app, "bramble-desktop", "x86_64-pc-windows-msvc"));
            (to, text(&ws, program, &COMPUTERS)?)
        }
        [to, "page"] => (to, of_the_page(&ws)?),
        [to, "of", dir, target, packages @ ..] if !packages.is_empty() => {
            (to, of_others(&ws, Path::new(dir), target, packages)?)
        }
        _ => {
            return Err(
                "licences <file> brambled <target> | kit | android | desktop | page | \
                        of <workspace> <target> <package>..."
                    .into(),
            );
        }
    };
    fs::write(to, &text).map_err(|e| at(Path::new(to), e))?;
    println!("{to}: {} bytes", text.len());
    Ok(())
}

/// The crates that these packages of a workspace of others hold, built together for this target, but for that workspace's own and Rust's
/// library: whose the workspace is has a licence beside this, and the library is in the file that this goes into.
fn of_others(ws: &Workspace, dir: &Path, target: &str, packages: &[&str]) -> Result<String> {
    let dir = &std::path::absolute(dir).map_err(|e| at(dir, e))?;
    let mut list = List::default();
    Cargo::of(&ws.root)?.adds(&mut list, target, &[], &[], dir)?;
    Cargo::of(dir)?.adds(&mut list, target, packages, packages, dir)?;
    list.by_hand(&ws.root.join("xtask").join("licences"))?;
    let mut out = format!(
        "The crates in the WebAssembly of {}, built for {target}, by their own lock file.\n",
        packages.join(" and ")
    );
    list.texts_to(&mut out);
    Ok(out)
}

/// The file for `program`, if there is one, a package of the workspace in this directory for this target, with the components of a build
/// that are `files`.
fn text(ws: &Workspace, program: Option<(&Path, &str, &str)>, files: &[&str]) -> Result<String> {
    let mut list = List::default();
    if let Some((dir, name, target)) = program {
        Cargo::of(dir)?.adds(&mut list, target, &[name], &[name], &ws.root)?;
    }
    // The components, ours and wasmnet's, each built from its own workspace.
    let Held {
        ours,
        theirs,
        images,
    } = held(ws, files)?;
    let all: Vec<&str> = ws
        .ours
        .iter()
        .filter(|o| !o.imports_nothing && !o.view)
        .map(|o| o.package.as_str())
        .collect();
    let root = Cargo::of(&ws.root)?;
    let (views, ours): (BTreeSet<&str>, BTreeSet<&str>) = ours
        .iter()
        .map(String::as_str)
        .partition(|name| !all.contains(name));
    root.adds(&mut list, TARGET, &all, &Vec::from_iter(ours), &ws.root)?;
    let mut targets = BTreeSet::from([TARGET]);
    for one in views {
        // A view, or a library that imports nothing.
        let bare = ws
            .ours
            .iter()
            .any(|o| o.package == one && o.imports_nothing);
        let target = if bare { LIBRARY_TARGET } else { TARGET };
        targets.insert(target);
        root.adds(&mut list, target, &[one], &[one], &ws.root)?;
    }
    let theirs: Vec<&str> = theirs.iter().map(String::as_str).collect();
    Cargo::of(&ws.wasmnet)?.adds(&mut list, TARGET, &theirs, &theirs, &ws.root)?;
    let hand = ws.root.join("xtask").join("licences");
    for image in ws.images.iter().filter(|i| images.contains(&i.wac_name)) {
        let provider = [wasmshim::PROVIDER.0];
        Cargo::of(&image.wasmshim)?.adds(&mut list, TARGET, &provider, &provider, &ws.root)?;
        list.programs(&read(&image.recipe)?, &hand)
            .map_err(|e| format!("{}: {e}", image.recipe.display()))?;
    }
    list.by_hand(&hand)?;
    // Rust's library, of the program's toolchain and of the components'.
    let program = program.map(|(dir, _, target)| (dir, target));
    let targets = targets.into_iter().map(|target| (&*ws.root, target));
    for (dir, target) in program.into_iter().chain(targets) {
        rusts(&mut list, dir, target)?;
        for (_, name, files) in BELOW.iter().filter(|(of, ..)| target.contains(of)) {
            for file in *files {
                list.add(name, &read(&hand.join(file))?);
            }
        }
    }
    Ok(list.written())
}

/// What components are made of: packages of ours and of wasmnet's, and wasmshim's images by their names in compositions.
struct Held {
    ours: BTreeSet<String>,
    theirs: BTreeSet<String>,
    images: BTreeSet<String>,
}

/// What the components in `files`, names in a build's directory, are made of.
fn held(ws: &Workspace, files: &[&str]) -> Result<Held> {
    let (mut ours, mut theirs, mut images) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for file in files {
        let name = file.strip_suffix(".wasm").unwrap_or(file);
        // A view, or a library that imports nothing, goes by its package and is in no composition.
        if ws.ours.iter().any(|o| o.package == name) {
            ours.insert(name.to_owned());
            continue;
        }
        let composed = match name.strip_prefix("node-") {
            Some(node) => Some(ws.root.join("compositions").join(format!("{node}.wac"))),
            None if WASMNET_IMAGES.contains(&name) => {
                Some(ws.wasmnet.join("compositions").join(format!("{name}.wac")))
            }
            None => None,
        };
        let parts = match composed {
            Some(wac) => instantiated(&read(&wac)?),
            None => BTreeSet::from([format!("wasmnet:{name}")]),
        };
        for part in parts {
            let (namespace, name) = part.split_once(':').unwrap_or_default();
            if namespace == "wasmnet" {
                theirs.insert(format!("wasmnet-{name}"));
                continue;
            }
            if namespace == wasmshim::PROVIDER_NAMESPACE {
                images.insert(name.to_owned());
                continue;
            }
            let mine = |o: &&crate::Ours| o.wac.0 == namespace && o.wac.1 == name;
            let mine = ws.ours.iter().find(mine);
            let mine = mine.ok_or_else(|| format!("{file}: {part} is no component of ours"))?;
            ours.insert(mine.package.clone());
        }
    }
    Ok(Held {
        ours,
        theirs,
        images,
    })
}

/// The components that a composition's text instantiates, `<namespace>:<name>`.
fn instantiated(wac: &str) -> BTreeSet<String> {
    let code = wac.lines().filter_map(|line| line.split("//").next());
    let words: Vec<String> = code
        .flat_map(str::split_whitespace)
        .map(str::to_owned)
        .collect();
    let named = words.windows(2).filter(|two| two[0] == "new");
    named
        .map(|two| two[1].trim_end_matches('{').to_owned())
        .collect()
}

/// A crate, as it goes into a list.
#[derive(Clone, Debug)]
struct Package {
    name: String,
    version: String,
    /// What it says of its licence, in SPDX's words.
    licence: String,
    /// Its own directory.
    dir: PathBuf,
    /// Where the files are looked for last: above its own directory in a repository of several crates.
    top: PathBuf,
}

/// A workspace, by what cargo says of it.
struct Cargo {
    dir: PathBuf,
    packages: Vec<Package>,
}

impl Cargo {
    fn of(dir: &Path) -> Result<Self> {
        let out = said(
            dir,
            "cargo",
            &["metadata", "--locked", "--format-version", "1"],
        )?;
        let all: serde_json::Value = serde_json::from_str(&out)?;
        let word =
            |of: &serde_json::Value, key: &str| of[key].as_str().unwrap_or_default().to_owned();
        let root = PathBuf::from(word(&all, "workspace_root"));
        let packages = all["packages"].as_array().into_iter().flatten();
        let packages = packages.map(|package| {
            let dir = PathBuf::from(word(package, "manifest_path"));
            let dir = dir.parent().unwrap_or(&root).to_owned();
            let source = package["source"].as_str().unwrap_or("path");
            let top = match source {
                // What we changed of another's is another's still: it has its own, or a line by hand.
                _ if source.starts_with("registry") => dir.clone(),
                _ if changed(&dir) => dir.clone(),
                _ => repository(&dir),
            };
            Package {
                name: word(package, "name"),
                version: word(package, "version"),
                licence: word(package, "license"),
                dir,
                top,
            }
        });
        Ok(Self {
            dir: dir.to_owned(),
            packages: packages.collect(),
        })
    }

    /// Adds what `wanted` hold on `target` when cargo builds `built` together, which shares their features. What lies in `own`
    /// is Bramble's, unless we have it from others.
    fn adds(
        &self,
        list: &mut List,
        target: &str,
        built: &[&str],
        wanted: &[&str],
        own: &Path,
    ) -> Result<()> {
        list.known.extend(self.packages.iter().cloned());
        if wanted.is_empty() {
            return Ok(());
        }
        let mut args = vec!["tree", "--locked", "--target", target, "--charset", "ascii"];
        args.extend([
            "-e",
            "normal,no-proc-macro",
            "--prefix",
            "depth",
            "-f",
            "|{p}",
        ]);
        args.extend(built.iter().flat_map(|name| ["-p", name]));
        let tree = said(&self.dir, "cargo", &args)?;
        for (name, version) in reached(&tree, wanted)? {
            let mut found = self
                .packages
                .iter()
                .filter(|p| p.name == name && p.version == version)
                .peekable();
            if found.peek().is_none() {
                return Err(format!("{name} {version}: cargo does not say where it is").into());
            }
            for package in found {
                if !package.dir.starts_with(own) || changed(&package.dir) {
                    list.packages
                        .insert((name.clone(), version.clone()), package.clone());
                }
            }
        }
        Ok(())
    }
}

/// Whether a directory holds a crate of others that a repository changed: `patches/`, and what `android ready` makes.
fn changed(dir: &Path) -> bool {
    let over = dir.parent().and_then(Path::file_name);
    over.is_some_and(|over| {
        ["patches", "patched", "vendor"]
            .iter()
            .any(|name| over == *name)
    })
}

/// The top of the repository that a directory lies in, or the directory itself.
fn repository(dir: &Path) -> PathBuf {
    let mut above = dir.ancestors();
    // The second is cargo's mark on what it fetched.
    let top = above.find(|dir| dir.join(".git").exists() || dir.join(".cargo-ok").exists());
    top.unwrap_or(dir).to_owned()
}

/// What `cargo tree --prefix depth -f "|{p}"` says that `wanted` reach, themselves among it: names and versions. It writes what
/// a crate depends on once, where it comes first.
fn reached(tree: &str, wanted: &[&str]) -> Result<BTreeSet<(String, String)>> {
    let mut depends: BTreeMap<(String, String), BTreeSet<(String, String)>> = BTreeMap::new();
    let mut above: Vec<(String, String)> = Vec::new();
    for line in tree.lines().filter(|line| !line.is_empty()) {
        let bad = || format!("`cargo tree` said: {line}");
        let (depth, package) = line.split_once('|').ok_or_else(bad)?;
        let depth: usize = depth.parse().map_err(|_| bad())?;
        let mut words = package.split_whitespace();
        let name = words.next().ok_or_else(bad)?.to_owned();
        let version = words.next().and_then(|v| v.strip_prefix('v'));
        let one = (name, version.ok_or_else(bad)?.to_owned());
        above.truncate(depth);
        if above.len() != depth {
            return Err(bad().into());
        }
        if let Some(over) = above.last() {
            depends.entry(over.clone()).or_default().insert(one.clone());
        }
        depends.entry(one.clone()).or_default();
        above.push(one);
    }
    let mut due = Vec::new();
    for name in wanted {
        let one = depends.keys().find(|(known, _)| known == name);
        due.push(one.ok_or_else(|| format!("`cargo tree` has no {name}"))?);
    }
    let mut reached = BTreeSet::new();
    while let Some(one) = due.pop() {
        if reached.insert(one.clone()) {
            due.extend(&depends[one]);
        }
    }
    Ok(reached)
}

/// Rust's library, as it is linked for `target` by the compiler that the workspace at `dir` is built with.
fn rusts(list: &mut List, dir: &Path, target: &str) -> Result<()> {
    let compiler = said(dir, "rustc", &["--version"])?;
    let compiler = compiler.split_whitespace().nth(1).unwrap_or_default();
    let sysroot = PathBuf::from(said(dir, "rustc", &["--print", "sysroot"])?.trim());
    let about = sysroot.join("share/doc/rust/COPYRIGHT-library.html");
    let about = read(&about)?;
    let licences = sysroot.join("share/doc/rust/licenses");
    for file in ["MIT.txt", "Apache-2.0.txt", "Unicode-3.0.txt"] {
        list.add("Rust's library", &read(&licences.join(file))?);
    }
    list.words
        .insert("Rust's library: Copyright (c) The Rust Project Developers (https://thanks.rust-lang.org); its tables of Unicode: Copyright (c) 1991-2024 Unicode, Inc.; its channels: Copyright (c) 2019 The Crossbeam Project Developers".to_owned());
    let lies = sysroot.join("lib/rustlib").join(target).join("lib");
    let mut names = BTreeSet::new();
    for file in fs::read_dir(&lies).map_err(|e| at(&lies, e))? {
        let file = file?.file_name().to_string_lossy().into_owned();
        let name = file
            .strip_prefix("lib")
            .and_then(|f| f.strip_suffix(".rlib"));
        if let Some((name, _)) = name.and_then(|name| name.rsplit_once('-')) {
            names.insert(name.to_owned());
        }
    }
    let crates = crates(&about);
    for name in names.iter().filter(|name| !RUSTS.contains(&name.as_str())) {
        let mut found = false;
        for one in crates.iter().filter(|one| one.name == *name) {
            found = true;
            allowed(&one.licence).map_err(|e| format!("Rust {compiler}'s {name}: {e}"))?;
            for text in &one.texts {
                list.add(
                    &format!("{} in Rust's library ({})", one.called, one.licence),
                    text,
                );
            }
        }
        // That file leaves out those that come with the part that writes a trace. They are among the crates of our own lock file.
        if !found
            && let Some(same) = list
                .newest(&name.replace('_', "-"))
                .or_else(|| list.newest(name))
        {
            allowed(&same.licence).map_err(|e| format!("Rust {compiler}'s {name}: {e}"))?;
            let texts = own(&same)?;
            found = !texts.is_empty();
            for text in texts {
                list.add(
                    &format!("{} in Rust's library ({})", same.name, same.licence),
                    &text,
                );
            }
        }
        if !found {
            return Err(format!(
                "Rust {compiler}'s library for {target} holds {name}, of which its COPYRIGHT-library.html says nothing"
            )
            .into());
        }
    }
    Ok(())
}

/// A crate in the file that the compiler has about its library.
struct InRust {
    /// As a library is named: `-` is `_`.
    name: String,
    /// Its name and version.
    called: String,
    licence: String,
    texts: Vec<String>,
}

/// The crates that `COPYRIGHT-library.html` tells of.
fn crates(html: &str) -> Vec<InRust> {
    let between = |text: &str, from: &str, to: &str| {
        let (_, rest) = text.split_once(from)?;
        Some(plain(rest.split_once(to)?.0))
    };
    let parts = html.split("<h3>\u{1f4e6} ").skip(1);
    let parts = parts.filter_map(|part| {
        let (called, rest) = part.split_once("</h3>")?;
        // A version may hold a `-` too: `wasip2-1.0.3+wasi-0.2.9`.
        let mut ends = called.match_indices('-').map(|(at, _)| at);
        let version = |at: &usize| called[at + 1..].starts_with(|c: char| c.is_ascii_digit());
        let name = &called[..ends.find(version)?];
        Some(InRust {
            name: name.replace('-', "_"),
            called: called.replacen(&format!("{name}-"), &format!("{name} "), 1),
            licence: between(rest, "<b>License:</b>", "</p>")?.trim().to_owned(),
            texts: rest
                .split("<pre>")
                .skip(1)
                .filter_map(|text| Some(plain(text.split_once("</pre>")?.0)))
                .collect(),
        })
    });
    parts.collect()
}

/// HTML's text without its escapes, of which that file has the numbered ones.
fn plain(html: &str) -> String {
    let mut parts = html.split("&#");
    let mut text = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let known = part
            .split_once(';')
            .and_then(|(number, rest)| Some((char::from_u32(number.parse().ok()?)?, rest)));
        match known {
            Some((c, rest)) => {
                text.push(c);
                text.push_str(rest);
            }
            None => {
                text.push_str("&#");
                text.push_str(part);
            }
        }
    }
    text
}

/// What goes into one file.
#[derive(Default)]
struct List {
    packages: BTreeMap<(String, String), Package>,
    /// All that the lock files know, for the lines by hand.
    known: Vec<Package>,
    /// What a licence wants said wherever its work goes: the first of the file.
    first: Vec<&'static str>,
    /// What is said of copyright beside the texts.
    words: BTreeSet<String>,
    /// Each text by its words alone, however they are broken into lines: as it stands, and whose it is.
    texts: BTreeMap<String, (String, BTreeSet<String>)>,
}

impl List {
    fn add(&mut self, whose: &str, text: &str) {
        let words: Vec<&str> = text.split_whitespace().collect();
        if words.is_empty() {
            return;
        }
        let one = self.texts.entry(words.join(" ")).or_insert_with(|| {
            let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
            (
                lines.join("\n").trim_matches('\n').to_owned(),
                BTreeSet::new(),
            )
        });
        one.1.insert(whose.to_owned());
    }

    /// The crate of this name in the lock files; the last by its version's text, one and the same each time.
    fn newest(&self, name: &str) -> Option<Package> {
        let known = self.known.iter().filter(|p| p.name == name);
        known.max_by(|a, b| a.version.cmp(&b.version)).cloned()
    }

    /// Adds the programs that an image's recipe takes as others built them, by their texts in `hand`.
    fn programs(&mut self, recipe: &str, hand: &Path) -> Result<()> {
        let sums = recipe.lines().filter_map(|line| {
            let (key, sum) = line.split_once('=')?;
            (key.trim() == "sha256").then(|| sum.trim().trim_matches('"'))
        });
        for sum in sums {
            let held = PROGRAMS.iter().find(|(of, _)| *of == sum);
            let (_, held) = held.ok_or_else(|| {
                format!("what it takes with the SHA-256 {sum} is not known to `PROGRAMS` in xtask/src/licences.rs: what it holds, and under which licences")
            })?;
            for (name, licence, file) in *held {
                match FOR_ONE
                    .iter()
                    .find(|(of, its, _)| of == name && its == licence)
                {
                    Some((_, _, says)) => self.first.extend(*says),
                    None => allowed(licence).map_err(|e| format!("{name}: {e}"))?,
                }
                self.add(&format!("{name} ({licence})"), &read(&hand.join(file))?);
            }
        }
        Ok(())
    }

    /// Takes each crate's texts, those of the ones without from what is said by hand in the directory `hand`.
    fn by_hand(&mut self, hand: &Path) -> Result<()> {
        let table = read(&hand.join("by-hand.txt"))?;
        let mut wrong = Vec::new();
        for ((name, version), package) in std::mem::take(&mut self.packages) {
            let whose = format!("{name} {version} ({})", package.licence);
            if let Err(why) = allowed(&package.licence) {
                wrong.push(format!("{name} {version}: {why}"));
                continue;
            }
            let mut texts = own(&package)?;
            if texts.is_empty() {
                let lines = table.lines().filter(|line| !line.starts_with('#'));
                let mut lines = lines.map(|line| line.split_whitespace().collect::<Vec<_>>());
                match lines.find(|line| line.first() == Some(&&*name)).as_deref() {
                    Some([_, "as", other]) => {
                        if let Some(other) = self.newest(other) {
                            texts = own(&other)?;
                        }
                    }
                    Some([_, files @ ..]) => {
                        for file in files {
                            texts.push(read(&hand.join(file))?);
                        }
                    }
                    _ => {}
                }
            }
            if texts.is_empty() {
                let why =
                    "it carries no text of its licence, and licences/by-hand.txt has none for it";
                wrong.push(format!("{name} {version} ({}): {why}", package.licence));
            }
            for text in texts {
                self.add(&whose, &text);
            }
        }
        if wrong.is_empty() {
            return Ok(());
        }
        Err(wrong.join("\n").into())
    }

    /// The file: what all is, and each text under the names of those that have it, in their order.
    fn written(&self) -> String {
        let mut out = String::new();
        for says in &self.first {
            let _ = writeln!(out, "{says}.");
        }
        if !self.first.is_empty() {
            out.push('\n');
        }
        out.push_str(
            "What others wrote and this holds, each under its own licence. Bramble itself is under MIT or Apache 2.0, as you choose\n\
             (https://github.com/backkem/bramble).\n",
        );
        for words in &self.words {
            let _ = write!(out, "\n{words}.\n");
        }
        self.texts_to(&mut out);
        out
    }

    /// Each text under the names of those that have it.
    fn texts_to(&self, out: &mut String) {
        let mut texts: Vec<_> = self.texts.values().collect();
        texts.sort_by_key(|(text, whose)| (whose.first(), text));
        for (text, whose) in texts {
            let _ = write!(out, "\n{}\n\n", "=".repeat(100));
            for name in whose {
                let _ = writeln!(out, "{name}");
            }
            let _ = write!(out, "\n{}\n\n{text}\n", "-".repeat(100));
        }
    }
}

/// The licence and notice files of a crate: in its directory, or else in the nearest above it that has any, up to its
/// repository's top.
fn own(package: &Package) -> Result<Vec<String>> {
    for dir in package.dir.ancestors() {
        let mut files = Vec::new();
        for file in fs::read_dir(dir).map_err(|e| at(dir, e))? {
            let path = file?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let name = name.to_ascii_lowercase();
            let is = ["licen", "copying", "copyright", "notice", "unlicen"]
                .iter()
                .any(|start| name.starts_with(start));
            if is && path.is_file() {
                files.push(path);
            }
        }
        files.sort();
        if !files.is_empty() {
            return files.iter().map(|file| read(file)).collect();
        }
        if dir == package.top {
            break;
        }
    }
    Ok(Vec::new())
}

/// Whether an SPDX expression leaves us a choice of which every part is [`ALLOWED`].
fn allowed(licence: &str) -> std::result::Result<(), String> {
    if licence.trim().is_empty() {
        return Err("it says no licence".to_owned());
    }
    // As crates.io had it once, `/` is a choice.
    let spaced = licence
        .replace('/', " OR ")
        .replace('(', " ( ")
        .replace(')', " ) ");
    let words: Vec<&str> = spaced.split_whitespace().collect();
    let mut at = 0;
    let fits = any(&words, &mut at).filter(|_| at == words.len());
    match fits {
        Some(true) => Ok(()),
        Some(false) => Err(format!("its licence, {licence}, is on no list of ours")),
        None => Err(format!(
            "its licence, {licence}, is no expression of SPDX's"
        )),
    }
}

/// `a OR b`: whether one of them is.
fn any(words: &[&str], at: &mut usize) -> Option<bool> {
    let mut fits = all(words, at)?;
    while words.get(*at) == Some(&"OR") {
        *at += 1;
        fits |= all(words, at)?;
    }
    Some(fits)
}

/// `a AND b`: whether both are.
fn all(words: &[&str], at: &mut usize) -> Option<bool> {
    let mut fits = one(words, at)?;
    while words.get(*at) == Some(&"AND") {
        *at += 1;
        fits &= one(words, at)?;
    }
    Some(fits)
}

fn one(words: &[&str], at: &mut usize) -> Option<bool> {
    let word = *words.get(*at)?;
    *at += 1;
    if word == "(" {
        let fits = any(words, at)?;
        let closed = words.get(*at) == Some(&")");
        *at += 1;
        return closed.then_some(fits);
    }
    if matches!(word, "OR" | "AND" | "WITH" | ")") {
        return None;
    }
    if words.get(*at) == Some(&"WITH") {
        let but = *words.get(*at + 1)?;
        *at += 2;
        return Some(ALLOWED.contains(&&*format!("{word} WITH {but}")));
    }
    Some(ALLOWED.contains(&word))
}

/// What a program of the workspace's own toolchain says.
fn said(dir: &Path, program: &str, args: &[&str]) -> Result<String> {
    let mut command = Command::new(program);
    // This runs by one toolchain, which rustup and cargo hand on; the app for a phone has another.
    command.current_dir(dir).args(args);
    command
        .env_remove("RUSTUP_TOOLCHAIN")
        .env_remove("CARGO")
        .env_remove("RUSTC");
    let out = command.output().map_err(|e| format!("{program}: {e}"))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        return Err(format!("{program} {}: {}", args.join(" "), why.trim()).into());
    }
    Ok(String::from_utf8(out.stdout)?)
}

/// A file's text. One old text of a licence is no UTF-8.
fn read(path: &Path) -> Result<String> {
    let bytes = fs::read(path).map_err(|e| at(path, e))?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

fn at(path: &Path, e: std::io::Error) -> String {
    format!("{}: {e}", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `app/android/make`, a workspace of its own, says which components the app holds.
    #[test]
    fn the_phones_components_are_those_that_it_is_made_with() {
        let make = Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/android/make/src/main.rs");
        let make = read(&make).unwrap();
        let held = make.split('"').filter(|word| word.ends_with(".wasm"));
        assert_eq!(BTreeSet::from_iter(held), BTreeSet::from(PHONES));
    }

    #[test]
    fn the_computers_components_are_those_that_it_is_built_with() {
        let build = Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/desktop/build.rs");
        let build = read(&build).unwrap();
        let held = build.split('"').filter(|word| word.ends_with(".wasm"));
        assert_eq!(BTreeSet::from_iter(held), BTreeSet::from(COMPUTERS));
    }

    /// A directory of made-up crates, gone with the test.
    struct Made(PathBuf);

    impl Made {
        fn new(name: &str) -> Self {
            let dir = format!("bramble-licences-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(dir);
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, path: &str, text: &str) {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        /// The crate at `at`, in the repository `top`.
        fn package(&self, at: &str, top: &str, licence: &str) -> Package {
            let dir = self.0.join(at);
            fs::create_dir_all(&dir).unwrap();
            Package {
                name: at.rsplit('/').next().unwrap().to_owned(),
                version: "1.0.0".to_owned(),
                licence: licence.to_owned(),
                dir,
                top: self.0.join(top),
            }
        }

        fn listed(&self, packages: &[Package]) -> Result<String> {
            let mut list = List::default();
            for one in packages {
                let id = (one.name.clone(), one.version.clone());
                list.packages.insert(id, one.clone());
                list.known.push(one.clone());
            }
            list.by_hand(&self.0.join("hand"))?;
            Ok(list.written())
        }
    }

    impl Drop for Made {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn each_text_is_there_once_under_all_its_names() {
        let made = Made::new("once");
        made.write(
            "hand/by-hand.txt",
            "# Said by hand.\nbare as one\nother bare.txt\n",
        );
        made.write("hand/bare.txt", "Copyright Other\n");
        made.write("one/LICENSE-MIT", "Copyright One\n\nMay be used.\n");
        // The same words, broken into other lines.
        made.write("two/license.txt", "Copyright One\r\nMay be   used.\r\n");
        made.write("two/NOTICE", "Two says this.");
        made.write("many/LICENSE", "Copyright Many");
        // Over a crate that is a repository by itself nobody looks.
        made.write("COPYING", "of nobody here");
        let packages = [
            made.package("one", "one", "MIT"),
            made.package("two", "two", "MIT OR Apache-2.0"),
            made.package("many/crates/three", "many", "ISC"),
            made.package("bare", "bare", "MIT"),
            made.package("other", "other", "Zlib"),
        ];
        let text = made.listed(&packages).unwrap();
        assert_eq!(text.matches("Copyright One").count(), 1);
        assert!(
            text.contains(
                "\nbare 1.0.0 (MIT)\none 1.0.0 (MIT)\ntwo 1.0.0 (MIT OR Apache-2.0)\n\n-"
            )
        );
        for has in [
            "\n\nCopyright One\n\nMay be used.\n",
            "Two says this.",
            "Copyright Many",
            "\nother 1.0.0 (Zlib)\n",
            "Copyright Other",
        ] {
            assert!(text.contains(has), "{has}");
        }
        assert!(!text.contains("of nobody here") && !text.contains('\r'));
        // In whatever order they come.
        let turned: Vec<Package> = packages.iter().rev().cloned().collect();
        assert_eq!(made.listed(&turned).unwrap(), text);
    }

    #[test]
    fn it_fails_at_each_crate_that_is_not_in_order() {
        let made = Made::new("fails");
        made.write("hand/by-hand.txt", "");
        made.write("right/LICENSE", "A text");
        made.write("silent/LICENSE", "A text");
        made.write("copyleft/LICENSE", "A text");
        let why = made.listed(&[
            made.package("right", "right", "MIT"),
            made.package("silent", "silent", ""),
            made.package("copyleft", "copyleft", "MIT AND GPL-3.0-only"),
            made.package("textless", "textless", "MIT"),
        ]);
        let why = why.unwrap_err().to_string();
        let lines: Vec<&str> = why.lines().collect();
        assert_eq!(lines.len(), 3, "{why}");
        assert!(lines[0].starts_with("copyleft 1.0.0: its licence, MIT AND GPL-3.0-only"));
        assert!(lines[1].starts_with("silent 1.0.0: it says no licence"));
        assert!(lines[2].starts_with("textless 1.0.0 (MIT): it carries no text"));
    }

    /// Each program that the terminal's recipe takes, and what OpenSSL's licence wants said first; no other by that licence.
    #[test]
    fn an_images_programs_are_known_by_what_the_recipe_takes() {
        let tree = Path::new(env!("CARGO_MANIFEST_DIR"));
        let recipe =
            read(&tree.join("../components/bramble-terminal/image/terminal.toml")).unwrap();
        let mut list = List::default();
        list.programs(&recipe, &tree.join("licences")).unwrap();
        let text = list.written();
        assert!(
            text.starts_with("This product includes software developed by the OpenSSL Project")
        );
        for has in [
            "Eric Young (eay@cryptsoft.com).\n",
            "\ntoybox 0.8.15 (0BSD)\n",
            "\ncurl 8.11.0 (curl)\n",
            "\nzlib 1.2.12 in curl (Zlib)\n",
            "Rob Landley",
        ] {
            assert!(text.contains(has), "{has}");
        }
        assert!(allowed("OpenSSL").is_err() && allowed("curl").is_err());
        let other = recipe.replacen("be360e78", "00000000", 1);
        let why = List::default().programs(&other, &tree.join("licences"));
        assert!(why.unwrap_err().to_string().contains("SHA-256 00000000"));
    }

    #[test]
    fn a_choice_needs_one_that_fits_and_both_need_both() {
        for fits in [
            "MIT",
            "MIT/Apache-2.0",
            "GPL-2.0-only OR MIT",
            "(MIT OR GPL-2.0-only) AND ISC",
            "Apache-2.0 WITH LLVM-exception OR MPL-2.0",
        ] {
            assert_eq!(allowed(fits), Ok(()), "{fits}");
        }
        for not in [
            "GPL-2.0-only",
            "MIT AND GPL-2.0-only",
            "MIT OR ISC AND",
            "MIT ISC",
            "(MIT",
            "MIT WITH Classpath-exception-2.0",
        ] {
            assert!(allowed(not).is_err(), "{not}");
        }
    }

    #[test]
    fn a_tree_is_followed_from_what_is_wanted() {
        // `b` and what it needs are written once, under `a`, and only named under `other`.
        let tree = "0|a v1.0.0 (/x y/a)\n1|b v2.0.0+c.3\n2|c v3.0.0\n1|d v1.0.0\n\n0|other v1.0.0\n1|b v2.0.0+c.3 (*)\n";
        let names = |wanted: &[&str]| {
            let reached = reached(tree, wanted).unwrap();
            let names: Vec<String> = reached.into_iter().map(|(name, _)| name).collect();
            names.join(" ")
        };
        assert_eq!(names(&["other"]), "b c other");
        assert_eq!(names(&["a"]), "a b c d");
        assert!(reached(tree, &["none"]).is_err());
        assert!(reached("1|a v1.0.0", &["a"]).is_err());
    }

    #[test]
    fn a_composition_names_its_components() {
        let wac = "// new not:this {\nlet a = new wasmnet:netstack { ... };\nlet b = new bramble:node{ x: a.x };\n";
        let found: Vec<String> = instantiated(wac).into_iter().collect();
        assert_eq!(found, ["bramble:node", "wasmnet:netstack"]);
    }

    #[test]
    fn the_compilers_file_is_read_by_its_crates() {
        let html = "<h2>All</h2><h3>\u{1f4e6} a-b-1.2.3+c-4</h3>\n<p><b>License:</b> MIT/Apache-2.0</p>\n<pre>\n&#34;One&#34; &#60;a&#62;\n</pre><pre>Two &#38; &#x;</pre>";
        let [one] = &crates(html)[..] else { panic!() };
        assert_eq!(
            (&*one.name, &*one.called, &*one.licence),
            ("a_b", "a-b 1.2.3+c-4", "MIT/Apache-2.0")
        );
        assert_eq!(one.texts, ["\n\"One\" <a>\n", "Two & &#x;"]);
    }
}
