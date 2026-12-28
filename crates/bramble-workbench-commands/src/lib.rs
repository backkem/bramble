//! What whoever works at a workbench types, as one program under several names: apps onto the box it is at (`deploy`,
//! `apps`, `source-of`, `remove`; decisions 0104, 0109 and 0111), projects sent to the development environments beside it
//! (`dev`, and each environment's own name; 0117), and what records from the page's microphone (`arecord`, `rec` and
//! `sox`; 0116). With them what the first program of such a machine does ([`first`]).
//!
//! It runs inside the workbench's emulated machine, an AArch64 Linux, and is told by the name it is called by which of
//! them it is, as busybox is. The program `bramble-bench` is these and no more, for a workbench whose work is a plain
//! shell; a workbench with a program of its own builds that around [`run`].
//!
//! It asks the machine's own `curl`, `tar`, `base64` and `sha256sum` for what they do. A new page of code is
//! interpreted there, so little of it is new, and nothing here needs a crate.

#![cfg(unix)]

mod arecord;
mod deploy;
mod dev;
pub mod first;
mod tools;

use std::path::Path;
use std::process::ExitCode;

pub use dev::{ENVIRONMENTS, list};

/// Does what the command `name` does with these arguments; `None` if there is no such command. The name of a
/// development environment is one: `dev` for that environment alone.
#[must_use]
pub fn run(name: &str, args: &[String]) -> Option<ExitCode> {
    let ended = match name {
        "deploy" => deploy::deploy(args),
        "apps" => deploy::apps(),
        "source-of" => deploy::source_of(args),
        "remove" => deploy::remove(args),
        deploy::AFTER => deploy::remove_after(args),
        "arecord" | "rec" | "sox" => arecord::arecord(name, args),
        _ => dev::dev(name, args)?,
    };
    Some(match ended {
        Ok(()) => ExitCode::SUCCESS,
        Err(end) => ExitCode::from(end.told(name)),
    })
}

/// The name a program was called by, and its arguments. Called by the name `own`, it is the one its first argument says.
#[must_use]
pub fn called(own: &str) -> (String, Vec<String>) {
    let mut args = std::env::args_os().map(|arg| arg.to_string_lossy().into_owned());
    let path = args.next().unwrap_or_default();
    let name = Path::new(&path).file_name().unwrap_or_default();
    let name = name.to_string_lossy().into_owned();
    if name == own {
        let name = args.next().unwrap_or_default();
        return (name, args.collect());
    }
    (name, args.collect())
}
