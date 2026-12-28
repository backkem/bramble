//! One place of the grid.

/// A place of the grid, four bytes: the number of its glyph and the number of its style, each two bytes, the
/// lower first. An array and not a struct, so that a row of them is a row of bytes without a copy
/// (`as_flattened`), and with that what a GPU is given.
pub type Cell = [u8; 4];

/// A cell of this glyph in this style.
#[must_use]
pub const fn cell(glyph: u16, style: u16) -> Cell {
    let (glyph, style) = (glyph.to_le_bytes(), style.to_le_bytes());
    [glyph[0], glyph[1], style[0], style[1]]
}

/// The number of a cell's glyph ([`Glyphs`](crate::Glyphs)); nought where nothing was ever written.
#[must_use]
pub const fn glyph(cell: Cell) -> u16 {
    u16::from_le_bytes([cell[0], cell[1]])
}

/// The number of a cell's style ([`Styles`](crate::Styles)).
#[must_use]
pub const fn style(cell: Cell) -> u16 {
    u16::from_le_bytes([cell[2], cell[3]])
}
