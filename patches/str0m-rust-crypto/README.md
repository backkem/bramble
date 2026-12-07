# str0m-rust-crypto

> **Changed in this tree** (Bramble, decisions 0056 and 0067): this is str0m-rust-crypto 0.7.0
> as published on crates.io (MIT OR Apache-2.0, by str0m's authors), with three changes so that
> it builds no C: dimpl is taken with its `rust-crypto` feature only (not `rcgen`, which builds
> aws-lc-rs); `src/cert.rs` writes the DTLS certificate in DER by hand and signs it with
> RustCrypto's `p256`; `getrandom` gives its key and serial. The root `Cargo.toml` applies it with
> `[patch.crates-io]`. It is not offered upstream.

Pure Rust crypto backend for [str0m](https://github.com/algesten/str0m).

## Usage

The primary way to use this backend is via the `rust-crypto` feature flag in `str0m`:

```toml
[dependencies]
str0m = { version = "0.14", default-features = false, features = ["rust-crypto"] }
```

## Advanced: Direct usage

For advanced use cases, you can use this crate directly without enabling the feature flag:

```rust
use str0m::Rtc;
use std::sync::Arc;

// Set as process-wide default
str0m_rust_crypto::default_provider().install_process_default();

// Or configure per-instance
let rtc = Rtc::builder()
    .set_crypto_provider(Arc::new(str0m_rust_crypto::default_provider()))
    .build();
```
