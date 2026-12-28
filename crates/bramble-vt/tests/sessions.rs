//! Recorded sessions give the same cells as in xterm.js: `sessions/*.vt` are the bytes a program wrote, `*.rows` what xterm.js
//! made of them, at eight points each. `BRAMBLE_VT_SESSIONS` names another directory to be read too.

// Nothing is read from a disk where the tests run as wasm.
#![cfg(not(target_family = "wasm"))]

mod common;

use common::{Heard, read, rows, terminal};
use std::path::Path;

/// What there is where it stops: the cursor, how many rows are above, whether the other screen is shown, the rows.
fn holds(vt: &Path) -> Result<(), String> {
    let name = vt.file_stem().unwrap().to_str().unwrap();
    let (columns, high) = name.rsplit_once('-').unwrap().1.split_once('x').unwrap();
    let mut terminal = terminal(columns.parse().unwrap(), high.parse().unwrap(), 1000);
    let bytes = std::fs::read(vt).unwrap();
    let theirs = std::fs::read_to_string(vt.with_extension("rows")).unwrap();
    let mut done = 0;
    for part in theirs
        .trim_start_matches('\u{1e}')
        .strip_suffix('\n')
        .unwrap()
        .split("\n\u{1e}")
    {
        let mut part = part.split('\n');
        let says = part.next().unwrap();
        let end: usize = says.split(' ').next().unwrap().parse().unwrap();
        read(&mut terminal, &bytes[done..end], &mut Heard::default());
        let before = String::from_utf8_lossy(&bytes[end.saturating_sub(60)..end]).into_owned();
        done = end;
        let (x, y) = terminal.cursor();
        let (up, other) = (terminal.history(), terminal.is_other());
        let ours = format!("{end} {x} {y} {up} {other}");
        if ours != says {
            return Err(format!("{name}: {ours}, there {says}, after {before:?}"));
        }
        let ours = rows(&terminal);
        // All rows at the end, those of the screen before.
        let there: Vec<&str> = part.collect();
        for (n, (ours, there)) in ours[ours.len() - there.len()..]
            .iter()
            .zip(there)
            .enumerate()
        {
            if ours != there {
                return Err(format!(
                    "{name}, at {end}, row {n}, after {before:?}:\n  ours  {ours:?}\n  there {there:?}"
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn the_same_cells_as_in_xterm_js() {
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sessions");
    let more = std::env::var_os("BRAMBLE_VT_SESSIONS").map(Into::into);
    let (mut count, mut wrong) = (0, Vec::new());
    for directory in [Some(own), more].into_iter().flatten() {
        for file in std::fs::read_dir(directory).unwrap() {
            let file = file.unwrap().path();
            if file.extension().is_some_and(|end| end == "vt") {
                count += 1;
                wrong.extend(holds(&file).err());
            }
        }
    }
    assert!(count > 0);
    assert!(
        wrong.is_empty(),
        "{} of {count}:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
