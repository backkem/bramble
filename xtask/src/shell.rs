//! `cargo run --release -p xtask -- shell <file.wasm>`: a workbench whose work is a plain shell, as one file for
//! `brambled --workbench` (decisions 0096 and 0119). A `build` first: its component and the terminal's image are from there.
//!
//! Its machine is the terminal's (`components/bramble-terminal`, toybox and curl) with what `dev` and `deploy` need: our program
//! `bramble-bench` under the commands' names, a few more of toybox's, and somebody who is not root. The page's terminal is
//! xterm.js (MIT), fetched once and checked by SHA-256. All of it may be passed on; a workbench with a program of
//! somebody else's is made as this one is, by `program`, `workbench` and `devenv`.

use std::fs;
use std::path::Path;

use wasmshim_image_pack::tar::Member;
use wasmshim_image_pack::{Extension, Members, NoFields, Packer, Recipe};

use crate::{Result, devenv, program, workspace};

/// The page's terminal: each file's name there, its URL and its SHA-256.
const PAGE: [(&str, &str, &str); 4] = [
    (
        "page-xterm.js",
        "https://cdn.jsdelivr.net/npm/@xterm/xterm@5.5.0/lib/xterm.js",
        "1f991ac3b4b283ebf96e60ae23a00a52765dd3a2e46fa6fdda9f1aab032f7495",
    ),
    (
        "page-xterm.css",
        "https://cdn.jsdelivr.net/npm/@xterm/xterm@5.5.0/css/xterm.css",
        "ba8e6985669488981ccf40c0cefe3aba80722cb6c92de7ad628b0bd717faf2b6",
    ),
    (
        "page-addon-fit.js",
        "https://cdn.jsdelivr.net/npm/@xterm/addon-fit@0.10.0/lib/addon-fit.js",
        "bdaefa370b1bfc42ee88d46fe6072400902a4d4b2d45cd93438dda9b23c97089",
    ),
    (
        "page-addon-webgl.js",
        "https://cdn.jsdelivr.net/npm/@xterm/addon-webgl@0.18.0/lib/addon-webgl.js",
        "9ffa9ac3ff6d47d4e6216ed1972ca8e0b5336cef744f50ebdc3f67b0ed727cdb",
    ),
];

const DESCRIPTION: &str = "bramble-workbench 1\nname shell\nabout A shell, and the commands that put apps on this box\nversion 1\n";

/// How its machine starts (`bramble_workbench::settings`).
const SETTINGS: &str = "\
bramble-workbench 1
image rootfs.tar
hostname workbench
keep /me
env TERM=xterm-256color
env PATH=/bin
env HOME=/me
env USER=me
option --dns-stub
option 127.0.0.53
option --ns-per-insn
option 0.1
option --quantum
option 100000
run /bin/bramble-bench
arg start
arg /bin/sh
";

/// The commands `bramble-bench` is under its other names (`bramble-workbench-commands`).
const COMMANDS: [&str; 5] = ["apps", "deploy", "dev", "remove", "source-of"];
/// What those ask toybox for, and what a person at a shell does, beside the terminal's own.
const TOOLS: [&str; 17] = [
    "base64",
    "chmod",
    "clear",
    "cp",
    "cut",
    "find",
    "id",
    "ln",
    "mkdir",
    "mv",
    "rm",
    "sed",
    "sha256sum",
    "tail",
    "tar",
    "touch",
    "wc",
];

/// What the terminal's recipe does not say.
struct Ours(Vec<u8>);

impl Extension for Ours {
    type Fields = NoFields;

    fn flatten(own: NoFields, _: Vec<NoFields>) -> NoFields {
        own
    }

    fn after_files(
        &self,
        _: &Packer,
        _: &Recipe<NoFields>,
        members: &mut Members,
    ) -> anyhow::Result<()> {
        let file = |mode, data: &[u8]| Member::File {
            mode,
            data: data.to_vec(),
        };
        members.insert("bin/bramble-bench".to_owned(), file(0o755, &self.0));
        let names = COMMANDS.map(|name| (name, "bramble-bench"));
        for (name, target) in names.into_iter().chain(TOOLS.map(|name| (name, "toybox"))) {
            let target = target.to_owned();
            members.insert(format!("bin/{name}"), Member::Symlink { target });
        }
        for (path, text) in [
            (
                "etc/passwd",
                "root:x:0:0:root:/root:/bin/sh\nme:x:1000:1000::/me:/bin/sh\n",
            ),
            ("etc/group", "root:x:0:\nme:x:1000:\n"),
        ] {
            members.insert(path.to_owned(), file(0o644, text.as_bytes()));
        }
        Ok(())
    }
}

/// Makes the file.
pub(crate) fn make(to: &Path) -> Result<()> {
    let ws = workspace()?;
    let component = ws.components().join("node-bramble-workbench.wasm");
    if !component.is_file() {
        return Err("no workbench: `cargo run -p xtask -- build` first".into());
    }
    let work = ws.target.join("shell");
    fs::create_dir_all(&work)?;
    let commands = work.join("bramble-bench");
    program(
        None,
        "bramble-workbench-commands",
        "bramble-bench",
        &commands,
    )?;

    let recipes = ws.root.join("components/bramble-terminal/image");
    let downloads = ws.target.join("wasmshim-images").join("downloads");
    let packer = Packer::new(&recipes, downloads, work.join("packed"));
    let image = packer
        .build("terminal", &Ours(fs::read(&commands)?))
        .map_err(|e| format!("packing its image: {e:#}"))?;

    let (says, settings) = (work.join("says"), work.join("settings"));
    fs::write(&says, DESCRIPTION)?;
    fs::write(&settings, SETTINGS)?;
    let mut files = Vec::new();
    for (name, url, sha256) in PAGE {
        let bytes = packer
            .fetch(url, sha256)
            .map_err(|e| format!("{name}: {e:#}"))?;
        fs::write(work.join(name), bytes)?;
        files.push(format!("{name}={}", work.join(name).display()));
    }
    files.push(format!("settings={}", settings.display()));
    let image = format!("rootfs.tar={}", image.display());
    let [to, component, says] = [to, &component, &says].map(|p| p.display().to_string());
    let mut args = vec![&to[..], &component, &says];
    args.extend(files.iter().map(String::as_str));
    args.extend(["--pack", &image]);
    devenv::make(&args)
}
