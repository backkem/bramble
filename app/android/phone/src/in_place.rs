//! Machine code of this library's own, run where it lies in the library's file.
//!
//! Wasmtime copies machine code that it is handed as bytes, and a copy is memory of the app's own: 48 MB for the box's
//! components (README.md, "Memory"). Used where it lies, its pages are the file's, which Android
//! may drop and read again, and one that nothing touches is never read. Wasmtime can load so (`deserialize_raw`), but leaves it to
//! its embedder to make the code executable, and then for all code of that engine: what it compiled or mapped itself too.
//! That is what is here.
//!
//! The bytes are as safe as the rest of the library: a part of the APK that Android checked by its signature, in a
//! directory where the app cannot write, mapped read-only and never made writable.

use std::sync::Arc;

use rustix::mm::{MprotectFlags, mprotect};
use wasmtime::{Config, CustomCodeMemory, Error, Result};
use wasmtime_internal_jit_icache_coherence::{clear_cache, pipeline_flush_mt};

use crate::once::Once;

/// Has the engine run code where it lies. `held` says whether an address is in what the library holds.
pub(crate) fn runs(config: &mut Config, held: fn(*const u8) -> bool) {
    config.with_custom_code_memory(Some(Arc::new(Once {
        ours: held,
        with: Runs(held),
    })));
}

/// Private to this module, so that only Wasmtime calls what is below.
struct Runs(fn(*const u8) -> bool);

impl CustomCodeMemory for Runs {
    fn required_alignment(&self) -> usize {
        rustix::param::page_size()
    }

    fn publish_executable(&self, code: *const u8, long: usize) -> Result<()> {
        // What came from the library's file was never written here, and the kernel makes an executable page of a file fit
        // to be run by itself, as it does for the library's own code.
        let written = !(self.0)(code);
        if written {
            // SAFETY: Wasmtime gives the instructions of a file it holds, which are mapped, whole and readable.
            unsafe { clear_cache(code.cast(), long)? };
        }
        // SAFETY: these are pages that hold machine code Wasmtime just loaded or made and hands to nobody before this
        // returns: its own, already read-only, or the library's, which are read-only from the start and stay so.
        // Nothing becomes writable. What else lies in the last page are tables of the same file, or what fills it up.
        unsafe {
            mprotect(
                code.cast_mut().cast(),
                long,
                MprotectFlags::READ | MprotectFlags::EXEC,
            )
        }
        .map_err(|e| Error::msg(format!("the code cannot be made executable: {e}")))?;
        if written {
            pipeline_flush_mt()?;
        }
        Ok(())
    }

    /// Nothing: Wasmtime asks when it lets go of code, which it then unmaps if it is its own. The library's stays as it is, for
    /// the next that loads it.
    fn unpublish_executable(&self, _: *const u8, _: usize) -> Result<()> {
        Ok(())
    }
}
