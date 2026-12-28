//! How many cells each character takes, as the terminal has it: `[[from, cells], ...]`, each up to the next. For
//! another terminal that is held against this one.

use bramble_vt::{Glyph, Outside, Size, Terminal, glyph};

struct Nobody;
impl Outside for Nobody {
    fn answer(&mut self, _: &[u8]) {}
}

fn main() {
    let mut terminal = Terminal::new(
        Size {
            columns: 10,
            rows: 1,
        },
        0,
    );
    let mut cells = |c: char| {
        terminal.read(format!("\x1b[2J\x1b[Ha{c}").as_bytes(), &mut Nobody);
        let line = terminal.line(0, 0);
        match terminal.glyphs().get(glyph(line[0])) {
            Glyph::Cluster(_) => 0,
            _ => terminal.cursor().0 - 1,
        }
    };
    let (mut before, mut all) = (None, Vec::new());
    // Below there are control characters, which take none and never come this far.
    for c in '\u{a0}'..=char::MAX {
        let now = cells(c);
        if before != Some(now) {
            all.push(format!("[{},{now}]", u32::from(c)));
            before = Some(now);
        }
    }
    println!("[{}]", all.join(","));
}
