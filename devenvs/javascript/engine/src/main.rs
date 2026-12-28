//! Writes codelib's engine component to the path given, after checking its bytes against the SHA-256 pinned here.
//!
//! `cargo run -p bramble-js-engine -- <file.wasm>`

use std::fmt::Write as _;
use std::process::ExitCode;

use sha2::{Digest as _, Sha256};

/// The engine that runs here: codelib's at the revision `Cargo.toml` names.
const PINNED: &str = "de8aa19c37de2d12bf28c38565e70e13a2f2e9dec319034213420694148ae49f";

fn main() -> ExitCode {
    let Some(path) = std::env::args_os().nth(1) else {
        eprintln!("usage: bramble-js-engine <file.wasm>");
        return ExitCode::FAILURE;
    };
    let engine = codelib_guest::COMPONENT;
    let hash = Sha256::digest(engine)
        .iter()
        .fold(String::new(), |mut hex, b| {
            let _ = write!(hex, "{b:02x}");
            hex
        });
    if hash != PINNED {
        eprintln!("bramble-js-engine: codelib's engine is {hash}, not the pinned {PINNED}");
        return ExitCode::FAILURE;
    }
    if let Err(e) = std::fs::write(&path, engine) {
        eprintln!("bramble-js-engine: {}: {e}", path.display());
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
