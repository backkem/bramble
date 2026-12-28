//! Compiling the box's components, through wasmnet's compile cache when the box has one
//! (decision 0069).
//!
//! What wasmtime compiles from a component is kept in a **compile cache**, a directory of
//! wasmnet's `CompileCache`, named by the SHA-256 of the bytes the box read and checked
//! (`components`) and by the engine's settings, so that a box's next start, and its next replica
//! of an image it ran before, loads the native code instead of compiling it again. The host
//! grows by the setting and nothing else: the cache, its keys, its locks and its pruning are
//! wasmnet's, and so is the one call that loads native code.
//!
//! The directory is the embedder's to name, never anything in the box's directory: a box copied
//! to another machine carries none of it. `brambled` names `--compile-cache <dir>`, or by default
//! the user's own cache directory (`<the platform's per-user cache>/bramble/compile-cache`);
//! `--compile-cache off` compiles everything at each start, as before.
//!
//! What is kept is native code that runs without a check of its own: whoever can write the
//! directory chooses what the box runs, whatever its components manifest says. So a directory is
//! used only if this process can write it and, on Unix, only if it is the user's and nobody else
//! may write it; otherwise the box runs without a cache and says why
//! (`host compile-cache-unusable`). Windows' access lists are not read: there the directory is
//! taken as the user's because it is in the user's profile, which the default is.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use wasmnet_host::wasmtime::component::Component;
use wasmnet_host::wasmtime::{Config, Engine};
use wasmnet_host::{CacheStats, CompileCache, CoreModules, FindModule};

/// The most the cache directory holds before wasmnet prunes the least recently used artifacts
/// (wasmnet raises it to twice the largest artifact, should one be larger).
pub(crate) const BUDGET: u64 = 2 << 30;

/// How a component becomes machine code for the host's engine: compiled, loaded from a compile
/// cache, or loaded as a build machine compiled it, as the embedder decides. [`Compiler`] is the
/// host's own; an embedder that ships machine code for its components writes its own, and
/// answers for the trust its loading needs (an `unsafe` call of wasmtime's, in its own crate).
///
/// Used from two threads: the box's, and the one that makes what its owner brought ready beside it.
pub trait Machine: Send + Sync {
    /// `bytes`, a component the box read and checked, as machine code for `engine`; and whether
    /// it was loaded rather than compiled. `Err` in words: the device it was for does not start
    /// (the switch and the node: the box does not).
    fn component(&self, engine: &Engine, bytes: &[u8]) -> Result<(Component, bool), String>;

    /// The pieces of its code that `component` imports (decision 0119) as machine code for `engine`, put
    /// into `modules`, from the bytes that `find` finds by an import's name; and whether all were loaded
    /// rather than compiled. One is compiled after another, and what each took is given back before the
    /// next. Each time `find` is asked, `made` is told first how many are ready; an error of `find` ends it, and what was
    /// made is kept as ever. Compiled anew each time, unless the embedder keeps them.
    fn pieces(
        &self,
        modules: &CoreModules,
        engine: &Engine,
        component: &Component,
        find: &FindModule<'_>,
        made: &(dyn Fn(usize) + Sync),
    ) -> Result<bool, String> {
        let asked = AtomicUsize::new(0);
        let find = |name: &str| {
            made(asked.fetch_add(1, Ordering::Relaxed));
            find(name)
        };
        let loaded = modules.load(engine, component, None, 1, &find);
        loaded.map(|()| false).map_err(|e| e.to_string())
    }

    /// Whether what it made once is loaded the next time, by another run of the box too.
    fn keeps(&self) -> bool {
        self.cache_dir().is_some()
    }

    /// What the console says of it at `host ready` and `host stats`.
    fn said(&self) -> String;

    /// A line the console says once at the start, if any: why a cache asked for is not used.
    fn note(&self) -> Option<&str> {
        None
    }

    /// A compile cache's directory, handed to wasmnet for what it compiles itself: the images
    /// the node supplies (decision 0070). A stopgap with a second way to machine code, until
    /// wasmnet's supply asks the embedder (wasmnet ask 74). With none, wasmnet compiles a supplied
    /// image without a cache; an engine that cannot compile fails it, and that device alone.
    fn cache_dir(&self) -> Option<&Path> {
        None
    }
}

/// The embedder's settings of the host's engine (a target, unwind information), applied when the
/// engine is made; machine code loaded from elsewhere must have been compiled with the same.
pub type EngineSettings = Arc<dyn Fn(&mut Config) + Send + Sync>;

/// The box's compiler: wasmtime, through the compile cache when there is one.
pub struct Compiler {
    cache: Option<CompileCache>,
    /// The same directory, for the pieces of a component alone: what it counts is how many of them are ready.
    pieces: Option<CompileCache>,
    /// What wasmtime compiled without a cache.
    compiled: AtomicU64,
    /// The console's line when the directory given cannot be used.
    note: Option<String>,
}

impl Compiler {
    /// The compiler with a cache in `dir` if it can be used, or with none (`None`, or a directory
    /// that cannot be used, which [`Compiler::note`] then says).
    pub fn open(dir: Option<PathBuf>) -> Compiler {
        let Some(dir) = dir else {
            return Compiler::without(None);
        };
        match usable(&dir) {
            Ok(()) => Compiler {
                cache: Some(CompileCache::new(&dir).with_budget(BUDGET)),
                pieces: Some(CompileCache::new(dir).with_budget(BUDGET)),
                compiled: AtomicU64::new(0),
                note: None,
            },
            Err(reason) => Compiler::without(Some(format!(
                "host compile-cache-unusable dir={} reason={reason:?}",
                dir.display()
            ))),
        }
    }

    /// A compiler with no cache, whose [`Compiler::note`] is `note`.
    pub fn without(note: Option<String>) -> Compiler {
        Compiler {
            cache: None,
            pieces: None,
            compiled: AtomicU64::new(0),
            note,
        }
    }

    /// The console's line when the cache asked for is not used, and why.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// The cache's directory, if the box has one.
    pub(crate) fn dir(&self) -> Option<&Path> {
        self.cache.as_ref().map(CompileCache::dir)
    }

    /// `bytes` compiled for `engine`, or loaded from the cache; and whether it was loaded.
    pub(crate) fn compile(
        &self,
        engine: &Engine,
        bytes: &[u8],
    ) -> Result<(Component, bool), String> {
        match &self.cache {
            Some(cache) => {
                let hits = cache.stats().hits;
                let component = cache.load_bytes(engine, bytes).map_err(|e| e.to_string())?;
                Ok((component, cache.stats().hits > hits))
            }
            None => {
                let component = Component::from_binary(engine, bytes).map_err(|e| e.to_string())?;
                self.compiled.fetch_add(1, Ordering::Relaxed);
                Ok((component, false))
            }
        }
    }

    /// What the console says of it: `compile-cache=<dir> compiled=<n> cached=<n>`, or
    /// `compile-cache=off compiled=<n>`: what wasmtime compiled so far, and what was loaded
    /// instead.
    pub(crate) fn said(&self) -> String {
        match &self.cache {
            Some(cache) => {
                let CacheStats { hits, misses, .. } = cache.stats();
                let pieces = self.pieces.as_ref().map(CompileCache::stats);
                let pieces = pieces.unwrap_or_default();
                let (hits, misses) = (hits + pieces.hits, misses + pieces.misses);
                format!(
                    "compile-cache={} compiled={misses} cached={hits}",
                    cache.dir().display()
                )
            }
            None => format!(
                "compile-cache=off compiled={}",
                self.compiled.load(Ordering::Relaxed)
            ),
        }
    }
}

/// Whether the box may keep native code in `dir`: it can be made and written, and, on Unix, it
/// belongs to the user this process runs as and nobody else may write it.
fn usable(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot make it: {e}"))?;
    let probe = dir.join(format!("probe-{}.tmp", std::process::id()));
    std::fs::write(&probe, b"").map_err(|e| format!("cannot write in it: {e}"))?;
    let checked = owned(dir, &probe);
    let _ = std::fs::remove_file(&probe);
    checked
}

/// On Unix: `dir` belongs to whoever owns `probe` (a file this process just made, so this
/// process's user), and neither its group nor others may write it.
#[cfg(unix)]
fn owned(dir: &Path, probe: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt as _;
    let meta = std::fs::metadata(dir).map_err(|e| e.to_string())?;
    let me = std::fs::metadata(probe).map_err(|e| e.to_string())?.uid();
    if meta.uid() != me {
        return Err(format!(
            "it belongs to user {}, not to this one ({me}); what it holds is run as native code",
            meta.uid()
        ));
    }
    let mode = meta.mode() & 0o777;
    if mode & 0o022 != 0 {
        return Err(format!(
            "others may write it (mode {mode:o}); what it holds is run as native code: chmod go-w"
        ));
    }
    Ok(())
}

/// Elsewhere (Windows) the access list is not read (decision 0069).
#[cfg(not(unix))]
fn owned(_dir: &Path, _probe: &Path) -> Result<(), String> {
    Ok(())
}

impl Machine for Compiler {
    fn component(&self, engine: &Engine, bytes: &[u8]) -> Result<(Component, bool), String> {
        self.compile(engine, bytes)
    }

    fn pieces(
        &self,
        modules: &CoreModules,
        engine: &Engine,
        component: &Component,
        find: &FindModule<'_>,
        made: &(dyn Fn(usize) + Sync),
    ) -> Result<bool, String> {
        let asked = AtomicUsize::new(0);
        let stats = || self.pieces.as_ref().map(CompileCache::stats);
        let before = stats();
        let find = |name: &str| {
            let asked = asked.fetch_add(1, Ordering::Relaxed);
            // Those it had are never asked for.
            let ready = stats().zip(before).map_or(asked, |(now, then)| {
                let ready = (now.hits + now.misses) - (then.hits + then.misses);
                usize::try_from(ready).unwrap_or(asked)
            });
            made(ready);
            find(name)
        };
        modules
            .load(engine, component, self.pieces.as_ref(), 1, &find)
            .map_err(|e| e.to_string())?;
        Ok(before.is_some() && asked.into_inner() == 0)
    }

    fn said(&self) -> String {
        Compiler::said(self)
    }

    fn note(&self) -> Option<&str> {
        Compiler::note(self)
    }

    fn cache_dir(&self) -> Option<&Path> {
        self.dir()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory under a file cannot be made: the cache is off, and said; one that can is
    /// used, and the probe leaves nothing in it.
    #[test]
    fn a_directory_that_cannot_be_made_is_not_used() {
        let base = std::env::temp_dir().join(format!("brambled-compile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let file = base.join("a-file");
        std::fs::write(&file, b"x").unwrap();
        let compiler = Compiler::open(Some(file.join("cache")));
        let said = compiler.note();
        assert!(compiler.dir().is_none());
        let said = said.unwrap();
        assert!(
            said.starts_with("host compile-cache-unusable dir="),
            "{said}"
        );
        assert_eq!(compiler.said(), "compile-cache=off compiled=0");
        let compiler = Compiler::open(Some(base.join("cache")));
        let said = compiler.note();
        assert!(said.is_none(), "{said:?}");
        assert_eq!(compiler.dir(), Some(base.join("cache").as_path()));
        assert_eq!(std::fs::read_dir(base.join("cache")).unwrap().count(), 0);
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// Off is off, and says nothing.
    #[test]
    fn off_is_off() {
        let compiler = Compiler::open(None);
        let said = compiler.note();
        assert!(compiler.dir().is_none() && said.is_none());
    }

    /// On Unix, a directory others may write is not used.
    #[cfg(unix)]
    #[test]
    fn a_directory_others_may_write_is_not_used() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("brambled-open-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
        let compiler = Compiler::open(Some(dir.clone()));
        let said = compiler.note();
        assert!(compiler.dir().is_none());
        assert!(said.unwrap().contains("others may write it"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
