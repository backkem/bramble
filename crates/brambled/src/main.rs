//! `brambled`, the native host of a Bramble box: wasmnet's fabric with the composed node in one
//! process, paced by the wall clock, the node's disks kept as files, its edge a tunnel of frames
//! to other hosts over UDP (decisions 0051 and 0053).
//!
//! The host itself is the library `bramble-native-host` (decision 0086); this program is what is
//! a program's: its arguments, its release's components, the per-user compile cache, stdin, the
//! signals, the ctl server and the owner's tools, and the words that name its commands.
//!
//! ```text
//! brambled --components <dir> --dir <box dir> --box <N> [--listen <ip:port>]
//!          [--peer <ip:port>]... [--dial <203.0.113.M:7000>]... [--hello <port>|off] [--lan <ip>]
//!          [--discovery mdns|off] [--image <image>=<value>]... [--ctl <ip:port>] [--daemon]
//!          [--way-out any|loopback|none|<address>/<length>,...] [--relay <URL>]
//!          [--allow '<out rule>']... [--grant '<app grant>']
//!          [--roots <PEM file>] [--meet <relay URL> [--stun <host>:<port>]]
//!          [--compile-cache <dir>|off] [--localhost <port>] [--name <name>]
//!          [--sign-in sha256:<hex> --sign-in-host <host>:<port>]
//!          [--workbench <dir|file.wasm> [--beside <name>=<dir|file.wasm>]... [--opened-at <port>] [--shut]]
//! brambled ctl <box dir>
//! brambled ctl <box dir> enter <key file>
//! brambled ctl <box dir> join [<code>|-] [--name <name>]
//! brambled ctl <box dir> remove <node id> [<key file>]
//! brambled ctl <box dir> leave --for-good
//! brambled ctl <box dir> image <key file> <file> [--name sha256:<hex>] [--apply <deployment file>]
//! brambled ctl <box dir> put <key file> <file> <bucket>/<key> [--type <content type>]
//! brambled ctl <box dir> made <app> <key file> [--prefix <prefix>] [--remove]
//! brambled ctl <box dir> secret <name> <file>|-|--remove
//! brambled ctl <box dir> lease <name> new federation --issuer <url> [--subject <subject>]
//! brambled ctl <box dir> lease <name> set <setting>=<value>...|show|--remove
//! brambled ctl <box dir> sign-in <lease> [--workspace <id>] [--remove]
//! brambled ctl <box dir> devenv [add <file.wasm> | remove <name>]
//! brambled ctl <box dir> workbench address
//! brambled ctl jwks <box dir>...
//! brambled key new <key file>
//! brambled admit [--meet <relay URL>] <key file> <node id>
//! brambled --version
//! ```
//!
//! `--components` defaults to `components/` beside the executable for a release's binary,
//! checked against the manifest the release was built with, and to `target/components` for a
//! build tree's (`components`, decision 0066). An app's own image is not a file of the box's: it
//! reaches the box through the store, by its hash (decision 0070), and the node hands it to the
//! fabric, which supplies it to wasmnet (`components.supply`, granted to the node alone, admitted
//! as an ordinary device's imports are; wasmnet's bounds: 16 MiB a component, 8 at once).
//! The box's sign-in device is supplied the same way (`--sign-in`, decision 0091: `sign_in`).
//!
//! The box is what `bramble-box` says a box is (decision 0057): its node at `10.0.0.<N>/24`
//! with its store interface, its layer 7 router and its app space, its system and app
//! segments, on a switch whose edge ports are tunnels to the peer hosts. The node makes its
//! router and its replicas from the components named by its images (the tree's, and any
//! `--image`), read from `--components` when the box starts. Besides the peers given, the host finds the other hosts on its LAN by a hello on a
//! multicast group (`--hello`, on by default, on the interface `--lan`: loopback only), and the
//! node says itself there by mDNS and hears the other boxes (decision 0054). Its disks are
//! directories in the box's directory (`files`). The owner's console is
//! stdin and stdout, and any `ctl` client (`ctl`): a line in is a line for the node (`enter`,
//! `invite`, `join <invite>`, ...), each line the node writes comes out as it is, and `host stats`
//! and `host quit` speak to the host. What the box's apps write comes out as `host app-line box=<N>
//! app=<a> replica=<r> text=...`, bounded, seen by whoever sees the console (decision 0101). The end
//! of stdin stops the host, unless it runs with
//! `--daemon`, which reads no stdin. The host prints `host ready ...` once the box is built.
//!
//! A stop is orderly (decision 0063): `host quit`, the end of stdin, and the signals the host can
//! catch (Ctrl-C and Ctrl-Break on Windows; SIGINT, SIGTERM and SIGHUP on Unix) each tell the node
//! `leave`, so that the other boxes see it `down` at once and take its copies, and the host prints
//! `host leaving`, goes on until 500 ms after the node's `reply command=leave` (2 s at most), tells
//! it `close`, so that no link of it is left at another box, and exits 100 ms later; a second stop
//! meanwhile exits at once. A console closed on Windows, a kill that cannot be caught, or a pulled
//! plug end the box at once: to the others it vanished, and they take its copies once they see it
//! `down`, 15 s after its last beat. `leave` typed on the console (or
//! through `ctl`) is the node's own line: the box says it is leaving and goes quiet, but keeps
//! running, and is `up` again after the quiet time; `host quit` through `ctl` is the orderly
//! stop.
//!
//! **The way out** (decision 0067), off by default. `--way-out <destinations>` makes the box's
//! router wasmnet's `router-uplink` and grants the host's own sockets to it and to no other device,
//! deny by default but for what the value names (`way_out`: `any` public address, the machine's
//! own `loopback`, a prefix, or `none`); the uplink's egress rules are the node's
//! (`bramble_box::UPLINK_RULES`). The box's HTTP edge device then makes real requests
//! (`bramble-http-client`, TLS with Mozilla's roots, and those of `--roots <PEM file>` for a
//! private relay or a check). `--relay <URL>` writes the node's one layer 7 rule (the meeting
//! device to that relay); without a way out such a request is answered `502` by the node.
//! Built with the cargo feature `probe` (never a release), `host probe <key>=<value> ...` on the
//! console makes a device that tries the way out from the meeting device's address, for checks
//! (`bramble-way-out-probe`, not in a release).
//!
//! **The mesh's apps in this machine's browser** (decision 0092), off by default. `--localhost
//! <port>` opens that port of `127.0.0.1` and of `::1`, where the machine has it, and of no other
//! address, and leads each connection to the box's own layer 7 router: `http://noticeboard.localhost:<port>/` is the app that states the LAN
//! name `noticeboard`, or the app of that name, wherever its replicas run. The host says each app
//! it opens: `host app name=board url=http://noticeboard.localhost:47080/ ready=1 wanted=2`. Port
//! 0 is any free one. A port another program has at either address is said and tried again. Every program of this machine reaches the port, whoever's it is, as every device of a LAN
//! reaches a box there, so an app of the mesh is open to all who have an account on it: do not open it on a machine others use; a page of another web site open in the browser does not (the access core
//! refuses it).
//!
//! **A workbench** (decision 0096), off by default. `--workbench <dir>` starts the device in that
//! directory, which its owner works at: `workbench.wasm`, composed with its netstack, and `files/`,
//! which it reads and nothing writes. Its page is at `http://workbench.localhost:<port>/`,
//! the port `--localhost`'s, and answers only the box's owner (decision 0127): `brambled ctl <dir> workbench address`
//! prints the address that opens it, good once and for ten minutes; the browser it was opened in stays let in. Every request
//! to it wants what `<box>/workbench-key` makes: a file for its owner alone (`0600`; on Windows whoever may read the
//! box's directory reads it, so keep that within your own user's). It reaches the Internet, by `--way-out`,
//! and nothing of the networks this machine is on, whatever `--way-out` names. What lasts of it is
//! in `<box>/workbench/`: another version of it is another directory over the same box. One file may be all of
//! it, `--workbench <file.wasm>` (decision 0119): it stays where it is, and is read as it is needed.
//! The box runs from the start: the workbench's code, and that of the devices beside it, is made machine code
//! meanwhile, and lines `host making component=workbench done=<n> of=<n>` and the page say how far that is. What
//! cannot be made is left out, and said. `host make <dir|file.wasm>` does it for the workbench of the box's next start,
//! while this one works; `host make nothing` gives that up.
//! It puts apps of its own on the box, their names beginning with `lab-`, at most twenty (decision 0104): the
//! app grant of `--grant`, below, which a box with a workbench has without it.
//!
//! `--opened-at <port>`: the port the owner's browser opens the box's pages at, if it is not `--localhost`'s
//! (a tunnel's), for the addresses the workbench tells of its apps.
//!
//! `--shut`: the workbench may connect to nothing, not the Internet, a device beside it or the box's store, until
//! its owner types `workbench open` (`brambled ctl <dir>`). `workbench shut` does it while the box runs: what the
//! workbench has open ends within ten seconds, and its page stays. A start without the flag begins open.
//!
//! `--beside <name>=<dir|file.wasm>`, up to eight times, gives the workbench a device to use, and nobody else
//! (0096, section 5): the directory holds `device.wasm`, its `files/`, and `port`, the number of the
//! port it serves; or it is a development environment's one file (0117), as `ctl devenv add` installs it. The
//! workbench reaches that port as `<name>`; the device reaches nothing. What lasts of it is in `<box>/beside-<name>/`.
//!
//! **The box's name** (decision 0093). `--name <name>` gives the box a name for people to read
//! (1 to 32 characters of plain text): every member shows it beside the box's node id, and
//! nothing finds a box or lets it in by it. None by default, and none is made up: the machine's
//! host name would tell the mesh what its owner did not choose to tell. The box keeps its name
//! without `--name` at the next start; `name <text>` on the console changes it (a space as `%20`),
//! `name ""` takes it away, `name` says it. `ctl <dir> join` gives the box the `--name` typed
//! there. The node says each box's name when it is another: `named node=<id> name=<text>`.
//!
//! **A visitor** (decision 0068, `visit`): `host visit <line>` hands `<line>` to a device that
//! asks a box's layer 7 router for an app's pages (`bramble-client`'s commands, as
//! `get g1 10.0.0.1:80 / host=web body=head`), made at the first, its answers said as
//! `host v<i> response ...`; it stands on the box's LAN at `10.0.0.<100 + N>` and
//! `fd00:1a::100:<N>`. `host visit-frame <k>` through `ctl` hands it a frame of the `k` bytes
//! that follow (decision 0072, part B); `host visit owner` is refused. Its component,
//! `node-bramble-client.wasm`, is in a release's components, read and checked when the box
//! starts, compiled at the first `host visit`. A stopgap: host code that goes when decision
//! 0055's forward exists.
//!
//! **Meeting** (decision 0067, section 11.9), off by default. `--meet <relay URL>` is `--relay`
//! with that URL and, unless `--way-out` is given, `--way-out any` (every public address and
//! names; a relay on a private address needs `--way-out <address>/<length>`, one on this machine
//! `--way-out loopback` and the URL at `198.51.100.1`, the inside address of the machine's
//! loopback, with `--roots` for its authority). The node starts its place's meeting device and
//! home router through its fabric; the host keeps the place's ground (`<dir>/ground`, drawn once)
//! and serves the meeting device its own disk, `<dir>/meeting/`, where `ctl enter` writes the
//! signaller root (`meet`). The box is then reachable at its home router's outer address on the
//! key's shared Internet; another box on the same LAN must not meet too (one home router per LAN).
//! Its peers are offered the address its router's uplink sees (on a home network, the machine's
//! LAN address) and, with `--stun <host>:<port>`, the address that STUN server sees, asked through
//! the uplink (section 11.10): what a box or a tab at another home reaches. The meeting device's
//! own lines (`peers-gathered`, `peers-unlinked`, ...) come out as `host m<i> <line>`.
//!
//! **The compile cache** (decision 0069). What wasmtime compiles from a component is kept, by the
//! SHA-256 of the bytes the box read and checked, in the user's own cache directory
//! (`<the platform's per-user cache>/bramble/compile-cache`, never in the box's directory), so a
//! box's next start, and a replica of an image compiled before, loads it instead of compiling
//! it. `--compile-cache <dir>` names another directory, `--compile-cache off` keeps nothing. A
//! directory the host cannot make or write, or on Unix one that is not the user's or that others
//! may write, is not used: the host says `host compile-cache-unusable` with the reason and runs
//! without one. `host ready` and `host stats` end with `compile-cache=<dir>|off compiled=<n>
//! cached=<n>` (`compile`).
//!
//! What the host provides, item by item, is decision 0053's table.
//!
//! `brambled ctl <box dir> enter <key file>` is the owner's tool, not the host: it reads an owner
//! secret text from the file, asks the box its node id, makes the box's admission off the box
//! and types `enter` with it (decision 0064). The secret never reaches the box's process; the tool
//! reads it on the box's machine. Once the box entered it writes the key's signaller root, never the
//! secret, to `<dir>/meeting/signaller-root` (decision 0067, section 1). The admission is the
//! access core's (decision 0081): the mesh's seed and the owner's membership grant of the node.
//!
//! `brambled admit <key file> <node id>` makes the same admission for a box `ctl` cannot reach (a
//! phone's app, decision 0086), the node id as its screen shows it, and prints `enter <admission>`
//! alone on standard output, the node's short id and the mesh's mark on standard error, for the
//! owner to compare with the box's screen. The line is no secret and admits that node alone
//! (`ctl::admit`). With `--meet <relay URL>` a second line follows, `meet <signaller root>
//! relay=<URL>`, for the box to meet its key's places there (decision 0089): the root is that
//! line's secret, never the key.
//!
//! `brambled ctl <box dir> remove <node id> <key file>` is the owner's removal of a box (decision
//! 0081, section 6): the tool asks the box what binds the node's key, signs the taking back with
//! the key here, off the box, and types it; the box's core takes it or refuses it, in its words.
//! Without a key file it is the box's own act, its node signing: taken only for a box it admitted
//! (it took the join and signed the membership) or invited (the join presented its invite,
//! whoever took it), or one admitted or invited by a box it admitted, and so on down (the owner's
//! answer of 2026-12-15). `brambled ctl <box dir> leave --for-good` takes back the box's own key:
//! it can never be a member again (`ctl::remove`, `ctl::leave_for_good`).
//!
//! `brambled ctl <box dir> image <key file> <file>` is the owner's tool that puts an app's image
//! into the store by its hash (decision 0070), and with `--apply <file>` applies the Deployment in
//! the file, `{image}` in it replaced by the image's reference. It signs its one `PUT` itself
//! and pipes one line carrying that signature, then the file in frames, to the visitor, whose
//! `bramble-client` does the rest (`ctl::image`). As with `enter`, the owner's key never reaches
//! the box's process (decision 0072, part B); no size of ours bounds the file.
//!
//! `brambled ctl <box dir> put <key file> <file> <bucket>/<key>` is the owner's write of one
//! file at one key, waiting for `safe` (decision 0073: what a script app's build and deploy write):
//! the same pipe as `image`'s, with one `put` line in place of the `image` line (`ctl::put`).
//!
//! `--allow '<out rule>'` is one of the owner's out rules (decision 0074), its fields as
//! `bramble-out-rules` writes them without `out-rule 1` before them; a start with one that does
//! not decode is refused, naming the field. `brambled ctl <box dir> secret <name> <file>` (or `-`,
//! piped in; or `--remove`) writes the secret a rule names to `<dir>/secrets/<name>`, the HTTP
//! edge device's own disk: the tool writes the file itself, so the value never reaches the box's
//! process over `ctl`, in an argument or in a line (`secrets.rs`).
//!
//! An out rule may name a lease in place of a secret (`lease=<name>`, decision 0078): a value made
//! for the occasion that the edge device gets and renews itself. `brambled ctl <box dir> lease
//! <name> new federation --issuer <url> [--subject <subject>]` draws the box's own federation key
//! and writes it, with the issuer and the subject, to `<dir>/leases/<name>`, the edge device's
//! other disk; `... set organization=<uuid> rule=<fdrl_...> [account=...] [workspace=...]
//! [token-url=...]` sets the provider's ids once the owner has made them, `... show` prints the
//! settings, the key id and the public key, and `... --remove` deletes it. `brambled ctl jwks
//! <box dir>...` prints the `keys` array of those boxes' public keys, for the issuer the owner
//! registers in the provider's Console (`leases.rs`). No private key is printed or sent.
//!
//! `--grant '<app grant>'` (decision 0077, a shortcut) lets one app apply apps of its own within
//! bounds: `app=agent prefix=agent-made- count=3 replicas=2 image=sha256:<hex>`, the fields of
//! `bramble-access`'s app grant. One a box; refused at the start, naming the field, when it does
//! not decode, and naming the rule when its prefix covers an app an `--allow` rule names. Its
//! node alone reads it; a restart without it takes it back, and what was made stays (`grant.rs`).
//! `service=workbench` in place of `app=` gives it to the workbench, and `image=any` allows any image.
//! `brambled ctl <box dir> made <app> <key file>` is the owner's one command over what was made
//! (`ctl/made.rs`): it lists each name under the prefix (the box's grant's, which `host grant`
//! says, or `--prefix`) with its state and bytes, and with `--remove` deletes them, every request
//! signed by the tool as `ctl put` signs its one.

mod cache;
mod ctl;
mod devenv;
mod grant;
mod key;
mod leases;
mod release;
mod secrets;
mod sign_in;
mod signals;
mod workbench;

use std::cell::OnceCell;
use std::io::{BufRead as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use bramble_native_host::{self as host, Console, Handle, Ready, edge, way_out};

/// A name typed for a box, if it is one.
fn name(text: &str) -> Result<host::Name, String> {
    host::Name::new(text).ok_or_else(|| format!("--name: {}", host::name::RULE))
}

/// `ctl <dir> join`'s arguments: `--name <name>` anywhere, the code's words (its text has a
/// space: quoted or not), or `-` or nothing for standard input.
fn join_args(
    dir: &str,
    a: Option<String>,
    b: Option<String>,
    rest: impl Iterator<Item = String>,
) -> Result<(), String> {
    let mut words = Vec::new();
    let mut name = None;
    let mut all = [a, b].into_iter().flatten().chain(rest);
    while let Some(w) = all.next() {
        if w == "--name" {
            name = Some(all.next().ok_or("--name needs a name")?);
        } else {
            words.push(w);
        }
    }
    let code = words.join(" ");
    let code = (!code.is_empty()).then_some(code);
    let name = name.as_deref().map(self::name).transpose()?;
    ctl::join(&PathBuf::from(dir), code.as_deref(), name)
}

/// `ctl <dir> image <key file> <file>` and its options.
fn image_args(
    dir: &str,
    key: &str,
    file: &str,
    mut rest: impl Iterator<Item = String>,
) -> Result<(), String> {
    let (mut name, mut apply) = (None, None);
    while let Some(flag) = rest.next() {
        let value = rest.next().ok_or(format!("{flag}: a value"))?;
        match flag.as_str() {
            "--name" => name = Some(value),
            "--apply" => apply = Some(PathBuf::from(value)),
            _ => return Err(format!("{flag}: not an option of ctl image")),
        }
    }
    let path = PathBuf::from;
    ctl::image(
        &path(dir),
        &path(key),
        &path(file),
        name.as_deref(),
        apply.as_deref(),
    )
}

/// `ctl <dir> put <key file> <file> <bucket>/<key>` and its option.
fn put_args(
    dir: &str,
    key: &str,
    file: &str,
    mut rest: impl Iterator<Item = String>,
) -> Result<(), String> {
    let at = rest
        .next()
        .ok_or("ctl put: <bucket>/<key> after the file")?;
    let mut content_type = None;
    while let Some(flag) = rest.next() {
        let value = rest.next().ok_or(format!("{flag}: a value"))?;
        match flag.as_str() {
            "--type" => content_type = Some(value),
            _ => return Err(format!("{flag}: not an option of ctl put")),
        }
    }
    let path = PathBuf::from;
    ctl::put(
        &path(dir),
        &path(key),
        &path(file),
        &at,
        content_type.as_deref(),
    )
}

/// `ctl <dir> made <app> <key file>` and its options.
fn made_args(
    dir: &str,
    app: &str,
    key: &str,
    mut rest: impl Iterator<Item = String>,
) -> Result<(), String> {
    let (mut prefix, mut remove) = (None, false);
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "--remove" => remove = true,
            "--prefix" => prefix = Some(rest.next().ok_or("--prefix: a value")?),
            _ => return Err(format!("{flag}: not an option of ctl made")),
        }
    }
    ctl::made(
        &PathBuf::from(dir),
        app,
        &PathBuf::from(key),
        prefix.as_deref(),
        remove,
    )
}

/// What `brambled ctl` says when its arguments are none of its commands.
const USAGE: &str = "usage: brambled ctl <box dir>, brambled ctl <box dir> enter <key file>, \
     brambled ctl <box dir> remove <node id> [<key file>] (with the owner's key file, the owner \
     removes any box; without, the box removes one it admitted or invited), \
     brambled ctl <box dir> leave --for-good (the box's key is taken back for good), \
     brambled ctl <box dir> cross <key file> \
     [--leave-out <node id>]... (a mesh of membership version 2 crosses to the key's mesh), \
     brambled ctl <box dir> image <key file> <file> [--name sha256:<hex>] \
     [--apply <deployment file>], brambled ctl <box dir> put <key file> <file> \
     <bucket>/<key> [--type <content type>], brambled ctl <box dir> made <app> <key file> \
     [--prefix <prefix>] [--remove], brambled ctl <box dir> secret <name> \
     <file>, - (piped in) or --remove, brambled ctl <box dir> lease <name> new \
     federation --issuer <url> [--subject <subject>], set <setting>=<value>..., show \
     or --remove, brambled ctl <box dir> sign-in <lease> [--workspace <id>] [--remove], \
     brambled ctl <box dir> devenv [add <file.wasm> | remove <name>], \
     brambled ctl <box dir> workbench address, \
     or brambled ctl jwks <box dir>...";

/// `ctl <dir> cross <key file> [--leave-out <node id>]...`'s arguments.
fn cross_args(dir: &str, key: &str, mut rest: impl Iterator<Item = String>) -> Result<(), String> {
    let mut leave_out = Vec::new();
    while let Some(flag) = rest.next() {
        match (flag.as_str(), rest.next()) {
            ("--leave-out", Some(node)) => leave_out.push(node),
            _ => return Err(USAGE.to_owned()),
        }
    }
    ctl::cross(&PathBuf::from(dir), &PathBuf::from(key), &leave_out)
}

/// What a box of membership version 2 says while it waits for its owner's crossing, and after
/// (decision 0081, section 4): the node's `crossing-…` and `crossed` lines as the owner's words,
/// with what to type at this box.
pub(crate) fn crossing_line(line: &str, dir: &std::path::Path) -> Option<String> {
    let field = |key: &str| {
        line.split(' ')
            .find_map(|w| w.trim_end().strip_prefix(key)?.strip_prefix('='))
            .map(|v| v.get(..8).unwrap_or(v).to_owned())
            .unwrap_or_default()
    };
    let dir = dir.display();
    let kind = line.split(' ').next()?.trim_end();
    Some(match kind {
        "crossing-awaiting" => format!(
            "host crossing awaiting: this box was a member of mesh {} in membership version 2 \
             ({} members) and waits for its owner to cross it to mesh {}; at this box or another \
             of the mesh, type: brambled ctl <box dir> cross <owner key file> (here: brambled ctl \
             {dir} cross <owner key file>); the other boxes follow",
            field("from"),
            field("members"),
            field("mesh")
        ),
        "crossing-claimed" => format!(
            "host crossing claimed: this box was a member of mesh {}, which a box claimed in \
             membership version 2 and no owner key roots; it does not cross by itself: make an \
             owner key once (brambled key new <key file>) and enter each box (brambled ctl {dir} \
             enter <key file>)",
            field("from")
        ),
        "crossing-left-out" => format!(
            "host crossing left-out: mesh {} crossed to mesh {} without this box; if it is to be \
             a member, its owner enters it: brambled ctl {dir} enter <owner key file>",
            field("from"),
            field("mesh")
        ),
        "crossed" => format!(
            "host crossed: this box is a member of mesh {}, crossed from mesh {} of membership \
             version 2; what it held it holds",
            field("mesh"),
            field("from")
        ),
        _ => return None,
    })
}

/// What a new box says once it is ready (decision 0081): what its owner types to make it a
/// member, as the release's first five minutes do.
fn new_box_line(dir: &std::path::Path) -> String {
    format!(
        "host new-box: this box is in no mesh. Its owner enters it: brambled key new <key file> \
         (once, for a new mesh), then brambled ctl {} enter <key file>; or a member's invite is \
         typed to it: join <invite>",
        dir.display()
    )
}

/// What `brambled --help` prints: the commands, and who may remove a box.
const HELP: &str = "\
brambled --components <dir> --dir <box dir> --box <N> [--listen <ip:port>] [--peer <ip:port>]...
         [--dial <203.0.113.M:7000>]... [--hello <port>|off] [--lan <ip>] [--discovery mdns|off]
         [--image <image>=<value>]... [--ctl <ip:port>] [--daemon]
         [--way-out any|loopback|none|<address>/<length>,...] [--relay <URL>]
         [--allow '<out rule>']... [--grant '<app grant>'] [--roots <PEM file>]
         [--meet <relay URL> [--stun <host>:<port>]] [--compile-cache <dir>|off]
         [--localhost <port>] [--name <name>]
         [--sign-in sha256:<hex> --sign-in-host <host>:<port>]
         [--workbench <dir|file.wasm> [--beside <name>=<dir|file.wasm> ...] [--opened-at <port>] [--shut]]
brambled key new <key file>
brambled admit [--meet <relay URL>] <key file> <node id>
                                              the line that enters a box out of ctl's reach (a phone):
                                              `enter <admission>`, for that node alone; with
                                              --meet, `meet <root> relay=<URL>` after it
brambled ctl <box dir>                        the box's console
brambled ctl <box dir> enter <key file>       enter the box into the mesh of the key
brambled ctl <box dir> join [<code>|-] [--name <name>]
                                              join a mesh by the code a tab of its owner
                                              shows (from standard input for - or none)
brambled ctl <box dir> remove <node id> <key file>
                                              the owner removes a box of the mesh
brambled ctl <box dir> remove <node id>       the box removes a box it admitted (it took
                                              the join) or invited (the join was on its
                                              invite), or one admitted or invited by a box
                                              it admitted, and so on down
brambled ctl <box dir> leave --for-good       the box's key is taken back: it can never be a
                                              member again
brambled ctl <box dir> cross <key file> [--leave-out <node id>]...
                                              cross a mesh of membership version 2 to the
                                              key's mesh: at one box, the others follow
brambled ctl <box dir> image <key file> <file> [--name sha256:<hex>] [--apply <deployment file>]
brambled ctl <box dir> put <key file> <file> <bucket>/<key> [--type <content type>]
brambled ctl <box dir> made <app> <key file> [--prefix <prefix>] [--remove]
brambled ctl <box dir> secret <name> <file>|-|--remove
brambled ctl <box dir> lease <name> new federation --issuer <url> [--subject <subject>]
brambled ctl <box dir> lease <name> set <setting>=<value>...|show|--remove
brambled ctl <box dir> sign-in <lease> [--workspace <id>] [--remove]
brambled ctl <box dir> devenv                 the development environments installed beside the
                                              workbench (devenv add <file.wasm>, devenv remove
                                              <name>); one counts from the next start
brambled ctl <box dir> workbench address      the address that opens the box's workbench in a
                                              browser: good once, for ten minutes
brambled ctl jwks <box dir>...
brambled --version
A removed box, and one that left for good, can never be a member again under its key: start it
with a new directory and enter it, and it is a new node.";

fn main() {
    let mut argv = std::env::args().skip(1);
    let result = match argv.next().as_deref() {
        Some("ctl") => match (argv.next(), argv.next(), argv.next(), argv.next()) {
            (Some(jwks), a, b, c) if jwks == "jwks" => {
                leases::jwks([a, b, c].into_iter().flatten().chain(argv))
            }
            (Some(dir), None, None, None) => ctl::client(&PathBuf::from(dir)),
            (Some(dir), Some(enter), Some(file), None) if enter == "enter" => {
                ctl::enter(&PathBuf::from(dir), &PathBuf::from(file))
            }
            (Some(dir), Some(join), code, name) if join == "join" => {
                join_args(&dir, code, name, argv)
            }
            (Some(dir), Some(remove), Some(node), key) if remove == "remove" => {
                match (key, argv.next()) {
                    (key, None) => ctl::remove(
                        &PathBuf::from(dir),
                        &node,
                        key.map(PathBuf::from).as_deref(),
                    ),
                    _ => Err(USAGE.to_owned()),
                }
            }
            (Some(dir), Some(cross), Some(key), first) if cross == "cross" => {
                cross_args(&dir, &key, first.into_iter().chain(argv))
            }
            (Some(dir), Some(leave), Some(flag), None)
                if leave == "leave" && flag == "--for-good" =>
            {
                ctl::leave_for_good(&PathBuf::from(dir))
            }
            (Some(dir), Some(image), Some(key), Some(file)) if image == "image" => {
                image_args(&dir, &key, &file, argv)
            }
            (Some(dir), Some(put), Some(key), Some(file)) if put == "put" => {
                put_args(&dir, &key, &file, argv)
            }
            (Some(dir), Some(made), Some(app), Some(key)) if made == "made" => {
                made_args(&dir, &app, &key, argv)
            }
            (Some(d), Some(s), Some(n), Some(f)) if s == "secret" => {
                secrets::secret(&d, &n, &f, argv)
            }
            (Some(d), Some(word), Some(what), None) if word == "workbench" && what == "address" => {
                workbench::address(&d)
            }
            (Some(d), Some(word), first, second) if word == "devenv" => {
                let words: Vec<_> = first.into_iter().chain(second).chain(argv).collect();
                devenv::ctl(&d, &words)
            }
            (Some(d), Some(l), Some(n), Some(verb)) if l == "lease" => {
                leases::lease(&d, &n, &verb, argv)
            }
            (Some(d), Some(s), Some(lease), fourth) if s == "sign-in" => {
                sign_in::ctl(&d, &lease, fourth.into_iter().chain(argv))
            }
            _ => Err(USAGE.to_owned()),
        },
        Some("admit") => {
            let rest: Vec<String> = argv.collect();
            match rest
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .as_slice()
            {
                [key, node] => ctl::admit(&PathBuf::from(key), node, None),
                ["--meet", relay, key, node] => ctl::admit(&PathBuf::from(key), node, Some(relay)),
                _ => Err(
                    "usage: brambled admit [--meet <relay URL>] <key file> <node id>".to_owned(),
                ),
            }
        }
        Some("key") => match (argv.next().as_deref(), argv.next(), argv.next()) {
            (Some("new"), Some(file), None) => key::new(&PathBuf::from(file)),
            _ => Err("usage: brambled key new <key file>".to_owned()),
        },
        Some("--help" | "-h") => {
            println!("{HELP}");
            Ok(())
        }
        Some("--version") if argv.next().is_none() => {
            println!("{}", release::version());
            Ok(())
        }
        _ => run(),
    };
    if let Err(message) = result {
        eprintln!("brambled: {message}");
        std::process::exit(1);
    }
}

/// The command line.
struct Args {
    /// `--components`; `None`: the default (`components::Components::open`).
    components: Option<PathBuf>,
    dir: Option<PathBuf>,
    n: u8,
    listen: SocketAddr,
    peers: Vec<SocketAddr>,
    dial: Vec<String>,
    /// The hello's port; `None`: no hello (`--hello off`).
    hello: Option<u16>,
    /// The interface the hello is said and heard on.
    lan: Ipv4Addr,
    ctl: SocketAddr,
    daemon: bool,
    /// The node says itself by mDNS and hears the other boxes (`--discovery off`: not).
    discovery: bool,
    /// Images beyond the tree's: `(image, value)`.
    images: Vec<(String, String)>,
    /// `--way-out`: what the host's grant to the box's router allows.
    way_out: Option<way_out::Grant>,
    /// `--relay`: the out side's one rule.
    relay: Option<String>,
    /// `--allow`: the owner's out rules, each written whole (decision 0074).
    allow: Vec<String>,
    /// `--grant`: the owner's app grant, written whole (decision 0077, a shortcut).
    grant: Option<String>,
    /// `--roots`: a PEM file of certificate authorities for the box's HTTP client.
    roots: Option<PathBuf>,
    /// `--meet`: the box meets its key's other places at this relay.
    meet: Option<String>,
    /// `--stun`: the STUN server its peers ask besides the uplink.
    stun: Option<bramble_box::Stun>,
    /// `--compile-cache`: where compiled components are kept (decision 0069).
    compile_cache: cache::Choice,
    /// `--sign-in`: the sign-in device's image by reference (decision 0091).
    sign_in: Option<String>,
    /// `--sign-in-host`: the host and port its one tunnel reaches, which `--sign-in` needs.
    sign_in_host: Option<String>,
    /// `--workbench`: the directory or the file of the device its owner works at (decision 0096).
    workbench: Option<PathBuf>,
    /// `--opened-at`: the port its owner's browser opens the box's pages at, if another (decision 0104).
    opened_at: Option<u16>,
    /// `--shut`: the workbench is started shut (0096, section 7).
    shut: bool,
    /// `--beside`: the devices beside it, each a name and a directory (0096, section 5).
    beside: Vec<host::Beside>,
    /// `--localhost`: the port of the loopback a browser here opens the mesh's apps at (decision
    /// 0092); 0 is any free one.
    localhost: Option<u16>,
    /// `--name`: the name the box gives itself for people (decision 0093).
    name: Option<host::Name>,
}

fn args() -> Result<Args, String> {
    let loopback = SocketAddr::from(([127, 0, 0, 1], 0));
    let mut args = Args {
        components: None,
        dir: None,
        n: 0,
        listen: loopback,
        peers: Vec::new(),
        dial: Vec::new(),
        hello: Some(edge::HELLO_PORT),
        lan: Ipv4Addr::LOCALHOST,
        ctl: loopback,
        daemon: false,
        discovery: true,
        images: Vec::new(),
        way_out: None,
        relay: None,
        allow: Vec::new(),
        grant: None,
        roots: None,
        meet: None,
        stun: None,
        compile_cache: cache::Choice::Default,
        sign_in: None,
        sign_in_host: None,
        workbench: None,
        opened_at: None,
        shut: false,
        beside: Vec::new(),
        localhost: None,
        name: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--components" => args.components = Some(PathBuf::from(value()?)),
            "--dir" => args.dir = Some(PathBuf::from(value()?)),
            "--box" => args.n = value()?.parse().map_err(|_| "--box: 1 to 99")?,
            "--listen" => args.listen = value()?.parse().map_err(|_| "--listen: ip:port")?,
            "--peer" => args
                .peers
                .push(value()?.parse().map_err(|_| "--peer: ip:port")?),
            "--dial" => {
                let address = value()?;
                // The boxes' LAN moved out of the ranges homes use (decision 0089).
                if let Some(rest) = address.strip_prefix("10.0.0.") {
                    let lan = lan_prefix();
                    return Err(format!(
                        "--dial {address}: the boxes' LAN is {lan}.0/24 since decision 0089; \
                         --dial {lan}.{rest}"
                    ));
                }
                args.dial.push(address);
            }
            "--hello" => {
                args.hello = match value()?.as_str() {
                    "off" => None,
                    v => Some(v.parse().map_err(|_| "--hello: a port, or off")?),
                }
            }
            "--lan" => args.lan = value()?.parse().map_err(|_| "--lan: an IPv4 address")?,
            "--ctl" => args.ctl = value()?.parse().map_err(|_| "--ctl: ip:port")?,
            "--daemon" => args.daemon = true,
            "--image" => {
                let v = value()?;
                let (image, spec) = v
                    .split_once('=')
                    .ok_or("--image: <image>=<component> <key>=<value> ...")?;
                args.images.push((image.to_owned(), spec.to_owned()));
            }
            "--way-out" => args.way_out = Some(way_out::grant(&value()?)?),
            "--relay" => args.relay = Some(value()?),
            "--allow" => args.allow.push(secrets::allow(&value()?)?),
            "--grant" => args.grant = Some(grant::parse(&value()?, args.grant.as_ref())?),
            "--roots" => args.roots = Some(PathBuf::from(value()?)),
            "--meet" => args.meet = Some(value()?),
            "--stun" => args.stun = Some(way_out::stun(&value()?)?),
            "--compile-cache" => args.compile_cache = cache::Choice::parse(&value()?),
            "--sign-in" => args.sign_in = Some(sign_in::image(&value()?)?),
            "--sign-in-host" => args.sign_in_host = Some(sign_in::host(&value()?)?),
            "--workbench" => args.workbench = Some(PathBuf::from(value()?)),
            "--opened-at" => {
                args.opened_at = Some(value()?.parse().map_err(|_| "--opened-at: a port")?);
            }
            "--shut" => args.shut = true,
            "--beside" => {
                let given = value()?;
                let (name, from) = given
                    .split_once('=')
                    .ok_or_else(|| format!("--beside {given}: <name>=<directory or file.wasm>"))?;
                args.beside.push(host::Beside {
                    name: name.to_owned(),
                    from: PathBuf::from(from),
                });
            }
            "--localhost" => {
                args.localhost = Some(value()?.parse().map_err(|_| "--localhost: a port")?);
            }
            "--name" => args.name = Some(name(&value()?)?),
            "--discovery" => {
                args.discovery = match value()?.as_str() {
                    "mdns" => true,
                    "off" => false,
                    _ => return Err("--discovery: mdns or off".to_owned()),
                }
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    // The hello is not authenticated: any host that can send to the group becomes a peer (decision
    // 0054). Refused here, as before, with or without a hello; the edge refuses it with one.
    if !args.lan.is_loopback() {
        return Err("--lan: the loopback address only".to_owned());
    }
    // `--meet <relay>` is `--relay <relay>` and a way out: `any` public address unless
    // `--way-out` says otherwise (a relay on a private address or on this machine needs it said).
    if let Some(relay) = &args.meet {
        if args.relay.as_ref().is_some_and(|r| r != relay) {
            return Err("--meet names the relay: --relay is not needed with it".to_owned());
        }
        args.relay = Some(relay.clone());
        if args.way_out.is_none() {
            args.way_out = Some(way_out::grant("any")?);
        }
    } else if args.stun.is_some() {
        return Err("--stun is for a box that meets: give --meet <relay URL> too".to_owned());
    }
    match (&args.sign_in, &args.sign_in_host) {
        (None, Some(_)) => {
            return Err(
                "--sign-in-host is for a box with a sign-in device: give --sign-in too".to_owned(),
            );
        }
        // No host is assumed: the device reaches the one its owner names (decision 0091).
        (Some(_), None) => {
            return Err(
                "--sign-in needs --sign-in-host <host>:<port>, the one host the sign-in \
                 device's tunnel reaches (its provider's)"
                    .to_owned(),
            );
        }
        _ => {}
    }
    if args
        .opened_at
        .is_some_and(|p| p == 0 || args.workbench.is_none())
    {
        return Err("--opened-at is a port, not 0, for a box with a --workbench".to_owned());
    }
    if args.shut && args.workbench.is_none() {
        return Err("--shut is for a box with a --workbench".to_owned());
    }
    // What a workbench may deploy, unless the owner says otherwise (decision 0104).
    if args.workbench.is_some() && args.grant.is_none() {
        args.grant = Some(bramble_access::hook::WORKBENCH_GRANT.to_owned());
    }
    // A grant never widens what a rule gives (decision 0077).
    if let Some(g) = &args.grant {
        grant::check(g, &args.allow)?;
    }
    Ok(args)
}

fn run() -> Result<(), String> {
    let args = args()?;
    let roots = args.roots.as_deref().map(way_out::roots).transpose()?;
    let settings = host::Settings {
        dir: args.dir.ok_or("--dir: the box's directory is needed")?,
        n: args.n,
        dial: args.dial,
        discovery: args.discovery,
        low_power: false,
        images: args.images,
        way_out: args.way_out,
        relay: args.relay,
        allow: args.allow,
        grant: args.grant.map(|text| host::AppGrant { text }),
        sign_in: args
            .sign_in
            .zip(args.sign_in_host)
            .map(|(image, host)| sign_in::device(image, host, roots.as_deref())),
        workbench: args.workbench.map(|from| host::Workbench {
            from,
            opened_at: args.opened_at,
            shut: args.shut,
            of_an_app: false,
        }),
        beside: args.beside,
        roots,
        zone: None,
        meet: args.meet.map(|relay| host::Meet {
            relay,
            stun: args.stun,
        }),
        // A new box draws its system address; one that ran keeps `::<N>` (decision 0089).
        system: host::Draw::IfNew,
        localhost: args.localhost,
        name: args.name,
        overview: args.localhost.is_some(),
    };
    settings.check()?;
    // The components first: a release whose components are not its own refuses before anything
    // else is made (decision 0066).
    let components = release::components(args.components)?;
    let (inputs, handle) = host::Inputs::new();
    // A signal to stop is an orderly stop, as `host quit` is: the node says `leave` first
    // (decision 0063). Ctrl-C and Ctrl-Break on Windows; SIGINT, SIGTERM and SIGHUP on Unix,
    // caught before the host starts any thread (`signals`), and before the loop runs a stop ends
    // the process at once. A console closed on Windows is not held, and a kill that cannot be
    // caught is a box that vanished.
    signals::watch(handle.clone())?;

    let hello = args.hello.map(|port| edge::Hello {
        port,
        interface: args.lan,
    });
    let edge = edge::Edge::open(args.listen, args.peers.clone(), hello, &handle)?;
    let console = Program {
        n: settings.n,
        dir: settings.dir.clone(),
        daemon: args.daemon,
        workbench: settings.workbench.is_some(),
        handle,
        listen: args.ctl,
        edge: &edge,
        peers: args.peers.len(),
        hello: hello.map_or_else(
            || "off".to_owned(),
            |h| format!("{}:{}", h.interface, h.port),
        ),
        manifest: components.manifest(),
        ctl: OnceCell::new(),
        apps: std::cell::RefCell::default(),
        browser: std::cell::RefCell::default(),
    };
    let result = host::run(
        &settings,
        &host::Embedder {
            components: &components,
            machine: std::sync::Arc::new(args.compile_cache.compiler()),
            engine: None,
            edge: Some(&edge),
            console: &console,
        },
        inputs,
    );
    if let Some(ctl) = console.ctl.get() {
        ctl.close();
    }
    result
}

/// The program's console: stdout, the owner's stdin unless `--daemon`, and the `ctl` clients
/// once the box is ready.
struct Program<'a> {
    n: u8,
    dir: PathBuf,
    daemon: bool,
    /// The box has one, and says how it is opened.
    workbench: bool,
    handle: Handle,
    /// Where the ctl server listens (`--ctl`).
    listen: SocketAddr,
    edge: &'a edge::Edge,
    peers: usize,
    hello: String,
    manifest: String,
    ctl: OnceCell<ctl::Ctl>,
    /// The line last said of each app a browser on this machine opens (`--localhost`).
    apps: std::cell::RefCell<std::collections::BTreeMap<String, String>>,
    /// What was last said of the port for it.
    browser: std::cell::RefCell<host::overview::Browser>,
}

impl Program<'_> {
    /// One line on stdout, and to every `ctl` client.
    fn line(&self, line: &str) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
        if let Some(ctl) = self.ctl.get() {
            ctl.say(line);
        }
    }
}

impl Console for Program<'_> {
    fn say(&self, line: &str) {
        self.line(line);
        if let Some(words) = crossing_line(line, &self.dir) {
            self.line(&words);
        }
    }

    /// With `--localhost`: each app a browser here can open, said when that is new or changed, and
    /// why the port is refused, if it is.
    fn overview(&self, overview: &host::Overview) {
        if self.browser.replace(overview.browser.clone()) != overview.browser
            && let host::overview::Browser::Refused(why) = &overview.browser
        {
            self.line(&format!("host localhost refused: {why}"));
        }
        let mut said = self.apps.borrow_mut();
        let mut now = std::collections::BTreeMap::new();
        for app in &overview.apps {
            let Some(url) = overview.url(app) else {
                continue;
            };
            let line = format!(
                "host app name={} url={url} ready={} wanted={}",
                app.name,
                app.ready.len(),
                app.wanted
            );
            if said.get(&app.name) != Some(&line) {
                self.line(&line);
            }
            now.insert(app.name.clone(), line);
        }
        *said = now;
    }

    fn ready(&self, ready: &Ready) -> Result<(), String> {
        if !self.daemon {
            let lines = self.handle.clone();
            std::thread::Builder::new()
                .name("stdin".to_owned())
                .spawn(move || {
                    for line in std::io::stdin().lock().lines() {
                        let Ok(line) = line else { break };
                        if !lines.line(line) {
                            return;
                        }
                    }
                    let _ = lines.closed();
                })
                .map_err(|e| format!("stdin thread: {e}"))?;
        }
        let store = format!("[fd00:1a::{:x}]:{}", self.n, bramble_box::HTTP_PORT);
        let ctl = ctl::Ctl::open(self.listen, &self.dir, &store, self.handle.clone())?;
        let address = ctl.address();
        let _ = self.ctl.set(ctl);
        // From here a stop waits for the loop, which takes it first; before, it ended the process.
        signals::running();

        println!(
            "host ready box={} listen={} peers={} hello={} ctl={} load-ms={} components={} manifest={} {}",
            self.n,
            self.edge.local(),
            self.peers,
            self.hello,
            address,
            ready.load.as_millis(),
            ready.catalog.join(","),
            self.manifest,
            ready.machine,
        );
        if ready.new_box {
            println!("{}", new_box_line(&self.dir));
        }
        if self.workbench {
            println!("{}", workbench::line(&self.dir));
        }
        Ok(())
    }
}

/// The first three octets of the boxes' LAN (`bramble_box::Inner::NATIVE`), as text.
fn lan_prefix() -> String {
    let [a, b, c] = bramble_box::Inner::NATIVE.lan;
    format!("{a}.{b}.{c}")
}
