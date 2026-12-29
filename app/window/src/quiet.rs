//! A speaker and a microphone that are made up, for a screen that nobody sits before: what is played is counted and
//! nobody hears it, what is heard is a tone. No device of this machine is opened.

use crate::wav::wav;
use bramble_screen_host::{Audio, Ear, Mouth, NoMicrophone, NoSpeaker};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// What was played.
#[derive(Debug, Default)]
pub(crate) struct Room(Mutex<Played>);

/// So much of it is kept, the latest.
const MOST: usize = 10 * 60;

/// What was played since it was asked last.
#[derive(Debug, Default)]
pub(crate) struct Played {
    /// How long there was a sound.
    pub(crate) sounded: Duration,
    /// Its loudest sample.
    pub(crate) loudest: f32,
    /// Every sample while a speaker was open, silence too, and how many a second of how many channels.
    samples: VecDeque<i16>,
    form: (u32, u8),
    /// Some of it is not in the samples any more.
    pub(crate) cut: bool,
}

impl Played {
    /// How long all of it is that is kept.
    pub(crate) fn long(&self) -> Duration {
        let (rate, channels) = self.form;
        let second = (rate * u32::from(channels)).max(1);
        Duration::from_secs_f64(self.samples.len() as f64 / f64::from(second))
    }

    /// It as a WAV file; none if no speaker was open.
    pub(crate) fn wav(&self) -> Option<Vec<u8>> {
        let (rate, channels) = self.form;
        let samples = self.samples.iter().copied();
        (!self.samples.is_empty()).then(|| wav(rate, channels, samples))
    }
}

impl Room {
    /// What was played since this was asked last.
    pub(crate) fn played(&self) -> Played {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn plays(&self, form: (u32, u8), samples: &[f32]) {
        let loud = samples.iter().fold(0.0f32, |most, one| most.max(one.abs()));
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if loud > 0.0 {
            all.sounded += TURN;
            all.loudest = all.loudest.max(loud);
        }
        // A file is of one form.
        if all.form != form {
            all.cut |= !all.samples.is_empty();
            all.samples.clear();
            all.form = form;
        }
        let most = form.0 as usize * usize::from(form.1) * MOST;
        let over = (all.samples.len() + samples.len()).saturating_sub(most);
        if over > 0 {
            all.cut = true;
            all.samples.drain(..over);
        }
        let whole = |one: &f32| (one.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        all.samples.extend(samples.iter().map(whole));
    }
}

/// The made-up devices.
pub(crate) struct Quiet(pub(crate) Arc<Room>);

const TURN: Duration = Duration::from_millis(10);

/// A device that is open: a thread that has its turn a hundred times a second until this is dropped.
struct Turns(Arc<AtomicBool>);

impl Turns {
    fn of(mut turn: impl FnMut() + Send + 'static) -> Box<dyn Send> {
        let on = Arc::new(AtomicBool::new(true));
        let goes = Arc::clone(&on);
        thread::spawn(move || {
            let mut next = Instant::now();
            while goes.load(Ordering::Acquire) {
                turn();
                next += TURN;
                thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        });
        Box::new(Self(on))
    }
}

impl Drop for Turns {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Audio for Quiet {
    fn speaker(
        &self,
        rate: u32,
        channels: u8,
        mut mouth: Mouth,
    ) -> Result<Box<dyn Send>, NoSpeaker> {
        let room = Arc::clone(&self.0);
        let mut samples = vec![0.0; (rate / 100) as usize * usize::from(channels)];
        Ok(Turns::of(move || {
            mouth.fill(&mut samples);
            room.plays((rate, channels), &samples);
        }))
    }

    fn microphone(&self, rate: u32, _: bool, mut ear: Ear) -> Result<Box<dyn Send>, NoMicrophone> {
        let mut at = 0u32;
        Ok(Turns::of(move || {
            // 440 times a second up and down.
            let sample = |n: u32| {
                let turns = f64::from(at.wrapping_add(n)) * 440.0 / f64::from(rate);
                (turns.fract() * std::f64::consts::TAU).sin() as f32 / 2.0
            };
            let some: Vec<f32> = (0..rate / 100).map(sample).collect();
            at = at.wrapping_add(rate / 100);
            ear.hear(&some);
        }))
    }
}
