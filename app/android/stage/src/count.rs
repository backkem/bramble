//! What a view's pictures came to: how many a second, the longest that one was waited for, and what happened, picture
//! by picture, in the first two seconds after an opening and after a return.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

#[cfg(target_os = "android")]
use crate::Said;

/// The longest time that has a box of its own, in milliseconds.
const BOXES: usize = 200;
/// A picture later than this after the one before is late, in milliseconds.
const LATE: usize = 20;
/// How long the pictures after an opening or a return are told one by one, and counted apart.
const EARLY: Duration = Duration::from_secs(2);
/// How many returns are told picture by picture: the last ones.
const TOLD: usize = 2;
/// How many pictures or marks at most, of one opening or return.
const ITEMS: usize = 400;

/// A picture, as the view's host tells of it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Picture {
    /// The moment of the display's signal that it was made for, in nanoseconds of the system's clock.
    pub at: u64,
    /// Waiting for one to draw on, drawing, handing it over.
    pub parts: [Duration; 3],
}

/// The pictures after an opening or a return.
#[derive(Clone, Debug, Default)]
struct Early {
    pictures: u32,
    late: u32,
    longest: Duration,
}

impl Early {
    fn add(&mut self, took: Duration) {
        self.pictures += 1;
        self.late += u32::from(took.as_millis() >= LATE as u128);
        self.longest = took.max(self.longest);
    }

    fn say(&self, text: &mut String, after: &str) {
        let _ = writeln!(
            text,
            "{after}: {} pictures, the longest {:.1} ms, {} over {LATE} ms",
            self.pictures,
            millis(self.longest),
            self.late
        );
    }
}

/// What happened after an opening or a return, in words.
#[derive(Clone, Debug)]
struct Tale {
    since: Instant,
    text: String,
    items: usize,
    /// The signal of the picture before.
    signal: Option<u64>,
}

impl Tale {
    fn new(since: Instant, name: &str) -> Self {
        Self {
            since,
            text: format!("{name}\n"),
            items: 0,
            signal: None,
        }
    }

    fn add(&mut self, now: Instant, item: &str) {
        if self.items < ITEMS && now.saturating_duration_since(self.since) < EARLY {
            self.items += 1;
            let _ = write!(self.text, "{item}");
        }
    }
}

/// Counted as each picture is handed to the display.
#[derive(Clone, Debug)]
pub struct Count {
    opened: Instant,
    /// From the opening to the first picture.
    first: Option<Duration>,
    /// When the last picture was shown, if the next was asked for by then: a view that has nothing new to show asks
    /// for none, and the time till it does is no picture's.
    since: Option<Instant>,
    pictures: u64,
    /// How many pictures came how many whole milliseconds after the one before. These, and `longest`, without the
    /// first ones after an opening or a return.
    boxes: [u32; BOXES],
    longest: Duration,
    /// Since the last word on it: the pictures, and the time they took.
    lately: (u32, Duration),
    /// The same, of all of them.
    moved: (u32, Duration),
    /// The longest a part of a picture took.
    parts: [Duration; 3],
    /// After the opening, and after the returns.
    early: [Early; 2],
    returns: u32,
    /// When it was opened or came back last.
    came: Instant,
    /// A signal and when it was heard, by which another is told to have been heard later than that one was.
    signal: Option<(u64, Instant)>,
    /// How old a finger's word was, in tenths of a millisecond: when the app had it, and when the first picture with it
    /// was handed over. And when Android expected to show that one, where it said so.
    fingers: [Vec<u16>; 3],
    tales: VecDeque<Tale>,
}

impl Count {
    /// A view opened at `now`.
    pub fn new(now: Instant) -> Self {
        Self {
            opened: now,
            first: None,
            since: None,
            pictures: 0,
            boxes: [0; BOXES],
            longest: Duration::ZERO,
            lately: (0, Duration::ZERO),
            moved: (0, Duration::ZERO),
            parts: [Duration::ZERO; 3],
            early: Default::default(),
            returns: 0,
            came: now,
            signal: None,
            fingers: Default::default(),
            tales: [Tale::new(now, "After the opening:")].into(),
        }
    }

    /// It came back into sight at `now`, or into another shape: `after` says which.
    pub fn returned(&mut self, now: Instant, after: &str) {
        self.since = None;
        self.returns += 1;
        self.came = now;
        if self.tales.len() > TOLD {
            // The opening stays, which is the first.
            self.tales.remove(1);
        }
        let name = format!("After {after}, the {}. of all:", self.returns);
        self.tales.push_back(Tale::new(now, &name));
    }

    /// The view's stage said something at `now`.
    #[cfg(target_os = "android")]
    pub fn hears(&mut self, now: Instant, said: &Said) {
        match said {
            Said::Drawn(drawn, more) => {
                let picture = Picture {
                    at: drawn.at,
                    parts: [drawn.waited, drawn.drew, drawn.showed],
                };
                self.shown(now, *more, picture);
            }
            Said::Lays(place, returned, turned) => {
                if *returned {
                    self.returned(now, "a return");
                } else if *turned {
                    self.returned(now, "a turn");
                }
                self.mark(
                    now,
                    &format!(
                        "to be laid at {}, {} by {}",
                        place.top, place.width, place.height
                    ),
                );
            }
            Said::Followed(had, handed, expected) => self.followed(*had, *handed, *expected),
            Said::Signals(words) => self.mark(now, words),
            Said::Laid(true) => self.mark(now, "laid"),
            Said::Laid(false) => self.mark(now, "no window to lay it on"),
            _ => {}
        }
    }

    /// The first picture with a finger's word was handed over: how old that was when the app had it, how old then, and
    /// how old when Android expects to show it.
    pub fn followed(&mut self, had: Duration, handed: Duration, expected: Option<Duration>) {
        for (ages, age) in self
            .fingers
            .iter_mut()
            .zip([Some(had), Some(handed), expected])
        {
            // An hour of it is a megabyte or two; there is no more to be learned from the next.
            if let Some(age) = age.filter(|_| ages.len() < 500_000) {
                ages.push(u16::try_from(age.as_micros() / 100).unwrap_or(u16::MAX));
            }
        }
    }

    /// Something happened that is no picture.
    pub fn mark(&mut self, now: Instant, what: &str) {
        if let Some(tale) = self.tales.back_mut() {
            let after = now.saturating_duration_since(tale.since).as_millis();
            tale.add(now, &format!("\n[{after} ms: {what}] "));
        }
    }

    /// A picture was shown at `now`; `more`, if another was asked for by then.
    pub fn shown(&mut self, now: Instant, more: bool, picture: Picture) {
        self.pictures += 1;
        let begun = now - picture.parts.iter().sum::<Duration>();
        self.tell(now, begun, &picture);
        if self.first.is_none() {
            // The first makes all the GPU's programs: it is said by itself.
            self.first = Some(now - self.opened);
        } else {
            for (longest, part) in self.parts.iter_mut().zip(picture.parts) {
                *longest = part.max(*longest);
            }
        }
        if let Some(since) = self.since {
            let took = now - since;
            if now - self.came < EARLY {
                self.early[usize::from(self.returns > 0)].add(took);
            } else {
                let box_of = |n: u128| usize::try_from(n).map_or(BOXES - 1, |n| n.min(BOXES - 1));
                self.boxes[box_of(took.as_millis())] += 1;
                self.longest = took.max(self.longest);
            }
            for (pictures, time) in [&mut self.lately, &mut self.moved] {
                *pictures += 1;
                *time += took;
            }
        }
        self.since = more.then_some(now);
    }

    /// `17/1/5`: made for a signal 17 ms after the one before, begun 1 ms after that signal and handed over 5 ms
    /// after it.
    fn tell(&mut self, now: Instant, begun: Instant, picture: &Picture) {
        let (signal, heard) = *self.signal.get_or_insert((picture.at, begun));
        let ms = |nanos: i64| (nanos as f64 / 1e6).round() as i64;
        let since = picture.at.wrapping_sub(signal).cast_signed();
        // In nanoseconds since the first of all was heard.
        let after = |then: Instant| match then.checked_duration_since(heard) {
            Some(later) => i64::try_from(later.as_nanos()).unwrap_or(i64::MAX),
            None => -i64::try_from((heard - then).as_nanos()).unwrap_or(i64::MAX),
        };
        let late = |then: Instant| ms(after(then).saturating_sub(since));
        let Some(tale) = self.tales.back_mut() else {
            return;
        };
        let step = tale.signal.replace(picture.at);
        let step = step.map_or(0, |before| {
            ms(picture.at.wrapping_sub(before).cast_signed())
        });
        tale.add(now, &format!("{step}/{}/{} ", late(begun), late(now)));
    }

    /// Nobody sees it for a while.
    pub fn pause(&mut self) {
        self.since = None;
    }

    /// For the bar: how many pictures a second since this was last asked, and the longest wait of all.
    pub fn line(&mut self) -> String {
        let (pictures, took) = std::mem::take(&mut self.lately);
        let early = self.early.iter().map(|early| early.longest);
        let longest = early.fold(self.longest, Duration::max).as_millis();
        match took.as_secs_f64() {
            // It stands still.
            0.0 => format!("standing still, longest {longest} ms"),
            took => format!(
                "{:.0} a second, longest {longest} ms",
                f64::from(pictures) / took
            ),
        }
    }

    /// The time that this part of a hundred of the pictures came within, in milliseconds.
    fn within(&self, percent: u64) -> usize {
        let all: u64 = self.boxes.iter().map(|&n| u64::from(n)).sum();
        let mut so_far = 0;
        let reached = |&n: &u32| {
            so_far += u64::from(n);
            so_far * 100 >= all * percent
        };
        self.boxes.iter().position(reached).unwrap_or(0) + 1
    }

    /// All of it, for whoever reads it afterwards.
    pub fn whole(&self) -> String {
        let mut text = String::new();
        let first = self.first.unwrap_or_default().as_millis();
        let [waited, drew, showed] = self.parts.map(millis);
        let late: u32 = self.boxes[LATE..].iter().sum();
        let _ = write!(text, "{} pictures", self.pictures);
        let (moved, took) = self.moved;
        if moved > 0 {
            let rate = f64::from(moved) / took.as_secs_f64().max(0.001);
            let _ = write!(text, ", {rate:.0} a second while it moved");
        }
        let _ = writeln!(text, ", the first after {first} ms");
        let [opened, returned] = &self.early;
        opened.say(&mut text, "2 s after the opening");
        if self.returns > 0 {
            let after = format!("2 s after a return or a turn, of {}", self.returns);
            returned.say(&mut text, &after);
        }
        let _ = writeln!(
            text,
            "later: half within {} ms, 99 of 100 within {} ms, the longest {:.1} ms, {late} over {LATE} ms",
            self.within(50),
            self.within(99),
            millis(self.longest)
        );
        let _ = writeln!(
            text,
            "the longest: waiting for one to draw on {waited:.1} ms, drawing {drew:.1} ms, handing it over {showed:.1} ms"
        );
        let ages = [
            "a finger's word, its age: with the app",
            "in a picture handed over",
            "when Android expects to show that one, which is no measure",
        ];
        for (what, ages) in ages.iter().zip(&self.fingers) {
            if !ages.is_empty() {
                let mut ages = ages.clone();
                ages.sort_unstable();
                let [half, most] = [2, 100]
                    .map(|of| f64::from(ages[ages.len() - 1 - (ages.len() - 1) / of]) / 10.0);
                let _ = writeln!(
                    text,
                    "{what}: half within {half:.1} ms, 99 of 100 within {most:.1} ({} pictures)",
                    ages.len()
                );
            }
        }
        text
    }

    /// The first two seconds after the opening and after the last returns, picture by picture.
    pub fn tales(&self) -> String {
        let mut text = String::from(
            "Each picture: ms from the signal before to its own / from its signal to its beginning / to its handing over\n",
        );
        for tale in &self.tales {
            let _ = writeln!(text, "{}", tale.text.trim_end());
        }
        text
    }
}

fn millis(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

/// The rates that a display has, from what Android's `Display` says of itself (`DisplayInfo`: `…, fps=120.00001, …`
/// for each of its modes), whole and in order.
pub fn rates(display: &str) -> Vec<u32> {
    let mut rates: Vec<u32> = display
        .split("fps=")
        .skip(1)
        .filter_map(|rest| {
            let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.');
            rest[..end.unwrap_or(rest.len())].parse::<f64>().ok()
        })
        .map(|rate| rate.round() as u32)
        .collect();
    rates.sort_unstable();
    rates.dedup();
    rates
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn picture(at: u64, parts: [u64; 3]) -> Picture {
        Picture {
            at: at * 1_000_000,
            parts: parts.map(ms),
        }
    }

    #[test]
    fn a_view_that_stands_still_has_no_slow_picture() {
        let start = Instant::now();
        let mut count = Count::new(start);
        count.shown(start + ms(300), true, picture(8, [1, 290, 1]));
        for n in 1..=180 {
            let at = 300 + 16 * n;
            count.shown(start + ms(at), n < 180, picture(at - 6, [2, 3, 1]));
        }
        assert_eq!(count.line(), "62 a second, longest 16 ms");
        // A minute of nothing, then one picture more.
        count.shown(start + ms(60_000), false, picture(59_994, [2, 3, 1]));
        assert_eq!(count.line(), "standing still, longest 16 ms");
        assert_eq!(
            count.whole(),
            "182 pictures, 62 a second while it moved, the first after 300 ms\n\
             2 s after the opening: 106 pictures, the longest 16.0 ms, 0 over 20 ms\n\
             later: half within 17 ms, 99 of 100 within 17 ms, the longest 16.0 ms, 0 over 20 ms\n\
             the longest: waiting for one to draw on 2.0 ms, drawing 3.0 ms, handing it over 1.0 ms\n"
        );
    }

    #[test]
    fn how_old_a_finger_is_in_a_picture_is_told() {
        let mut count = Count::new(Instant::now());
        assert!(!count.whole().contains("a finger"));
        for n in 1..=100 {
            count.followed(ms(2), ms(n), (n > 90).then(|| ms(n + 20)));
        }
        assert!(count.whole().ends_with(
            "a finger's word, its age: with the app: half within 2.0 ms, 99 of 100 within 2.0 (100 pictures)\n\
             in a picture handed over: half within 51.0 ms, 99 of 100 within 100.0 (100 pictures)\n\
             when Android expects to show that one, which is no measure: half within 116.0 ms, 99 of 100 within 120.0 (10 pictures)\n"
        ));
    }

    #[test]
    fn a_picture_that_is_late_is_told() {
        let start = Instant::now();
        let mut count = Count::new(start - ms(5000));
        for at in [0, 8, 16, 24, 74, 82] {
            count.shown(start + ms(at), true, Picture::default());
        }
        assert_eq!(count.line(), "61 a second, longest 50 ms");
        assert!(
            count
                .whole()
                .contains("99 of 100 within 51 ms, the longest 50.0 ms, 1 over 20 ms")
        );
    }

    #[test]
    fn a_return_is_told_picture_by_picture() {
        let start = Instant::now();
        let mut count = Count::new(start);
        count.mark(start + ms(20), "it has a device");
        // The first signal is at 100 and is heard at 101.
        count.shown(start + ms(110), true, picture(100, [0, 9, 0]));
        count.shown(start + ms(121), true, picture(117, [0, 3, 0]));
        count.shown(start + ms(9000), true, picture(8996, [0, 3, 0]));
        count.returned(start + ms(20_000), "a return");
        // Handed over late, though its signal came in time.
        count.shown(start + ms(20_050), true, picture(20_010, [10, 5, 1]));
        count.shown(start + ms(20_054), true, picture(20_027, [0, 3, 0]));
        assert_eq!(
            count.tales(),
            "Each picture: ms from the signal before to its own / from its signal to its beginning / to its handing over\n\
             After the opening:\n\n\
             [20 ms: it has a device] 0/0/9 17/0/3\n\
             After a return, the 1. of all:\n\
             0/23/39 17/23/26\n"
        );
        assert!(count.whole().contains(
            "2 s after a return or a turn, of 1: 1 pictures, the longest 4.0 ms, 0 over 20 ms"
        ));
        for n in 2..9 {
            count.returned(start + ms(n * 20_000), "a turn");
        }
        let tales = count.tales();
        assert!(tales.contains("After the opening:") && tales.contains("the 8. of all"));
        assert!(!tales.contains("the 6. of all"), "{tales}");
    }

    #[test]
    fn a_displays_rates_are_read() {
        let said = "Display id 0: DisplayInfo{\"Built-in\", modes [{id=1, width=1080, height=2424, fps=60.0, \
                    alternativeRefreshRates=[]}, {id=2, width=1080, height=2424, fps=120.00001, \
                    alternativeRefreshRates=[60.0]}, {id=3, width=720, height=1616, fps=60.0}], hdr";
        assert_eq!(rates(said), [60, 120]);
        assert!(rates("nothing").is_empty());
    }
}
