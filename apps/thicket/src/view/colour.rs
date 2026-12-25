//! Colours, and those of the page the game stands on (`web/page/style.css`, by its names).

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

    /// This one with `part` of the other in it.
    pub(crate) fn mix(self, other: Self, part: f32) -> Self {
        let part = part.clamp(0.0, 1.0);
        let one = |index: usize| self.0[index] + (other.0[index] - self.0[index]) * part;
        Self([one(0), one(1), one(2)])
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

    pub(crate) fn mix(self, other: Self, part: f32) -> Self {
        Self {
            light: self.light.mix(other.light, part),
            base: self.base.mix(other.base, part),
            shade: self.shade.mix(other.shade, part),
        }
    }
}

/// The page's colours in one of its two looks.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Palette {
    /// `--card`: the ground.
    pub(crate) ground: Colour,
    /// `--rule`: the line around the field.
    pub(crate) rule: Colour,
    /// What a shadow on the ground looks like.
    pub(crate) shadow: Colour,
    /// `--cane`: the stem.
    pub(crate) cane: Tone,
    /// `--green`: leaves, the tip, a berry that is not ripe.
    pub(crate) green: Tone,
    /// `--turn`: a berry that turns, a danger.
    pub(crate) turn: Tone,
    /// `--ripe`: a berry.
    pub(crate) ripe: Tone,
    /// `--thorn`.
    pub(crate) thorn: Colour,
    /// A bramble that withered.
    pub(crate) dry: Tone,
    /// Petals.
    pub(crate) petal: Tone,
}

pub(crate) const LIGHT: Palette = Palette {
    ground: Colour::hex(0xFF_FFFF),
    rule: Colour::hex(0xD9_D5C8),
    shadow: Colour::hex(0xE9_E5DB),
    cane: Tone::hex(0x6A_987F, 0x4C_7460, 0x35_594A),
    green: Tone::hex(0xE3_EFA0, 0x93_BC62, 0x55_803F),
    turn: Tone::hex(0xFF_A9B8, 0xD9_3A61, 0x8A_1F45),
    ripe: Tone::hex(0x9C_8AF5, 0x51_36C4, 0x27_176A),
    thorn: Colour::hex(0xC8_824D),
    dry: Tone::hex(0xD8_CFBC, 0xB4_AD9C, 0x8E_8776),
    petal: Tone::hex(0xFF_FFFF, 0xFF_DCE3, 0xFF_A9B8),
};

pub(crate) const DARK: Palette = Palette {
    ground: Colour::hex(0x1B_1827),
    rule: Colour::hex(0x3A_3550),
    shadow: Colour::hex(0x12_101B),
    cane: Tone::hex(0x7D_B096, 0x5B_937A, 0x2F_6B55),
    green: Tone::hex(0xEE_F6B4, 0xA6_CB73, 0x44_7360),
    turn: Tone::hex(0xFF_C2CC, 0xEC_5578, 0x93_234B),
    ripe: Tone::hex(0xCF_C4FF, 0x7C_5DF2, 0x3A_2599),
    thorn: Colour::hex(0xF0_B27A),
    dry: Tone::hex(0x6B_6582, 0x4B_4662, 0x2F_2A40),
    petal: Tone::hex(0xFF_FFFF, 0xFF_DCE3, 0xFF_A9B8),
};
