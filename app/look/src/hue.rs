//! A colour on its way to another.

use std::time::Duration;

use masonry::peniko::Color;
use masonry::peniko::color::PremulColor;
use motion::{Motion, Moving, Progress};

/// A colour that moves. It is moved premultiplied, so that nothing fading in comes from black.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hue(Moving<[f32; 4]>);

fn channels(color: Color) -> [f32; 4] {
    color.premultiply().components
}

/// `a` as it is seen over `b`.
pub(crate) fn over(a: Color, b: Color) -> Color {
    let [a, b] = [channels(a), channels(b)];
    let seen = std::array::from_fn(|i| a[i] + b[i] * (1.0 - a[3]));
    PremulColor::new(seen).un_premultiply()
}

impl Hue {
    pub(crate) fn at(color: Color) -> Self {
        Hue(Moving::at(channels(color)))
    }

    pub(crate) fn go(&mut self, color: Color, motion: Motion) {
        self.0.go(channels(color), motion);
    }

    pub(crate) fn step(&mut self, by: Duration) -> Progress {
        self.0.step(by)
    }

    pub(crate) fn progress(&self) -> Progress {
        self.0.progress()
    }

    pub(crate) fn color(&self) -> Color {
        PremulColor::new(self.0.value()).un_premultiply()
    }
}
