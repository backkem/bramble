//! What a program asked for that is not in the grid.

/// How a program wants to hear of the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mouse {
    /// Not at all.
    #[default]
    Off,
    /// Presses alone (mode 9).
    Presses,
    /// Presses and releases (1000).
    Buttons,
    /// And moves with a button held (1002).
    Drags,
    /// And every move (1003).
    Moves,
}

/// The shape of the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    /// A full cell.
    #[default]
    Block,
    /// A line beneath.
    Underline,
    /// A line at the left.
    Bar,
}

/// What a program asked for, for whoever draws and types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modes {
    /// Arrows are said the application's way (`DECCKM`).
    pub arrows: bool,
    /// The number pad too (`DECKPAM`).
    pub keypad: bool,
    /// A paste is said to be one (2004).
    pub pastes: bool,
    /// Whether the terminal has the keys is told (1004).
    pub focus: bool,
    /// The mouse.
    pub mouse: Mouse,
    /// The mouse in decimal numbers (1006).
    pub decimal_mouse: bool,
    /// The cursor is seen.
    pub cursor: bool,
    /// What it looks like.
    pub shape: Shape,
    /// It blinks.
    pub blinks: bool,
    /// What is typed may be shown before the program says it: ours alone, 7772.
    pub guesses: bool,
    /// Letter and ground turned about everywhere (`DECSCNM`).
    pub reversed: bool,
    pub(crate) origin: bool,
    pub(crate) wrap: bool,
    pub(crate) insert: bool,
    pub(crate) newline: bool,
}

impl Default for Modes {
    fn default() -> Self {
        Self {
            arrows: false,
            keypad: false,
            pastes: false,
            focus: false,
            mouse: Mouse::Off,
            decimal_mouse: false,
            cursor: true,
            shape: Shape::Block,
            blinks: true,
            guesses: true,
            reversed: false,
            origin: false,
            wrap: true,
            insert: false,
            newline: false,
        }
    }
}
