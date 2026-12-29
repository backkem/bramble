//! Builds in what `../make` made (`built.rs`). What the library links against for Android is `oxidroid build`'s to say.

use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    built();
}

/// `$OUT_DIR/built.rs`: the components `../make` wrote to `$BRAMBLE_PRECOMPILED` (its `index.txt`). Of each its file as it lies
/// among the box's components, and its machine code for the phone, both built into the library. For Android the file is a
/// reference to that code, since nothing else of the component runs there (`machine`); elsewhere it is the component. Without
/// the variable, none: a box then compiles what it finds.
fn built() {
    println!("cargo:rerun-if-env-changed=BRAMBLE_PRECOMPILED");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let android = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android");
    let (mut files, mut codes) = (String::new(), String::new());
    if let Ok(dir) = std::env::var("BRAMBLE_PRECOMPILED") {
        let dir = PathBuf::from(dir);
        let index = dir.join("index.txt");
        println!("cargo:rerun-if-changed={}", index.display());
        let text =
            std::fs::read_to_string(&index).unwrap_or_else(|e| panic!("{}: {e}", index.display()));
        for line in text.lines() {
            let (hex, file) = line
                .split_once(' ')
                .unwrap_or_else(|| panic!("{}: not `<sha256> <file>`: {line}", index.display()));
            assert!(
                hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()),
                "{}: {line}",
                index.display()
            );
            let wasm = dir.join(file);
            let cwasm = dir.join(format!("{file}.aarch64.cwasm"));
            for p in [&wasm, &cwasm] {
                println!("cargo:rerun-if-changed={}", p.display());
            }
            let is = if android {
                format!("concat!(REFERENCE!(), {hex:?}, \"\\n\").as_bytes()")
            } else {
                format!("include_bytes!({:?})", wasm.display().to_string())
            };
            let _ = writeln!(files, "    ({file:?}, {is}),");
            let _ = writeln!(
                codes,
                "    Built {{ file: {file:?}, sha256: {hex:?}, aarch64: &Paged(*include_bytes!({:?})).0 }},",
                cwasm.display().to_string()
            );
        }
    }
    let code = format!(
        "/// Each file of the components that are built in.\n\
         pub(crate) static FILES: &[(&str, &[u8])] = &[\n{files}];\n\
         /// The machine code of each.\n\
         static BUILT: &[Built] = &[\n{codes}];\n"
    );
    std::fs::write(out.join("built.rs"), code).expect("writing built.rs");
}
