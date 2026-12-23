//! The glue: exports `bramble:admission/owner` (world `bramble:admission/admission`), imports
//! nothing. Compiled for the component only (`wasm32-unknown-unknown`).

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

mod bindings {
    wit_bindgen::generate!({
        world: "admission",
        path: "wit",
    });
}

use bindings::exports::bramble::admission::owner::{Guest, Signing};

struct Component;

impl Guest for Component {
    fn mesh(owner_key: Vec<u8>) -> Result<Vec<u8>, String> {
        crate::mesh(&owner_key)
            .map(|m| m.to_vec())
            .map_err(String::from)
    }

    fn to_sign(owner_key: Vec<u8>, node: Vec<u8>) -> Result<Signing, String> {
        crate::to_sign(&owner_key, &node)
            .map(|t| Signing {
                mesh: t.mesh.as_bytes().to_vec(),
                seed: t.seed,
                grant: t.grant,
            })
            .map_err(String::from)
    }

    fn admission(
        owner_key: Vec<u8>,
        node: Vec<u8>,
        seed_signature: Vec<u8>,
        grant_signature: Vec<u8>,
    ) -> Result<String, String> {
        crate::admission(&owner_key, &node, &seed_signature, &grant_signature).map_err(String::from)
    }
}

bindings::export!(Component with_types_in bindings);
