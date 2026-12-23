//! The wait for a deadline by the wall clock (decision 0088): how long a host waits on its
//! monotonic clock before it reads the wall again, and a machine that sleeps through a deadline.

use bramble_meeting::{Millis, WALL_SLICE, wait_for};

/// A host's loop as the component runs it, on a machine whose monotonic clock stops for a sleep
/// of `asleep` ms that begins `after` ms into the wait: the monotonic ms it waited once the wall
/// read `deadline` or later, and the wall then.
fn sleep_through(
    start: Millis,
    deadline: Millis,
    after: Millis,
    asleep: Millis,
) -> (Millis, Millis) {
    let (mut mono, mut wall) = (0, start);
    let mut slept = false;
    while let Some(ms) = wait_for(deadline, wall) {
        // The sleep begins inside this slice: the wall runs on through it, the monotonic clock not.
        if !slept && mono + ms > after {
            slept = true;
            wall += asleep;
        }
        mono += ms;
        wall += ms;
    }
    (mono, wall)
}

proptest::proptest! {
    /// Law: nothing to wait once the deadline has come; else no longer than the deadline is away,
    /// and never longer than a slice.
    #[test]
    fn a_wait_is_at_most_a_slice_and_never_past_the_deadline(deadline: u64, now: u64) {
        match wait_for(deadline, now) {
            None => proptest::prop_assert!(now >= deadline),
            Some(ms) => {
                proptest::prop_assert!(now < deadline);
                proptest::prop_assert!(ms > 0 && ms <= WALL_SLICE && ms <= deadline - now);
            }
        }
    }

    /// Law: a machine that sleeps through a deadline sees it at most a slice of waking time after
    /// it wakes, and never before it.
    #[test]
    fn a_deadline_passed_in_a_sleep_is_seen_within_a_slice_of_the_wake(
        start in 0u64..1 << 40,
        away in 1u64..10_000_000,
        after in 0u64..10_000_000,
        asleep in 0u64..100_000_000,
    ) {
        let deadline = start + away;
        let (mono, wall) = sleep_through(start, deadline, after, asleep);
        proptest::prop_assert!(wall >= deadline);
        // The waking time at which the wall reached the deadline: before the sleep if it came
        // first; else at the wake, or what was left of it after the wake.
        let due = if after >= away { away } else { after + (away - after).saturating_sub(asleep) };
        proptest::prop_assert!(mono >= due, "mono {mono}, due {due}");
        proptest::prop_assert!(mono <= due + WALL_SLICE, "mono {mono}, due {due}");
    }
}

/// The capability's hour (decision 0087's list): a meeting minted at the start waits for its end,
/// the machine sleeps two hours a minute in, and the end is seen 5 s at most after the wake, not an
/// hour of waking time later as one monotonic wait of the hour would.
#[test]
fn the_capabilitys_hour_ends_within_a_slice_of_a_wake() {
    let start = 1_798_000_000_000;
    let (mono, wall) = sleep_through(start, start + 3_600_000, 60_000, 7_200_000);
    assert!(mono <= 60_000 + WALL_SLICE, "{mono} ms awake");
    assert!(wall >= start + 3_600_000);
}
