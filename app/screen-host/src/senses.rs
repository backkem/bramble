//! `bramble:speaker` and `bramble:microphone` for a view (decision 0112), over what the caller opens
//! ([`Audio`](crate::Audio)).
//!
//! Whether anything sounds or is heard does not hang on the view's thread: what is hidden, left or closed is silent
//! and deaf from the call that says so, while the view may hang.

use crate::sound::{Audio, Ear, Heard, Mouth, Player, Tune};
use crate::state::State;
use crate::view::{Word, aside};
use std::future::Future;
use std::ops::RangeInclusive;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::task::{Context, Poll};
use std::thread;
use std::time::Duration;
use tokio::sync::{Notify, oneshot};
use tokio::time::{Sleep, sleep};
use wasmtime::component::{
    Accessor, Destination, HasSelf, Linker, Source, StreamConsumer, StreamProducer, StreamReader,
    StreamResult, VecBuffer,
};
use wasmtime::{Result, StoreContextMut};

mod bindings {
    #![allow(missing_docs, unreachable_pub)]
    pub(crate) mod sounds {
        wasmtime::component::bindgen!({
            path: "../../wit/speaker",
            world: "sounds",
            imports: { default: trappable },
        });
    }
    pub(crate) mod hears {
        wasmtime::component::bindgen!({
            path: "../../wit/microphone",
            world: "hears",
            imports: { default: trappable },
        });
    }
}
pub(crate) use bindings::hears::bramble::microphone::microphone;
pub(crate) use bindings::sounds::bramble::speaker::speaker;

const RATES: RangeInclusive<u32> = 8_000..=96_000;
/// How often the ring of a sound is looked at; the thread that plays it wakes nobody.
const TURN: Duration = Duration::from_millis(4);
/// A speaker stays open so long after a sound, so that the next begins at once.
const REST: Duration = Duration::from_secs(10);

pub(crate) fn link(linker: &mut Linker<State>) -> Result<()> {
    speaker::add_to_linker::<_, HasSelf<State>>(linker, |state| state)?;
    microphone::add_to_linker::<_, HasSelf<State>>(linker, |state| state)
}

/// What one view sounds and hears by.
pub(crate) struct Senses {
    audio: Option<Arc<dyn Audio>>,
    hear: Arc<dyn Fn(Word) + Send + Sync>,
    player: Arc<Player>,
    shown: AtomicBool,
    held: Mutex<Held>,
    /// What it plays or whether it is seen is another.
    moved: Notify,
    sounds: AtomicU64,
}

#[derive(Default)]
struct Held {
    /// The view is at its end.
    over: bool,
    count: u64,
    speaker: Option<Speaker>,
    microphone: Option<Microphone>,
}

struct Speaker {
    id: u64,
    form: (u32, u8),
    is: Is,
}

enum Is {
    /// Being opened.
    Coming,
    There(#[allow(dead_code)] Box<dyn Send>),
    /// There is none, or no more.
    Not,
}

struct Microphone {
    id: u64,
    heard: Arc<Heard>,
    /// None while the person is asked and it is opened.
    open: Option<Box<dyn Send>>,
}

/// Which speaker a [`Mouth`] was given to: one that lets go of it is gone.
pub(crate) struct Opened(Weak<Senses>, u64);

impl Opened {
    #[cfg(test)]
    pub(crate) fn none() -> Self {
        Self(Weak::new(), 0)
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        let Some(senses) = self.0.upgrade() else {
            return;
        };
        let mut held = senses.held();
        let its = held.speaker.as_mut().filter(|its| its.id == self.1);
        let was = its.map(|its| std::mem::replace(&mut its.is, Is::Not));
        drop(held);
        // It may be this very thread that is to end with it.
        aside(move || drop(was));
    }
}

impl Senses {
    pub(crate) fn new(
        audio: Option<Arc<dyn Audio>>,
        shown: bool,
        hear: Arc<dyn Fn(Word) + Send + Sync>,
    ) -> Arc<Self> {
        let senses = Self {
            audio,
            hear,
            player: Arc::default(),
            shown: AtomicBool::new(shown),
            held: Mutex::default(),
            moved: Notify::new(),
            sounds: AtomicU64::new(0),
        };
        senses.player.hush(!shown);
        Arc::new(senses)
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether anybody sees the view. Out of sight nothing sounds and nobody is heard.
    pub(crate) fn seen(&self, shown: bool) {
        self.shown.store(shown, Ordering::Release);
        self.player.hush(!shown);
        if !shown {
            self.shut();
        }
        self.moved.notify_waiters();
    }

    /// The view is at its end, or about to be.
    pub(crate) fn end(&self) {
        self.held().over = true;
        self.seen(false);
    }

    /// Closes the microphone.
    pub(crate) fn deaf(&self) {
        let mut held = self.held();
        let microphone = held.microphone.take();
        self.deafened(microphone);
    }

    /// Closes the one and the other.
    fn shut(&self) {
        let mut held = self.held();
        let speaker = held.speaker.take();
        let microphone = held.microphone.take();
        self.deafened(microphone);
        drop(held);
        aside(move || drop(speaker));
    }

    /// This microphone is closed: whoever reads it hears so, and the caller.
    /// Said while the lock is held, as that it is open: so the last word is the true one.
    fn deafened(&self, microphone: Option<Microphone>) {
        let Some(microphone) = microphone else { return };
        microphone.heard.close();
        if microphone.open.is_some() {
            (self.hear)(Word::Hears(false));
        }
        aside(move || drop(microphone.open));
    }

    /// Closes the microphone, if it is still this one.
    fn deafen(&self, id: u64) {
        let mut held = self.held();
        let its = held.microphone.take_if(|its| its.id == id);
        self.deafened(its);
    }

    fn is_seen(&self) -> bool {
        self.shown.load(Ordering::Acquire) && !self.held().over
    }

    /// Has a speaker of this form be open. False if there is none.
    fn speaks(self: &Arc<Self>, form: (u32, u8)) -> bool {
        let Some(audio) = self.audio.clone() else {
            return false;
        };
        let mut held = self.held();
        if held.over || !self.shown.load(Ordering::Acquire) {
            return true;
        }
        let one = held.speaker.as_ref().filter(|its| its.form == form);
        if let Some(one) = one {
            let gone = matches!(one.is, Is::Not);
            if gone {
                // The next sound asks once more.
                held.speaker = None;
            }
            return !gone;
        }
        held.count += 1;
        let id = held.count;
        let last = held.speaker.replace(Speaker {
            id,
            form,
            is: Is::Coming,
        });
        drop(held);
        let senses = self.clone();
        let (rate, channels) = form;
        let opens = move || {
            drop(last);
            let opened = Opened(Arc::downgrade(&senses), id);
            let mouth = Mouth::new(senses.player.clone(), rate, channels, opened);
            let opened = audio.speaker(rate, channels, mouth);
            let mut held = senses.held();
            // One whose device was lost already is not there.
            let its = held.speaker.as_mut();
            if let Some(its) = its.filter(|its| its.id == id && matches!(its.is, Is::Coming)) {
                its.is = opened.map_or(Is::Not, Is::There);
            } else {
                drop(held);
                drop(opened);
            }
        };
        let opens = thread::Builder::new()
            .name("bramble-view-sound".into())
            .spawn(opens);
        opens.is_ok()
    }

    /// The speaker is closed, if nothing was played since this sound.
    fn rest(&self, sound: u64) {
        if self.sounds.load(Ordering::Acquire) == sound && !self.player.plays() {
            let speaker = self.held().speaker.take();
            aside(move || drop(speaker));
        }
    }

    /// Plays this sound to its end, or as long as it may.
    async fn plays(self: &Arc<Self>, tune: &Tune) -> Result<(), speaker::Trouble> {
        loop {
            // Asked for before it is looked at, so that no change is missed.
            let moved = self.moved.notified();
            tokio::pin!(moved);
            moved.as_mut().enable();
            if tune.is_aborted() {
                return Err(speaker::Trouble::Aborted);
            }
            if tune.is_over() {
                return Ok(());
            }
            if !self.is_seen() {
                moved.await;
                continue;
            }
            if !self.speaks((tune.rate, tune.channels)) {
                return Err(speaker::Trouble::NotFound);
            }
            if tune.room() > 0 {
                tune.go_on();
            }
            sleep(TURN).await;
        }
    }

    /// Another microphone from now on, by its number; the one before is closed. None where nobody sees the view.
    fn may_hear(&self, heard: &Arc<Heard>) -> Option<u64> {
        let mut held = self.held();
        if held.over || !self.shown.load(Ordering::Acquire) {
            return None;
        }
        held.count += 1;
        let id = held.count;
        let last = held.microphone.replace(Microphone {
            id,
            heard: heard.clone(),
            open: None,
        });
        self.deafened(last);
        Some(id)
    }

    /// It is open. If the view was hidden while the person was asked, it is closed again, and what is heard ends at once.
    fn opened(&self, id: u64, open: Box<dyn Send>) {
        let mut held = self.held();
        if let Some(its) = held.microphone.as_mut().filter(|its| its.id == id) {
            its.open = Some(open);
            (self.hear)(Word::Hears(true));
        } else {
            drop(held);
            aside(move || drop(open));
        }
    }

    /// Opens the microphone, and says what is heard.
    async fn listens(
        self: &Arc<Self>,
        rate: u32,
        voice: bool,
    ) -> Result<(Deafens, Arc<Heard>), microphone::Trouble> {
        use microphone::Trouble;
        if !RATES.contains(&rate) {
            return Err(Trouble::NotSupported);
        }
        let audio = self.audio.clone().ok_or(Trouble::NotFound)?;
        let heard = Arc::new(Heard::new(rate));
        let id = self.may_hear(&heard).ok_or(Trouble::NotAllowed)?;
        // Closed again if the view gives up in the meantime.
        let closes = Deafens(self.clone(), id);
        let (tell, said) = oneshot::channel();
        let ear = Ear::new(heard.clone());
        let opens = move || drop(tell.send(audio.microphone(rate, voice, ear)));
        let opens = thread::Builder::new()
            .name("bramble-view-sound".into())
            .spawn(opens);
        let open = match opens {
            Ok(_) => said.await.unwrap_or(Err(Trouble::NotFound))?,
            Err(_) => return Err(Trouble::NotFound),
        };
        self.opened(id, open);
        Ok((closes, heard))
    }
}

struct Deafens(Arc<Senses>, u64);

impl Drop for Deafens {
    fn drop(&mut self) {
        self.0.deafen(self.1);
    }
}

/// Gives a sound up that nobody waits for any more.
struct Aborts(Arc<Tune>);

impl Drop for Aborts {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl speaker::Host for State {}

impl<T: Send + 'static> speaker::HostWithStore<T> for HasSelf<State> {
    async fn play(
        accessor: &Accessor<T, Self>,
        rate: u32,
        channels: u8,
        mut samples: StreamReader<f32>,
    ) -> Result<Result<(), speaker::Trouble>> {
        if !RATES.contains(&rate) || !(1..=2).contains(&channels) {
            accessor.with(|access| samples.close(access))?;
            return Ok(Err(speaker::Trouble::NotSupported));
        }
        let senses = accessor.with(|mut access| access.get().senses.clone());
        let tune = senses.player.begin(rate, channels);
        // One that this took the place of hears so.
        senses.moved.notify_waiters();
        let aborts = Aborts(tune.clone());
        let sound = senses.sounds.fetch_add(1, Ordering::AcqRel) + 1;
        accessor.with(|access| samples.pipe(access, Pours(tune.clone())))?;
        let ended = senses.plays(&tune).await;
        drop(aborts);
        tokio::spawn(async move {
            sleep(REST).await;
            senses.rest(sound);
        });
        Ok(ended)
    }
}

/// The samples of a sound on their way from the view into the ring.
struct Pours(Arc<Tune>);

impl Drop for Pours {
    fn drop(&mut self) {
        self.0.end();
    }
}

impl<D> StreamConsumer<D> for Pours {
    type Item = f32;

    fn poll_consume(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        mut store: StoreContextMut<D>,
        mut source: Source<'_, f32>,
        finish: bool,
    ) -> Poll<Result<StreamResult>> {
        let tune = &self.0;
        if tune.is_aborted() {
            return Poll::Ready(Ok(StreamResult::Dropped));
        }
        let room = tune.room();
        if room == 0 {
            if finish {
                return Poll::Ready(Ok(StreamResult::Cancelled));
            }
            tune.wait(cx.waker());
            return Poll::Pending;
        }
        let some = room.min(source.remaining(&mut store));
        let mut samples = Vec::with_capacity(some);
        if some > 0 {
            source.read(&mut store, &mut samples)?;
            tune.put(&samples);
        }
        Poll::Ready(Ok(StreamResult::Completed))
    }
}

impl microphone::Host for State {
    fn lost(&mut self) -> Result<u64> {
        Ok(self.heard.as_ref().map_or(0, |heard| heard.lost()))
    }
}

impl<T: Send + 'static> microphone::HostWithStore<T> for HasSelf<State> {
    async fn listen(
        accessor: &Accessor<T, Self>,
        rate: u32,
        voice: bool,
    ) -> Result<Result<StreamReader<f32>, microphone::Trouble>> {
        let senses = accessor.with(|mut access| access.get().senses.clone());
        let (closes, heard) = match senses.listens(rate, voice).await {
            Ok(opened) => opened,
            Err(trouble) => return Ok(Err(trouble)),
        };
        accessor.with(|mut access| {
            access.get().heard = Some(heard.clone());
            let gives = Gives {
                heard,
                least: (rate / 100) as usize,
                most: (rate / 10) as usize,
                looks: None,
                _closes: closes,
            };
            StreamReader::new(access, gives).map(Ok)
        })
    }
}

/// What is heard on its way from the ring to the view, some at a time.
struct Gives {
    heard: Arc<Heard>,
    least: usize,
    most: usize,
    looks: Option<Pin<Box<Sleep>>>,
    /// The view drops the stream to close the microphone.
    _closes: Deafens,
}

impl<D> StreamProducer<D> for Gives {
    type Item = f32;
    type Buffer = VecBuffer<f32>;

    fn poll_produce<'a>(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        mut store: StoreContextMut<'a, D>,
        mut destination: Destination<'a, f32, VecBuffer<f32>>,
        finish: bool,
    ) -> Poll<Result<StreamResult>> {
        loop {
            if self.heard.is_closed() {
                return Poll::Ready(Ok(StreamResult::Dropped));
            }
            let wants = destination.remaining(&mut store).unwrap_or(self.most);
            if self.heard.holds() >= self.least.min(wants.max(1)) {
                if wants > 0 {
                    destination.set_buffer(self.heard.take(wants.min(self.most)).into());
                }
                return Poll::Ready(Ok(StreamResult::Completed));
            }
            if finish {
                return Poll::Ready(Ok(StreamResult::Cancelled));
            }
            let looks = self.looks.get_or_insert_with(|| Box::pin(sleep(TURN)));
            if looks.as_mut().poll(cx).is_pending() {
                return Poll::Pending;
            }
            self.looks = None;
        }
    }
}
