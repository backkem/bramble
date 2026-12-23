//! The glue: exports `bramble:qr/code` (world `bramble:qr/qr`), imports nothing. Compiled for the
//! component only (`wasm32-unknown-unknown`).

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

mod bindings {
    wit_bindgen::generate!({
        world: "qr",
        path: "wit",
    });
}

use bindings::exports::bramble::qr::code::{Guest, Modules};

struct Component;

impl Guest for Component {
    fn encode(text: String) -> Result<Modules, String> {
        crate::modules(&text).map(|(size, dark)| Modules { size, dark })
    }
}

bindings::export!(Component with_types_in bindings);
