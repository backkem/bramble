//! The laws of values that move, over many made-up journeys.

use std::time::Duration;

use motion::{Cycle, Ease, Motion, Moving, Progress, Spring};

/// Made-up numbers in 0..1, the same on every run (a linear congruential generator).
struct Made(u64);

impl Made {
    fn unit(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }

    fn time(&mut self, most_ms: f64) -> Duration {
        Duration::from_nanos((self.between(0.0, most_ms) * 1e6) as u64)
    }

    fn motion(&mut self) -> Motion {
        match (self.unit() * 8.0) as u32 {
            0 => Motion::Still,
            1 | 2 => Motion::Ease(Ease::new(self.time(600.0))),
            3 => Motion::Spring(Spring::new(self.time(800.0), 0.0)),
            _ => Motion::Spring(Spring::new(self.time(800.0), self.between(0.0, 0.9) as f32)),
        }
    }

    /// A value already under way, sent out twice.
    fn under_way(&mut self) -> Moving<f64> {
        let mut value = Moving::at(self.between(-2.0, 2.0));
        value.go(self.between(-2.0, 2.0), self.motion());
        let _ = value.step(self.time(200.0));
        value.go(self.between(-2.0, 2.0), self.motion());
        value
    }
}

#[test]
fn two_steps_are_one_step_to_the_last_bit() {
    let mut made = Made(1);
    for _ in 0..20_000 {
        let mut twice = made.under_way();
        let mut once = twice;
        let (a, b) = (made.time(300.0), made.time(300.0));
        let _ = twice.step(a);
        let _ = twice.step(b);
        let _ = once.step(a + b);
        assert_eq!(twice, once);
    }
}

#[test]
fn many_frames_are_one_wait() {
    let mut made = Made(2);
    for _ in 0..500 {
        let mut frames = made.under_way();
        let mut wait = frames;
        let mut all = Duration::ZERO;
        for _ in 0..40 {
            let frame = made.time(20.0);
            all += frame;
            let _ = frames.step(frame);
        }
        let _ = wait.step(all);
        assert_eq!(frames, wait);
    }
}

#[test]
fn sent_elsewhere_it_goes_on_from_where_it_is_and_as_fast() {
    let mut made = Made(3);
    let mut interrupted = 0;
    for _ in 0..20_000 {
        let mut value = Moving::at(made.between(-2.0, 2.0));
        value.go(made.between(-2.0, 2.0), made.motion());
        let _ = value.step(made.time(200.0));
        let (at, fast) = (value.value(), value.velocity());
        let next = made.motion();
        value.go(made.between(-2.0, 2.0), next);
        if value.progress() == Progress::Rest {
            continue; // Still, no time at all, or there already.
        }
        interrupted += 1;
        assert!((value.value() - at).abs() < 1e-12, "no jump");
        assert!((value.velocity() - fast).abs() < 1e-9, "no jolt");
    }
    assert!(interrupted > 10_000, "{interrupted} journeys interrupted");
}

#[test]
fn the_velocity_is_the_slope_of_the_value() {
    let mut made = Made(4);
    let h = Duration::from_nanos(1_000);
    for _ in 0..20_000 {
        let motion = match made.motion() {
            // Slow enough that a microsecond is a small part of it.
            Motion::Spring(_) => Motion::Spring(Spring::new(
                Duration::from_millis(100) + made.time(700.0),
                made.between(0.0, 0.9) as f32,
            )),
            _ => Motion::Ease(Ease::new(Duration::from_millis(100) + made.time(700.0))),
        };
        let mut a = Moving::at(made.between(-2.0, 2.0));
        a.go(made.between(-2.0, 2.0), motion);
        let _ = a.step(made.time(80.0));
        let mut b = a;
        if a.progress() == Progress::Rest || b.step(h) == Progress::Rest {
            continue;
        }
        let slope = (b.value() - a.value()) / h.as_secs_f64();
        let mean = (a.velocity() + b.velocity()) / 2.0;
        assert!(
            (slope - mean).abs() < 1e-3 * (1.0 + mean.abs()),
            "{motion:?}: {slope} {mean}"
        );
    }
}

#[test]
fn it_arrives_and_stays() {
    let mut made = Made(5);
    for _ in 0..2_000 {
        let mut value = made.under_way();
        let mut frames = 0;
        while value.step(Duration::from_millis(16)) == Progress::Moving {
            frames += 1;
            assert!(frames < 2_000, "{value:?} never arrives");
        }
        assert_eq!((value.value(), value.velocity()), (value.target(), 0.0));
        let there = value;
        assert_eq!(value.step(Duration::from_secs(3)), Progress::Rest);
        assert_eq!(value, there);
    }
}

#[test]
fn arriving_is_not_seen() {
    // The frame before it is called there, it is there to about a thousandth.
    let mut made = Made(6);
    for _ in 0..2_000 {
        let mut value = Moving::at(0.0);
        value.go(
            1.0,
            Motion::Spring(Spring::new(
                Duration::from_millis(100) + made.time(700.0),
                made.between(0.0, 0.9) as f32,
            )),
        );
        let mut last = value.value();
        while value.step(Duration::from_micros(500)) == Progress::Moving {
            last = value.value();
        }
        assert!((last - 1.0).abs() < 0.002, "{last}");
    }
}

#[test]
fn an_ease_never_passes_its_target_and_a_spring_does() {
    let passes = |motion| {
        let mut value = Moving::at(0.0);
        value.go(1.0, motion);
        let mut most = 0.0_f64;
        while value.step(Duration::from_millis(1)) == Progress::Moving {
            most = most.max(value.value());
        }
        most
    };
    let time = Duration::from_millis(300);
    assert!(passes(Motion::Ease(Ease::new(time))) <= 1.0);
    assert!(passes(Motion::Spring(Spring::new(time, 0.0))) <= 1.0);
    assert!(passes(Motion::Spring(Spring::new(time, 0.3))) > 1.02);
}

#[test]
fn still_is_there_at_once() {
    let mut value = Moving::at(0.0);
    value.go(
        1.0,
        Motion::Spring(Spring::new(Duration::from_millis(300), 0.2)),
    );
    let _ = value.step(Duration::from_millis(50));
    value.go(-1.0, Motion::Still);
    assert_eq!((value.value(), value.velocity()), (-1.0, 0.0));
    assert_eq!(value.progress(), Progress::Rest);
}

#[test]
fn several_numbers_move_each_as_one_would() {
    let spring = Motion::Spring(Spring::new(Duration::from_millis(400), 0.25));
    let mut both = Moving::at([0.0_f32, 1.0]);
    both.go([1.0, -1.0], spring);
    let mut one = Moving::at(0.0_f64);
    one.go(1.0, spring);
    for _ in 0..10 {
        let _ = both.step(Duration::from_millis(16));
        let _ = one.step(Duration::from_millis(16));
        assert!((f64::from(both.value()[0]) - one.value()).abs() < 1e-6);
        assert!((f64::from(both.value()[1]) - (1.0 - 2.0 * one.value())).abs() < 1e-6);
    }
}

#[test]
fn nonsense_does_no_harm() {
    for bounce in [f32::NAN, -1.0, 7.0, f32::INFINITY] {
        let mut value = Moving::at(0.0);
        value.go(
            1.0,
            Motion::Spring(Spring::new(Duration::from_millis(300), bounce)),
        );
        let _ = value.step(Duration::MAX);
        let _ = value.step(Duration::MAX);
        assert_eq!(value.value(), 1.0);
    }
    for motion in [
        Motion::Spring(Spring::new(Duration::ZERO, 0.5)),
        Motion::Ease(Ease::new(Duration::ZERO)),
    ] {
        let mut value = Moving::at(0.0);
        value.go(1.0, motion);
        assert_eq!(value.progress(), Progress::Rest);
    }
}

#[test]
fn a_cycle_turns() {
    let mut made = Made(7);
    for _ in 0..5_000 {
        let period = Duration::from_millis(1) + made.time(3_000.0);
        let mut twice = Cycle::new(period);
        let mut once = twice;
        let (a, b) = (made.time(9_000.0), made.time(9_000.0));
        twice.step(a);
        twice.step(b);
        once.step(a + b);
        assert_eq!(twice, once);
        let offset = made.between(-3.0, 3.0);
        assert!((0.0..1.0).contains(&twice.phase(offset)));
        let mut turned = twice;
        turned.step(period);
        assert_eq!(turned, twice, "a whole turn is none");
    }
    let mut quarter = Cycle::new(Duration::from_secs(1));
    quarter.step(Duration::from_millis(250));
    assert_eq!(
        (quarter.phase(0.0), quarter.phase(0.5), quarter.phase(0.75)),
        (0.25, 0.75, 0.0)
    );
    let mut none = Cycle::new(Duration::ZERO);
    none.step(Duration::from_secs(1));
    assert_eq!(none.phase(0.25), 0.25);
}
