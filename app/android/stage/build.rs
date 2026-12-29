//! Builds in what `../make` made of the views, all that the directory `BRAMBLE_VIEWS` names holds: the machine code of
//! each for the phone, and the SHA-256 of the file it was made from. Nothing here builds a view.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=BRAMBLE_VIEWS");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("made.rs");
    let android = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android");
    let Ok(dir) = std::env::var("BRAMBLE_VIEWS") else {
        // On the build machine the tests need none. For the phone, `cargo clippy` does without too, and says so.
        if android {
            println!("cargo:warning=BRAMBLE_VIEWS is not set: this build holds no view");
        }
        std::fs::write(out, "&[]").expect("writing made.rs");
        return;
    };
    let dir = PathBuf::from(dir);
    println!("cargo:rerun-if-changed={}", dir.display());
    let all = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    let mut names: Vec<String> = all
        .filter_map(|file| file.ok()?.file_name().into_string().ok())
        .filter_map(|file| file.strip_suffix(".sha256").map(str::to_owned))
        .collect();
    names.sort();
    let mut made = String::from("&[");
    for name in names {
        let named = name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        assert!(named, "no name of a view: {name}");
        let code = dir.join(format!("{name}.aarch64.cwasm"));
        let hash = dir.join(format!("{name}.sha256"));
        for file in [&code, &hash] {
            println!("cargo:rerun-if-changed={}", file.display());
        }
        let read =
            std::fs::read_to_string(&hash).unwrap_or_else(|e| panic!("{}: {e}", hash.display()));
        let hash = read.trim();
        assert!(
            hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
            "no SHA-256: {hash}"
        );
        let code = code.display().to_string();
        made += &format!(
            "Held {{ name: {name:?}, sha256: {hash:?}, code: include_bytes!({code:?}) }}, "
        );
    }
    std::fs::write(out, made + "]").expect("writing made.rs");
}
