use crate::{Board, Glass, Guess, Over, SETTING, Seen, Theme, choice};
use bramble_vt::{Outside, Size, Terminal};

const MS: u64 = 1_000_000;

struct Nobody;
impl Outside for Nobody {
    fn answer(&mut self, _bytes: &[u8]) {}
    fn told(&mut self, _number: u16, _said: &[u8]) {}
}

/// A terminal, and who types at it.
struct Desk {
    terminal: Terminal,
    guess: Guess,
    now: u64,
}

impl Desk {
    fn new(says: &str) -> Self {
        let size = Size {
            columns: 40,
            rows: 4,
        };
        let mut desk = Self {
            terminal: Terminal::new(size, 10),
            guess: Guess::default(),
            now: 1000 * MS,
        };
        desk.says(says, 0);
        desk
    }

    fn says(&mut self, text: &str, after: u64) {
        self.now += after * MS;
        self.terminal.read(text.as_bytes(), &mut Nobody);
    }

    fn types(&mut self, text: &str) {
        self.guess.typed(text.as_bytes(), &self.terminal, self.now);
    }

    fn over(&mut self) -> Option<Over> {
        self.guess.look(&self.terminal, self.now)
    }

    /// What is seen of the cursor's row, and how far the cursor is moved.
    fn sees(&mut self) -> (String, u16) {
        let over = self.over();
        let rows = choice::rows(&self.terminal, 0, over.as_ref());
        let row = rows.lines().nth(self.terminal.cursor().1.into()).unwrap();
        (row.to_owned(), over.map_or(0, |over| over.ahead))
    }
}

fn is(row: &str, ahead: u16) -> (String, u16) {
    (row.to_owned(), ahead)
}

#[test]
fn a_letter_is_shown_at_once_when_one_was_echoed() {
    let mut desk = Desk::new("$ ");
    desk.types("l");
    assert_eq!(
        desk.sees(),
        is("$", 0),
        "nobody knows yet whether it is echoed"
    );
    desk.says("l", 200);
    assert_eq!(desk.sees(), is("$ l", 0));
    desk.types("s");
    assert_eq!(desk.sees(), is("$ ls", 1));
    desk.types(" ");
    desk.types("a");
    assert_eq!(desk.sees(), is("$ ls a", 3));
    // The echo comes in parts, and changes nothing that is seen.
    desk.says("s", 150);
    assert_eq!(desk.sees(), is("$ ls a", 2));
    desk.says(" a", 50);
    assert_eq!(desk.sees(), is("$ ls a", 0));
    assert_eq!(desk.over(), None);
}

#[test]
fn what_is_not_echoed_is_never_shown() {
    let mut desk = Desk::new("$ ");
    desk.types("s");
    desk.says("s", 200);
    desk.types("u");
    assert_eq!(desk.sees(), is("$ su", 1));
    desk.says("u", 200);
    assert!(desk.over().is_none());
    desk.types("\r");
    desk.says("\r\nPassword: ", 400);
    for letter in ["s", "e", "c"] {
        desk.now += 500 * MS;
        desk.types(letter);
        assert_eq!(desk.sees(), is("Password:", 0));
    }
    desk.now += 5000 * MS;
    assert!(desk.over().is_none() && !desk.guess.is_waiting());
    // One star for each: that is no echo either.
    desk.types("\r");
    desk.says("\r\nCode: ", 400);
    for letter in ["1", "2", "3"] {
        desk.now += 500 * MS;
        desk.types(letter);
        assert_eq!(desk.sees().1, 0);
        desk.says("*", 200);
        assert!(desk.over().is_none());
    }
}

#[test]
fn a_wrong_one_is_taken_back() {
    let mut desk = Desk::new("$ ");
    desk.types("a");
    desk.says("a", 200);
    assert!(desk.over().is_none());
    desk.types("b");
    assert_eq!(desk.sees(), is("$ ab", 1));
    // The program writes something else there.
    desk.says("?", 200);
    assert_eq!(desk.sees(), is("$ a?", 0));
    desk.now += 5000 * MS;
    assert!(desk.over().is_none() && !desk.guess.is_waiting());
    // And one that is never echoed goes again by itself.
    let mut desk = Desk::new("$ ");
    desk.types("a");
    desk.says("a", 200);
    assert!(desk.over().is_none());
    desk.types("b");
    assert!(desk.over().is_some() && desk.guess.is_waiting());
    desk.now += 601 * MS;
    assert!(desk.over().is_none() && !desk.guess.is_waiting());
}

#[test]
fn a_space_bar_that_is_held() {
    let mut desk = Desk::new("$ ");
    desk.types("a");
    desk.says("a", 200);
    assert!(desk.over().is_none());
    desk.types(" ");
    assert!(desk.over().is_some());
    for _ in 0..20 {
        desk.now += 33 * MS;
        desk.types(" ");
        assert!(desk.over().is_none());
    }
}

#[test]
fn only_at_the_end_of_a_line() {
    let mut desk = Desk::new("$ one\x1b[2D");
    desk.types("x");
    desk.says("\x1b[@x", 200);
    desk.now += 500 * MS;
    desk.types("y");
    assert_eq!(desk.sees(), is("$ oxne", 0));
    // Nor in the last columns, where the program may break the line.
    let mut desk = Desk::new(&"w".repeat(35));
    for letter in ["a", "b", "c", "d"] {
        desk.now += 500 * MS;
        desk.types(letter);
        assert_eq!(desk.over().is_some(), letter == "b", "{letter}");
        desk.says(letter, 200);
        assert!(desk.over().is_none());
    }
}

#[test]
fn a_program_that_draws_its_own_cursor() {
    let mut desk = Desk::new("\x1b[?25l> \x1b[7m \x1b[27m\x1b[D");
    desk.types("a");
    desk.says("a\x1b[7m \x1b[27m\x1b[D", 200);
    assert!(desk.over().is_none());
    desk.types("b");
    let over = desk.over().unwrap();
    let mine = desk.terminal.line(0, 0)[3];
    assert_eq!((over.ahead, over.cells().len()), (0, 2));
    assert_eq!(over.cells()[1], mine, "its cursor goes along");
    assert_eq!(
        over.cells()[0][2..],
        desk.terminal.line(0, 0)[2][2..],
        "in the style of the letter before"
    );
}

/// A GPU that remembers the cells.
struct Cells(Vec<u8>, [u8; SETTING]);

impl Glass for Cells {
    fn cells(&mut self, at: usize, cells: &[u8]) {
        self.0[4 * at..][..cells.len()].copy_from_slice(cells);
    }
    fn looks(&mut self, _at: u16, _looks: &[u8]) {}
    fn slots(&mut self, _at: usize, _tiles: [u8; 4]) {}
    fn tile(&mut self, _tile: u16, _coverage: &[u8]) {}
    fn setting(&mut self, setting: &[u8; SETTING]) {
        self.1 = *setting;
    }
}

#[test]
fn no_trace_is_left_of_it() {
    let mut desk = Desk::new("one\r\ntwo\r\nthree\r\nfour\r\n$ ");
    let mut board = Board::new(9.0, Theme::DARK);
    let mut glass = Cells(vec![0; 4 * desk.terminal.cells()], [0; SETTING]);
    let seen = Seen::default();
    let mut told = |desk: &mut Desk| {
        let over = desk.over();
        board.tell_with(&mut desk.terminal, &seen, over.as_ref(), &mut glass);
        // The same again tells nothing.
        assert!(!board.tell_with(&mut desk.terminal, &seen, over.as_ref(), &mut glass));
        let cells: Vec<u8> = (0..4)
            .flat_map(|y| desk.terminal.line(0, y).as_flattened().to_vec())
            .collect();
        let first = 4 * 40 * desk.terminal.row_of(0);
        let there = glass.0.iter().cycle().skip(first).take(cells.len());
        (over.is_some(), there.copied().eq(cells))
    };
    desk.types("a");
    assert_eq!(told(&mut desk), (false, true));
    desk.says("a", 200);
    assert_eq!(told(&mut desk), (false, true));
    desk.types("bc");
    assert_eq!(told(&mut desk), (true, false));
    // The rows move on under it.
    desk.says("\r\x1b[Kmore\r\n$ a", 10);
    assert_eq!(told(&mut desk), (true, false));
    desk.now += 5000 * MS;
    assert_eq!(told(&mut desk), (false, true));
}

#[test]
fn letters_typed_before_it_is_known_where() {
    let mut desk = Desk::new("$ old");
    // The line is emptied, and typed on at once.
    desk.types("\x15");
    for letter in ["n", "e", "w", "s"] {
        desk.now += 50 * MS;
        desk.types(letter);
        assert!(desk.over().is_none());
    }
    desk.says("\r\x1b[K$ ", 10);
    assert!(desk.over().is_none());
    desk.says("n", 50);
    assert_eq!(
        desk.sees(),
        is("$ n", 0),
        "one alone may have been there before"
    );
    desk.says("e", 50);
    assert_eq!(desk.sees(), is("$ news", 2));
    desk.says("ws", 50);
    assert_eq!(desk.sees(), is("$ news", 0));
}

#[test]
fn how_long_echoes_take_is_told_now_and_then() {
    let mut desk = Desk::new("$ ");
    for (count, letter) in (1..=80).zip("abcdefgh".chars().cycle()) {
        desk.types(&letter.to_string());
        // Every eighth takes longer.
        desk.says(
            &letter.to_string(),
            if letter == 'h' { 300 } else { 10 + count },
        );
        desk.over();
        if count % 8 == 0 {
            // The row is as empty again.
            desk.says("\r\n$ ", 0);
        }
        let told = desk.guess.echoes();
        assert_eq!(told.is_some(), count == 4 || count % 16 == 0);
        let most = if count == 4 { 14 } else { 300 };
        assert!(told.is_none_or(|(_, longest)| longest == most));
        // Of the last 64 alone.
        if count == 80 {
            assert_eq!(told, Some((63, 300)));
        }
    }
}
