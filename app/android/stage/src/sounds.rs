//! A view's sound and what it hears, by the phone's speaker and microphone; and how long it takes from a finger to a
//! sound.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use bramble_screen_host::{Audio, Ear, Mouth, NoMicrophone, NoSpeaker};
use oxidroid_activity::{Priority, log};
use oxidroid_sound::{Form, Microphone, Moment, Speaker};
use oxidroid_xilem::changed;

/// Asks the person for the microphone, unless they were asked, and waits for what they say.
type Asks = Box<dyn Fn() -> bool + Send + Sync>;

static ASKS: OnceLock<Asks> = OnceLock::new();
/// What was opened, until it is said.
static OPENED: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// How the person is asked whether an app may hear them: by Android's own question, on a thread of its own that may
/// wait for the answer. Until the app has said it, no view hears anything. The first word on it counts.
pub fn asks(asks: impl Fn() -> bool + Send + Sync + 'static) {
    let _ = ASKS.set(Box::new(asks));
}

fn opened() -> MutexGuard<'static, VecDeque<String>> {
    OPENED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What was opened since this was asked last, in words.
pub(crate) fn told() -> impl Iterator<Item = String> {
    std::mem::take(&mut *opened()).into_iter()
}

fn tells(what: &str, since: Instant, says: &str) {
    let took = since.elapsed().as_millis();
    let line = format!("{what} opened in {took} ms: {says}");
    log(Priority::Info, &line);
    opened().push_back(line);
    changed();
}

/// This phone's.
pub(crate) struct Sounds;

impl Audio for Sounds {
    fn speaker(
        &self,
        rate: u32,
        channels: u8,
        mut mouth: Mouth,
    ) -> Result<Box<dyn Send>, NoSpeaker> {
        let since = Instant::now();
        let mut first = First::new(rate);
        let fills = move |out: &mut [f32], moment: &Moment| {
            mouth.fill(out);
            first.hears(out, usize::from(channels), moment);
        };
        let speaker = Speaker::open(Form { rate, channels }, fills).map_err(|error| {
            log(Priority::Warn, &format!("no speaker: {error}"));
            NoSpeaker::NotFound
        })?;
        tells("the speaker", since, speaker.says());
        Ok(Box::new(speaker))
    }

    fn microphone(
        &self,
        rate: u32,
        voice: bool,
        mut ear: Ear,
    ) -> Result<Box<dyn Send>, NoMicrophone> {
        if !ASKS.get().is_some_and(|asks| asks()) {
            return Err(NoMicrophone::NotAllowed);
        }
        let since = Instant::now();
        let form = Form { rate, channels: 1 };
        let hears = move |heard: &[f32]| ear.hear(heard);
        let microphone = Microphone::open(form, voice, hears).map_err(|error| {
            log(Priority::Warn, &format!("no microphone: {error}"));
            match error {
                oxidroid_sound::Error::Busy(_) => NoMicrophone::NotReadable,
                _ => NoMicrophone::NotFound,
            }
        })?;
        tells("the microphone", since, microphone.says());
        Ok(Box::new(microphone))
    }
}

/// When a finger last came down, by Android's clock in nanoseconds, until a sound has followed; else 0.
static TOUCHED: AtomicU64 = AtomicU64::new(0);
/// From the one to the other, in nanoseconds, until it is said; else 0.
static SOUNDED: AtomicU64 = AtomicU64::new(0);
/// A sound that comes so long after a finger is not taken for its.
const ITS: Duration = Duration::from_secs(1);

pub(crate) fn touched(at: Duration) {
    TOUCHED.store(nanos(at), Ordering::Release);
}

/// How long it was from a finger that came down until the first sound after it was heard, by Android's word on when it
/// is; once.
pub(crate) fn sounded() -> Option<Duration> {
    let took = SOUNDED.swap(0, Ordering::AcqRel);
    (took > 0).then(|| Duration::from_nanos(took))
}

fn nanos(time: Duration) -> u64 {
    u64::try_from(time.as_nanos()).unwrap_or(u64::MAX)
}

/// Finds the first sample that sounds after a silence. On the thread that plays, so it waits for nothing.
struct First {
    /// How many silent samples are a silence, and how many there were up to now.
    silence: usize,
    silent: usize,
    /// The first one that sounded, by its number, and the finger before it: until Android can say when it is heard.
    waits: Option<(i64, Duration)>,
}

impl First {
    fn new(rate: u32) -> Self {
        let silence = rate as usize / 100;
        Self {
            silence,
            silent: silence,
            waits: None,
        }
    }

    fn hears(&mut self, out: &[f32], channels: usize, moment: &Moment) {
        let begins = |frame: &[f32]| frame.iter().any(|sample| *sample != 0.0);
        let mut frames = out.chunks_exact(channels);
        let long = frames.len();
        if let Some(at) = frames.position(begins) {
            if self.silent + at >= self.silence {
                let touched = TOUCHED.swap(0, Ordering::AcqRel);
                let first = moment.given() + i64::try_from(at).unwrap_or(0);
                self.waits = (touched > 0).then(|| (first, Duration::from_nanos(touched)));
            }
            let after = out.chunks_exact(channels).rev();
            self.silent = after.take_while(|frame| !begins(frame)).count();
        } else {
            self.silent = self.silent.saturating_add(long);
        }
        if let Some((first, touched)) = self.waits
            && let Some(heard) = moment.when(first)
        {
            self.waits = None;
            let took = heard.saturating_sub(touched);
            if took < ITS {
                SOUNDED.store(nanos(took), Ordering::Release);
            }
        }
    }
}
