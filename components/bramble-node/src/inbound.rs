//! The receive side's bound: per session, at most [`RECEIVE_FRAMES`] frames taken from karyon
//! and not yet handled by the host loop.
//!
//! Each session's reader takes a [`Ticket`] before it takes the next frame from karyon, and the
//! frame carries the ticket to the host loop, which drops it once `Host::frame` has handled the
//! frame. While a session's tickets are all out, its reader takes nothing: karyon's queue for
//! the session fills (128 messages), karyon's reader stops reading the stream, the in-memory
//! pipe fills (`karyon_wasi::transport::PIPE_BYTES`), its pump stops reading the socket, the
//! netstack's receive buffer fills and TCP's window closes on the sender. So a fast sender
//! cannot grow a slow box's memory without limit. The bound is karyon's now: its queue holds
//! up to 128 messages of up to 4 MiB each (karyon's frame limit; a frame longer than ours,
//! 65,537 bytes, ends the session once it is taken), against `RECEIVE_FRAMES × MAX_FRAME`
//! (256 KiB) before karyon held the sessions; and at most 64 accepted and 64 dialed sessions
//! exist (karyon's slots).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Frames of one connection read and not yet handled, at most.
pub(crate) const RECEIVE_FRAMES: usize = 4;

/// One connection's receive budget. Clones share it.
#[derive(Clone)]
pub(crate) struct Inbound {
    room: Arc<Semaphore>,
    /// How many times a reader found no room and waited, over every connection that shares
    /// this counter.
    waits: Arc<AtomicU64>,
}

/// Room for one frame, held until the frame is handled.
pub(crate) struct Ticket {
    _permit: OwnedSemaphorePermit,
}

impl Inbound {
    /// A connection's budget, counting its waits in `waits`.
    pub(crate) fn new(waits: Arc<AtomicU64>) -> Inbound {
        Inbound {
            room: Arc::new(Semaphore::new(RECEIVE_FRAMES)),
            waits,
        }
    }

    /// Waits until there is room for one more frame. `None` only if the budget was closed,
    /// which nothing does.
    pub(crate) async fn admit(&self) -> Option<Ticket> {
        let permit = match Arc::clone(&self.room).try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => {
                self.waits.fetch_add(1, Ordering::Relaxed);
                Arc::clone(&self.room).acquire_owned().await.ok()?
            }
        };
        Some(Ticket { _permit: permit })
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use super::*;

    fn poll<F: Future>(f: std::pin::Pin<&mut F>) -> Poll<F::Output> {
        f.poll(&mut Context::from_waker(Waker::noop()))
    }

    #[test]
    fn a_reader_waits_once_its_frames_are_all_unhandled() {
        let waits = Arc::new(AtomicU64::new(0));
        let inbound = Inbound::new(Arc::clone(&waits));
        let mut tickets = Vec::new();
        for _ in 0..RECEIVE_FRAMES {
            let mut admit = pin!(inbound.admit());
            match poll(admit.as_mut()) {
                Poll::Ready(Some(ticket)) => tickets.push(ticket),
                _ => panic!("room for {RECEIVE_FRAMES} frames"),
            }
        }
        assert_eq!(waits.load(Ordering::Relaxed), 0);
        // The next frame is not read until one is handled.
        let mut next = pin!(inbound.admit());
        assert!(poll(next.as_mut()).is_pending());
        assert!(poll(next.as_mut()).is_pending());
        assert_eq!(waits.load(Ordering::Relaxed), 1);
        drop(tickets.pop());
        assert!(matches!(poll(next.as_mut()), Poll::Ready(Some(_))));
        // Another connection has a budget of its own.
        let other = Inbound::new(waits);
        assert!(matches!(poll(pin!(other.admit())), Poll::Ready(Some(_))));
    }
}
