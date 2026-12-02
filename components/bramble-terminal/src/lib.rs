//! A terminal device for the playground: wasmshim's Linux node, running stock AArch64 programs
//! (toybox's shell, `ping`, `curl`) on a site's LAN as a stranger's laptop would (decision 0039).
//!
//! ```text
//!   stdin: curl http://noticeboard.local/notes          (raw bytes: the node's console)
//!   ──▶ toybox sh ──▶ curl ──▶ the node's sockets = the netstack's ──▶ frames on the LAN
//!   stdout: {"board":1,"site":"home","notes":[...]}     (the console's output, as a tty)
//! ```
//!
//! The node is wasmshim's, unchanged, as a library. This component gives it what a wasmnet node
//! has and WASI 0.3 does not (the netstack's ICMP echo sockets for `ping`, TCP abort, and the
//! netstack's interfaces for what `ifconfig`, `route` and netlink report), the answers of its DNS stub from the
//! netstack's resolver (`wasi:sockets/ip-name-lookup`: multicast DNS for a `.local` name), and a
//! default CPU. It is one app of a composed node: a failure returns from `run`, never ends the
//! whole node. Its root filesystem is the image of `image/terminal.toml` (toybox, a static
//! `curl`, and an `/etc/resolv.conf` naming the stub), served by wasmshim's image provider in the
//! composition.
//!
//! # Arguments
//!
//! The node's own (`--console --hostname laptop --dns-stub 127.0.0.53 /bin/sh`, say): a device's
//! arguments in wasmnet. A terminal needs `--console`: without it the node reads lines through
//! WASI 0.2's stdin, which ends at once when nothing is queued, and the shell exits. Without
//! `--dns-stub 127.0.0.53` no name resolves, since the image's resolver asks the stub there.
//!
//! # The CPU
//!
//! Unless the arguments say otherwise, the guest is charged [`NS_PER_INSN`] of virtual time per
//! instruction and is scheduled in quanta of [`QUANTUM`] instructions. The node's defaults (1 ns,
//! 100,000) make a guest a 1 GHz machine: in a browser tab, where it interprets some 60 million
//! instructions a second, a busy guest then holds back every device of the run, since each waits
//! for the terminal's instants (decision 0039, "The build, part one").

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;

/// Virtual nanoseconds charged per guest instruction, unless `--ns-per-insn` is given: a guest
/// of 12.5 million instructions per second of the run's clock, no faster than a browser tab
/// interprets it at the playground's pace of four to one.
pub const NS_PER_INSN: u64 = 80;

/// Guest instructions per scheduling quantum, unless `--quantum` is given: fewer yields to the
/// host for the same work.
pub const QUANTUM: u64 = 1_000_000;

/// The node's options that take a value (`--hostname laptop`): the next argument is the value,
/// not the program.
const WITH_VALUE: [&str; 15] = [
    "--console-size",
    "--hostname",
    "--kernel-release",
    "--kernel-version",
    "--kernel-builder",
    "--iface",
    "--image",
    "--engine",
    "--env",
    "--profile-out",
    "--jit-threshold",
    "--jit-max-records",
    "--jit-max-funcs",
    "--jit-policy",
    "--ns-per-insn",
];

/// The CPU options the terminal sets: each `Some` where the node's arguments do not set it
/// themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) struct Cpu {
    pub(crate) ns_per_insn: Option<u64>,
    pub(crate) quantum: Option<u64>,
}

/// The CPU options to set for the node's arguments `args` (without `argv[0]`): the terminal's
/// defaults, except for an option the arguments give before the program.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn cpu(args: &[String]) -> Cpu {
    let mut given = (false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--" => break,
            "--ns-per-insn" => given.0 = true,
            "--quantum" => given.1 = true,
            _ => {}
        }
        if a == "--quantum" || WITH_VALUE.contains(&a.as_str()) {
            let _ = it.next();
        } else if !a.starts_with("--") {
            break;
        }
    }
    Cpu {
        ns_per_insn: (!given.0).then_some(NS_PER_INSN),
        quantum: (!given.1).then_some(QUANTUM),
    }
}

/// A hardware address as Linux presents an Ethernet interface's: six bytes, or zeros when the
/// provider reports none or another length.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn mac(hardware: Option<&[u8]>) -> [u8; 6] {
    hardware
        .and_then(|h| <[u8; 6]>::try_from(h).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn the_defaults_when_nothing_is_said() {
        assert_eq!(
            cpu(&args("--console --hostname laptop /bin/sh")),
            Cpu {
                ns_per_insn: Some(NS_PER_INSN),
                quantum: Some(QUANTUM)
            }
        );
    }

    #[test]
    fn an_option_given_is_left_to_the_node() {
        let c = cpu(&args("--ns-per-insn 1 --console /bin/sh"));
        assert_eq!(c.ns_per_insn, None);
        assert_eq!(c.quantum, Some(QUANTUM));
        let c = cpu(&args("--quantum 100000 --ns-per-insn 1 /bin/sh"));
        assert_eq!(
            c,
            Cpu {
                ns_per_insn: None,
                quantum: None
            }
        );
    }

    #[test]
    fn the_programs_arguments_are_not_the_nodes() {
        // After the program, and after `--`, an option is the guest's.
        assert_eq!(
            cpu(&args("/bin/sh --ns-per-insn 1")).ns_per_insn,
            Some(NS_PER_INSN)
        );
        assert_eq!(cpu(&args("-- --quantum 5")).quantum, Some(QUANTUM));
        // A value is not taken for an option: `--hostname --quantum` names a host.
        assert_eq!(
            cpu(&args("--hostname --quantum /bin/sh")).quantum,
            Some(QUANTUM)
        );
    }

    #[test]
    fn a_mac_of_six_bytes_or_none() {
        assert_eq!(mac(Some(&[2, 0, 0, 0, 5, 1])), [2, 0, 0, 0, 5, 1]);
        assert_eq!(mac(Some(&[2, 0, 0])), [0; 6]);
        assert_eq!(mac(None), [0; 6]);
    }

    proptest! {
        /// An option before the program is the node's to say; the terminal fills in only what
        /// is not said, whatever else is there.
        #[test]
        fn given_options_win(
            ns in proptest::option::of(1u64..1_000),
            q in proptest::option::of(1u64..10_000_000),
            host in "[a-z]{1,8}",
            rest in proptest::collection::vec("[a-z-]{0,6}", 0..4),
        ) {
            let mut a = vec!["--hostname".to_owned(), host];
            if let Some(ns) = ns { a.extend(["--ns-per-insn".to_owned(), ns.to_string()]); }
            if let Some(q) = q { a.extend(["--quantum".to_owned(), q.to_string()]); }
            a.push("/bin/sh".to_owned());
            a.extend(rest);
            let c = cpu(&a);
            prop_assert_eq!(c.ns_per_insn, if ns.is_some() { None } else { Some(NS_PER_INSN) });
            prop_assert_eq!(c.quantum, if q.is_some() { None } else { Some(QUANTUM) });
        }
    }
}
