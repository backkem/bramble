//! The app's mark, as its icon has it: a berry on a sprig.

use masonry::accesskit::{Node, Role};
use masonry::core::{
    AccessCtx, ChildrenIds, LayoutCtx, MeasureCtx, NoAction, PaintCtx, PropertiesRef, RegisterCtx,
    Widget,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Affine, Axis, BezPath, Rect, Shape as _, Size, Vec2};
use masonry::layout::{LenReq, Length};
use masonry::peniko::Color;
use masonry::peniko::color::Rgba8;
use xilem_masonry::core::{MessageCtx, MessageResult, Mut, View, ViewMarker};
use xilem_masonry::{Pod, ViewCtx};

/// As large as there is room for, up to the first height, and not at all where there is no room for the
/// second: it is never cut, and claims no room of what is to be read.
const HIGH: (f64, f64) = (190.0, 96.0);
/// What stays free above and under it.
const AIR: f64 = 8.0;

/// The sprig in the middle of what room is left, in its colours of the day or of the `night`.
pub(crate) fn sprig(night: bool) -> Sprig {
    Sprig {
        night,
        fills: false,
    }
}

/// The sprig as large as the room it is given.
pub(crate) fn mark(night: bool) -> Sprig {
    Sprig { night, fills: true }
}

/// The view [`sprig`] makes.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Sprig {
    night: bool,
    fills: bool,
}

impl ViewMarker for Sprig {}
impl<State: 'static, Action: 'static> View<State, Action, ViewCtx> for Sprig {
    type Element = Pod<Drawn>;
    type ViewState = ();

    fn build(&self, ctx: &mut ViewCtx, _: &mut State) -> (Self::Element, ()) {
        let parts = PARTS.map(|part| {
            let mut all = BezPath::new();
            // What cannot be read is not drawn: the test below tells.
            for svg in part {
                all.extend(BezPath::from_svg(svg).unwrap_or_default());
            }
            all
        });
        let drawn = Drawn {
            parts,
            night: self.night,
            fills: self.fills,
        };
        (ctx.create_pod(drawn), ())
    }

    fn rebuild(
        &self,
        prev: &Self,
        (): &mut (),
        _: &mut ViewCtx,
        mut element: Mut<'_, Self::Element>,
        _: &mut State,
    ) {
        if self != prev {
            element.widget.night = self.night;
            element.ctx.request_paint_only();
        }
    }

    fn teardown(&self, (): &mut (), _: &mut ViewCtx, _: Mut<'_, Self::Element>) {}

    fn message(
        &self,
        (): &mut (),
        _: &mut MessageCtx,
        _: Mut<'_, Self::Element>,
        _: &mut State,
    ) -> MessageResult<Action> {
        MessageResult::Stale
    }
}

/// The widget of [`Sprig`].
pub(crate) struct Drawn {
    parts: [BezPath; 3],
    night: bool,
    fills: bool,
}

impl Widget for Drawn {
    type Action = NoAction;

    fn register_children(&mut self, _: &mut RegisterCtx<'_>) {}

    fn measure(
        &mut self,
        _: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        _: Axis,
        len_req: LenReq,
        _: Option<Length>,
    ) -> Length {
        match len_req {
            LenReq::FitContent(room) => room,
            _ => Length::ZERO,
        }
    }

    fn layout(&mut self, _: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, _: Size) {}

    fn paint(&mut self, ctx: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, painter: &mut Painter<'_>) {
        let room = ctx.content_box();
        let high = match self.fills {
            true => room.height(),
            false => (room.height() - 2.0 * AIR).min(HIGH.0),
        };
        if high < HIGH.1 && !self.fills {
            return;
        }
        let place = Affine::translate(room.center().to_vec2())
            * Affine::scale(high / IN.height())
            * Affine::translate(-IN.center().to_vec2());
        for (path, colors) in self.parts.iter().zip(COLORS) {
            let color = colors[usize::from(self.night)];
            painter.fill(path, color).transform(place).draw();
        }
    }

    // A picture says nothing by itself.
    fn accessibility_role(&self) -> Role {
        Role::GenericContainer
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, _: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::new()
    }
}

/// The mark on a square of so many pixels, for what draws icons: red, green, blue and how much of it there is, a byte each,
/// from the top left.
pub fn icon(side: u32) -> Vec<u8> {
    /// So many places are looked at in a pixel, beside and above each other.
    const FINE: u32 = 4;
    let parts = PARTS.map(|part| part.iter().filter_map(|svg| BezPath::from_svg(svg).ok()));
    let parts = parts.map(Iterator::collect::<Vec<_>>);
    let long = IN.width().max(IN.height()) / f64::from(side * FINE);
    let corner = IN.center() - Vec2::splat(long * f64::from(side * FINE) / 2.0);
    let at = |x: u32, y: u32| {
        let place = corner + Vec2::new(f64::from(x) + 0.5, f64::from(y) + 0.5) * long;
        let part = (0..PARTS.len()).rev().find(|part| {
            let mut paths = parts[*part].iter();
            paths.any(|path| path.contains(place))
        });
        part.map(|part| COLORS[part][0].to_rgba8())
    };
    let pixel = |x: u32, y: u32| {
        let all = (0..FINE * FINE).filter_map(|n| at(x * FINE + n % FINE, y * FINE + n / FINE));
        let all: Vec<_> = all.collect();
        let count = all.len() as u32;
        let mean = |of: fn(&Rgba8) -> u8| {
            let sum: u32 = all.iter().map(|one| u32::from(of(one))).sum();
            (sum / count.max(1)) as u8
        };
        let much = (count * 255 / (FINE * FINE)) as u8;
        [mean(|c| c.r), mean(|c| c.g), mean(|c| c.b), much]
    };
    (0..side * side)
        .flat_map(|n| pixel(n % side, n / side))
        .collect()
}

const fn rgb(hex: u32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    Color::from_rgb8(r, g, b)
}

/// The colour of each of the [`PARTS`] by day and by night, the icon's.
const COLORS: [[Color; 2]; 3] = [
    [rgb(0xD9982A), rgb(0xF5B84B)],
    [rgb(0x0B7259), rgb(0x4FD1A8)],
    [rgb(0x5B4BC0), rgb(0xA99CFF)],
];

/// What the sprig takes of the square its paths are on.
const IN: Rect = Rect::new(26.0, 26.5, 82.0, 81.5);

/// The thorns, the vine and the berry, those behind first: the paths of the start's picture, which
/// `../../look/app/examples/icon.rs` writes.
const PARTS: [&[&str]; 3] = [THORNS, VINE, BERRY];

#[rustfmt::skip]
const THORNS: &[&str] = &[
    "M29.75,59.89 Q33.44,58.33 38.04,58.08 Q34.98,54.96 31.92,54.1 Z",
    "M41.06,36.41 Q41.07,32.42 39.51,28.08 Q43.58,29.69 45.56,32.18 Z",
];

#[rustfmt::skip]
const VINE: &[&str] = &[
    "M61.41,42.05 C58.4,45.36 53.42,45.02 50.35,41.27 C53.91,37.99 58.89,38.34 61.41,42.05 Z",
    "M61.41,42.05 C57.03,42.96 53.2,39.75 52.92,34.92 C57.73,34.36 61.55,37.57 61.41,42.05 Z",
    "M61.41,42.05 C61.27,37.57 65.09,34.36 69.9,34.92 C69.62,39.75 65.8,42.96 61.41,42.05 Z",
    "M61.41,42.05 C63.93,38.34 68.91,37.99 72.47,41.27 C69.4,45.02 64.42,45.36 61.41,42.05 Z",
    "M26.52,61.11 C27.74,58.05 28.86,54.99 29.98,51.96 L29.96,51.99 C32.69,44.27 36.25,38.09 40.23,33.79 C44.18,29.52 48.77,26.88 53.49,26.88 C57.18,26.88 60.06,28.42 61.82,31.52 C63.42,34.35 63.96,38.25 63.96,42.8 L58.86,42.8 C58.86,38.46 58.3,35.68 57.38,34.04 C56.61,32.68 55.52,31.98 53.49,31.98 C50.73,31.98 47.4,33.56 43.98,37.25 C40.59,40.92 37.33,46.44 34.78,53.68 C34.77,53.69 34.77,53.7 34.77,53.71 C33.65,56.75 32.51,59.86 31.26,62.99 Z",
    "M31.44,62.05 C31.44,63.46 30.3,64.6 28.89,64.6 C27.48,64.6 26.34,63.46 26.34,62.05 C26.34,60.64 27.48,59.5 28.89,59.5 C30.3,59.5 31.44,60.64 31.44,62.05 Z",
];

#[rustfmt::skip]
const BERRY: &[&str] = &[
    "M55.7,49.91 C55.7,51.21 55.01,52.41 53.88,53.07 L52.85,53.66 C51.72,54.31 50.33,54.31 49.2,53.66 L48.18,53.07 C47.05,52.41 46.35,51.21 46.35,49.91 L46.35,48.72 C46.35,47.42 47.05,46.22 48.18,45.57 L49.2,44.97 C50.33,44.32 51.72,44.32 52.85,44.97 L53.88,45.57 C55.01,46.22 55.7,47.42 55.7,48.72 Z",
    "M66.08,49.91 C66.08,51.21 65.39,52.41 64.26,53.07 L63.23,53.66 C62.11,54.31 60.72,54.31 59.59,53.66 L58.56,53.07 C57.43,52.41 56.74,51.21 56.74,49.91 L56.74,48.72 C56.74,47.42 57.43,46.22 58.56,45.57 L59.59,44.97 C60.72,44.32 62.11,44.32 63.23,44.97 L64.26,45.57 C65.39,46.22 66.08,47.42 66.08,48.72 Z",
    "M76.47,49.91 C76.47,51.21 75.77,52.41 74.65,53.07 L73.62,53.66 C72.49,54.31 71.1,54.31 69.97,53.66 L68.94,53.07 C67.82,52.41 67.12,51.21 67.12,49.91 L67.12,48.72 C67.12,47.42 67.82,46.22 68.94,45.57 L69.97,44.97 C71.1,44.32 72.49,44.32 73.62,44.97 L74.65,45.57 C75.77,46.22 76.47,47.42 76.47,48.72 Z",
    "M50.51,58.9 C50.51,60.2 49.81,61.41 48.69,62.06 L47.66,62.65 C46.53,63.3 45.14,63.3 44.01,62.65 L42.98,62.06 C41.86,61.41 41.16,60.2 41.16,58.9 L41.16,57.71 C41.16,56.41 41.86,55.21 42.98,54.56 L44.01,53.96 C45.14,53.31 46.53,53.31 47.66,53.96 L48.69,54.56 C49.81,55.21 50.51,56.41 50.51,57.71 Z",
    "M60.89,58.9 C60.89,60.2 60.2,61.41 59.07,62.06 L58.04,62.65 C56.91,63.3 55.52,63.3 54.4,62.65 L53.37,62.06 C52.24,61.41 51.55,60.2 51.55,58.9 L51.55,57.71 C51.55,56.41 52.24,55.21 53.37,54.56 L54.4,53.96 C55.52,53.31 56.91,53.31 58.04,53.96 L59.07,54.56 C60.2,55.21 60.89,56.41 60.89,57.71 Z",
    "M71.28,58.9 C71.28,60.2 70.58,61.41 69.45,62.06 L68.43,62.65 C67.3,63.3 65.91,63.3 64.78,62.65 L63.75,62.06 C62.62,61.41 61.93,60.2 61.93,58.9 L61.93,57.71 C61.93,56.41 62.62,55.21 63.75,54.56 L64.78,53.96 C65.91,53.31 67.3,53.31 68.43,53.96 L69.45,54.56 C70.58,55.21 71.28,56.41 71.28,57.71 Z",
    "M81.66,58.9 C81.66,60.2 80.97,61.41 79.84,62.06 L78.81,62.65 C77.68,63.3 76.29,63.3 75.16,62.65 L74.14,62.06 C73.01,61.41 72.31,60.2 72.31,58.9 L72.31,57.71 C72.31,56.41 73.01,55.21 74.14,54.56 L75.16,53.96 C76.29,53.31 77.68,53.31 78.81,53.96 L79.84,54.56 C80.97,55.21 81.66,56.41 81.66,57.71 Z",
    "M55.7,67.89 C55.7,69.2 55.01,70.4 53.88,71.05 L52.85,71.64 C51.72,72.29 50.33,72.29 49.2,71.64 L48.18,71.05 C47.05,70.4 46.35,69.2 46.35,67.89 L46.35,66.71 C46.35,65.4 47.05,64.2 48.18,63.55 L49.2,62.96 C50.33,62.31 51.72,62.31 52.85,62.96 L53.88,63.55 C55.01,64.2 55.7,65.4 55.7,66.71 Z",
    "M66.08,67.89 C66.08,69.2 65.39,70.4 64.26,71.05 L63.23,71.64 C62.11,72.29 60.72,72.29 59.59,71.64 L58.56,71.05 C57.43,70.4 56.74,69.2 56.74,67.89 L56.74,66.71 C56.74,65.4 57.43,64.2 58.56,63.55 L59.59,62.96 C60.72,62.31 62.11,62.31 63.23,62.96 L64.26,63.55 C65.39,64.2 66.08,65.4 66.08,66.71 Z",
    "M76.47,67.89 C76.47,69.2 75.77,70.4 74.65,71.05 L73.62,71.64 C72.49,72.29 71.1,72.29 69.97,71.64 L68.94,71.05 C67.82,70.4 67.12,69.2 67.12,67.89 L67.12,66.71 C67.12,65.4 67.82,64.2 68.94,63.55 L69.97,62.96 C71.1,62.31 72.49,62.31 73.62,62.96 L74.65,63.55 C75.77,64.2 76.47,65.4 76.47,66.71 Z",
    "M60.89,76.89 C60.89,78.19 60.2,79.39 59.07,80.04 L58.04,80.64 C56.91,81.29 55.52,81.29 54.4,80.64 L53.37,80.04 C52.24,79.39 51.55,78.19 51.55,76.89 L51.55,75.7 C51.55,74.4 52.24,73.19 53.37,72.54 L54.4,71.95 C55.52,71.3 56.91,71.3 58.04,71.95 L59.07,72.54 C60.2,73.19 60.89,74.4 60.89,75.7 Z",
    "M71.28,76.89 C71.28,78.19 70.58,79.39 69.45,80.04 L68.43,80.64 C67.3,81.29 65.91,81.29 64.78,80.64 L63.75,80.04 C62.62,79.39 61.93,78.19 61.93,76.89 L61.93,75.7 C61.93,74.4 62.62,73.19 63.75,72.54 L64.78,71.95 C65.91,71.3 67.3,71.3 68.43,71.95 L69.45,72.54 C70.58,73.19 71.28,74.4 71.28,75.7 Z",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_has_the_berry_and_nothing_around_it() {
        let (side, all) = (32, icon(32));
        assert_eq!(all.len(), side * side * 4);
        let at = |x: usize, y: usize| &all[(y * side + x) * 4..][..4];
        assert_eq!(at(0, 0), [0; 4]);
        let berry = COLORS[2][0].to_rgba8();
        // The middle of a drupelet, by its place on the picture.
        assert_eq!(at(20, 13), [berry.r, berry.g, berry.b, 255]);
    }

    #[test]
    fn it_stays_within_its_room() {
        for svg in PARTS.concat() {
            let path = BezPath::from_svg(svg).expect("a path");
            let b = path.bounding_box();
            assert_eq!(IN.union(b), IN, "{b:?}");
        }
    }
}
