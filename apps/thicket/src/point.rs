//! Places and directions.

use std::ops::{Add, Mul, Sub};

/// A place, or the way from one to another. `y` grows downwards, as on a screen.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    /// From the left.
    pub x: f32,
    /// From the top.
    pub y: f32,
}

impl Point {
    /// A point of its two parts.
    #[must_use]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// The direction at `angle`, one long; 0 is to the right, a quarter turn is down.
    #[must_use]
    pub fn toward(angle: f32) -> Self {
        Self::new(angle.cos(), angle.sin())
    }

    /// The angle of this direction, the inverse of [`Point::toward`].
    #[must_use]
    pub fn angle(self) -> f32 {
        self.y.atan2(self.x)
    }

    /// How long it is.
    #[must_use]
    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    /// How far it is to `other`.
    #[must_use]
    pub fn distance(self, other: Self) -> f32 {
        (other - self).length()
    }

    /// The place `part` of the way to `other`, 0 here and 1 there.
    #[must_use]
    pub fn mix(self, other: Self, part: f32) -> Self {
        self + (other - self) * part
    }
}

impl Add for Point {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl Sub for Point {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

impl Mul<f32> for Point {
    type Output = Self;
    fn mul(self, by: f32) -> Self {
        Self::new(self.x * by, self.y * by)
    }
}
