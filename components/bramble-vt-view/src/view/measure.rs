//! What a picture costs, said on the line beside it with the feature `measure` and not counted without it.

#[cfg(not(feature = "measure"))]
mod counts {
    pub(in crate::view) const fn out(_calls: u32, _bytes: usize) {}
    pub(in crate::view) fn piece(_bytes: usize) {}
    pub(in crate::view) fn frame(job: impl FnOnce()) {
        job();
    }
}

#[cfg(feature = "measure")]
mod counts {
    use crate::view::clock::monotonic_clock::now;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    /// Counts what is taken of memory.
    struct Counting;

    #[global_allocator]
    static COUNTING: Counting = Counting;

    thread_local! {
        static TAKEN: Cell<u64> = const { Cell::new(0) };
        static CALLS: Cell<(u32, usize)> = const { Cell::new((0, 0)) };
        /// Since the last picture: bytes read, in how many pieces, when the first of them came, what memory was taken by then.
        static READ: Cell<(usize, u32, u64)> = const { Cell::new((0, 0, 0)) };
        static BEFORE: Cell<u64> = const { Cell::new(0) };
        static COUNT: Cell<u32> = const { Cell::new(0) };
    }

    // SAFETY: every call goes to the system's allocator as it came.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            TAKEN.set(TAKEN.get() + 1);
            // SAFETY: as the caller promised.
            unsafe { System.alloc(layout) }
        }
        unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
            // SAFETY: as the caller promised.
            unsafe { System.dealloc(at, layout) }
        }
        unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            TAKEN.set(TAKEN.get() + 1);
            // SAFETY: as the caller promised.
            unsafe { System.realloc(at, layout, size) }
        }
    }

    pub(in crate::view) fn out(calls: u32, bytes: usize) {
        let (before, length) = CALLS.get();
        CALLS.set((before + calls, length + bytes));
    }

    pub(in crate::view) fn piece(bytes: usize) {
        let (length, pieces, first) = READ.get();
        let first = if pieces == 0 { now() } else { first };
        READ.set((length + bytes, pieces + 1, first));
    }

    pub(in crate::view) fn frame(job: impl FnOnce()) {
        let (taken, begun) = (TAKEN.get(), now());
        job();
        let ended = now();
        let (calls, bytes) = CALLS.take();
        let (read, pieces, first) = READ.take();
        let waited = if pieces == 0 { 0 } else { ended - first };
        COUNT.set(COUNT.get() + 1);
        super::super::host::say(&format!(
            "picture {}: {calls} calls, {bytes} bytes to the GPU, {} times memory, {} us; read {read} bytes in {pieces} pieces, \
             {} times memory, from the first of them {} us",
            COUNT.get(),
            TAKEN.get() - taken,
            (ended - begun) / 1000,
            taken - BEFORE.get(),
            waited / 1000,
        ));
        BEFORE.set(TAKEN.get());
    }
}

pub(super) use counts::{frame, out, piece};
