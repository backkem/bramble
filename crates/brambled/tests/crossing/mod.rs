//! What the crossing's checks share (decision 0081, section 4): the boxes of membership version
//! 2 checked in under `tests/cross/v2/` (made once by `brambled` built from `main`, as its README
//! says, by `cross.rs`'s ignored `make_v2_fixtures`), and starting boxes and tools of either
//! release.

#![allow(dead_code, unreachable_pub)]

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::common::{Host, STEP, compile_cache, components, copy_dir, write_key};

/// The boxes of the fixture.
pub const BOXES: u8 = 4;

/// The app the fixture's owner applied: Pages, two replicas, serving the bucket `web`.
pub const APP: &str = "web";

/// The map's values the fixture's owner put, as `put` typed them.
pub const VALUES: [(&str, &str); 2] = [("cross/one", "first-value"), ("cross/two", "second-value")];

/// The objects the fixture's owner made (`object-make <key> <size> 1`).
pub const OBJECTS: [(&str, u32); 2] = [("web/index.html", 1_000), ("web/big", 70_000)];

/// The made-up owner secret of the crossing's mesh: `bramble-owner`'s vectors' `0e`×32, not the
/// other checks' `common::OWNER`. The fixture is checked in and the export carries it, and boxes 1
/// and 2 hold the signaller root `ctl enter` wrote from this key (`meeting/signaller-root`); the
/// export's scan lets through the root of this published made-up key alone (decision 0064).
pub const OWNER: [u8; 32] = [0x0e; 32];

/// The made-up key of the fixture's box 1 (`ctl secret provider`): no provider's.
pub const SECRET: &str = "mu-7d2e9a41c05b3f86e1a4d07c";

/// The lease's made-up issuer, organization and rule (`ctl lease anthropic new federation`).
pub const ISSUER: &str = "https://bramble.invalid/owner/0a0b0c0d";
pub const ORG: &str = "00000000-0000-4000-8000-000000000000";
pub const RULE: &str = "fdrl_01standin";

/// Where the fixture is checked in.
pub fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/cross/v2")
}

/// Pages as a Deployment of two replicas of the tree's image `pages:1`, serving `web`.
pub fn deployment() -> String {
    format!(
        r#"{{"apiVersion": "apps/v1", "kind": "Deployment",
 "metadata": {{"name": "{APP}", "labels": {{"app": "{APP}"}}}},
 "spec": {{"replicas": 2, "selector": {{"matchLabels": {{"app": "{APP}"}}}},
  "template": {{"metadata": {{"labels": {{"app": "{APP}"}}}},
   "spec": {{"containers": [{{"name": "web", "image": "pages:1",
    "env": [{{"name": "app.bramble-app-pages.bucket", "value": "web"}}],
    "ports": [{{"containerPort": 8080}}]}}]}}}}}}}}"#
    )
}

/// The node's text form of a value: printable bytes as they are, others as `%XX`.
pub fn text(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if b.is_ascii_graphic() && !matches!(b, b'%' | b'"' | b'\\' | b'@') {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// A release: its `brambled`, its components, the compile cache its boxes use.
pub struct Release {
    pub program: OsString,
    pub components: PathBuf,
    pub cache: OsString,
}

impl Release {
    /// This tree's.
    pub fn this() -> Release {
        Release {
            program: env!("CARGO_BIN_EXE_brambled").into(),
            components: components(),
            cache: compile_cache(),
        }
    }

    /// Starts box `n` of `ports` with its files in `dir`: every other box a peer host and a node
    /// to dial, the hello off, and `extra` arguments.
    pub fn start(&self, n: u8, dir: &Path, ports: &[u16], extra: &[&str]) -> Host {
        let i = usize::from(n) - 1;
        let mut args: Vec<OsString> = vec![
            "--components".into(),
            self.components.clone().into(),
            "--dir".into(),
            dir.into(),
            "--box".into(),
            n.to_string().into(),
            "--listen".into(),
            format!("127.0.0.1:{}", ports[i]).into(),
            "--hello".into(),
            "off".into(),
            "--compile-cache".into(),
            self.cache.clone(),
        ];
        for (j, p) in ports.iter().enumerate() {
            if j != i {
                args.push("--peer".into());
                args.push(format!("127.0.0.1:{p}").into());
                args.push("--dial".into());
                args.push(format!("203.0.113.{}:7000", j + 1).into());
            }
        }
        args.extend(extra.iter().map(OsString::from));
        Host::spawn_program(
            &self.program,
            None,
            &format!("box {n} ({})", dir.display()),
            &args,
        )
    }

    /// Starts box `n` with its files in `dir` as the release's first minutes start a box: no peer
    /// and no address, the boxes finding each other only by the hello on `hello` (a port of the
    /// check's own) and what their nodes hear on the LAN (decision 0054).
    pub fn start_found(&self, n: u8, dir: &Path, hello: u16) -> Host {
        let args: Vec<OsString> = vec![
            "--components".into(),
            self.components.clone().into(),
            "--dir".into(),
            dir.into(),
            "--box".into(),
            n.to_string().into(),
            "--hello".into(),
            hello.to_string().into(),
            "--compile-cache".into(),
            self.cache.clone(),
        ];
        Host::spawn_program(
            &self.program,
            None,
            &format!("box {n} ({})", dir.display()),
            &args,
        )
    }

    /// `brambled ctl <args>`, run to its end; the tool and its exit code.
    pub fn ctl(&self, name: &str, args: &[&OsStr]) -> (Host, Option<i32>) {
        let mut all: Vec<OsString> = vec!["ctl".into()];
        all.extend(args.iter().map(|a| a.to_os_string()));
        let mut tool = Host::spawn_program(&self.program, None, name, &all);
        tool.close_stdin();
        let code = tool.exited(STEP * 2);
        (tool, code)
    }
}

/// The owner's key file under `root`: [`OWNER`]'s text, readable by its owner only.
pub fn key_file(root: &Path) -> PathBuf {
    key_file_of(root, "owner.key", &OWNER)
}

/// A key file `name` under `root` holding `secret`'s text, readable by its owner only.
pub fn key_file_of(root: &Path, name: &str, secret: &[u8; 32]) -> PathBuf {
    let file = root.join(name);
    let secret = bramble_owner::OwnerSecret::from_bytes(secret);
    write_key(&file, &format!("{}\n", bramble_owner::encode(&secret)));
    file
}

/// The mesh [`OWNER`]'s seed founds, in hex: the crossing's new mesh.
pub fn owner_mesh() -> String {
    let secret = bramble_owner::OwnerSecret::from_bytes(&OWNER);
    hex(bramble_owner::mesh(&secret).as_bytes())
}

/// The signaller root text [`OWNER`] gives (what `ctl enter` wrote on boxes 1 and 2).
pub fn owner_root() -> String {
    let secret = bramble_owner::OwnerSecret::from_bytes(&OWNER);
    bramble_owner::encode_root(&bramble_owner::signaller_root(&secret))
}

/// Lower-case hex.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The fixture's boxes copied under `root`: `root/box<n>`.
pub fn copy_fixtures(root: &Path) -> Vec<PathBuf> {
    (1..=BOXES)
        .map(|n| {
            let dir = root.join(format!("box{n}"));
            copy_dir(&fixtures().join(format!("box{n}")), &dir);
            private(&dir);
            dir
        })
        .collect()
}

/// A checkout gives every file of the fixture the mode git keeps (`644` under the usual umask),
/// and a box refuses to start with a secret or a lease others can read: on Unix, the box's
/// secrets and leases are made its user's alone again, as the box that wrote them had them
/// (folders `700`, files `600`). Windows checks neither.
fn private(dir: &Path) {
    #[cfg(unix)]
    for folder in ["secrets", "leases"] {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = dir.join(folder);
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        let mode = |p: &Path, m: u32| {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(m))
                .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        };
        mode(&folder, 0o700);
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_file()) {
                mode(&entry.path(), 0o600);
            }
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// What the fixture's boxes said before they were stopped (`tests/cross/v2/before.txt`): each
/// line's first word, then the rest.
pub fn before() -> Vec<(String, String)> {
    std::fs::read_to_string(fixtures().join("before.txt"))
        .expect("tests/cross/v2/before.txt")
        .lines()
        .filter_map(|l| l.split_once(' '))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

/// The values of `kind` in [`before`].
pub fn before_of(kind: &str) -> Vec<String> {
    before()
        .into_iter()
        .filter(|(k, _)| k == kind)
        .map(|(_, v)| v)
        .collect()
}
