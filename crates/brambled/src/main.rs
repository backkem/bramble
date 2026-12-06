//! `brambled`, the native host of a Bramble box: wasmnet's fabric with the composed node in one
//! process, paced by the wall clock, the node's disks kept as files, its edge a tunnel of frames
//! to other hosts over UDP (decisions 0051 and 0053).
//!
//! ```text
//! brambled --components <dir> --dir <box dir> --box <N> [--listen <ip:port>]
//!          [--peer <ip:port>]... [--dial <10.0.0.M:7000>]... [--hello <port>|off] [--lan <ip>]
//!          [--discovery mdns|off] [--image <image>=<value>]... [--ctl <ip:port>] [--daemon]
//! brambled ctl <box dir>
//! ```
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
//! What the host provides, item by item, is decision 0053's table.

mod ctl;
mod edge;
mod fabric;
mod files;
mod pace;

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
        Some("ctl") => match (argv.next(), argv.next()) {
            (Some(dir), None) => ctl::client(&PathBuf::from(dir)),
            _ => Err("usage: brambled ctl <box dir>".to_owned()),
        },
        _ => run(),
    };
    if let Err(message) = result {
        eprintln!("brambled: {message}");
        std::process::exit(1);
    }
}

/// The command line.
struct Args {
    components: PathBuf,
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
}

fn args() -> Result<Args, String> {
    let loopback = SocketAddr::from(([127, 0, 0, 1], 0));
    let mut args = Args {
        components: PathBuf::from("target/components"),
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
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--components" => args.components = PathBuf::from(value()?),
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
    let dir = args.dir.ok_or("--dir: the box's directory is needed")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("making {}: {e}", dir.display()))?;
    let started = Instant::now();
    let (inputs, receiver) = mpsc::channel();

    let hello = args.hello.map(|port| edge::Hello {
        port,
        interface: args.lan,
    });
    let edge = edge::Edge::open(args.listen, args.peers.clone(), hello, inputs.clone())
        .map_err(|e| format!("binding {}: {e}", args.listen))?;

    let host = fabric::host()?;
    let parts = fabric::load(&host, &args.components)?;
    let loaded = started.elapsed();
    let spec = fabric::Spec {
        n: args.n,
        dial: args.dial,
        edges: edge.ports(),
        dir: dir.clone(),
        seed: os_seed(),
        discovery: args.discovery,
        images: args.images,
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

    println!(
        "host ready box={} listen={} peers={} hello={} ctl={} load-ms={} components={}",
        args.n,
        edge.local(),
        args.peers.len(),
        args.hello
            .map_or_else(|| "off".to_owned(), |p| format!("{}:{p}", args.lan)),
        ctl.address(),
        loaded.as_millis(),
        box_.catalog.join(","),
    );
    let result = pace::run(&mut box_, &edge, &ctl, &receiver, &inputs);
    ctl.close();
    result
}
