//! What the button sounds like: a bar of wood that is struck.

use std::f32::consts::TAU;

/// Samples a second, of what is played and what is recorded.
pub const RATE: u32 = 48_000;

/// Five notes that sound well after one another, in hertz.
const NOTES: [f32; 5] = [523.25, 587.33, 659.26, 783.99, 880.0];

/// The sound of the `n`th press: nine tenths of a second, from its first sample on.
#[must_use]
pub fn bell(n: u32) -> Vec<f32> {
    let note = NOTES[n as usize % NOTES.len()];
    let long = RATE * 9 / 10;
    (1..=long)
        .map(|sample| {
            let at = sample as f32 / RATE as f32;
            let wave =
                |times: f32, fades: f32| (TAU * note * times * at).sin() * (-fades * at).exp();
            let ends = ((long - sample) as f32 / 480.0).min(1.0);
            (wave(1.0, 6.0) + 0.35 * wave(4.0, 18.0)) * 0.4 * ends
        })
        .collect()
}

/// What was recorded, as loud as may be: a voice is recorded softly. Nothing is made louder than eight times, so that
/// silence stays silent.
pub fn louden(samples: &mut [f32]) {
    let loud = samples.iter().fold(0f32, |loud, one| loud.max(one.abs()));
    let by = (0.8 / loud.max(0.1)).clamp(1.0, 8.0);
    samples.iter_mut().for_each(|one| *one *= by);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bell_begins_at_once_ends_in_silence_and_is_never_cut() {
        for n in 0..6 {
            let bell = bell(n);
            assert!(bell[0] != 0.0 && bell[bell.len() - 1] == 0.0);
            assert!(bell.iter().all(|one| one.abs() < 0.6));
        }
    }

    #[test]
    fn what_is_soft_is_made_louder_and_never_too_loud() {
        for loud in [0.0, 0.01, 0.2, 0.8, 1.0] {
            let mut some = [0.0, loud, -loud];
            louden(&mut some);
            assert!(some[1] >= loud && some[1] <= loud.max(0.81));
        }
    }
}
