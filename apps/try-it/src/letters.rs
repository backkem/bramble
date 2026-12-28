//! Letters drawn with one pen: each is a few strokes, so that a view that draws round-ended lines writes with them,
//! and needs no font. Enough for a line in most of Europe's languages; anything else is an empty box.

/// How tall a capital is, in the units of all that is here. A small letter is ten, and what hangs below the line four.
pub const TALL: f32 = 14.0;
/// Between two letters.
const APART: f32 = 4.5;
/// A letter nobody drew.
const UNKNOWN: (f32, &str) = (9.0, "m0,0 l0,12 l9,12 l9,0 l0,0");

/// A stroke: a line of the pen's through these places, `y` upwards from the line that is written on.
pub type Stroke = Vec<(f32, f32)>;

/// A character's width with what is between it and the next, and its strokes.
#[must_use]
pub fn letter(character: char) -> (f32, Vec<Stroke>) {
    let (base, mark) = parts(character);
    let (width, path) = drawn(base).unwrap_or(UNKNOWN);
    let mut strokes = strokes(path);
    if let Some((mark, below)) = mark {
        // The dot of an i gives way to what stands above it.
        if base == 'i' {
            strokes.truncate(1);
        }
        let up = match (below, base.is_uppercase()) {
            (true, _) => 0.0,
            (false, true) => 4.0,
            (false, false) => 0.0,
        };
        for mut stroke in self::strokes(mark) {
            for (x, y) in &mut stroke {
                *x += width / 2.0;
                *y += up;
            }
            strokes.push(stroke);
        }
    }
    (width + APART, strokes)
}

/// How wide a text is.
#[must_use]
pub fn width(text: &str) -> f32 {
    text.chars().map(|character| letter(character).0).sum()
}

/// Steps that a quarter of an ellipse is drawn in.
const STEPS: u8 = 6;

/// Reads a path: `m` begins a stroke, `l` goes straight to a place, `v` and `h` by a quarter of an ellipse that
/// begins upright or level.
fn strokes(path: &str) -> Vec<Stroke> {
    let mut strokes: Vec<Stroke> = Vec::new();
    for word in path.split(' ') {
        let Some((step, place)) = word.split_at_checked(1) else {
            continue;
        };
        let Some((x, y)) = place.split_once(',') else {
            continue;
        };
        let (Ok(x), Ok(y)) = (x.parse(), y.parse()) else {
            continue;
        };
        if step == "m" {
            strokes.push(vec![(x, y)]);
            continue;
        }
        let Some(stroke) = strokes.last_mut() else {
            continue;
        };
        let (from_x, from_y) = *stroke.last().unwrap_or(&(x, y));
        if step != "l" {
            for part in 1..STEPS {
                let turn = f32::from(part) / f32::from(STEPS) * std::f32::consts::FRAC_PI_2;
                let (soon, late) = (turn.sin(), 1.0 - turn.cos());
                let (across, along) = if step == "v" {
                    (late, soon)
                } else {
                    (soon, late)
                };
                stroke.push((
                    from_x + (x - from_x) * across,
                    from_y + (y - from_y) * along,
                ));
            }
        }
        stroke.push((x, y));
    }
    strokes
}

/// Letters with a mark, each with the letter and the mark it is made of.
const MARKED: &str = "áa' àa` âa^ äa: ãa~ åao ée' èe` êe^ ëe: íi' ìi` îi^ ïi: óo' òo` ôo^ öo: õo~ úu' ùu` ûu^ üu: \
    ñn~ çc, ýy' ÿy: šsv žzv čcv ÁA' ÀA` ÂA^ ÄA: ÃA~ ÅAo ÉE' ÈE` ÊE^ ËE: ÍI' ÌI` ÎI^ ÏI: ÓO' ÒO` ÔO^ ÖO: ÕO~ ÚU' ÙU` \
    ÛU^ ÜU: ÑN~ ÇC, ÝY' ŠSv ŽZv ČCv";

/// What a character is made of: a letter, and a mark with whether it hangs below.
fn parts(character: char) -> (char, Option<(&'static str, bool)>) {
    let made = MARKED.split(' ').find_map(|word| {
        let mut parts = word.chars();
        (parts.next()? == character).then_some((parts.next()?, parts.next()?))
    });
    let Some((base, mark)) = made else {
        return (character, None);
    };
    let mark = match mark {
        '\'' => "m-1,12.5 l1.5,15.5",
        '`' => "m1,12.5 l-1.5,15.5",
        '^' => "m-2.5,12.5 l0,15 l2.5,12.5",
        'v' => "m-2.5,15 l0,12.5 l2.5,15",
        ':' => "m-2,14 l-2,14 m2,14 l2,14",
        '~' => "m-3,13 v-1.5,14.5 h0,13.8 v1.5,13 h3,14.6",
        'o' => "m-1.6,14.2 v0,15.8 h1.6,14.2 v0,12.6 h-1.6,14.2",
        _ => return (base, Some(("m0,0 l0,-1.5 h1.5,-3 v-1,-4", true))),
    };
    (base, Some((mark, false)))
}

/// A character's width and path.
fn drawn(character: char) -> Option<(f32, &'static str)> {
    Some(match character {
        ' ' | '\u{A0}' => (3.0, ""),
        'a' => (8.0, "m8,10 l8,0 m8,5 v4,10 h0,5 v4,0 h8,5"),
        'b' => (8.0, "m0,14 l0,0 m0,5 v4,10 h8,5 v4,0 h0,5"),
        'c' => (7.5, "m7.5,8 v4,10 h0,5 v4,0 h7.5,2"),
        'd' => (8.0, "m8,14 l8,0 m8,5 v4,10 h0,5 v4,0 h8,5"),
        'e' => (8.0, "m0,5 l8,5 v4,10 h0,5 v4,0 h7.5,2"),
        'f' => (5.0, "m5,14 h2,11 l2,0 m0,10 l5,10"),
        'g' => (8.0, "m8,10 l8,0 v4,-4 h0.5,-2 m8,5 v4,10 h0,5 v4,0 h8,5"),
        'h' => (8.0, "m0,14 l0,0 m0,6 v4,10 h8,6 l8,0"),
        'i' => (0.0, "m0,10 l0,0 m0,14 l0,14"),
        'j' => (2.0, "m2,10 l2,-2 v0,-4 m2,14 l2,14"),
        'k' => (7.0, "m0,14 l0,0 m7,10 l0,4 m2.8,6.4 l7,0"),
        'l' => (2.0, "m0,14 l0,2 v2,0"),
        'm' => (
            12.0,
            "m0,10 l0,0 m0,7 v3,10 h6,7 l6,0 m6,7 v9,10 h12,7 l12,0",
        ),
        'n' => (8.0, "m0,10 l0,0 m0,6 v4,10 h8,6 l8,0"),
        'o' => (8.0, "m0,5 v4,10 h8,5 v4,0 h0,5"),
        'p' => (8.0, "m0,10 l0,-4 m0,5 v4,10 h8,5 v4,0 h0,5"),
        'q' => (8.0, "m8,10 l8,-4 m8,5 v4,10 h0,5 v4,0 h8,5"),
        'r' => (5.0, "m0,10 l0,0 m0,6 v4,10 l5,10"),
        's' => (6.0, "m6,8.5 v3,10 h0,7.5 v3,5 h6,2.5 v3,0 h0,1.5"),
        't' => (5.0, "m2,14 l2,3 v5,0 m0,10 l5,10"),
        'u' => (8.0, "m0,10 l0,4 v4,0 h8,4 m8,10 l8,0"),
        'v' => (8.0, "m0,10 l4,0 l8,10"),
        'w' => (12.0, "m0,10 l3,0 l6,10 l9,0 l12,10"),
        'x' => (7.0, "m0,10 l7,0 m7,10 l0,0"),
        'y' => (8.0, "m0,10 l4,0 m8,10 l2.4,-4"),
        'z' => (7.0, "m0,10 l7,10 l0,0 l7,0"),
        'A' => (10.0, "m0,0 l5,14 l10,0 m1.8,5 l8.2,5"),
        'B' => (
            9.0,
            "m0,0 l0,14 l5,14 h8,10.7 v5,7.5 l0,7.5 m5,7.5 h9,3.75 v5,0 l0,0",
        ),
        'C' => (10.0, "m10,11 v5.5,14 h0,7 v5.5,0 h10,3"),
        'D' => (10.0, "m0,0 l0,14 l4,14 h10,7 v4,0 l0,0"),
        'E' => (8.0, "m8,14 l0,14 l0,0 l8,0 m0,7.5 l7,7.5"),
        'F' => (8.0, "m8,14 l0,14 l0,0 m0,7.5 l7,7.5"),
        'G' => (
            10.5,
            "m10,11 v5.5,14 h0,7 v5.5,0 h10.5,5 l10.5,6.5 l6.5,6.5",
        ),
        'H' => (10.0, "m0,0 l0,14 m10,0 l10,14 m0,7.5 l10,7.5"),
        'I' => (0.0, "m0,0 l0,14"),
        'J' => (6.0, "m6,14 l6,4 v3,0 h0,3"),
        'K' => (9.0, "m0,0 l0,14 m9,14 l0,5.5 m3.2,8.5 l9,0"),
        'L' => (7.0, "m0,14 l0,0 l7,0"),
        'M' => (12.0, "m0,0 l0,14 l6,4 l12,14 l12,0"),
        'N' => (10.0, "m0,0 l0,14 l10,0 l10,14"),
        'O' => (12.0, "m0,7 v6,14 h12,7 v6,0 h0,7"),
        'P' => (9.0, "m0,0 l0,14 l5,14 h9,10.2 v5,6.4 l0,6.4"),
        'Q' => (12.0, "m0,7 v6,14 h12,7 v6,0 h0,7 m7.5,4 l12,-1"),
        'R' => (9.0, "m0,0 l0,14 l5,14 h9,10.2 v5,6.4 l0,6.4 m5,6.4 l9,0"),
        'S' => (
            8.5,
            "m8,11.2 v4.2,14 h0.3,10.7 v4.2,7.4 h8.5,3.7 v4.2,0 h0,2.8",
        ),
        'T' => (10.0, "m0,14 l10,14 m5,14 l5,0"),
        'U' => (10.0, "m0,14 l0,5 v5,0 h10,5 l10,14"),
        'V' => (10.0, "m0,14 l5,0 l10,14"),
        'W' => (15.0, "m0,14 l3.75,0 l7.5,14 l11.25,0 l15,14"),
        'X' => (10.0, "m0,14 l10,0 m10,14 l0,0"),
        'Y' => (10.0, "m0,14 l5,7 l10,14 m5,7 l5,0"),
        'Z' => (9.0, "m0,14 l9,14 l0,0 l9,0"),
        '0' => (8.0, "m0,7 v4,14 h8,7 v4,0 h0,7"),
        '1' => (4.0, "m0,11 l4,14 l4,0"),
        '2' => (8.0, "m0.3,10.5 v4,14 h7.8,10.2 l7,7.6 l0,0 l8,0"),
        '3' => (
            8.0,
            "m0.4,11.5 v4,14 h7.6,10.8 v4,7.6 l3,7.6 m4,7.6 h8,3.8 v4,0 h0,2.6",
        ),
        '4' => (9.0, "m6.5,0 l6.5,14 l0,4 l9,4"),
        '5' => (8.0, "m7.5,14 l1,14 l0.5,7.6 v4,9 h8,4.5 v4,0 h0,2.4"),
        '6' => (8.0, "m7,14 h0,5 v4,0 h8,4.5 v4,9 h0,4.5"),
        '7' => (8.0, "m0,14 l8,14 l3,0"),
        '8' => (
            8.0,
            "m4,7.6 h0.6,10.8 v4,14 h7.4,10.8 v4,7.6 h0,3.8 v4,0 h8,3.8 v4,7.6",
        ),
        '9' => (8.0, "m1,0 h8,9 v4,14 h0,9.5 v4,5 h8,9.5"),
        '!' => (0.0, "m0,14 l0,4.5 m0,0 l0,0"),
        '"' | '“' | '”' | '„' => (3.0, "m0,14 l0,10.5 m3,14 l3,10.5"),
        '#' => (
            10.0,
            "m3,1 l4.5,13 m7,1 l8.5,13 m0.5,4.7 l9.5,4.7 m1,9.3 l10,9.3",
        ),
        '$' => (
            8.0,
            "m7.5,10.5 v4,12.5 h0.5,9.8 v4,7.1 h8,4.4 v4,1.5 h0,3.5 m4,14.5 l4,-0.5",
        ),
        '%' => (
            12.0,
            "m10.5,14 l1.5,0 m0,11 v2.5,14 h5,11 v2.5,8 h0,11 m7,3 v9.5,6 h12,3 v9.5,0 h7,3",
        ),
        '&' => (
            9.5,
            "m9.5,0 l1.8,10.4 v4.2,14 h6.6,11 l0.8,5.2 l0,3.5 v3.8,0 h9,6",
        ),
        '\'' | '’' | '‘' | '´' => (0.0, "m0,14 l0,10.5"),
        '(' => (3.0, "m3,15 h0,6 v3,-3"),
        ')' => (3.0, "m0,15 h3,6 v0,-3"),
        '*' => (6.0, "m3,14 l3,7 m0,12.2 l6,8.8 m6,12.2 l0,8.8"),
        '+' => (8.0, "m4,10 l4,2 m0,6 l8,6"),
        ',' => (1.0, "m1,0.5 l0,-2.5"),
        '-' | '–' => (5.0, "m0,5.5 l5,5.5"),
        '—' => (9.0, "m0,5.5 l9,5.5"),
        '.' => (0.0, "m0,0 l0,0"),
        '…' => (8.0, "m0,0 l0,0 m4,0 l4,0 m8,0 l8,0"),
        '/' => (6.0, "m0,-2 l6,15"),
        ':' => (0.0, "m0,8 l0,8 m0,1 l0,1"),
        ';' => (1.0, "m1,8 l1,8 m1,1 l0,-2"),
        '<' => (7.0, "m7,10.5 l0,6 l7,1.5"),
        '=' => (8.0, "m0,8 l8,8 m0,4 l8,4"),
        '>' => (7.0, "m0,10.5 l7,6 l0,1.5"),
        '?' => (
            7.0,
            "m0,11 v3.5,14 h7,10.7 l6.3,8.4 l3.5,6.2 l3.5,4.5 m3.5,0 l3.5,0",
        ),
        '@' => (
            13.0,
            "m9,7 v6.5,10 h4,7 v6.5,4 h9,7 l9,5.5 v11,4 h13,7 v6.5,14 h0,7 v6.5,0 l9.5,0.6",
        ),
        '[' => (3.0, "m3,15 l0,15 l0,-3 l3,-3"),
        '\\' => (6.0, "m0,15 l6,-2"),
        ']' => (3.0, "m0,15 l3,15 l3,-3 l0,-3"),
        '^' => (6.0, "m0,10 l3,14 l6,10"),
        '_' => (8.0, "m0,-2 l8,-2"),
        '`' => (2.0, "m0,14 l2,11.5"),
        '{' => (4.0, "m4,15 h2,13 l2,8 v0,6 h2,4 l2,-1 v4,-3"),
        '|' => (0.0, "m0,15 l0,-3"),
        '}' => (4.0, "m0,15 h2,13 l2,8 v4,6 h2,4 l2,-1 v0,-3"),
        '~' => (8.0, "m0,5 v2.2,7.2 l5.8,4.8 h8,7"),
        '€' => (
            9.0,
            "m9,11.5 v5.5,14 h1.5,7 v5.5,0 h9,2.5 m0,8.3 l7,8.3 m0,5.7 l6.5,5.7",
        ),
        '°' => (4.0, "m0,12 v2,14 h4,12 v2,10 h0,12"),
        'ß' => (8.0, "m0,0 l0,11 v3.5,14 h7,11 v4,8 h8,4 v4,0 l3,0"),
        'ø' => (8.0, "m0,5 v4,10 h8,5 v4,0 h0,5 m1,-1 l7,11"),
        'æ' => (
            12.0,
            "m6,5 v3,10 h0,5 v3,0 h6,5 l12,5 v9,10 h6,5 v9,0 h12,2",
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_of_a_plain_keyboard_has_its_letter_and_all_of_it_is_read() {
        for character in ('!'..='~').chain(MARKED.split(' ').filter_map(|word| word.chars().next()))
        {
            let (base, _) = parts(character);
            let (width, path) = drawn(base).unwrap_or_else(|| panic!("{character} is not drawn"));
            let steps = strokes(path);
            assert_eq!(steps.len(), path.matches('m').count(), "{character}");
            assert!(steps.iter().all(|stroke| stroke.len() > 1), "{character}");
            for (x, y) in steps.iter().flatten() {
                assert!((-0.1..=width + 0.1).contains(x), "{character} at {x}");
                assert!((-4.0..=15.0).contains(y), "{character} at {y}");
            }
        }
    }

    #[test]
    fn a_mark_stands_above_its_letter_and_an_unknown_one_is_a_box() {
        let highest = |character| {
            let (_, strokes) = letter(character);
            strokes
                .iter()
                .flatten()
                .fold(0f32, |most, (_, y)| most.max(*y))
        };
        assert!(highest('é') > highest('e') + 2.0);
        assert!(highest('É') > highest('E') + 2.0);
        assert_eq!(letter('\u{1F986}').1.len(), 1);
        assert!(width("aa") > width("a") * 1.9);
    }
}
