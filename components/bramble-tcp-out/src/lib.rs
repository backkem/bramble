//! Plain TCP connections for a device that has no route of its own (decision 0096).
//!
//! It stands between a device's program and its netstack and is its `wasi:sockets/types`:
//!
//! - **A connect to the node's own address** is a plain connection to it: the node knows the device
//!   by its port and asks its access core there (decision 0104).
//! - **A connect** to any other address is a connection to the box's node (the config key
//!   `app.bramble.out`, `address:port`) and a `CONNECT` there for that address. The node asks its
//!   access core and opens the way out, or refuses; the program sees a connection, or the error a
//!   firewall would give it. So an IPv4 address written as an IPv6 one is asked for as
//!   the IPv4 address it is, and nothing the program connects to is reached past the node, the
//!   device's own segment included.
//! - **A listener** is the netstack's: whoever is on the segment reaches it, as the node does.
//! - **UDP goes nowhere**: a socket is made and bound, what it sends is refused
//!   (`access-denied`), and it hears nothing. Names are the netstack's to look up, beside this.
//!
//! The program calls `bramble:tcp-out/tasks.run` once, for the sockets' work to go on in.

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;

#[cfg(any(target_arch = "wasm32", test))]
mod ask {
    use std::net::{IpAddr, SocketAddr};

    use bramble_http_wire::{Asked, answer};

    /// How a connection was not opened.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Failed {
        /// The access core said no.
        Refused,
        /// The way out did not open it: nobody answers there, or it refused.
        Unreachable,
        /// Nobody answered in time.
        Late,
        /// The node did not answer as a node does, or not at all.
        NoNode,
    }

    /// The `CONNECT` for `to`.
    pub(crate) fn head(to: SocketAddr) -> Vec<u8> {
        let to = SocketAddr::new(to.ip().to_canonical(), to.port());
        format!("CONNECT {to} HTTP/1.1\r\nHost: {to}\r\n\r\n").into_bytes()
    }

    /// Reads the node's answer at the start of `buf`; `ended`: nothing more comes. None while more
    /// is needed; then how many bytes it took, the tunnel's after them, or why there is no tunnel.
    pub(crate) fn opened(buf: &[u8], ended: bool) -> Option<Result<usize, Failed>> {
        match answer(buf, ended, Asked::Tunnel) {
            Ok(None) => None,
            Ok(Some((a, used))) => Some(match a.status {
                200..=299 => Ok(used),
                403 => Err(Failed::Refused),
                502 => Err(Failed::Unreachable),
                504 => Err(Failed::Late),
                _ => Err(Failed::NoNode),
            }),
            Err(_) => Some(Err(Failed::NoNode)),
        }
    }

    /// Whether `to` is the node itself, whose out side is at `out`.
    pub(crate) fn is_node(to: SocketAddr, out: SocketAddr) -> bool {
        to.ip().to_canonical() == out.ip().to_canonical() && to.port() != out.port()
    }

    /// Whether `ip` is one a program may ask for at all: an unspecified one means itself.
    pub(crate) fn named(ip: IpAddr) -> bool {
        !ip.to_canonical().is_unspecified()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn an_address_is_asked_for_as_itself() {
            for (to, asked) in [
                ("8.8.8.8:22", "8.8.8.8:22"),
                ("[::ffff:192.168.1.1]:80", "192.168.1.1:80"),
                ("[2606:4700::1111]:443", "[2606:4700::1111]:443"),
            ] {
                let head = String::from_utf8(head(to.parse().unwrap())).unwrap();
                assert_eq!(
                    head,
                    format!("CONNECT {asked} HTTP/1.1\r\nHost: {asked}\r\n\r\n")
                );
            }
            let out = "169.254.1.1:3128".parse().unwrap();
            for (to, node) in [
                ("169.254.1.1:8080", true),
                ("[::ffff:169.254.1.1]:8080", true),
                ("169.254.1.1:3128", false),
                ("169.254.1.2:8080", false),
            ] {
                assert_eq!(is_node(to.parse().unwrap(), out), node, "{to}");
            }
            assert!(named("8.8.8.8".parse().unwrap()));
            assert!(!named("::ffff:0.0.0.0".parse().unwrap()));
        }

        #[test]
        fn the_nodes_answer() {
            let yes = b"HTTP/1.1 200 Connection established\r\n\r\nSSH-2.0";
            assert_eq!(opened(&yes[..20], false), None);
            assert_eq!(opened(yes, false), Some(Ok(yes.len() - 7)));
            for (status, failed) in [
                (403, Failed::Refused),
                (502, Failed::Unreachable),
                (504, Failed::Late),
                (503, Failed::NoNode),
            ] {
                let no = format!("HTTP/1.1 {status} No\r\nContent-Length: 2\r\n\r\nno");
                assert_eq!(opened(no.as_bytes(), false), Some(Err(failed)), "{status}");
            }
            assert_eq!(opened(b"", true), Some(Err(Failed::NoNode)));
            assert_eq!(
                opened(b"SSH-2.0-x\r\n\r\n", false),
                Some(Err(Failed::NoNode))
            );
        }
    }
}
