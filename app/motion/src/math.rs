//! The functions `core` lacks. Written out, they also give the same bits on every machine,
//! which a system's own do not promise: a picture taken half way through a motion is the same on
//! the phone and on the build machine.

use core::f64::consts::{FRAC_PI_2, LN_2};

/// The square root of a number that is not negative, to rounding.
pub(crate) fn sqrt(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    // Half the exponent, for a start within a few per cent; each round doubles the digits.
    let mut y = f64::from_bits((x.to_bits() >> 1) + (0x1ff8 << 48));
    for _ in 0..5 {
        y = 0.5 * (y + x / y);
    }
    y
}

/// `e` to the power of `x`, for an `x` that is not above zero.
pub(crate) fn decay(x: f64) -> f64 {
    if x < -700.0 {
        return 0.0;
    }
    let halvings = (x / LN_2) as i64;
    let rest = x - halvings as f64 * LN_2;
    // `rest` is in (-ln 2, 0]: twenty terms are past the last bit.
    let mut sum = 1.0;
    for k in (1..=20).rev() {
        sum = 1.0 + sum * rest / f64::from(k);
    }
    // `halvings` is in -1010..=0, so the exponent stays a normal number's.
    sum * f64::from_bits(((1023 + halvings) as u64) << 52)
}

/// `x` to the power of `p`, for numbers above zero that a finger's speed gives: far from the ends of
/// what a number can hold.
pub(crate) fn pow(x: f64, p: f64) -> f64 {
    let e = p * ln(x);
    if e > 0.0 { 1.0 / decay(-e) } else { decay(e) }
}

/// The natural logarithm of a normal number above zero.
fn ln(x: f64) -> f64 {
    let bits = x.to_bits();
    let halvings = 1023 - (bits >> 52) as i64;
    // `m` is in [1, 2).
    let m = f64::from_bits((bits & ((1 << 52) - 1)) | (1023 << 52));
    // `z` is in [0, 1/3]: eighteen terms are past the last bit.
    let z = (m - 1.0) / (m + 1.0);
    let mut sum = 0.0;
    for k in (0..18).rev() {
        sum = sum * z * z + 1.0 / f64::from(2 * k + 1);
    }
    2.0 * z * sum - halvings as f64 * LN_2
}

/// The sine and the cosine of `x`, for an `x` that is not negative and below a million.
pub(crate) fn sin_cos(x: f64) -> (f64, f64) {
    let quarters = (x / FRAC_PI_2 + 0.5) as u64;
    let r = x - quarters as f64 * FRAC_PI_2;
    let r2 = r * r;
    // `r` is in [-pi/4, pi/4]: nine terms are past the last bit.
    let (mut sin, mut cos) = (1.0, 1.0);
    for k in (1..=9).rev() {
        let k = f64::from(k);
        sin = 1.0 - sin * r2 / ((2.0 * k) * (2.0 * k + 1.0));
        cos = 1.0 - cos * r2 / ((2.0 * k - 1.0) * (2.0 * k));
    }
    let sin = sin * r;
    match quarters % 4 {
        0 => (sin, cos),
        1 => (cos, -sin),
        2 => (-sin, -cos),
        _ => (-cos, sin),
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    #[test]
    fn as_the_standard_library_has_them() {
        for i in 0..20_000 {
            let x = f64::from(i) * 0.037;
            assert!((sqrt(x) - x.sqrt()).abs() <= 1e-15 * (1.0 + x), "sqrt {x}");
            let (sin, cos) = sin_cos(x);
            assert!((sin - x.sin()).abs() < 1e-12, "sin {x}");
            assert!((cos - x.cos()).abs() < 1e-12, "cos {x}");
            assert!((decay(-x) - (-x).exp()).abs() < 1e-14, "exp -{x}");
            let p = f64::from(i % 7) * 0.6;
            let by = (0.01 + x).powf(p);
            assert!((pow(0.01 + x, p) - by).abs() <= 1e-13 * by, "{x} to {p}");
        }
        assert_eq!((sqrt(0.0), decay(0.0), decay(-1e9)), (0.0, 1.0, 0.0));
        assert_eq!(sin_cos(0.0), (0.0, 1.0));
    }
}
