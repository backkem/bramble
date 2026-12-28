//! How much memory and disk this machine has free, for a warning about a large file (decision 0117), and how much memory
//! this program has: what the system says, or nothing. Nothing is refused by it.
//!
//! Windows says each by a call of its own, so this is the one module here with unsafe code. A Unix needs none: the disk is
//! asked by `statvfs` of `rustix`, which wasmtime brings, and Linux writes its memory into a file. What a Unix without
//! `/proc` has in memory is not asked.

// Allowed for the three calls below and nothing else; `Cargo.toml` denies it for the crate.
#![cfg_attr(windows, allow(unsafe_code))]

use std::path::Path;

use crate::devenv::Free;

/// What is free now, the disk's being that of the folder `dir`.
#[must_use]
pub fn at(dir: &Path) -> Free {
    Free {
        memory: memory(),
        disk: disk(dir),
    }
}

/// The memory that is this program's own, in bytes, with what the system put aside of it: what is only read of files is not
/// in it. A box's is that of the program that runs it.
#[must_use]
pub fn taken() -> Option<u64> {
    own()
}

#[cfg(unix)]
fn own() -> Option<u64> {
    in_status(&std::fs::read_to_string("/proc/self/status").ok()?)
}

/// `RssAnon:   12345 kB`, and the same of `VmSwap`.
#[cfg(any(unix, test))]
fn in_status(text: &str) -> Option<u64> {
    let of = |name| {
        let line = text.lines().find_map(|l| l.strip_prefix(name))?;
        line.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()
    };
    let swapped = of("VmSwap:").unwrap_or(0);
    of("RssAnon:")?.checked_add(swapped)?.checked_mul(1024)
}

#[cfg(unix)]
fn memory() -> Option<u64> {
    in_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

#[cfg(unix)]
fn disk(dir: &Path) -> Option<u64> {
    let disk = rustix::fs::statvfs(dir).ok()?;
    disk.f_bavail.checked_mul(disk.f_frsize)
}

/// `MemAvailable:   12345 kB`.
#[cfg(any(unix, test))]
fn in_meminfo(text: &str) -> Option<u64> {
    let line = text.lines().find_map(|l| l.strip_prefix("MemAvailable:"))?;
    let kb: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    kb.checked_mul(1024)
}

#[cfg(windows)]
mod system {
    /// `MEMORYSTATUSEX`: 64 bytes, the first field saying so.
    #[repr(C)]
    #[derive(Default)]
    pub(super) struct Memory {
        pub(super) length: u32,
        pub(super) load: u32,
        pub(super) total: u64,
        pub(super) available: u64,
        /// The page file, the address space and what is reserved.
        pub(super) others: [u64; 5],
    }

    /// `PROCESS_MEMORY_COUNTERS_EX`: the first field says how long it is, and the last is what is this process's own.
    #[repr(C)]
    #[derive(Default)]
    pub(super) struct Counters {
        pub(super) length: u32,
        pub(super) faults: u32,
        /// The working set and the pools, each also at its highest, and the page file's.
        pub(super) others: [usize; 8],
        pub(super) own: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        /// Never fails, and gives no handle that is to be closed.
        pub(super) fn GetCurrentProcess() -> *mut std::ffi::c_void;
        /// Nonzero on success.
        pub(super) fn K32GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            counters: *mut Counters,
            length: u32,
        ) -> i32;
        /// Nonzero on success.
        pub(super) fn GlobalMemoryStatusEx(memory: *mut Memory) -> i32;
        /// `folder` ends in a zero; `available` is what this user may take. The other two may be null. Nonzero on success.
        pub(super) fn GetDiskFreeSpaceExW(
            folder: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }
}

#[cfg(windows)]
fn memory() -> Option<u64> {
    let mut memory = system::Memory {
        length: u32::try_from(size_of::<system::Memory>()).ok()?,
        ..Default::default()
    };
    // SAFETY: `GlobalMemoryStatusEx` is `kernel32`'s, declared with its signature. It writes one `MEMORYSTATUSEX`, whose
    // fields are declared in their order and sizes and whose length is set as it asks, to a value of this frame's that
    // nothing else holds, and keeps no pointer to it.
    let said = unsafe { system::GlobalMemoryStatusEx(&raw mut memory) };
    (said != 0).then_some(memory.available)
}

#[cfg(windows)]
fn own() -> Option<u64> {
    let length = u32::try_from(size_of::<system::Counters>()).ok()?;
    let mut counters = system::Counters {
        length,
        ..Default::default()
    };
    // SAFETY: both are `kernel32`'s, declared with their signatures. The first gives a handle that always stands for this
    // process. The second writes at most `length` bytes, which is the size of `counters`, a value of this frame's that
    // nothing else holds and whose fields are declared in their order and sizes; it keeps no pointer to it.
    let said = unsafe {
        system::K32GetProcessMemoryInfo(system::GetCurrentProcess(), &raw mut counters, length)
    };
    (said != 0).then_some(u64::try_from(counters.own).ok()?)
}

#[cfg(windows)]
fn disk(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt as _;
    let folder: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let (mut available, none) = (0, std::ptr::null_mut());
    // SAFETY: `GetDiskFreeSpaceExW` is `kernel32`'s, declared with its signature. `folder` ends in a zero and lives
    // through the call, which reads it to there; `available` is a `u64` of this frame's that nothing else holds; the other
    // two may be null. It keeps none of them.
    let said =
        unsafe { system::GetDiskFreeSpaceExW(folder.as_ptr(), &raw mut available, none, none) };
    (said != 0).then_some(available)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_linux_says_is_read() {
        let meminfo = "MemTotal:       16000000 kB\nMemFree:  5 kB\nMemAvailable:    8000 kB\n";
        assert_eq!(in_meminfo(meminfo), Some(8000 * 1024));
        assert_eq!(in_meminfo("MemTotal: 1 kB\n"), None);
    }

    #[test]
    fn what_a_linux_says_of_a_program_is_read() {
        let status = "Name: x\nVmRSS:  900 kB\nRssAnon:     640 kB\nVmSwap:       10 kB\n";
        assert_eq!(in_status(status), Some(650 * 1024));
        assert_eq!(in_status("VmSwap: 10 kB\n"), None);
    }

    /// What is taken here is counted, once it is written to.
    #[test]
    fn what_this_program_takes_is_counted() {
        if cfg!(any(windows, target_os = "linux")) {
            let before = taken().expect("a number");
            let much = std::hint::black_box(vec![1u8; 64 << 20]);
            let after = taken().expect("a number");
            assert!(after > before + (48 << 20), "{before} {after}");
            drop(much);
        }
    }

    /// The system's own calls: a number that this machine can have, and none for a folder that is not there.
    #[test]
    fn this_machine_says_something() {
        let free = at(&std::env::temp_dir());
        let likely = 1 << 20..1u64 << 60;
        assert!(free.disk.is_some_and(|n| likely.contains(&n)), "{free:?}");
        if cfg!(any(windows, target_os = "linux")) {
            assert!(free.memory.is_some_and(|n| likely.contains(&n)), "{free:?}");
        }
        assert_eq!(at(Path::new("/no such folder/here")).disk, None);
    }
}
