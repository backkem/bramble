//! Links ahead-of-time translations into the wasm artifact: `$LINUX_AOT_OBJ`, an object
//! wasmshim's translator wrote from the programs an owner's image holds, or, without it, an empty
//! one, and everything the guest runs is interpreted. The node's engine looks the translations up
//! by a page's content (`linux_aot_directory`); a component that embeds the node links them.
//!
//! With `$LINUX_AOT_MODULES`, translations come from modules of the host's (decision 0119): what those import of the
//! node's engine is exported, and its table may grow.
fn main() {
    println!("cargo:rerun-if-env-changed=LINUX_AOT_OBJ");
    println!("cargo:rerun-if-env-changed=LINUX_AOT_MODULES");
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32") {
        return;
    }
    let object = match std::env::var_os("LINUX_AOT_OBJ") {
        Some(path) => {
            println!("cargo:rerun-if-changed={}", path.to_string_lossy());
            std::path::PathBuf::from(path)
        }
        None => {
            let Some(out) = std::env::var_os("OUT_DIR") else {
                panic!("cargo sets OUT_DIR for build scripts");
            };
            let path = std::path::PathBuf::from(out).join("linux-aot-empty.o");
            let (bytes, _) = wasmshim_aarch64_translate::aot::object(&[]);
            if let Err(e) = std::fs::write(&path, bytes) {
                panic!("writing {}: {e}", path.display());
            }
            path
        }
    };
    println!("cargo:rustc-link-arg={}", object.display());
    if std::env::var_os("LINUX_AOT_MODULES").is_some() {
        for arg in [
            "--export-table",
            "--growable-table",
            "--export=linux_jit_step",
            "--export=linux_jit_fill",
            "--export=linux_aot_reserve",
            "--export=linux_aot_add",
        ] {
            println!("cargo:rustc-link-arg={arg}");
        }
    }
}
