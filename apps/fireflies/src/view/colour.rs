//! Colours, 0 to 1, as they are written in a style sheet.

/// Red, green, blue, and how much it covers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Colour(pub(crate) [f32; 4]);

/// The colour `0xRRGGBB`, covering all.
pub(crate) const fn hex(hex: u32) -> Colour {
    Colour([
        ((hex >> 16) & 0xFF) as f32 / 255.0,
        ((hex >> 8) & 0xFF) as f32 / 255.0,
        (hex & 0xFF) as f32 / 255.0,
        1.0,
    ])
}

impl Colour {
    /// The same, covering this much.
    pub(crate) const fn at(self, alpha: f32) -> Self {
        let [red, green, blue, _] = self.0;
        Self([red, green, blue, alpha])
    }

    pub(crate) fn bytes(self) -> [u8; 4] {
        self.0
            .map(|part| (part.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
    }
}
