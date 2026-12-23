//! An answer's `date` (RFC 9110, 5.6.7: the IMF-fixdate a server sends), read as seconds since
//! 1970, so that a refusal can say how far the box's clock is from the provider's.

/// The seconds since 1970 of `Sun, 06 Nov 1994 08:49:37 GMT`; `None` for anything else (the two
/// obsolete forms included: a server must not send them).
pub(crate) fn http_date(text: &[u8]) -> Option<u64> {
    if text.len() != 29 || text.get(3..5)? != b", " || text.get(25..)? != b" GMT" {
        return None;
    }
    let day_name = text.get(..3)?;
    const DAYS: [&[u8]; 7] = [b"Mon", b"Tue", b"Wed", b"Thu", b"Fri", b"Sat", b"Sun"];
    let weekday = DAYS.iter().position(|d| *d == day_name)?;
    const MONTHS: [&[u8]; 12] = [
        b"Jan", b"Feb", b"Mar", b"Apr", b"May", b"Jun", b"Jul", b"Aug", b"Sep", b"Oct", b"Nov",
        b"Dec",
    ];
    let number = |from: usize, to: usize| -> Option<u64> {
        let digits = text.get(from..to)?;
        digits.iter().try_fold(0u64, |n, d| {
            d.is_ascii_digit().then(|| n * 10 + u64::from(d - b'0'))
        })
    };
    let separators = [(7, b' '), (11, b' '), (16, b' '), (19, b':'), (22, b':')];
    if separators.iter().any(|(at, c)| text.get(*at) != Some(c)) {
        return None;
    }
    let day = number(5, 7)?;
    let month = MONTHS.iter().position(|m| Some(*m) == text.get(8..11))?;
    let year = number(12, 16)?;
    let (hour, minute, second) = (number(17, 19)?, number(20, 22)?, number(23, 25)?);
    if year < 1970 || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let days = days_since_1970(year, month as u64 + 1, day)?;
    // 1970-01-01 was a Thursday; the day's name must be its own.
    if (days + 3) % 7 != weekday as u64 {
        return None;
    }
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Days from 1970-01-01 to a date of the proleptic Gregorian calendar, refusing a day that month
/// does not have.
fn days_since_1970(year: u64, month: u64, day: u64) -> Option<u64> {
    let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    let lengths = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let length = *lengths.get(usize::try_from(month.checked_sub(1)?).ok()?)?;
    if day == 0 || day > length {
        return None;
    }
    // Howard Hinnant's days_from_civil, for years from 1970 (no negative eras).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe).checked_sub(719_468)
}

#[cfg(test)]
mod tests {
    use super::http_date;

    #[test]
    fn dates() {
        assert_eq!(
            http_date(b"Sun, 06 Nov 1994 08:49:37 GMT"),
            Some(784_111_777)
        );
        assert_eq!(http_date(b"Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
        assert_eq!(
            http_date(b"Sat, 12 Dec 2026 20:10:44 GMT"),
            Some(1_797_106_244)
        );
        assert_eq!(
            http_date(b"Tue, 29 Feb 2028 00:00:00 GMT"),
            Some(1_835_395_200)
        );
        for wrong in [
            &b"Mon, 06 Nov 1994 08:49:37 GMT"[..],
            b"Sun, 06 Nov 1994 08:49:37 UTC",
            b"Sunday, 06-Nov-94 08:49:37 GMT",
            b"Sun Nov  6 08:49:37 1994",
            b"Thu, 29 Feb 2027 00:00:00 GMT",
            b"Sun, 06 Nov 1994 24:49:37 GMT",
            b"Sun, 06 Nox 1994 08:49:37 GMT",
            b"",
        ] {
            assert_eq!(
                http_date(wrong),
                None,
                "{}",
                alloc::string::String::from_utf8_lossy(wrong)
            );
        }
    }
}
