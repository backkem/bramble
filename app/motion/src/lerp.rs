//! What can move: a value, and the difference of two.

/// A value that can move: two of them have a difference, and one can be moved by a difference.
///
/// Laws: `a.moved(b.since(a))` is `b`, to rounding; `a.moved(Delta::ZERO)` is `a`.
pub trait Lerp: Copy {
    /// The difference of two values. A velocity is one too: the difference made in a second.
    type Delta: Delta;

    /// How far this value is from `from`.
    fn since(self, from: Self) -> Self::Delta;

    /// This value, moved by `by`.
    fn moved(self, by: Self::Delta) -> Self;
}

/// A difference of two values, or a velocity.
pub trait Delta: Copy {
    /// No difference.
    const ZERO: Self;

    /// `a` of this and `b` of `other`, added.
    fn mix(self, a: f64, other: Self, b: f64) -> Self;

    /// How large it is, never negative: a value less than [`Moving::REST`](crate::Moving::REST)
    /// from its target has arrived.
    fn size(self) -> f64;
}

impl Lerp for f64 {
    type Delta = f64;

    fn since(self, from: f64) -> f64 {
        self - from
    }

    fn moved(self, by: f64) -> f64 {
        self + by
    }
}

impl Delta for f64 {
    const ZERO: f64 = 0.0;

    fn mix(self, a: f64, other: f64, b: f64) -> f64 {
        self * a + other * b
    }

    fn size(self) -> f64 {
        self.abs()
    }
}

/// Several numbers that move together, each on its own: a colour's channels.
impl<const N: usize> Lerp for [f32; N] {
    type Delta = [f32; N];

    fn since(self, from: Self) -> Self {
        core::array::from_fn(|i| self[i] - from[i])
    }

    fn moved(self, by: Self) -> Self {
        core::array::from_fn(|i| self[i] + by[i])
    }
}

impl<const N: usize> Delta for [f32; N] {
    const ZERO: Self = [0.0; N];

    fn mix(self, a: f64, other: Self, b: f64) -> Self {
        core::array::from_fn(|i| (f64::from(self[i]) * a + f64::from(other[i]) * b) as f32)
    }

    fn size(self) -> f64 {
        self.iter()
            .fold(0.0, |most, v| most.max(f64::from(v.abs())))
    }
}
