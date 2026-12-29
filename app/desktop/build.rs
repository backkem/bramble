//! The box's components, built into the program where `BRAMBLE_COMPONENTS` names a directory of them: a Bramble build's
//! `target/components`. Without it the program has none, and looks for them where it is told to, or beside itself.

use std::path::PathBuf;

/// What a box that meets others reads: the switch, the node, the router with its uplink, what it meets with, the
/// visitor that carries its owner's requests to the store, and the view by which one sits at a workbench.
const FILES: [&str; 8] = [
    "switch.wasm",
    "node-bramble-node.wasm",
    "router.wasm",
    "router-uplink.wasm",
    "node-bramble-meeting-box.wasm",
    "node-bramble-http-edge-client.wasm",
    "node-bramble-client.wasm",
    "node-bramble-tty-view.wasm",
];

fn main() {
    println!("cargo:rerun-if-env-changed=BRAMBLE_COMPONENTS");
    println!("cargo:rerun-if-env-changed=BRAMBLE_RELAY");
    println!("cargo:rerun-if-changed=build.rs");
    let mut list = String::new();
    if let Some(from) = std::env::var_os("BRAMBLE_COMPONENTS").map(PathBuf::from) {
        for file in FILES {
            let path = from.join(file);
            let path = path
                .canonicalize()
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            println!("cargo:rerun-if-changed={}", path.display());
            list += &format!("({file:?}, include_bytes!({path:?}) as &[u8]),\n");
        }
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo's own"));
    std::fs::write(out.join("components.rs"), format!("&[\n{list}]\n")).expect("the list");
}
