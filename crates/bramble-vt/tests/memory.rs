//! No memory is taken while a terminal reads or its changes are taken: counted, not read off the code.

// A counting allocator cannot be written without.
#![allow(unsafe_code)]

mod common;

use bramble_vt::Outside;
use common::terminal;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static TAKEN: Cell<u64> = const { Cell::new(0) };
}

// SAFETY: every call goes to the system's allocator as it came.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = TAKEN.try_with(|taken| taken.set(taken.get() + 1));
        // SAFETY: as the caller promised.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        // SAFETY: as the caller promised.
        unsafe { System.dealloc(at, layout) }
    }
    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let _ = TAKEN.try_with(|taken| taken.set(taken.get() + 1));
        // SAFETY: as the caller promised.
        unsafe { System.realloc(at, layout, size) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

struct Counts(u64);
impl Outside for Counts {
    fn answer(&mut self, bytes: &[u8]) {
        self.0 += bytes.len() as u64;
    }
    fn told(&mut self, _: u16, text: &[u8]) {
        self.0 += text.len() as u64;
    }
}

#[test]
fn reading_takes_none() {
    // Text, colours past what there are numbers for, wide characters past it too, clusters, links, titles, a long
    // copy, questions, scrolling, the other screen.
    let mut out = Vec::new();
    for n in 0..90_000_u32 {
        let [r, g, b, _] = n.to_le_bytes();
        let wide = char::from_u32(0x4e00 + n % 0x5200).unwrap();
        out.extend(format!("\x1b[1;38;2;{r};{g};{b}mword {wide}e\u{301}").bytes());
        match n % 64 {
            0 => out.extend(
                format!(
                    "\x1b]8;;https://a.example/{n}{:0400}\x1b\\link\x1b]8;;\x07",
                    0
                )
                .bytes(),
            ),
            1 => out.extend(b"\x1b]0;a title\x07\x1b[6n\x1b[c\x1b[?2026$p"),
            2 => {
                out.extend(b"\x1b[?1049h\x1b[2;5r\x1b[5;1H\n\n\x1bM\x1b[3@\x1b[2P\x1b[?1049l\x1b[r")
            }
            3 => out.extend(format!("\x1b]52;c;{:020000}\x07", 0).bytes()),
            _ => out.extend(b"\r\n"),
        }
    }
    let mut terminal = terminal(120, 40, 2000);
    let mut counts = Counts(0);
    let mut told = 0;
    let before = TAKEN.get();
    for chunk in out.chunks(4096) {
        let mut rest = chunk;
        while !rest.is_empty() {
            let read = terminal.read(rest, &mut counts);
            rest = &rest[read..];
        }
        terminal.take_changes(0, 41, |_, _, cells| told += cells.len());
        told += terminal.take_styles().len();
    }
    terminal.tidy();
    assert_eq!(TAKEN.get() - before, 0);
    assert!(counts.0 > 0 && told > 0);
}
