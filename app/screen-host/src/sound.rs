//! What is heard from a view and what it hears, between its own thread and the one a system gives for sound
//! (decision 0112). Neither waits for the other: what lies between is a ring of samples, and one that is empty is a
//! gap, one that is full loses its oldest.

use crate::senses::Opened;
pub use crate::senses::microphone::Trouble as NoMicrophone;
pub use crate::senses::speaker::Trouble as NoSpeaker;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering, fence};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::Waker;

/// What this machine plays and hears by: the caller's, who knows its system ([`crate::Host::with_audio`]).
///
/// Both calls come on a thread of their own and may take their time. What they answer with is dropped when the one or
/// the other is to be closed: from then on nothing is played or heard. A caller that loses the device for good, with no
/// other to go on with, drops the [`Mouth`] or the [`Ear`] by itself.
pub trait Audio: Send + Sync + 'static {
    /// Opens the speaker: `rate` samples a second for each of `channels`, turn about. Whenever it wants some more, on
    /// whatever thread, it has `mouth` fill them.
    ///
    /// # Errors
    /// There is none.
    fn speaker(&self, rate: u32, channels: u8, mouth: Mouth) -> Result<Box<dyn Send>, NoSpeaker>;

    /// Opens the microphone, one channel, and hands what it hears to `ear`. The person is asked here, by the system's
    /// own question, if they were not before. `voice`: with the echo, the noise and unequal loudness taken out.
    ///
    /// # Errors
    /// There is none, or it cannot be had, or the person does not let it.
    fn microphone(&self, rate: u32, voice: bool, ear: Ear) -> Result<Box<dyn Send>, NoMicrophone>;
}

/// Samples between two threads: one puts in, the other takes out, and neither locks or allocates.
struct Ring {
    all: Box<[AtomicU32]>,
    /// How many were ever put in; and how many will have been once what is being put in now is there.
    put: AtomicU64,
    begins: AtomicU64,
    taken: AtomicU64,
}

impl Ring {
    fn new(most: usize) -> Self {
        Self {
            all: (0..most.max(1)).map(|_| AtomicU32::new(0)).collect(),
            put: AtomicU64::new(0),
            begins: AtomicU64::new(0),
            taken: AtomicU64::new(0),
        }
    }

    fn most(&self) -> u64 {
        self.all.len() as u64
    }

    fn at(&self, count: u64) -> &AtomicU32 {
        &self.all[(count % self.most()) as usize]
    }

    /// Puts these in, over the oldest if there is no room for them.
    fn put(&self, samples: &[f32]) {
        let put = self.put.load(Ordering::Relaxed);
        let end = put + samples.len() as u64;
        self.begins.store(end, Ordering::Relaxed);
        fence(Ordering::Release);
        for (count, sample) in (put..end).zip(samples) {
            let sample = if sample.is_nan() { 0.0 } else { *sample };
            let sample = sample.clamp(-1.0, 1.0);
            self.at(count).store(sample.to_bits(), Ordering::Relaxed);
        }
        self.put.store(end, Ordering::Release);
    }

    fn holds(&self) -> u64 {
        let taken = self.taken.load(Ordering::Acquire);
        self.put.load(Ordering::Acquire).saturating_sub(taken)
    }

    /// One of those that [`Ring::holds`] says are there. Only for a ring that is never given more than it has room for.
    fn take(&self) -> f32 {
        let taken = self.taken.load(Ordering::Relaxed);
        let sample = f32::from_bits(self.at(taken).load(Ordering::Relaxed));
        self.taken.store(taken + 1, Ordering::Release);
        sample
    }

    /// At most so many, the oldest first, and how many before them are lost.
    fn take_some(&self, most: usize) -> (Vec<f32>, u64) {
        let from = self.taken.load(Ordering::Relaxed);
        let put = self.put.load(Ordering::Acquire);
        let start = from.max(put.saturating_sub(self.most()));
        let end = put.min(start + most as u64);
        let mut some: Vec<f32> = (start..end)
            .map(|count| f32::from_bits(self.at(count).load(Ordering::Relaxed)))
            .collect();
        // What was written over in the meantime is lost too.
        fence(Ordering::Acquire);
        let begins = self.begins.load(Ordering::Relaxed);
        let whole = begins.saturating_sub(self.most()).clamp(start, end);
        some.drain(..(whole - start) as usize);
        self.taken.store(end, Ordering::Release);
        (some, whole - from)
    }
}

/// One sound that a view plays, from its first sample to its last.
pub(crate) struct Tune {
    pub(crate) rate: u32,
    pub(crate) channels: u8,
    ring: Ring,
    /// The view has no more of it.
    ended: AtomicBool,
    /// Another took its place, or it was given up.
    aborted: AtomicBool,
    /// The last of it was played.
    over: AtomicBool,
    /// Who waits for room in the ring.
    waits: Mutex<Option<Waker>>,
}

impl Tune {
    /// A ring of a twentieth of a second.
    fn new(rate: u32, channels: u8) -> Self {
        Self {
            rate,
            channels,
            ring: Ring::new((rate / 20) as usize * usize::from(channels)),
            ended: AtomicBool::new(false),
            aborted: AtomicBool::new(false),
            over: AtomicBool::new(false),
            waits: Mutex::new(None),
        }
    }

    pub(crate) fn room(&self) -> usize {
        self.ring.most().saturating_sub(self.ring.holds()) as usize
    }

    /// No more than there is room for.
    pub(crate) fn put(&self, samples: &[f32]) {
        self.ring.put(samples);
    }

    pub(crate) fn end(&self) {
        self.ended.store(true, Ordering::Release);
    }

    pub(crate) fn abort(&self) {
        self.aborted.store(true, Ordering::Release);
        self.go_on();
    }

    pub(crate) fn is_aborted(&self) -> bool {
        self.aborted.load(Ordering::Acquire)
    }

    pub(crate) fn is_over(&self) -> bool {
        self.over.load(Ordering::Acquire)
    }

    pub(crate) fn wait(&self, waker: &Waker) {
        *self.waits.lock().unwrap_or_else(PoisonError::into_inner) = Some(waker.clone());
    }

    /// Whoever waits for room looks again.
    pub(crate) fn go_on(&self) {
        let mut waits = self.waits.lock().unwrap_or_else(PoisonError::into_inner);
        let waker = waits.take();
        drop(waits);
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

struct Playing {
    tune: Arc<Tune>,
    /// It holds back until the ring is half full or so many moments have gone by: at the start, and after a gap.
    waits: u32,
    begun: bool,
}

/// What a view plays now, whatever it is played by.
#[derive(Default)]
pub(crate) struct Player {
    silent: AtomicBool,
    playing: Mutex<Option<Playing>>,
}

impl Player {
    /// Another sound from now on; the one before ends here.
    pub(crate) fn begin(&self, rate: u32, channels: u8) -> Arc<Tune> {
        let tune = Arc::new(Tune::new(rate, channels));
        let next = Playing {
            tune: tune.clone(),
            waits: rate / 40,
            begun: false,
        };
        let mut playing = self.playing.lock().unwrap_or_else(PoisonError::into_inner);
        let last = playing.replace(next);
        drop(playing);
        if let Some(last) = last.filter(|last| !last.tune.is_over()) {
            last.tune.abort();
        }
        tune
    }

    /// Whether a sound is not at its end.
    pub(crate) fn plays(&self) -> bool {
        let playing = self.playing.lock().unwrap_or_else(PoisonError::into_inner);
        let tune = playing.as_ref().map(|playing| &playing.tune);
        tune.is_some_and(|tune| !tune.is_over() && !tune.is_aborted())
    }

    pub(crate) fn hush(&self, silent: bool) {
        self.silent.store(silent, Ordering::Release);
    }
}

/// Where the sound of a view comes from.
pub struct Mouth {
    player: Arc<Player>,
    rate: u32,
    channels: u8,
    /// The last sound, and what is still taken from it where one that does not join on follows: no crackle.
    last: [f32; 2],
    step: [f32; 2],
    /// Which one sounded last, while it still does.
    sounding: Option<usize>,
    _opened: Opened,
}

impl Mouth {
    pub(crate) fn new(player: Arc<Player>, rate: u32, channels: u8, opened: Opened) -> Self {
        Self {
            player,
            rate,
            channels,
            last: [0.0; 2],
            step: [0.0; 2],
            sounding: None,
            _opened: opened,
        }
    }

    /// Fills all of `out` with what is to be played next: whole frames of as many samples as the speaker was opened
    /// with channels. Never waits; what the view has not brought in time is silence.
    pub fn fill(&mut self, out: &mut [f32]) {
        // Held by another only for the moment in which one sound takes the place of another.
        let mut playing = self.player.playing.try_lock().ok();
        let silent = self.player.silent.load(Ordering::Acquire);
        let mut playing = playing
            .as_deref_mut()
            .and_then(Option::as_mut)
            .filter(|playing| {
                let tune = &playing.tune;
                (tune.rate, tune.channels) == (self.rate, self.channels) && !silent
            });
        for frame in out.chunks_mut(usize::from(self.channels)) {
            let mut sounds = false;
            let mut joins = self.sounding.is_none();
            if let Some(playing) = &mut playing {
                let tune = &playing.tune;
                let ended = tune.ended.load(Ordering::Acquire);
                let holds = tune.ring.holds();
                let some = holds >= u64::from(self.channels);
                if some && playing.waits > 0 {
                    let enough = ended || holds * 2 >= tune.ring.most();
                    playing.waits = if enough { 0 } else { playing.waits - 1 };
                }
                sounds = some && playing.waits == 0 && !tune.is_aborted();
                let this = Arc::as_ptr(tune) as usize;
                if sounds {
                    // The first of it begins from silence as it is.
                    joins = match self.sounding {
                        Some(last) => last == this,
                        None => !playing.begun,
                    };
                    playing.begun = true;
                    self.sounding = Some(this);
                } else if !some && self.sounding == Some(this) {
                    playing.waits = tune.rate / 40;
                }
                if ended && !some && self.step == [0.0; 2] && self.sounding.is_none() {
                    tune.over.store(true, Ordering::Release);
                }
            }
            for (c, out) in frame.iter_mut().enumerate() {
                let sample = match &playing {
                    Some(playing) if sounds => playing.tune.ring.take(),
                    _ => 0.0,
                };
                if !joins {
                    self.step[c] = self.last[c] - sample;
                }
                self.step[c] = match self.step[c] {
                    small if small.abs() < 1e-4 => 0.0,
                    step => step * 0.98,
                };
                self.last[c] = sample + self.step[c];
                *out = self.last[c];
            }
            if !sounds {
                self.sounding = None;
            }
        }
    }
}

/// Where what is heard goes.
pub struct Ear {
    heard: Arc<Heard>,
}

/// What was heard and the view has not read.
pub(crate) struct Heard {
    ring: Ring,
    lost: AtomicU64,
    closed: AtomicBool,
}

impl Heard {
    /// A second of it.
    pub(crate) fn new(rate: u32) -> Self {
        Self {
            ring: Ring::new(rate as usize),
            lost: AtomicU64::new(0),
            closed: AtomicBool::new(false),
        }
    }

    pub(crate) fn holds(&self) -> usize {
        self.ring.holds().min(self.ring.most()) as usize
    }

    pub(crate) fn take(&self, most: usize) -> Vec<f32> {
        let (some, lost) = self.ring.take_some(most);
        self.lost.fetch_add(lost, Ordering::Relaxed);
        some
    }

    pub(crate) fn lost(&self) -> u64 {
        self.lost.load(Ordering::Relaxed)
    }

    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

impl Ear {
    pub(crate) fn new(heard: Arc<Heard>) -> Self {
        Self { heard }
    }

    /// These were heard, one after another. Never waits.
    pub fn hear(&mut self, samples: &[f32]) {
        if !self.heard.is_closed() {
            self.heard.ring.put(samples);
        }
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        self.heard.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mouth(rate: u32) -> (Arc<Player>, Arc<Tune>, Mouth) {
        let player = Arc::new(Player::default());
        let tune = player.begin(rate, 1);
        let mouth = Mouth::new(player.clone(), rate, 1, Opened::none());
        (player, tune, mouth)
    }

    fn tone(from: usize, count: usize) -> Vec<f32> {
        let at = |n: usize| (n as f32 * 0.02).sin() * 0.5;
        (from..from + count).map(at).collect()
    }

    /// The steepest step between two samples.
    fn steepest(all: &[f32]) -> f32 {
        let steps = all.windows(2).map(|two| (two[1] - two[0]).abs());
        steps.fold(0.0, f32::max)
    }

    #[test]
    fn a_sound_is_played_as_it_is_and_a_gap_does_not_crackle() {
        let (_, tune, mut mouth) = mouth(48_000);
        assert_eq!(tune.room(), 2400);
        tune.put(&tone(0, 1300));
        let mut all = vec![9.0; 2000];
        mouth.fill(&mut all);
        // More than half of the ring: it begins at once, sample by sample.
        assert_eq!(all[..1300], tone(0, 1300));
        assert_eq!(all[1999], 0.0);
        assert!(!tune.is_over());
        // The rest is late. It waits for half a ring again, or a fortieth of a second.
        tune.put(&tone(1300, 100));
        let mut late = vec![9.0; 1500];
        mouth.fill(&mut late);
        assert_eq!(late[1100], 0.0);
        assert!(late[1200..1299].iter().any(|sample| *sample != 0.0));
        tune.end();
        let mut rest = vec![9.0; 600];
        mouth.fill(&mut rest);
        all.extend(late);
        all.extend(rest);
        assert!(steepest(&all) < 0.03, "{}", steepest(&all));
        assert!(tune.is_over());
        assert_eq!(all.last(), Some(&0.0));
    }

    #[test]
    fn another_sound_takes_the_place_of_one_without_a_crackle() {
        let (player, first, mut mouth) = mouth(48_000);
        first.put(&tone(0, 2400));
        let mut all = vec![0.0; 90];
        mouth.fill(&mut all);
        let second = player.begin(48_000, 1);
        assert!(first.is_aborted() && player.plays());
        second.put(&tone(0, 1000));
        second.end();
        let mut more = vec![0.0; 1800];
        mouth.fill(&mut more);
        all.extend(more);
        assert!(steepest(&all) < 0.03, "{}", steepest(&all));
        assert!(second.is_over() && !player.plays());
    }

    #[test]
    fn hushed_it_takes_nothing_and_goes_on_where_it_was() {
        let (player, tune, mut mouth) = mouth(8_000);
        tune.put(&[f32::NAN, 0.25, 7.0]);
        tune.end();
        player.hush(true);
        let mut all = [1.0; 8];
        mouth.fill(&mut all);
        assert_eq!(all, [0.0; 8]);
        player.hush(false);
        mouth.fill(&mut all[..3]);
        assert_eq!(all[..3], [0.0, 0.25, 1.0]);
    }

    #[test]
    fn of_what_is_read_late_the_oldest_is_lost_and_counted() {
        let heard = Arc::new(Heard::new(8_000));
        let mut ear = Ear::new(heard.clone());
        let ramp = |from: usize, count: usize| -> Vec<f32> {
            (from..from + count).map(|n| n as f32 / 65_536.0).collect()
        };
        ear.hear(&ramp(0, 5_000));
        assert_eq!(heard.take(1_000), ramp(0, 1_000));
        assert_eq!((heard.holds(), heard.lost()), (4_000, 0));
        ear.hear(&ramp(5_000, 6_000));
        assert_eq!(heard.holds(), 8_000);
        assert_eq!(heard.take(2_000), ramp(3_000, 2_000));
        assert_eq!(heard.lost(), 2_000);
        drop(ear);
        assert!(heard.is_closed());
    }

    /// Two threads, one that never waits and one that is late now and then: what is read is in order and whole, and
    /// what is not is counted.
    #[test]
    fn a_ring_between_two_threads_gives_nothing_torn() {
        const ALL: u64 = 4_000_000;
        let of = |n: u64| (n % 65_521) as f32 / 65_536.0;
        let heard = Arc::new(Heard::new(8_000));
        let mut ear = Ear::new(heard.clone());
        let writes = std::thread::spawn(move || {
            for n in (0..ALL).step_by(100) {
                let some: Vec<f32> = (n..n + 100).map(of).collect();
                ear.hear(&some);
            }
        });
        let mut next = 0;
        loop {
            let (closed, lost) = (heard.is_closed(), heard.lost());
            let some = heard.take(700);
            next += heard.lost() - lost;
            for sample in &some {
                assert_eq!(*sample, of(next));
                next += 1;
            }
            if some.is_empty() && closed {
                break;
            }
        }
        writes.join().expect("it wrote");
        assert_eq!(next, ALL);
    }
}
