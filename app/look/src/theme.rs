//! The tokens: every colour, distance, corner and motion a screen may use, light and dark.

use std::time::Duration;

use masonry::layout::Length;
use masonry::peniko::Color;
use motion::{Ease, Motion, Spring};

use crate::Letters;

/// What a screen is drawn with. A view function takes one as an argument, so a theme is changed by
/// making the view again with another.
///
/// The colours and lengths are Xilem's own types: they go into plain Xilem's setters as well.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Theme {
    /// Whether it is the one by night: for who has colours of its own beside these.
    pub night: bool,
    /// The ground of a screen.
    pub ground: Color,
    /// What is written on a [`card`](Self::card).
    pub ink: Color,
    /// What is written there and matters less.
    pub quiet: Color,
    /// The ground of what lies on a screen.
    pub card: Color,
    /// The ground of what can be pressed on a card.
    pub chip: Color,
    /// The grounds of what lies over a screen ([`sheet`](crate::sheet())).
    pub over: Raised,
    /// What lies on a screen while something is over it.
    pub shade: Color,
    /// The one chosen of several, on a [`chip`](Self::chip).
    pub pick: Tint,
    /// What parts two rows of a card.
    pub line: Color,
    /// What a screen offers first: the ground that stands out from all others.
    pub hero: Tint,
    /// What waits for an answer.
    pub ask: Tint,
    /// What is asked for or was missed, written on a card.
    pub asked: Color,
    /// What is well, on a card.
    pub good: Color,
    /// What is not, on a card.
    pub warn: Color,
    /// What cannot be taken back, written on a card.
    pub grave: Color,
    /// What says where the keys of a keyboard go: a line along the edge of it.
    pub focus: Color,
    /// What is switched on: the same in light and dark, for it lies on a colour that is so.
    pub lit: Tint,
    /// What ends something.
    pub stop: Tint,
    /// What starts something.
    pub start: Tint,
    /// The distances.
    pub space: Space,
    /// The corners.
    pub round: Corners,
    /// The motions.
    pub motion: Motions,
    /// How large the system has its letters; all text follows it ([`words`](crate::words())).
    pub letters: Letters,
    /// Whether it is pressed by a finger, which a mouse's place is too small for.
    pub finger: bool,
}

/// The grounds a [`Theme`] has above a screen: by night what is nearer is lighter.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Raised {
    /// For [`Theme::ground`].
    pub ground: Color,
    /// For [`Theme::card`].
    pub card: Color,
    /// For [`Theme::chip`].
    pub chip: Color,
    /// For [`Theme::line`].
    pub line: Color,
}

/// A ground, and what is written on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    /// The ground.
    pub ground: Color,
    /// What is written on it.
    pub ink: Color,
}

impl Tint {
    /// `ink` written on `ground`.
    pub const fn new(ground: Color, ink: Color) -> Tint {
        Tint { ground, ink }
    }

    /// The ground of what lies on this one: its ink, thinned.
    pub const fn soft(&self) -> Color {
        self.ink.with_alpha(0.18)
    }

    /// What is written on this one and matters less: its ink, thinned.
    pub const fn quiet(&self) -> Color {
        self.ink.with_alpha(0.78)
    }
}

/// How a thing that is pressed answers the finger ([`press`](crate::press())): made by
/// [`Theme::touch`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Touch {
    /// What is written on it: its ground goes a step towards this, and so becomes lighter or darker
    /// and not only of another hue.
    pub ink: Color,
    /// How large that step is, from none to 1.
    pub veil: f32,
    /// The same, for a mouse that is over it.
    pub hover: f32,
    /// The line along its edge while the keys of a keyboard come to it.
    pub focus: Color,
    /// How far its edges give way.
    pub give: Length,
    /// How it gives way.
    pub down: Motion,
    /// How it springs back.
    pub up: Motion,
    /// How the step in its ground goes again; it comes at once.
    pub fade: Motion,
    /// How long a tap is seen at the least, however short it was.
    pub hold: Duration,
}

/// The distances.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Space {
    /// Between a drawing and its words.
    pub s: Length,
    /// Between lines that belong together.
    pub m: Length,
    /// From a screen's sides to its cards.
    pub side: Length,
    /// From a screen's sides, and between parts.
    pub l: Length,
}

/// The corners.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Corners {
    /// Of what lies on a bar or in a row: a tab, a drawing's ground.
    pub chip: Length,
    /// A bar's of tabs.
    pub bar: Length,
    /// A card's.
    pub card: Length,
    /// As round as the thing is small: a disc, a pill.
    pub full: Length,
}

/// The motions.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Motions {
    /// For what a finger does.
    pub quick: Motion,
    /// For a ground that changes its colour.
    pub fade: Motion,
    /// For what gives way under a finger.
    pub down: Motion,
    /// For what leaves the screen, and what comes over it.
    pub leave: Motion,
    /// How long a tap is seen at the least.
    pub hold: Duration,
}

/// `0xRRGGBB`.
const fn rgb(hex: u32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    Color::from_rgb8(r, g, b)
}

/// How far a pressed ground goes towards its ink: enough on each of them to be seen without
/// colours, as the test below counts it.
const VEIL: f32 = 0.18;
/// How far one under a mouse goes.
const HOVER: f32 = 0.06;
/// How far the edges of what is pressed give way.
const GIVE: Length = Length::const_px(3.5);

const WHITE: Color = rgb(0xFFFFFF);
const BLACK: Color = rgb(0x15161A);
const NIGHT_INK: Color = rgb(0xF3F3EF);

const fn tint(ground: u32, ink: Color) -> Tint {
    Tint {
        ground: rgb(ground),
        ink,
    }
}

impl Theme {
    /// By day.
    pub const LIGHT: Theme = Theme {
        night: false,
        ground: rgb(0xF1F1EC),
        ink: BLACK,
        quiet: rgb(0x575A61),
        card: WHITE,
        chip: rgb(0xE2E2DB),
        over: Raised {
            ground: rgb(0xF1F1EC),
            card: WHITE,
            chip: rgb(0xE2E2DB),
            line: rgb(0xECECE7),
        },
        shade: BLACK.with_alpha(0.5),
        pick: tint(0xFFFFFF, BLACK),
        line: rgb(0xECECE7),
        hero: tint(0x15161A, WHITE),
        ask: tint(0xA3205F, WHITE),
        asked: rgb(0xA3205F),
        good: rgb(0x17783F),
        warn: rgb(0x8A5300),
        grave: rgb(0xB3261E),
        focus: rgb(0x1B55BE),
        lit: tint(0xFFFFFF, BLACK),
        stop: tint(0xC4321F, WHITE),
        start: tint(0x17783F, WHITE),
        space: Space {
            s: Length::const_px(8.0),
            m: Length::const_px(12.0),
            side: Length::const_px(16.0),
            l: Length::const_px(24.0),
        },
        round: Corners {
            chip: Length::const_px(14.0),
            bar: Length::const_px(18.0),
            card: Length::const_px(28.0),
            full: Length::const_px(9999.0),
        },
        motion: Motions {
            quick: Motion::Spring(Spring::new(Duration::from_millis(200), 0.3)),
            fade: Motion::Ease(Ease::new(Duration::from_millis(160))),
            down: Motion::Ease(Ease::new(Duration::from_millis(80))),
            leave: Motion::Spring(Spring::new(Duration::from_millis(300), 0.0)),
            hold: Duration::from_millis(100),
        },
        letters: Letters::DRAWN,
        finger: false,
    };

    /// By night.
    pub const DARK: Theme = Theme {
        night: true,
        ground: rgb(0x0B0C0F),
        ink: NIGHT_INK,
        quiet: rgb(0xA6AAB3),
        card: rgb(0x1A1C22),
        chip: rgb(0x282B34),
        over: Raised {
            ground: rgb(0x16181E),
            card: rgb(0x23262E),
            chip: rgb(0x323640),
            line: rgb(0x323640),
        },
        shade: Color::BLACK.with_alpha(0.66),
        pick: tint(0x414653, NIGHT_INK),
        line: rgb(0x2A2D36),
        hero: tint(0x1F2229, WHITE),
        asked: rgb(0xF58DBB),
        good: rgb(0x62D28C),
        warn: rgb(0xF2BE6A),
        grave: rgb(0xFF8E7E),
        focus: rgb(0x6FA4FF),
        ..Theme::LIGHT
    };

    /// The same, for what lies over a screen.
    pub const fn raised(self) -> Theme {
        Theme {
            ground: self.over.ground,
            card: self.over.card,
            chip: self.over.chip,
            line: self.over.line,
            ..self
        }
    }

    /// The same, for a system that has its letters so large.
    pub const fn letters(self, letters: Letters) -> Theme {
        Theme { letters, ..self }
    }

    /// The same, for a screen that is touched.
    pub const fn fingers(self, finger: bool) -> Theme {
        Theme { finger, ..self }
    }

    /// The same, with everything a fifth quicker.
    pub const fn brisk(self) -> Theme {
        Theme {
            motion: Motions {
                quick: Motion::Spring(Spring::new(Duration::from_millis(160), 0.3)),
                fade: Motion::Ease(Ease::new(Duration::from_millis(130))),
                down: Motion::Ease(Ease::new(Duration::from_millis(60))),
                leave: Motion::Spring(Spring::new(Duration::from_millis(240), 0.0)),
                hold: Duration::from_millis(80),
            },
            ..self
        }
    }

    /// The same, with nothing that moves: the one switch for motion.
    pub const fn still(self) -> Theme {
        Theme {
            motion: Motions {
                quick: Motion::Still,
                fade: Motion::Still,
                down: Motion::Still,
                leave: Motion::Still,
                hold: Duration::ZERO,
                ..self.motion
            },
            ..self
        }
    }

    /// How a thing answers the finger that has `ink` written on it.
    pub const fn touch(&self, ink: Color) -> Touch {
        Touch {
            ink,
            veil: VEIL,
            hover: HOVER,
            focus: self.focus,
            give: GIVE,
            down: self.motion.down,
            up: self.motion.quick,
            fade: self.motion.fade,
            hold: self.motion.hold,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hue::over;

    /// The contrast of two opaque colours, as the Web's accessibility guidelines count it (WCAG
    /// 2.2, "contrast ratio"): 1 for the same, 21 for black on white.
    fn contrast(a: Color, b: Color) -> f32 {
        let light = |c: Color| {
            let [r, g, b] = [0, 1, 2].map(|i| {
                let v = c.components[i];
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn what_is_written_can_be_read() {
        assert!((contrast(WHITE, Color::BLACK) - 21.0).abs() < 0.01);
        for (day, t) in [
            ("light", Theme::LIGHT),
            ("dark", Theme::DARK),
            ("light, raised", Theme::LIGHT.raised()),
            ("dark, raised", Theme::DARK.raised()),
        ] {
            for (what, ground, ink) in [
                ("ink on card", t.card, t.ink),
                ("quiet on card", t.card, t.quiet),
                ("ink on ground", t.ground, t.ink),
                ("quiet on ground", t.ground, t.quiet),
                ("asked on card", t.card, t.asked),
                ("good on card", t.card, t.good),
                ("warn on card", t.card, t.warn),
                ("grave on card", t.card, t.grave),
                ("ink on chip", t.chip, t.ink),
                ("quiet on chip", t.chip, t.quiet),
                ("pick", t.pick.ground, t.pick.ink),
                ("hero", t.hero.ground, t.hero.ink),
                (
                    "quiet on hero",
                    t.hero.ground,
                    over(t.hero.quiet(), t.hero.ground),
                ),
                ("ask", t.ask.ground, t.ask.ink),
                ("lit", t.lit.ground, t.lit.ink),
                ("stop", t.stop.ground, t.stop.ink),
                ("start", t.start.ground, t.start.ink),
            ] {
                let c = contrast(ground, ink);
                assert!(c >= 4.5, "{what}, {day}: {c:.2}");
                // Pressed: of another lightness, and still read.
                let touch = t.touch(ink);
                let pressed = over(touch.ink.multiply_alpha(touch.veil), ground);
                let (step, read) = (contrast(ground, pressed), contrast(pressed, ink));
                assert!(step >= 1.25, "{what}, {day}, pressed: {step:.2}");
                assert!(read >= 3.0, "{what}, {day}, pressed: {read:.2}");
            }
        }
    }
}
