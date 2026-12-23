//! `x-amz-date`: a moment as `YYYYMMDDTHHMMSSZ`, in UTC, both ways.
//!
//! Every number here is bounded by the format before any arithmetic: a year of four digits from
//! 1970, a moment no later than the last second of the year 9999. None comes near a `u64`'s range, and none goes below
//! zero, so plain arithmetic is safe on untrusted bytes.
#![allow(clippy::arithmetic_side_effects)]

use alloc::string::String;
use core::fmt::Write as _;

/// The latest moment written: 9999-12-31 23:59:59, in seconds since the Unix epoch.
const LAST: u64 = 253_402_300_799;

/// The moment `ms` (since the Unix epoch) as `x-amz-date` writes it, to the second. A moment
/// past the year 9999 is written as its last second.
pub fn format(ms: u64) -> String {
    let secs = (ms / 1_000).min(LAST);
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil(days);
    let mut out = String::with_capacity(16);
    let _ = write!(
        out,
        "{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    );
    out
}

/// Reads `x-amz-date`: seconds since the Unix epoch, or `None` for anything but exactly
/// `YYYYMMDDTHHMMSSZ` naming a moment from 1970 to 9999 (no leap second, no 31 February).
pub fn parse(text: &[u8]) -> Option<u64> {
    let [
        y0,
        y1,
        y2,
        y3,
        mo0,
        mo1,
        d0,
        d1,
        b'T',
        h0,
        h1,
        mi0,
        mi1,
        s0,
        s1,
        b'Z',
    ] = *text
    else {
        return None;
    };
    let n = |digits: &[u8]| -> Option<u64> {
        digits.iter().try_fold(0u64, |acc, &d| {
            d.is_ascii_digit().then(|| acc * 10 + u64::from(d - b'0'))
        })
    };
    let (y, m, d) = (n(&[y0, y1, y2, y3])?, n(&[mo0, mo1])?, n(&[d0, d1])?);
    let (h, mi, s) = (n(&[h0, h1])?, n(&[mi0, mi1])?, n(&[s0, s1])?);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let month_days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if y < 1970 || d == 0 || d > month_days || h > 23 || mi > 59 || s > 59 {
        return None;
    }
    Some(days(y, m, d) * 86_400 + h * 3_600 + mi * 60 + s)
}

/// Days since 1970-01-01 of a date from 1970 to 9999 (Howard Hinnant's `days_from_civil`).
fn days(y: u64, m: u64, d: u64) -> u64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day since 1970-01-01, up to 9999-12-31 (Hinnant's `civil_from_days`).
fn civil(z: u64) -> (u64, u64, u64) {
    let z = z + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + u64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn known_moments() {
        assert_eq!(format(0), "19700101T000000Z");
        assert_eq!(parse(b"19700101T000000Z"), Some(0));
        // AWS's examples are dated 2013-05-24.
        assert_eq!(parse(b"20130524T000000Z"), Some(1_369_353_600));
        assert_eq!(format(1_369_353_600_999), "20130524T000000Z");
        assert_eq!(parse(b"20240229T235959Z"), Some(1_709_251_199));
        assert_eq!(format(u64::MAX), "99991231T235959Z");
        assert_eq!(parse(b"99991231T235959Z"), Some(LAST));
        for bad in [
            &b"20230229T000000Z"[..],
            b"21000229T000000Z",
            b"19691231T235959Z",
            b"20130524T240000Z",
            b"20130524T236000Z",
            b"20130524T235960Z",
            b"20131324T000000Z",
            b"20130500T000000Z",
            b"20130524 000000Z",
            b"20130524T000000",
            b"2013-05-24T00:00:00Z",
            b"+0130524T000000Z",
            b"",
        ] {
            assert_eq!(parse(bad), None, "{}", String::from_utf8_lossy(bad));
        }
    }

    proptest! {
        /// Every second from 1970 to 9999 is written one way, and read back as itself.
        #[test]
        fn a_moment_round_trips(secs in 0..=LAST) {
            let text = format(secs * 1_000);
            prop_assert_eq!(parse(text.as_bytes()), Some(secs));
        }

        /// No bytes make the reader panic.
        #[test]
        fn any_bytes_are_read_or_refused(bytes in proptest::collection::vec(any::<u8>(), 0..20)) {
            let _ = parse(&bytes);
        }
    }
}
