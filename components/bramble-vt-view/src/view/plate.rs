//! A few words that lie over the terminal, in a small terminal of their own: the row of keys, and the way back down.

use super::Out;
use super::gpu::{Gpu, Held};
use crate::{Board, Room, Seen, Theme};
use bramble_vt::{Size, Terminal};

pub(super) struct Plate {
    terminal: Terminal,
    board: Board,
    pub(super) held: Held,
    /// Where in the picture.
    pub(super) part: [u32; 4],
    seen: Seen,
}

impl Plate {
    pub(super) fn new(gpu: &Gpu, room: &Room, part: [u32; 4]) -> Self {
        let theme = Theme {
            ground: [0x22, 0x22, 0x24],
            ..Theme::DARK
        };
        let board = Board::new(room.letters() * 13.0 / 14.0, theme).small();
        let (width, height) = (board.pen().width(), board.pen().height());
        let [left, top, wide, tall] = part;
        let columns = (wide / u32::from(width)).clamp(2, 1000);
        let size = Size {
            columns: columns as u16,
            rows: 1,
        };
        let middle =
            |start: u32, long: u32, part: u32| (start + long.saturating_sub(part) / 2) as i32;
        let seen = Seen {
            left: middle(left, wide, columns * u32::from(width)),
            top: middle(top, tall, height.into()),
            ..Seen::default()
        };
        let terminal = Terminal::new(size, 0);
        let held = gpu.hold(terminal.cells(), board.pen(), board.tiles());
        Self {
            terminal,
            board,
            held,
            part,
            seen,
        }
    }

    pub(super) fn columns(&self) -> u16 {
        self.terminal.size().columns
    }

    /// Shows these words, in a terminal's own language.
    pub(super) fn show(&mut self, words: &[u8]) {
        self.terminal.read(words, &mut Out::default());
        self.board
            .tell(&mut self.terminal, &self.seen, &mut self.held);
    }
}
