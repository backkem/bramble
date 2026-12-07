//! `brambled`, the native host of a Bramble box: wasmnet's fabric with the composed node in one
//! process, paced by the wall clock, the node's disks kept as files, its edge a tunnel of frames
//! to other hosts over UDP (decisions 0051 and 0053).
//!
//! ```text
//! brambled --components <dir> --dir <box dir> --box <N> [--listen <ip:port>]
//!          [--peer <ip:port>]... [--dial <10.0.0.M:7000>]... [--hello <port>|off] [--lan <ip>]
//!          [--discovery mdns|off] [--image <image>=<value>]... [--ctl <ip:port>] [--daemon]
//!          [--way-out any|loopback|none|<address>/<length>,...] [--relay <URL>]
//!          [--roots <PEM file>] [--meet <relay URL> [--stun <host>:<port>]]
//! brambled ctl <box dir>
//! brambled ctl <box dir> enter <key file>
//! brambled key new <key file>
//! brambled --version
//! ```
//!
//! `--components` defaults to `components/` beside the executable for a release's binary,
//! checked against the manifest the release was built with, and to `target/components` for a
//! build tree's (`components`, decision 0066).
//!
//! The box is what `bramble-box` says a box is (decision 0057): its node at `10.0.0.<N>/24`
//! with its store interface, its layer 7 router and its app space, its system and app
//! segments, on a switch whose edge ports are tunnels to the peer hosts. The node makes its
//! router and its replicas from the components named by its images (the tree's, and any
//! `--image`), read from `--components` when the box starts. Besides the peers given, the host finds the other hosts on its LAN by a hello on a
//! multicast group (`--hello`, on by default, on the interface `--lan`: loopback only), and the
//! node says itself there by mDNS and hears the other boxes (decision 0054). Its disks are
//! directories in the box's directory (`files`). The owner's console is
//! stdin and stdout, and any `ctl` client (`ctl`): a line in is a line for the node (`claim`,
//! `invite`, `join <invite>`, ...), each line the node writes comes out as it is, and `host stats`
//! and `host quit` speak to the host. The end of stdin stops the host, unless it runs with
//! `--daemon`, which reads no stdin. The host prints `host ready ...` once the box is built.
//!
//! A stop is orderly (decision 0063): `host quit`, the end of stdin, and the signals the host can
//! catch (Ctrl-C and Ctrl-Break on Windows; SIGINT, SIGTERM and SIGHUP on Unix) each tell the node
//! `leave`, so that the other boxes see it `down` at once and take its copies, and the host prints
//! `host leaving`, goes on until 500 ms after the node's `reply command=leave` (2 s at most), and
//! exits; a second stop meanwhile exits at once. A console closed on Windows, a kill that cannot
//! be caught, or a pulled plug end the box at once: to the others it vanished, and they take its
//! copies once they see it `down`, 15 s after its last beat. `leave` typed on the console (or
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
//! What the host provides, item by item, is decision 0053's table.
//!
//! `brambled ctl <box dir> enter <key file>` is the owner's tool, not the host: it reads an owner
//! secret text from the file, asks the box its node id, makes the box's admission off the box
//! and types `enter` with it (decision 0064). The secret never reaches the box's process; the tool
//! reads it on the box's machine. Once the box entered it writes the key's signaller root, never the
//! secret, to `<dir>/meeting/signaller-root` (decision 0067, section 1).

mod components;
mod ctl;
mod edge;
mod fabric;
mod files;
mod key;
mod meet;
mod pace;
#[cfg(feature = "probe")]
mod probe;
mod signals;
mod way_out;

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher as _;
use std::io::BufRead as _;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Instant;

use crate::pace::Input;

fn main() {
    let mut argv = std::env::args().skip(1);
    let result = match argv.next().as_deref() {
        Some("ctl") => match (argv.next(), argv.next(), argv.next(), argv.next()) {
            (Some(dir), None, None, None) => ctl::client(&PathBuf::from(dir)),
            (Some(dir), Some(enter), Some(file), None) if enter == "enter" => {
                ctl::enter(&PathBuf::from(dir), &PathBuf::from(file))
            }
            _ => Err(
                "usage: brambled ctl <box dir>, or brambled ctl <box dir> enter <key file>"
                    .to_owned(),
            ),
        },
        Some("key") => match (argv.next().as_deref(), argv.next(), argv.next()) {
            (Some("new"), Some(file), None) => key::new(&PathBuf::from(file)),
            _ => Err("usage: brambled key new <key file>".to_owned()),
        },
        Some("--version") if argv.next().is_none() => {
            println!("{}", components::version());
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
    /// `--roots`: a PEM file of certificate authorities for the box's HTTP client.
    roots: Option<PathBuf>,
    /// `--meet`: the box meets its key's other places at this relay.
    meet: Option<String>,
    /// `--stun`: the STUN server its peers ask besides the uplink.
    stun: Option<bramble_box::Stun>,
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
        roots: None,
        meet: None,
        stun: None,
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
            "--dial" => args.dial.push(value()?),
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
            "--roots" => args.roots = Some(PathBuf::from(value()?)),
            "--meet" => args.meet = Some(value()?),
            "--stun" => args.stun = Some(way_out::stun(&value()?)?),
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
    // The box's address on the hosts' shared LAN: given by the owner until a component owns the
    // address plan (decision 0053, question 4, assumed).
    if !(1..=99).contains(&args.n) {
        return Err("--box: 1 to 99".to_owned());
    }
    // The tunnel is not authenticated (decision 0053): loopback only until it is.
    if !args.listen.ip().is_loopback() || args.peers.iter().any(|p| !p.ip().is_loopback()) {
        return Err("--listen and --peer: the loopback address only".to_owned());
    }
    // Nor is the hello: any host that can send to the group becomes a peer (decision 0054).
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
        // The STUN server is granted with the rest (an address: that address and port alone).
        if let Some(g) = args.way_out.as_mut() {
            g.stun = args.stun.clone();
        }
    } else if args.stun.is_some() {
        return Err("--stun is for a box that meets: give --meet <relay URL> too".to_owned());
    }
    Ok(args)
}

/// 64 bits from the operating system's randomness, through the standard library's hash keys:
/// the network's root seed, for the streams the network derives for itself. The devices' random
/// bytes do not come from it but from the operating system (`system_random`, decision 0053).
fn os_seed() -> u64 {
    RandomState::new().hash_one(std::process::id())
}

fn run() -> Result<(), String> {
    let args = args()?;
    // The components first: a release whose components are not its own refuses before anything
    // else is made (decision 0066).
    let components = components::Components::open(args.components)?;
    let dir = args.dir.ok_or("--dir: the box's directory is needed")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("making {}: {e}", dir.display()))?;
    let started = Instant::now();
    let (inputs, receiver) = mpsc::channel();
    // A signal to stop is an orderly stop, as `host quit` is: the node says `leave` first
    // (decision 0063). Ctrl-C and Ctrl-Break on Windows; SIGINT, SIGTERM and SIGHUP on Unix,
    // caught before the host starts any thread (`signals`), and before the loop runs a stop ends
    // the process at once. A console closed on Windows is not held, and a kill that cannot be
    // caught is a box that vanished.
    signals::watch(inputs.clone())?;

    let hello = args.hello.map(|port| edge::Hello {
        port,
        interface: args.lan,
    });
    let edge = edge::Edge::open(args.listen, args.peers.clone(), hello, inputs.clone())
        .map_err(|e| format!("binding {}: {e}", args.listen))?;

    let roots = args.roots.as_deref().map(way_out::roots).transpose()?;
    // A box that meets: its ground, and the words a person reads before anything leaves.
    let ground = match &args.meet {
        Some(relay) => {
            let ground = meet::ground(&dir)?;
            for line in meet::said(relay, args.stun.as_ref()) {
                println!("{line}");
            }
            if let Some(waiting) = meet::waiting(&dir) {
                println!("{waiting}");
            }
            Some(ground)
        }
        None => None,
    };
    let host = fabric::host(args.way_out.is_some())?;
    let parts = fabric::load(&host, &components)?;
    let loaded = started.elapsed();
    let spec = fabric::Spec {
        n: args.n,
        dial: args.dial,
        edges: edge.ports(),
        dir: dir.clone(),
        seed: os_seed(),
        discovery: args.discovery,
        images: args.images,
        way_out: args.way_out,
        relay: args.relay,
        roots,
        meet: ground,
    };
    let mut box_ = fabric::build(&host, &parts, &spec)?;

    if !args.daemon {
        let lines = inputs.clone();
        std::thread::Builder::new()
            .name("stdin".to_owned())
            .spawn(move || {
                for line in std::io::stdin().lock().lines() {
                    let Ok(line) = line else { break };
                    if lines.send(Input::Line(line)).is_err() {
                        return;
                    }
                }
                let _ = lines.send(Input::Closed);
            })
            .map_err(|e| format!("stdin thread: {e}"))?;
    }
    let ctl = ctl::Ctl::open(args.ctl, &dir, inputs.clone())?;
    // From here a stop waits for the loop, which takes it first; before, it ended the process.
    signals::running();

    println!(
        "host ready box={} listen={} peers={} hello={} ctl={} load-ms={} components={} manifest={}",
        args.n,
        edge.local(),
        args.peers.len(),
        args.hello
            .map_or_else(|| "off".to_owned(), |p| format!("{}:{p}", args.lan)),
        ctl.address(),
        loaded.as_millis(),
        box_.catalog.join(","),
        components.manifest(),
    );
    let result = pace::run(&mut box_, &edge, &ctl, &receiver, &inputs);
    ctl.close();
    result
}
