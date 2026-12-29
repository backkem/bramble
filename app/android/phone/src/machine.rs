//! The box's machine code. What this build holds was made on the build machine (`../make`) and is found by the SHA-256 of its
//! component's bytes. All else is compiled here by the box's own compiler and kept for the next start: an app's image, the pieces
//! of a workbench. What is built in runs where it lies in the library (`in_place`), or as a copy where a phone does
//! not allow that. Unsafe code is here because machine code runs as it is.

use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use bramble_native_host::components::hex;
use bramble_native_host::wasmtime::Engine;
use bramble_native_host::wasmtime::component::Component;
use bramble_native_host::{Compiler, Machine};
use sha2::{Digest as _, Sha256};
use wasmnet_host::{CoreModules, FindModule};

/// The machine code of a component `../make` compiled, built into the library (`build.rs`).
struct Built {
    /// The component's file in the components directory.
    file: &'static str,
    /// The SHA-256 of its bytes, in small letters.
    sha256: &'static str,
    /// Its machine code for AArch64 Android.
    aarch64: &'static [u8],
}

/// Machine code that begins where a page does, whatever Android's pages are, 4 KB or 16: its instructions are then on pages of
/// their own, which can be made executable. A build given no components (`cargo test`, a lint) has none.
#[allow(dead_code)]
#[repr(C, align(16384))]
struct Paged<T: ?Sized>(T);

/// What a reference to a built-in component starts with: the file the box reads in the component's
/// place on the phone, where its machine code is all it runs, followed by its SHA-256 in hex and a
/// line break. The library carries no copy of the component there, only its machine code.
macro_rules! REFERENCE {
    () => {
        "bramble built-in sha256:"
    };
}

include!(concat!(env!("OUT_DIR"), "/built.rs"));

/// The SHA-256 a reference names, if `bytes` is one.
fn reference(bytes: &[u8]) -> Option<&str> {
    let hex = std::str::from_utf8(bytes).ok()?;
    let hex = hex.strip_prefix(REFERENCE!())?.strip_suffix('\n')?;
    (hex.len() == 64).then_some(hex)
}

/// What the app says of its built-in code where the phone lets it run so.
const IN_PLACE: &str = "the built-in code runs where it lies in the app's file";

/// The component of `code`, run where it lies; or, where a phone does not have that or something else holds it already (`once`),
/// a copy, with the reason.
///
/// # Safety
///
/// `code` is what Wasmtime itself precompiled, whole.
unsafe fn load(
    engine: &Engine,
    code: &'static [u8],
) -> wasmtime::Result<(Component, Option<wasmtime::Error>)> {
    // SAFETY: the caller's word, and `code` stays as it is for as long as the process runs.
    match unsafe { Component::deserialize_raw(engine, NonNull::from(code)) } {
        Ok(loaded) => Ok((loaded, None)),
        // SAFETY: the caller's word.
        Err(why) => unsafe { Component::deserialize(engine, code) }.map(|copy| (copy, Some(why))),
    }
}

/// The box's machine.
pub(crate) struct Phones {
    compiler: Compiler,
    loaded: AtomicU32,
    /// How many of those run where they lie in the library, and what loading all took.
    in_place: AtomicU32,
    took: AtomicU64,
    /// Which way that is, as it was said last.
    said: Mutex<String>,
}

impl Phones {
    /// One that keeps what it compiles in `dir`.
    pub(crate) fn keeps_in(dir: PathBuf) -> Self {
        Self {
            compiler: Compiler::open(Some(dir)),
            loaded: AtomicU32::new(0),
            in_place: AtomicU32::new(0),
            took: AtomicU64::new(0),
            said: Mutex::default(),
        }
    }

    /// Which way the built-in code runs, once for each that comes: among the box's lines, and in what is told of this run
    /// if it ends badly. One copy among many says more than those that need none.
    fn says(&self, words: &str) {
        let mut said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        if *said == words || (words == IN_PLACE && !said.is_empty()) {
            return;
        }
        words.clone_into(&mut said);
        drop(said);
        #[cfg(target_os = "android")]
        {
            oxidroid_xilem::says(words);
            crate::phone::node().tell(words);
        }
    }
}

impl Machine for Phones {
    fn component(&self, engine: &Engine, bytes: &[u8]) -> Result<(Component, bool), String> {
        let refers = reference(bytes);
        let sha256 = refers.map_or_else(|| hex(&Sha256::digest(bytes)), str::to_owned);
        let built = BUILT.iter().find(|built| built.sha256 == sha256);
        let Some(built) = built else {
            return match refers {
                Some(_) => Err(format!(
                    "a reference to the component sha256:{sha256}, which this build does not hold"
                )),
                None => Machine::component(&self.compiler, engine, bytes),
            };
        };
        if !cfg!(all(target_os = "android", target_arch = "aarch64")) {
            let made = Machine::component(&self.compiler, engine, bytes);
            return made.map_err(|e| format!("{}: {e}", built.file));
        }
        let since = Instant::now();
        // SAFETY: the only bytes ever given to these calls are the constants of `BUILT`, built
        // into the library and packed in the APK with it, and chosen by the SHA-256 of the
        // component the box asks for (its reference's, on the phone): `bramble-android-make` made them with Wasmtime's own
        // `precompile_component`, from those very bytes, with the box's engine (wasmnet's host
        // and its disk adapter, as `bramble-native-host` makes it, and `place::engine`'s
        // settings), by the same Wasmtime (50.0.1 with this workspace's patch), for AArch64
        // Android. No file, download or other source is ever deserialized. A mismatch is
        // refused by Wasmtime itself before anything is run (`check_compatible`: the
        // object's format and version, Wasmtime's version, the target, Cranelift's flags
        // against this CPU, the engine's tunables and WebAssembly features).
        // Where they lie they are constants, mapped read-only for as long as the library is, which is never unloaded.
        let loaded = unsafe { load(engine, built.aarch64) };
        let (loaded, copied) = loaded.map_err(|e| {
            format!(
                "{}: its machine code is refused by this engine: {e}",
                built.file
            )
        })?;
        match copied {
            None => {
                self.in_place.fetch_add(1, Ordering::Relaxed);
                self.says(IN_PLACE);
            }
            Some(why) => self.says(&format!("the built-in code runs as a copy of it: {why:#}")),
        }
        self.loaded.fetch_add(1, Ordering::Relaxed);
        let took = u64::try_from(since.elapsed().as_micros()).unwrap_or(u64::MAX);
        self.took.fetch_add(took, Ordering::Relaxed);
        Ok((loaded, true))
    }

    fn pieces(
        &self,
        modules: &CoreModules,
        engine: &Engine,
        component: &Component,
        find: &FindModule<'_>,
        made: &(dyn Fn(usize) + Sync),
    ) -> Result<bool, String> {
        self.compiler.pieces(modules, engine, component, find, made)
    }

    fn keeps(&self) -> bool {
        self.compiler.keeps()
    }

    fn said(&self) -> String {
        let [loaded, in_place] = [&self.loaded, &self.in_place].map(|n| n.load(Ordering::Relaxed));
        let took = self.took.load(Ordering::Relaxed);
        let compiler = Machine::said(&self.compiler);
        format!("built-in={loaded} in-place={in_place} built-in-us={took} {compiler}")
    }

    fn note(&self) -> Option<&str> {
        self.compiler.note()
    }

    fn cache_dir(&self) -> Option<&Path> {
        Machine::cache_dir(&self.compiler)
    }
}

/// Whether an address is in the machine code that the library holds.
#[cfg(target_os = "android")]
pub(crate) fn held(code: *const u8) -> bool {
    let mut all = BUILT.iter();
    all.any(|built| built.aarch64.as_ptr_range().contains(&code))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Barrier, OnceLock};

    use wasmtime::{Config, CustomCodeMemory};

    use super::*;
    use crate::once::Once;

    #[test]
    fn a_reference_is_its_words_and_a_hash() {
        let sha256 = "5b".repeat(32);
        let whole = format!("{}{sha256}\n", REFERENCE!());
        assert_eq!(reference(whole.as_bytes()), Some(&*sha256));
        for none in [
            &whole[1..],
            whole.trim_end(),
            "\0asm",
            &format!("{whole}\n"),
        ] {
            assert_eq!(reference(none.as_bytes()), None, "{none:?}");
        }
    }

    /// Code made for a test, by Wasmtime, and lent to it for good; and where that is.
    static LENT: OnceLock<&'static [u8]> = OnceLock::new();

    fn lent(code: *const u8) -> bool {
        LENT.get()
            .is_some_and(|lent| lent.as_ptr_range().contains(&code))
    }

    /// The test runs nothing of what it loads, so nothing is made executable.
    struct Nothing;

    impl CustomCodeMemory for Nothing {
        /// What Wasmtime's own copies lie at on every machine that this is tested on.
        fn required_alignment(&self) -> usize {
            4096
        }
        fn publish_executable(&self, _: *const u8, _: usize) -> wasmtime::Result<()> {
            Ok(())
        }
        fn unpublish_executable(&self, _: *const u8, _: usize) -> wasmtime::Result<()> {
            Ok(())
        }
    }

    /// An engine of its own, as each box has.
    fn engine() -> Engine {
        let mut config = Config::new();
        config.with_custom_code_memory(Some(Arc::new(Once {
            ours: lent,
            with: Nothing,
        })));
        Engine::new(&config).unwrap()
    }

    /// Whether what was loaded is a copy.
    fn loads(engine: &Engine) -> (Component, bool) {
        // SAFETY: `LENT` is what `precompile_component` gave.
        let (loaded, copied) = unsafe { load(engine, LENT.get().unwrap()) }.unwrap();
        (loaded, copied.is_some())
    }

    /// Without `once` Wasmtime ends the process here: what is held is let in a second time.
    #[test]
    fn built_in_code_held_already_is_loaded_as_a_copy() {
        // A component of one module of one function that does nothing.
        let module = b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x03\x02\x01\0\x0a\x04\x01\x02\0\x0b";
        let mut component = b"\0asm\x0d\0\x01\0\x01".to_vec();
        component.push(module.len().try_into().unwrap());
        component.extend_from_slice(module);
        let made = engine().precompile_component(&component).unwrap();
        // Begins where a page does, as `Paged` does.
        let room = vec![0; made.len() + (1 << 16)].leak();
        let at = room.as_ptr().align_offset(1 << 16);
        let place = &mut room[at..][..made.len()];
        place.copy_from_slice(&made);
        LENT.set(place).unwrap();

        let boxes = [engine(), engine()];
        let (first, copy) = loads(&boxes[0]);
        assert!(!copy);
        let (second, copy) = loads(&boxes[1]);
        assert!(copy);
        // A handle outlives the box and its first handle.
        let last = first.clone();
        drop((first, second));
        assert!(loads(&boxes[1]).1);
        assert!(loads(&boxes[1]).1, "a copy let go of frees nothing");
        drop(last);
        assert!(!loads(&boxes[1]).1);

        // Both at once, again and again: never two where it lies, and all of them loaded.
        let (lying, start) = (AtomicU32::new(0), Barrier::new(2));
        std::thread::scope(|threads| {
            for engine in &boxes {
                threads.spawn(|| {
                    start.wait();
                    for _ in 0..500 {
                        let (loaded, copy) = loads(engine);
                        if !copy {
                            assert_eq!(lying.fetch_add(1, Ordering::SeqCst), 0);
                            lying.fetch_sub(1, Ordering::SeqCst);
                        }
                        drop(loaded);
                    }
                });
            }
        });
        assert!(!loads(&boxes[0]).1, "all let go of");
    }
}
