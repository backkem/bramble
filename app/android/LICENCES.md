# What is in the APK, and under which licence

Bramble itself is under MIT or Apache 2.0, as you choose (`LICENSE-MIT` and `LICENSE-APACHE` in the repository's root). With it, in one library
(`libbramble_android.so`), go the crates below. All of them may be used and passed on under these terms.

This is the short of it. The whole, with every crate, its version and the text of its licence, is in the APK:
`unzip -p bramble.apk assets/notices/bramble-android/THIRD-PARTY-LICENCES`. `cargo run -p xtask -- licences <file> android` writes the same file.

| Part | What it is there for | Licence |
|---|---|---|
| Wasmtime and Cranelift 50.0.1 | run and compile WebAssembly; one crate is patched (`wasmtime-50.0.1-no-c.patch`) | Apache 2.0 with the LLVM exception |
| `wasi-webgpu-wasmtime` | lets an app draw on the GPU | Apache 2.0 with the LLVM exception |
| `wgpu` and `naga` | the GPU | MIT or Apache 2.0 |
| Xilem, Masonry, `tree_arena` | the screens | Apache 2.0 |
| Parley, Fontique, Skrifa, Vello CPU | letters and drawing | Apache 2.0 or MIT |
| `smoltcp`, `managed` | the box's network, in the components | 0BSD |
| `webpki-roots` | the authorities a browser trusts, which is data | CDLA Permissive 2.0 |
| `harfrust`, `rustybuzz`, `fontdb`, `parley_emoji` | letters | MIT |
| `tiny-skia` | drawing | BSD, three clauses |
| Tokio, `tracing`, `mio`, `bytes` | the box's tasks and lines | MIT |
| `ed25519-dalek`, `curve25519-dalek`, `subtle` | keys and signatures | BSD, three clauses |
| ICU4X (`icu_*`, `zerovec` and others) | Unicode | Unicode 3.0 |
| `rqrr` | reads QR codes | MIT or Apache 2.0, and ISC for what it has of `quirc` |
| `g2p`, `g2gen`, `g2poly`; `lru` | `rqrr`'s arithmetic; its cache | MIT or Apache 2.0; MIT |
| oxidroid | Android from Rust | MIT or Apache 2.0 |
| oxidroid's bindings to Android's classes, and the forwarders in `classes.dex` | made from files of the Android Open Source Project | Apache 2.0, with that project's `NOTICE` (`assets/notices` in the APK) |
| wasmnet, wasmshim | the box's network, and the machine under a workbench | MIT or Apache 2.0 |

The box's components, in the APK as machine code, are Bramble's and wasmnet's, with crates of the same kinds. Under all of it is Rust's own library, with
LLVM's libunwind, and in the components wasi-libc.

- **Letters**: the APK holds no font. The screens are drawn in the phone's own.
- **Icons and the mark**: Bramble's own drawings (`app/look/src/art.rs`, `res/drawable`), from no set of icons.
- **What oxidroid is made from**: its `LINEAGE.md`.
