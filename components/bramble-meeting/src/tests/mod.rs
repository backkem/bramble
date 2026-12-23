//! The core's laws, as unit tests: the component crates' pattern, so that the test binaries hold
//! none of the component's glue (it imports what a test runner does not give). Each module reads
//! the crate by its name, as a user of it would. Run natively and as wasm.

#![allow(unreachable_pub)]

mod bridge;
mod common;
mod join;
mod meet;
mod pow;
mod wall;
