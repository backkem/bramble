//! A QR code's modules for a host that runs no Rust of its own: the component a page asks for the
//! code of a join code's text (decision 0090), `bramble-qr`'s encoder behind one call.
//!
//! The component imports nothing (`wit/qr.wit`; `cargo run -p xtask -- build` refuses it if its
//! build imports anything), so the text it is handed reaches nothing.

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod component;

/// The code of `text`: its modules a side, and its rows from the top, a byte a module, 1 dark and
/// 0 light. Refused in `bramble-qr`'s words, which never repeat the text.
pub fn modules(text: &str) -> Result<(u8, Vec<u8>), String> {
    let code = bramble_qr::encode(text).map_err(|e| e.to_string())?;
    let size = i32::from(code.size());
    let dark = (0..size)
        .flat_map(|y| (0..size).map(move |x| (x, y)))
        .map(|(x, y)| u8::from(code.dark(x, y)))
        .collect();
    Ok((code.size(), dark))
}
