//! karyon's [`Runtime`] on one thread with no OS poller: a run queue and a timer table,
//! drained by one future the embedder polls ([`LocalRuntime::drive`]).
//!
//! # What it adapts
//!
//! karyon's executor hands its tasks to [`Runtime::schedule`] and asks [`Runtime::sleep`] for
//! timers; the runtime must be `Send + Sync` and the sleep future `Send`. A WASI 0.3 component
//! has one thread, and its async work runs inside the component-model task of an export (here
//! `wasi:cli/run`), polled by wit-bindgen's executor. This runtime:
//!
//! * `schedule` pushes the task onto a queue and wakes the driver;
//! * `sleep` returns a future that records its deadline and waker in a table and completes
//!   once the clock has passed the deadline;
//! * [`LocalRuntime::drive`] runs the queued tasks, wakes the timers that are due, and
//!   otherwise waits for the earliest deadline with one timer the embedder supplies (on WASI,
//!   `wasi:clocks/monotonic-clock.wait-until`). It never completes; poll it beside the work it
//!   serves. It need not be `Send`.
//!
//! The WASI bindings would allow a shorter adapter (their futures are `Send`; see
//! decision 0005): `schedule` as `wit_bindgen::spawn_local(async move { runnable.run(); })` and
//! `sleep` as a boxed `wait_for`. Not chosen: wit-bindgen's executor keeps polling while new
//! tasks are spawned, so a karyon task that keeps waking itself would never let the host
//! deliver I/O; it would also make one host timer per sleep, and tie the adapter to WASI. Here a
//! turn runs one batch and then yields to the host, there is one host timer at a time, and the
//! module is tested natively.
//!
//! # What it assumes
//!
//! * **One thread.** Every task runs inside `drive`, on the thread that polls it. The locks are
//!   there for the type system; they are never contended.
//! * **No OS poller.** Nothing blocks. When nothing is ready, `drive` returns `Pending` and the
//!   embedder's own event loop (on WASI, the component model's) wakes it: for a new task, for
//!   the timer, or for I/O that some task waits on.
//! * **A monotonic clock in nanoseconds**, given as a plain function, so the module has no WASI
//!   dependency and is tested natively with a fake clock.
//! * **Fairness by batches.** One turn of `drive` runs the tasks that were queued when it began,
//!   then fires the due timers; if more work is ready it wakes itself and returns `Pending`, so
//!   the host can deliver I/O between batches.

use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use karyon_core::async_runtime::{Runnable, Runtime, RuntimeRef, SleepFuture};

/// Nanoseconds on the embedder's monotonic clock.
pub type Nanos = u64;

/// A run queue and a timer table for karyon, on one thread. Cheap to clone; clones share the
/// queue and the timers.
///
/// Give it to karyon with [`runtime_ref`](Self::runtime_ref) and
/// `karyon_core::async_runtime::Executor::from`, and poll [`drive`](Self::drive) for as long
/// as karyon's tasks should run.
#[derive(Clone)]
pub struct LocalRuntime {
    shared: Arc<Shared>,
}

struct Shared {
    now: fn() -> Nanos,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Tasks woken and not yet run.
    ready: VecDeque<Runnable>,
    /// Pending sleeps by (deadline, id): the id keeps equal deadlines apart and in order.
    timers: BTreeMap<(Nanos, u64), Waker>,
    next_id: u64,
    /// The waker of the future polling `drive`, once it has been polled.
    driver: Option<Waker>,
}

impl Shared {
    /// The state. A panic inside a task does not leave the queue or the table half-updated
    /// (they are only touched here, under short critical sections), so a poisoned lock is
    /// taken over.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wake_driver(&self) {
        let driver = self.state().driver.clone();
        if let Some(waker) = driver {
            waker.wake();
        }
    }
}

impl LocalRuntime {
    /// A runtime whose timers read `now`, a monotonic clock in nanoseconds.
    pub fn new(now: fn() -> Nanos) -> Self {
        LocalRuntime {
            shared: Arc::new(Shared {
                now,
                state: Mutex::new(State::default()),
            }),
        }
    }

    /// This runtime as karyon takes it: `Executor::from(runtime.runtime_ref())`.
    pub fn runtime_ref(&self) -> RuntimeRef {
        Arc::new(self.clone())
    }

    /// Tasks queued and not yet run.
    pub fn queued(&self) -> usize {
        self.shared.state().ready.len()
    }

    /// Sleeps not yet woken.
    pub fn timers(&self) -> usize {
        self.shared.state().timers.len()
    }

    /// Runs karyon's tasks and timers; never completes. `wait_until(deadline)` must complete
    /// once the clock reads `deadline` or later (on WASI,
    /// `wasip3::clocks::monotonic_clock::wait_until`). It is called again whenever the
    /// earliest deadline changes; the previous future is dropped.
    ///
    /// The returned future need not be `Send`, and neither need `wait_until`'s.
    pub fn drive<W, F>(&self, wait_until: W) -> Drive<W, F>
    where
        W: FnMut(Nanos) -> F,
        F: Future<Output = ()>,
    {
        Drive {
            shared: self.shared.clone(),
            wait_until,
            timer: None,
        }
    }
}

impl Runtime for LocalRuntime {
    fn schedule(&self, runnable: Runnable) {
        let driver = {
            let mut state = self.shared.state();
            state.ready.push_back(runnable);
            state.driver.clone()
        };
        if let Some(waker) = driver {
            waker.wake();
        }
    }

    fn sleep(&self, duration: Duration) -> SleepFuture {
        let ns = Nanos::try_from(duration.as_nanos()).unwrap_or(Nanos::MAX);
        Box::pin(Sleep {
            deadline: (self.shared.now)().saturating_add(ns),
            shared: self.shared.clone(),
            key: None,
        })
    }
}

/// A sleep on a [`LocalRuntime`]: `Send`, and woken by its driver.
struct Sleep {
    shared: Arc<Shared>,
    deadline: Nanos,
    /// Its entry in the timer table, once registered.
    key: Option<(Nanos, u64)>,
}

impl Future for Sleep {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if (self.shared.now)() >= self.deadline {
            if let Some(key) = self.key.take() {
                self.shared.state().timers.remove(&key);
            }
            return Poll::Ready(());
        }
        let deadline = self.deadline;
        let (key, earliest) = {
            let mut state = self.shared.state();
            let key = match self.key {
                Some(key) => key,
                None => {
                    let id = state.next_id;
                    state.next_id = id.wrapping_add(1);
                    (deadline, id)
                }
            };
            state.timers.insert(key, cx.waker().clone());
            let earliest = state.timers.keys().next() == Some(&key);
            (key, earliest)
        };
        let new = self.key.replace(key).is_none();
        // A new earliest deadline: the driver must wait for this one instead.
        if new && earliest {
            self.shared.wake_driver();
        }
        Poll::Pending
    }
}

impl Drop for Sleep {
    fn drop(&mut self) {
        if let Some(key) = self.key.take() {
            self.shared.state().timers.remove(&key);
        }
    }
}

/// The future returned by [`LocalRuntime::drive`]. Never completes.
pub struct Drive<W, F> {
    shared: Arc<Shared>,
    wait_until: W,
    /// The embedder's timer for the earliest deadline, and that deadline.
    timer: Option<(Nanos, Pin<Box<F>>)>,
}

// `Drive` moves nothing out of its pinned fields: `timer` is boxed.
impl<W, F> Unpin for Drive<W, F> {}

impl<W, F> Future for Drive<W, F>
where
    W: FnMut(Nanos) -> F,
    F: Future<Output = ()>,
{
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = &mut *self;
        loop {
            // Run the batch that is queued now. Tasks run without the lock held: running one
            // may schedule others, or this one again.
            let batch = {
                let mut state = this.shared.state();
                if !state
                    .driver
                    .as_ref()
                    .is_some_and(|w| w.will_wake(cx.waker()))
                {
                    state.driver = Some(cx.waker().clone());
                }
                std::mem::take(&mut state.ready)
            };
            for runnable in batch {
                runnable.run();
            }

            // Wake the sleeps that are due; their tasks join the queue.
            let now = (this.shared.now)();
            let due = {
                let mut state = this.shared.state();
                let later = state.timers.split_off(&(now.saturating_add(1), 0));
                std::mem::replace(&mut state.timers, later)
            };
            for (_, waker) in due {
                waker.wake();
            }

            let earliest = {
                let state = this.shared.state();
                if !state.ready.is_empty() {
                    // More to run: let the host deliver I/O first, then come back.
                    cx.waker().wake_by_ref();
                    return Poll::Pending;
                }
                state.timers.keys().next().map(|(deadline, _)| *deadline)
            };

            let Some(deadline) = earliest else {
                this.timer = None;
                return Poll::Pending;
            };
            if this.timer.as_ref().is_none_or(|(d, _)| *d != deadline) {
                this.timer = Some((deadline, Box::pin((this.wait_until)(deadline))));
            }
            let fired = match this.timer.as_mut() {
                Some((_, timer)) => timer.as_mut().poll(cx).is_ready(),
                None => false,
            };
            if !fired {
                return Poll::Pending;
            }
            this.timer = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::future::poll_fn;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::task::Wake;

    use karyon_core::async_runtime::Executor;
    use karyon_core::async_util::TaskGroup;

    use super::*;

    /// A waker that counts its wakes.
    #[derive(Default)]
    struct Count(AtomicU64);

    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// One fake clock per test: each test owns its static.
    macro_rules! clock {
        ($name:ident) => {
            static NOW: AtomicU64 = AtomicU64::new(0);
            fn $name() -> Nanos {
                NOW.load(Ordering::SeqCst)
            }
        };
    }

    /// Polls `f` once with a counting waker.
    fn poll_once<F: Future + Unpin>(f: &mut F, waker: &Waker) -> Poll<F::Output> {
        Pin::new(f).poll(&mut Context::from_waker(waker))
    }

    #[test]
    fn a_spawned_task_runs_inside_drive_and_returns_its_value() {
        clock!(now);
        let rt = LocalRuntime::new(now);
        let ex = Executor::from(rt.runtime_ref());
        let mut task = ex.spawn(async { 6 * 7 });
        let count = Arc::new(Count::default());
        let waker = Waker::from(count.clone());

        // Nothing runs until the driver is polled.
        assert!(poll_once(&mut task, &waker).is_pending());
        assert_eq!(rt.queued(), 1);

        let mut drive = rt.drive(|_| std::future::pending::<()>());
        assert!(poll_once(&mut drive, &waker).is_pending());
        assert_eq!(rt.queued(), 0);
        assert!(
            count.0.load(Ordering::SeqCst) >= 1,
            "the task's awaiter was woken"
        );
        assert!(matches!(poll_once(&mut task, &waker), Poll::Ready(Ok(42))));
    }

    #[test]
    fn sleep_completes_when_the_clock_passes_the_deadline_and_not_before() {
        clock!(now);
        let rt = LocalRuntime::new(now);
        let waker = Waker::from(Arc::new(Count::default()));
        let mut sleep = rt.sleep(Duration::from_nanos(100));
        assert!(poll_once(&mut sleep, &waker).is_pending());
        assert_eq!(rt.timers(), 1);

        // The driver asks for a timer at the deadline, and fires nothing early.
        let asked = Arc::new(AtomicU64::new(0));
        let seen = asked.clone();
        let mut drive = rt.drive(move |d| {
            seen.store(d, Ordering::SeqCst);
            std::future::pending::<()>()
        });
        NOW.store(99, Ordering::SeqCst);
        assert!(poll_once(&mut drive, &waker).is_pending());
        assert_eq!(asked.load(Ordering::SeqCst), 100);
        assert!(poll_once(&mut sleep, &waker).is_pending());

        NOW.store(100, Ordering::SeqCst);
        assert!(poll_once(&mut drive, &waker).is_pending());
        assert_eq!(rt.timers(), 0, "the driver took the due timer");
        assert!(poll_once(&mut sleep, &waker).is_ready());
    }

    #[test]
    fn a_dropped_sleep_leaves_no_timer() {
        clock!(now);
        let rt = LocalRuntime::new(now);
        let waker = Waker::from(Arc::new(Count::default()));
        let mut sleep = rt.sleep(Duration::from_secs(1));
        assert!(poll_once(&mut sleep, &waker).is_pending());
        assert_eq!(rt.timers(), 1);
        drop(sleep);
        assert_eq!(rt.timers(), 0);
    }

    #[test]
    fn timeout_fires_on_the_runtime_timers_and_a_task_group_cancels() {
        clock!(now);
        let rt = LocalRuntime::new(now);
        let ex = Executor::from(rt.runtime_ref());
        let ex2 = ex.clone();
        let mut task = ex.spawn(async move {
            let never = std::future::pending::<()>();
            let timed_out = ex2.timeout(Duration::from_millis(5), never).await.is_err();
            let group = TaskGroup::with_executor(ex2.clone());
            let sleeper = ex2.clone();
            group.spawn(async move { sleeper.sleep(Duration::from_secs(60)).await });
            group.cancel().await;
            timed_out
        });
        let waker = Waker::from(Arc::new(Count::default()));
        // The test moves the fake clock; the driver's own timer never fires.
        let mut drive = rt.drive(|_| std::future::pending::<()>());
        let mut out = None;
        for _ in 0..100 {
            let _ = poll_once(&mut drive, &waker);
            // Jump to the earliest deadline, as virtual time does.
            let deadline = rt.shared.state().timers.keys().next().map(|(d, _)| *d);
            if let Some(d) = deadline {
                NOW.store(d, Ordering::SeqCst);
            }
            let _ = poll_once(&mut drive, &waker);
            if let Poll::Ready(v) = poll_once(&mut task, &waker) {
                out = Some(v);
                break;
            }
        }
        assert!(matches!(out, Some(Ok(true))), "timed out and cancelled");
        assert_eq!(rt.timers(), 0, "the cancelled sleeper left no timer");
    }

    #[test]
    fn the_runtime_is_send_and_sync_and_drive_need_not_be() {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<LocalRuntime>();
        // A non-`Send` timer is fine for `drive`.
        clock!(now);
        let rt = LocalRuntime::new(now);
        let local = std::rc::Rc::new(());
        let _drive = rt.drive(move |_| {
            let _keep = local.clone();
            poll_fn(|_| Poll::<()>::Pending)
        });
    }
}
