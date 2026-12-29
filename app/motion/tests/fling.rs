//! A fling is Android's, and how fast a finger was too.

use std::time::Duration;

use motion::{Fling, Progress, Track};

/// `OverScroller.SplineOverScroller` as AOSP has it: its table of a hundred places, its `float`s,
/// its whole milliseconds. In pixels of a display of `density`. A rewriting in Rust, for this test, of
/// that part of `core/java/android/widget/OverScroller.java` in `frameworks/base` (Copyright 2010 The
/// Android Open Source Project; Apache License, Version 2.0).
struct OverScroller {
    position: [f32; 101],
    physical: f32,
}

const RATE: f64 = 2.358_201_815_880_045;
const FRICTION: f32 = 0.015;

impl OverScroller {
    fn new(density: f32) -> Self {
        let mut position = [1.0; 101];
        let mut x_min = 0.0_f32;
        for (i, place) in position.iter_mut().enumerate().take(100) {
            let alpha = i as f32 / 100.0;
            let mut x_max = 1.0_f32;
            let (mut x, mut coef);
            loop {
                x = x_min + (x_max - x_min) / 2.0;
                coef = 3.0 * x * (1.0 - x);
                let tx = coef * ((1.0 - x) * 0.175 + x * 0.35) + x * x * x;
                if (tx - alpha).abs() < 1e-5 {
                    break;
                }
                if tx > alpha { x_max = x } else { x_min = x }
            }
            *place = coef * ((1.0 - x) * 0.5 + x) + x * x * x;
        }
        OverScroller {
            position,
            physical: 9.80665 * 39.37 * (density * 160.0) * 0.84,
        }
    }

    fn deceleration(&self, velocity: i32) -> f64 {
        (0.35 * f64::from(velocity.abs()) / f64::from(FRICTION * self.physical)).ln()
    }

    fn distance(&self, velocity: i32) -> f64 {
        let l = self.deceleration(velocity);
        f64::from(FRICTION * self.physical) * (RATE / (RATE - 1.0) * l).exp()
    }

    fn duration(&self, velocity: i32) -> i32 {
        (1000.0 * (self.deceleration(velocity) / (RATE - 1.0)).exp()) as i32
    }

    fn at(&self, velocity: i32, ms: i32) -> f64 {
        let t = ms as f32 / self.duration(velocity) as f32;
        let index = (100.0 * t) as usize;
        let part = if index < 100 {
            let (low, high) = (self.position[index], self.position[index + 1]);
            low + (t - index as f32 / 100.0) * (high - low) * 100.0
        } else {
            1.0
        };
        f64::from(part) * self.distance(velocity)
    }
}

#[test]
fn it_goes_as_android_s_goes() {
    let density = 2.625;
    let android = OverScroller::new(density);
    for speed in [50, 120, 400, 1000, 2400, 5000, 8000] {
        let fling = Fling::new(f64::from(speed));
        let pixels = (f64::from(speed) * f64::from(density)).round() as i32;
        let lasts = android.duration(pixels);
        assert!(
            (fling.lasts().as_millis() as i32 - lasts).abs() <= 2,
            "{speed}"
        );
        for ms in (0..lasts).step_by(7) {
            let mut fling = fling;
            let _ = fling.step(Duration::from_millis(ms as u64));
            let ours = fling.gone() * f64::from(density);
            let theirs = android.at(pixels, ms);
            // Android goes straight between its hundred places: a thousandth of a long way.
            let near = 1.0 + theirs * 1.5e-3;
            assert!(
                (ours - theirs).abs() < near,
                "{speed} at {ms}: {ours} {theirs}"
            );
        }
    }
    // By hand: a quick flick goes most of two screens.
    let quick = Fling::new(3000.0);
    assert_eq!(quick.lasts().as_millis(), 1246);
    assert!((quick.way() - 1309.0).abs() < 1.0, "{}", quick.way());
}

#[test]
fn it_sets_out_as_fast_as_the_finger_and_only_slows() {
    for speed in [-8000.0, -900.0, 60.0, 777.0, 4321.0] {
        let mut fling = Fling::new(speed);
        let frame = Duration::from_micros(500);
        let (mut last, mut slower) = (0.0, f64::INFINITY);
        while fling.step(frame) == Progress::Moving {
            let now = (fling.gone() - last) / frame.as_secs_f64() * speed.signum();
            if last == 0.0 {
                assert!((now / speed.abs() - 1.0).abs() < 0.02, "{speed}: {now}");
            }
            assert!(now > 0.0 && now <= slower + 1e-3, "{speed}: {now} {slower}");
            (last, slower) = (fling.gone(), now);
        }
        assert!((fling.gone() - fling.way()).abs() <= 0.2);
        let _ = fling.step(Duration::MAX);
        assert_eq!(fling.gone(), fling.way());
    }
}

#[test]
fn two_steps_of_a_fling_are_one() {
    for i in 0..500_u32 {
        let mut twice = Fling::new(f64::from(i) * 17.0 - 4000.0);
        let mut once = twice;
        let (a, b) = (
            Duration::from_micros(u64::from(i) * 611),
            Duration::from_micros(8333),
        );
        let _ = (twice.step(a), twice.step(b), once.step(a + b));
        assert_eq!(
            (twice, twice.gone().to_bits()),
            (once, once.gone().to_bits())
        );
    }
}

#[test]
fn slow_fast_and_nonsense() {
    for nothing in [0.0, 49.9, -49.9, f64::NAN] {
        let fling = Fling::new(nothing);
        assert_eq!((fling.way(), fling.progress()), (0.0, Progress::Rest));
    }
    assert_eq!(Fling::new(1e9), Fling::new(Fling::MOST));
    assert_eq!(Fling::new(f64::NEG_INFINITY), Fling::new(-Fling::MOST));
}

fn ms(ms: f64) -> Duration {
    Duration::from_secs_f64(ms / 1000.0)
}

#[test]
fn a_finger_that_slows_is_as_fast_as_it_is_at_last() {
    // 240 places a second, 3000 a second at first and slower by 10,000 for each second.
    let at = |t: f64| 3000.0 * t - 5000.0 * t * t;
    let mut track = Track::new();
    for i in 0..60 {
        let t = f64::from(i) / 240.0;
        track.add(ms(500.0 + t * 1000.0), at(t));
    }
    let last = 59.0 / 240.0;
    let speed = track.speed(ms(510.0 + last * 1000.0));
    assert!((speed - (3000.0 - 10_000.0 * last)).abs() < 1.0, "{speed}");
}

#[test]
fn few_places_are_enough_and_none_are_nothing() {
    let mut track = Track::new();
    assert_eq!(track.speed(ms(0.0)), 0.0);
    track.add(ms(10.0), 100.0);
    assert_eq!(track.speed(ms(12.0)), 0.0);
    track.add(ms(10.0), 130.0);
    assert_eq!(track.speed(ms(12.0)), 0.0, "all at one time");
    let mut track = Track::new();
    track.add(ms(10.0), 100.0);
    track.add(ms(20.0), 90.0);
    assert!((track.speed(ms(22.0)) + 1000.0).abs() < 1e-6);
    track.add(ms(20.0), 90.0);
    assert!((track.speed(ms(22.0)) + 1000.0).abs() < 1e-3, "two times");
}

#[test]
fn a_finger_that_stopped_puts_it_down() {
    let mut track = Track::new();
    for i in 0..10 {
        track.add(ms(f64::from(i) * 8.0), f64::from(i) * 20.0);
    }
    assert!(track.speed(ms(100.0)) > 2000.0);
    assert_eq!(track.speed(ms(120.0)), 0.0, "still for 48 ms");
    // What was before a rest says nothing of what comes after.
    track.add(ms(200.0), 180.0);
    track.add(ms(210.0), 175.0);
    assert!((track.speed(ms(211.0)) + 500.0).abs() < 1e-6);
}
