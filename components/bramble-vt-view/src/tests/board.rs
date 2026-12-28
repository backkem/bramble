//! What the GPU holds is what the terminal shows, whatever was read and however it was told; and in a steady state it is told
//! little, and takes no memory for it.

use crate::{Board, Glass, SETTING, SLOTS, Seen, Theme};
use bramble_glyphs::{Face, Pen};
use bramble_vt::{Glyph, Marks, Outside, Size, Terminal, glyph, style};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;
#[global_allocator]
static COUNTING: Counting = Counting;
thread_local!(static TAKEN: Cell<usize> = const { Cell::new(0) });

// A counting allocator cannot be written without.
// SAFETY: every call goes to the system's allocator as it came.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        TAKEN.set(TAKEN.get() + 1);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        unsafe { System.dealloc(at, layout) }
    }
}

/// A GPU that only remembers.
struct Memory {
    cells: Vec<u8>,
    looks: Vec<u8>,
    slots: Vec<u8>,
    tiles: Vec<Vec<u8>>,
    setting: [u8; SETTING],
    calls: usize,
    bytes: usize,
}

impl Memory {
    fn new(cells: usize, tiles: u16, pen: &Pen) -> Self {
        let tile = usize::from(pen.width()) * usize::from(pen.height());
        Self {
            cells: vec![0; 4 * cells],
            looks: vec![0; 16 << 16],
            slots: vec![0; 2 * SLOTS],
            tiles: vec![vec![0; tile]; tiles.into()],
            setting: [0; SETTING],
            calls: 0,
            bytes: 0,
        }
    }
    fn count(&mut self, bytes: usize) {
        self.calls += 1;
        self.bytes += bytes;
    }
    fn number(&self, at: usize) -> usize {
        u32::from_le_bytes(self.setting[4 * at..][..4].try_into().unwrap()) as usize
    }
}

impl Glass for Memory {
    fn cells(&mut self, at: usize, cells: &[u8]) {
        self.count(cells.len());
        self.cells[4 * at..][..cells.len()].copy_from_slice(cells);
    }
    fn looks(&mut self, at: u16, looks: &[u8]) {
        self.count(looks.len());
        self.looks[16 * usize::from(at)..][..looks.len()].copy_from_slice(looks);
    }
    fn slots(&mut self, at: usize, tiles: [u8; 4]) {
        assert_eq!(at % 2, 0);
        self.count(4);
        self.slots[2 * at..][..4].copy_from_slice(&tiles);
    }
    fn tile(&mut self, tile: u16, coverage: &[u8]) {
        self.count(coverage.len());
        self.tiles[usize::from(tile)].copy_from_slice(coverage);
    }
    fn setting(&mut self, setting: &[u8; SETTING]) {
        self.count(SETTING);
        self.setting = *setting;
    }
}

struct Nobody;
impl Outside for Nobody {
    fn answer(&mut self, _: &[u8]) {}
}

/// The picture of a cell drawn alone.
fn alone(pen: &mut Pen, terminal: &Terminal, number: u16, face: Face) -> Vec<u8> {
    let width = usize::from(pen.width());
    let cells = 1 + u16::from(terminal.glyphs().is_wide(number));
    let half = |pen: &Pen, from: usize| -> Vec<u8> {
        let rows = pen.coverage().chunks(2 * width);
        rows.flat_map(|row| row[from..][..width].to_vec()).collect()
    };
    match terminal.glyphs().get(number) {
        Glyph::Right(c) => {
            pen.draw(face, &[c], 2);
            half(pen, width)
        }
        Glyph::Blank => vec![0; width * usize::from(pen.height())],
        Glyph::One(c) => {
            pen.draw(face, &[c], cells);
            if cells == 2 {
                half(pen, 0)
            } else {
                pen.coverage().to_vec()
            }
        }
        Glyph::Cluster(all) => {
            pen.draw(face, all, cells);
            if cells == 2 {
                half(pen, 0)
            } else {
                pen.coverage().to_vec()
            }
        }
    }
}

/// Looks up each cell as the shader does, and compares it with the terminal's own.
fn holds(terminal: &Terminal, seen: &Seen, memory: &Memory, pen: &mut Pen, unknown: bool) {
    let size = terminal.size();
    let (columns, rows) = (usize::from(size.columns), usize::from(size.rows));
    assert_eq!(memory.number(4), columns);
    let (first, ring) = (memory.number(6), memory.number(7));
    for y in 0..rows + usize::from(seen.up > 0) {
        let mut row = first + y;
        if first < ring && row >= ring {
            row -= ring;
        }
        for (x, cell) in terminal.line(seen.up, y).iter().enumerate() {
            let told = &memory.cells[4 * (row * columns + x)..][..4];
            assert_eq!(told, cell, "the cell at {x}, {y}");
            let of = terminal.styles().get(style(*cell));
            let look = &memory.looks[16 * usize::from(style(*cell))..][..16];
            let face = usize::from(look[13]);
            let is = |mark, bit| usize::from(of.marks.has(mark)) * bit;
            assert_eq!(face, is(Marks::BOLD, 1) + is(Marks::ITALIC, 2));
            let slot = 4 * usize::from(glyph(*cell)) + face;
            let tile = u16::from_le_bytes([memory.slots[2 * slot], memory.slots[2 * slot + 1]]);
            if unknown && tile == 1 {
                continue;
            }
            let is = &memory.tiles[usize::from(tile)];
            let expected = alone(pen, terminal, glyph(*cell), Face::ALL[face]);
            assert!(
                *is == expected,
                "the letter at {x}, {y}: {:?}",
                terminal.glyphs().get(glyph(*cell))
            );
        }
    }
}

struct Chance(u64);
impl Chance {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        ((self.0 >> 33) % below as u64) as usize
    }
}

const SIZE: Size = Size {
    columns: 40,
    rows: 12,
};

#[test]
fn the_gpu_holds_what_the_terminal_shows() {
    for seed in 1..=8 {
        let mut chance = Chance(seed);
        let mut terminal = Terminal::new(SIZE, 50);
        let mut board = Board::new(9.0, Theme::DARK);
        let mut pen = Pen::new(9.0);
        let mut memory = Memory::new(terminal.cells(), board.tiles(), &pen);
        for turn in 0..60 {
            let mut bytes = String::new();
            for _ in 0..chance.next(80) {
                match chance.next(12) {
                    0 => bytes.push_str("\r\n"),
                    1 => bytes += &format!("\x1b[{};{}H", 1 + chance.next(12), 1 + chance.next(40)),
                    2 => {
                        bytes +=
                            &format!("\x1b[{}m", [0, 1, 3, 4, 7, 9, 31, 44, 92][chance.next(9)])
                    }
                    3 => {
                        bytes += &format!("\x1b[38;2;{};{};9m", chance.next(256), chance.next(256))
                    }
                    4 => bytes.push(['漢', '字', '한'][chance.next(3)]),
                    5 => bytes += "e\u{301}",
                    6 => bytes.push(['─', '│', '█', '▒', '❯', '⏺'][chance.next(6)]),
                    7 => {
                        bytes += [
                            "\x1b[2J",
                            "\x1b[K",
                            "\x1b[3L",
                            "\x1b[2M",
                            "\x1b[?1049h",
                            "\x1b[?1049l",
                        ][chance.next(6)]
                    }
                    // Other characters than before, now and then so many that the numbers are taken back.
                    _ => (0..chance.next(20)).for_each(|_| {
                        bytes.extend(char::from_u32(0xa1 + chance.next(1500) as u32));
                    }),
                }
            }
            let mut rest = bytes.as_bytes();
            while !rest.is_empty() {
                rest = &rest[terminal.read(rest, &mut Nobody)..];
            }
            if turn % 20 == 19 {
                terminal.tidy();
            }
            let seen = Seen {
                up: chance.next(terminal.history() + 1),
                ..Seen::default()
            };
            board.tell(&mut terminal, &seen, &mut memory);
            holds(&terminal, &seen, &memory, &mut pen, false);
            memory.calls = 0;
            assert!(!board.tell(&mut terminal, &seen, &mut memory) && memory.calls == 0);
        }
    }
}

#[test]
fn more_letters_than_there_is_room_for() {
    let mut terminal = Terminal::new(SIZE, 200);
    let mut board = Board::new(9.0, Theme::DARK);
    let mut pen = Pen::new(9.0);
    let mut memory = Memory::new(terminal.cells(), board.tiles(), &pen);
    // Three times what there are tiles, a screen at a time: what is in sight always has its own.
    let all = (0x4e00..)
        .filter_map(char::from_u32)
        .take(3 * usize::from(board.tiles()) / 2);
    let text: Vec<char> = all.collect();
    for some in text.chunks(200) {
        let bytes: String = some.iter().collect();
        terminal.read(bytes.as_bytes(), &mut Nobody);
        let seen = Seen::default();
        board.tell(&mut terminal, &seen, &mut memory);
        holds(&terminal, &seen, &memory, &mut pen, false);
    }
    // And what comes back into sight is given its tiles again.
    for up in (0..terminal.history()).step_by(5) {
        let seen = Seen {
            up,
            ..Seen::default()
        };
        board.tell(&mut terminal, &seen, &mut memory);
        holds(&terminal, &seen, &memory, &mut pen, false);
    }
}

#[test]
fn a_letter_costs_little_and_no_memory() {
    let mut terminal = Terminal::new(
        Size {
            columns: 120,
            rows: 40,
        },
        1000,
    );
    let mut board = Board::new(14.0, Theme::DARK);
    let mut memory = Memory::new(terminal.cells(), board.tiles(), &Pen::new(14.0));
    let seen = Seen::default();
    let all: String = (' '..='~').collect();
    let warm = format!("{all}\x1b[1;31m{all}\x1b[0m\r\n");
    for _ in 0..60 {
        terminal.read(warm.as_bytes(), &mut Nobody);
        board.tell(&mut terminal, &seen, &mut memory);
    }
    let mut costs = |text: &str| {
        (memory.calls, memory.bytes) = (0, 0);
        let before = TAKEN.get();
        terminal.read(text.as_bytes(), &mut Nobody);
        board.tell(&mut terminal, &seen, &mut memory);
        assert_eq!(TAKEN.get(), before, "memory was taken for {text:?}");
        (memory.calls, memory.bytes)
    };
    // The letter and the cursor.
    assert_eq!(costs("a"), (2, 4 + SETTING));
    // A row further: what the new row holds, and where the first is.
    let (calls, bytes) = costs("\n");
    assert!(
        calls <= 3 && bytes <= SETTING + 4 * 240,
        "{calls} calls, {bytes} bytes"
    );
    // All of the screen: no more than its cells.
    let screen: String = (0..40)
        .map(|y| format!("\x1b[{};1H{}", y + 1, "b".repeat(120)))
        .collect();
    let (calls, bytes) = costs(&screen);
    assert!(
        calls <= 42 && bytes <= SETTING + 4 * 120 * 40,
        "{calls} calls, {bytes} bytes"
    );
}

#[test]
fn numbers_that_are_given_again() {
    let mut terminal = Terminal::new(SIZE, 0);
    let mut board = Board::new(9.0, Theme::DARK);
    let mut pen = Pen::new(9.0);
    let mut memory = Memory::new(terminal.cells(), board.tiles(), &pen);
    let seen = Seen::default();
    // Letters with a mark on them: so many that the numbers of those no longer there are taken back.
    let letters = ('A'..='Z').chain('a'..='z');
    let marks = ('\u{300}'..='\u{33f}')
        .chain('\u{350}'..='\u{36f}')
        .filter(|c| *c != '\u{34f}');
    let all: Vec<String> = letters
        .flat_map(|a| marks.clone().map(move |b| format!("{a}{b}")))
        .collect();
    let mut show = |terminal: &mut Terminal, some: &[String]| {
        terminal.read(some.concat().as_bytes(), &mut Nobody);
        board.tell(terminal, &seen, &mut memory);
        holds(terminal, &seen, &memory, &mut pen, false);
    };
    all[..900]
        .chunks(90)
        .for_each(|some| show(&mut terminal, some));
    let before = terminal.glyphs().turn();
    // These pass by, and nobody sees them.
    for some in all[900..].chunks(90) {
        terminal.read(some.concat().as_bytes(), &mut Nobody);
        terminal.tidy();
    }
    assert_ne!(terminal.glyphs().turn(), before, "no number was taken back");
    all[2000..2900]
        .chunks(90)
        .for_each(|some| show(&mut terminal, some));
}
