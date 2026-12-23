//! The checks' relay as a program of its own, for a check outside this tree that meets a box of
//! this one (the node app's on the build machine, decision 0089): the signaller's relay core over
//! TLS with the made-up authority of `components/bramble-http-client/tests/tls`, on a port the system
//! chooses, of the loopback address or of the address its one argument names (`0.0.0.0`, for a
//! check on a network of its own). Prints `relay port=<port>`, then each request and socket
//! it served, `request <method> <route> <status>` and `socket <route> <status>`; stops when its
//! standard input closes. Never a relay for anything but a check: its certificate is made up.

#[path = "../tests/relay/mod.rs"]
mod relay;

use std::io::{Read as _, Write as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

fn main() {
    let relay = match std::env::args().nth(1) {
        Some(address) => relay::Relay::start_at(&format!("{address}:0")),
        None => relay::Relay::start(),
    };
    println!("relay port={}", relay.port);
    let _ = std::io::stdout().flush();
    let closed = Arc::new(AtomicBool::new(false));
    let seen = closed.clone();
    std::thread::spawn(move || {
        let mut sink = [0u8; 256];
        while matches!(std::io::stdin().read(&mut sink), Ok(n) if n > 0) {}
        seen.store(true, Ordering::SeqCst);
    });
    let mut said = 0;
    while !closed.load(Ordering::SeqCst) {
        let lines = relay.lines();
        for l in &lines[said.min(lines.len())..] {
            println!("{l}");
        }
        said = lines.len();
        let _ = std::io::stdout().flush();
        std::thread::sleep(Duration::from_millis(100));
    }
}
