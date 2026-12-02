//! Links an empty ahead-of-time translation object into the wasm artifact: the node's engine
//! looks its directory up (`linux_aot_directory`), and a component that embeds the node links it
//! itself. Everything the guest runs is then interpreted.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32") {
        return;
    }
    let Some(out) = std::env::var_os("OUT_DIR") else {
        panic!("cargo sets OUT_DIR for build scripts");
    };
    let path = std::path::PathBuf::from(out).join("linux-aot-empty.o");
    let (bytes, _) = wasmshim_aarch64_translate::aot::object(&[]);
    if let Err(e) = std::fs::write(&path, bytes) {
        panic!("writing {}: {e}", path.display());
    }
    println!("cargo:rustc-link-arg={}", path.display());
}
