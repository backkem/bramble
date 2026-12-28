//! Colours: those of Bramble's page (`web/page/style.css`, by its names).

/// Red, green and blue, 0 to 1, as they are written in a style sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Colour(pub(crate) [f32; 3]);

impl Colour {
    const fn hex(hex: u32) -> Self {
        Self([
            ((hex >> 16) & 0xFF) as f32 / 255.0,
            ((hex >> 8) & 0xFF) as f32 / 255.0,
            (hex & 0xFF) as f32 / 255.0,
        ])
    }
}

/// A colour with its light side and its shaded one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Tone {
    pub(crate) light: Colour,
    pub(crate) base: Colour,
    pub(crate) shade: Colour,
}

impl Tone {
    const fn hex(light: u32, base: u32, shade: u32) -> Self {
        Self {
            light: Colour::hex(light),
            base: Colour::hex(base),
            shade: Colour::hex(shade),
        }
    }

    pub(crate) const fn one(colour: Colour) -> Self {
        Self {
            light: colour,
            base: colour,
            shade: colour,
        }
    }

    /// While it is pressed: its light side goes.
    pub(crate) const fn pressed(self) -> Self {
        Self {
            light: self.base,
            base: self.base,
            shade: self.shade,
        }
    }
}

/// The page's colours in one of its two looks.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Palette {
    /// `--paper`: the ground.
    pub(crate) paper: Colour,
    /// `--card`: what is written on.
    pub(crate) card: Colour,
    /// `--rule`: the line around it.
    pub(crate) rule: Colour,
    /// `--ink`: what is written.
    pub(crate) ink: Colour,
    /// `--muted`: what stands there before.
    pub(crate) muted: Colour,
    /// `--you-soft`: what is chosen.
    pub(crate) chosen: Colour,
    /// `--ripe`: the button that sounds, the caret, what is played.
    pub(crate) ripe: Tone,
    /// `--turn`: the button that records, and what it hears.
    pub(crate) turn: Tone,
}

/// What is written on a button.
pub(crate) const ON_BUTTON: Colour = Colour::hex(0xFF_FFFF);

pub(crate) const LIGHT: Palette = Palette {
    paper: Colour::hex(0xF8_F6F0),
    card: Colour::hex(0xFF_FFFF),
    rule: Colour::hex(0xD9_D5C8),
    ink: Colour::hex(0x27_233A),
    muted: Colour::hex(0x6C_6880),
    chosen: Colour::hex(0xE9_E3FF),
    ripe: Tone::hex(0x9C_8AF5, 0x51_36C4, 0x27_176A),
    turn: Tone::hex(0xFF_A9B8, 0xD9_3A61, 0x8A_1F45),
};

pub(crate) const DARK: Palette = Palette {
    paper: Colour::hex(0x13_111C),
    card: Colour::hex(0x1B_1827),
    rule: Colour::hex(0x3A_3550),
    ink: Colour::hex(0xEC_E8F7),
    muted: Colour::hex(0x9C_97B0),
    chosen: Colour::hex(0x2B_2452),
    ripe: Tone::hex(0xCF_C4FF, 0x7C_5DF2, 0x3A_2599),
    turn: Tone::hex(0xFF_C2CC, 0xEC_5578, 0x93_234B),
};
