//! A mouse, as programs in a terminal expect to hear of it.

use crate::Keys;
use bramble_vt::{Modes, Mouse};

/// What a mouse did at a cell. Its buttons are numbered from the left: 0, 1 in the middle, 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// This button went down.
    Press(u8),
    /// The button that was down went up.
    Release,
    /// It is here now.
    Move,
    /// The wheel went on by one, up or down.
    Wheel(bool),
}

/// What the program was told last.
#[derive(Debug, Default)]
pub struct Reports {
    held: Option<u8>,
    at: Option<(u16, u16)>,
}

impl Reports {
    /// Whether a button is down that the program knows of.
    #[must_use]
    pub const fn is_held(&self) -> bool {
        self.held.is_some()
    }

    /// Appends what a program hears of it, by what it asked for. The cell is counted from nought.
    pub fn say(
        &mut self,
        act: Act,
        cell: (u16, u16),
        keys: &Keys,
        modes: &Modes,
        to: &mut Vec<u8>,
    ) {
        let was = (self.held, self.at.replace(cell));
        let code = match act {
            Act::Press(button) => {
                self.held = Some(button);
                button
            }
            Act::Release => {
                self.held = None;
                let Some(button) = was.0 else { return };
                button
            }
            Act::Move if was.1 == Some(cell) => return,
            // Three is no button.
            Act::Move => 32 + was.0.unwrap_or(3),
            Act::Wheel(is_up) => 64 + u8::from(!is_up),
        };
        let is_wanted = match modes.mouse {
            Mouse::Off => false,
            Mouse::Presses => matches!(act, Act::Press(_)),
            Mouse::Buttons => act != Act::Move,
            Mouse::Drags => act != Act::Move || was.0.is_some(),
            Mouse::Moves => true,
        };
        if !is_wanted {
            return;
        }
        let held = if modes.mouse == Mouse::Presses {
            0
        } else {
            keys.beside_a_button()
        };
        let (column, row) = (u32::from(cell.0) + 1, u32::from(cell.1) + 1);
        if modes.decimal_mouse {
            let end = if act == Act::Release { 'm' } else { 'M' };
            to.extend(format!("\x1b[<{};{column};{row}{end}", code + held).bytes());
        } else if let (Ok(column), Ok(row)) = (u8::try_from(column + 32), u8::try_from(row + 32)) {
            // The older way does not say which button went up, and has no numbers for what is further off.
            let code = if act == Act::Release { 3 } else { code };
            to.extend([0x1b, b'[', b'M', 32 + code + held, column, row]);
        }
    }
}
