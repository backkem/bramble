//! No window: the same view, the same pictures and the same remote control, and nothing on anybody's screen.

use crate::stage::{Around, Event, RATE, Stage, Which, setting};
use bramble_screen_host::Window;
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvError, TryRecvError};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Nothing is around it; the clipboard is its own.
#[derive(Default)]
pub(crate) struct Nowhere(RefCell<String>);

impl Around for Nowhere {
    fn window(&self) -> Option<Arc<dyn Window>> {
        None
    }

    fn resize(&self, _: u32, _: u32) -> bool {
        true
    }

    fn whole(&self, _: bool) {}

    fn hide(&self, _: bool) -> bool {
        true
    }

    fn away(&self, _: bool) {}

    fn title(&self, _: &str) {}

    fn writes(&self, _: Option<[f64; 4]>) {}

    fn cursor(&self, _: &str) {}

    fn copy(&self, text: String) {
        self.0.replace(text);
    }

    fn paste(&self) -> String {
        self.0.borrow().clone()
    }

    fn period(&self) -> Duration {
        Duration::from_nanos(1_000_000_000 / RATE)
    }
}

/// Does what comes, until nobody is left to say anything, or `None` comes.
pub(crate) fn live(stage: &mut Stage, events: &Receiver<Option<Event>>) {
    // A thread that waits for a time wakes at the system's coarse ticks; one that sleeps, when it said.
    const NAP: Duration = Duration::from_millis(1);
    loop {
        if stage.wants_own() != stage.has_own() {
            let is = stage.setting(Which::Main);
            let (width, height) = (is.width.min(900), is.height.min(600));
            let own = setting(width, height, is.scale, is.dark);
            let own = (Box::<Nowhere>::default() as Box<dyn Around>, own);
            stage.owns(stage.wants_own().then_some(own));
        }
        let event = match (events.try_recv(), stage.due()) {
            (Err(TryRecvError::Empty), Some(due)) => {
                sleep(due.saturating_duration_since(Instant::now()).min(NAP));
                stage.turn();
                continue;
            }
            (Err(TryRecvError::Empty), None) => events.recv(),
            (event, _) => event.map_err(|_| RecvError),
        };
        match event {
            Ok(Some(event)) => stage.hear(event),
            _ => return,
        }
        stage.turn();
        if stage.is_ended() {
            return;
        }
    }
}

/// Ends what is open and gives it its moment.
pub(crate) fn end(stage: &mut Stage, events: &Receiver<Option<Event>>) {
    let last = Instant::now() + Duration::from_millis(1500);
    stage.close();
    while !stage.rests() && Instant::now() < last {
        while let Ok(event) = events.try_recv() {
            event.into_iter().for_each(|event| stage.hear(event));
        }
        sleep(Duration::from_millis(2));
    }
    // What the view said last.
    events
        .try_iter()
        .flatten()
        .for_each(|event| stage.hear(event));
}
