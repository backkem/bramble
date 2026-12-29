//! A piece of the library's machine code is in use where it lies once at a time.
//!
//! Wasmtime keeps the code of a process by its address, and ends the process where a piece comes a second time while the
//! first is still held: by a box that ends while the next one begins, by a second box in the process, or for an app's file that is a
//! component the library holds too. So the second is refused here, and `machine` loads a copy of it.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use wasmtime::{CustomCodeMemory, Error, Result};

/// How often each piece is held, by its address: all of the process's, as Wasmtime keeps them.
static HELD: Mutex<BTreeMap<usize, usize>> = Mutex::new(BTreeMap::new());

fn held() -> MutexGuard<'static, BTreeMap<usize, usize>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What makes code executable (`with`), asked for a piece of the library's only while nothing else holds that piece.
pub(crate) struct Once<M> {
    /// Whether an address is in what the library holds.
    pub(crate) ours: fn(*const u8) -> bool,
    pub(crate) with: M,
}

impl<M: CustomCodeMemory> CustomCodeMemory for Once<M> {
    fn required_alignment(&self) -> usize {
        self.with.required_alignment()
    }

    fn publish_executable(&self, code: *const u8, long: usize) -> Result<()> {
        if (self.ours)(code) {
            // Asked and taken under one lock. Counted if it is refused too: Wasmtime lets go of that as of any other.
            let mut held = held();
            let holders = held.entry(code.addr()).or_insert(0);
            *holders += 1;
            if *holders > 1 {
                return Err(Error::msg("it is in use there already"));
            }
        }
        self.with.publish_executable(code, long)
    }

    /// Wasmtime asks when the last that held the code is gone, after it has forgotten the address.
    fn unpublish_executable(&self, code: *const u8, long: usize) -> Result<()> {
        let done = self.with.unpublish_executable(code, long);
        if (self.ours)(code) {
            let mut held = held();
            if let Some(holders) = held.get_mut(&code.addr()) {
                *holders -= 1;
                if *holders == 0 {
                    held.remove(&code.addr());
                }
            }
        }
        done
    }
}
