//! How pictures follow each other, and a finger, with the feature `paces`, and nothing without it: to see on a phone that nobody
//! has a cable to. The program says when what it writes is to be counted (`OSC 7779 ; name`, and without a name that this is
//! over); a finger that moves is counted by itself. What it came to is told to the program, by the same number.

#[cfg(not(feature = "paces"))]
mod counts {
    use crate::view::bindings::bramble::screen::types::Input;
    use crate::view::gpu::Gpu;

    pub(in crate::view) const fn told(_number: u16, _said: &[u8]) -> bool {
        false
    }
    pub(in crate::view) const fn takes(_input: &Input) -> bool {
        false
    }
    pub(in crate::view) const fn frame(_now: u64) {}
    pub(in crate::view) const fn drawn(_gpu: &Gpu) {}
    pub(in crate::view) const fn begins() {}
    pub(in crate::view) const fn is_over() -> bool {
        false
    }
}

#[cfg(feature = "paces")]
mod counts {
    use crate::view::bindings::bramble::screen::types::{Deed, Input};
    use crate::view::bindings::wasi::webgpu::webgpu as w;
    use crate::view::clock::monotonic_clock::now as clock;
    use crate::view::gpu::Gpu;
    use crate::view::tty::program;
    use std::cell::RefCell;
    use std::fmt::Write;
    use std::future::poll_fn;
    use std::task::{Poll, Waker};
    use wit_bindgen::spawn_local;

    const NUMBER: u16 = 7779;
    /// Fewer pictures than these say nothing.
    const FEW: usize = 20;

    /// All times are in nanoseconds.
    #[derive(Default)]
    struct Counts {
        /// What is counted.
        name: String,
        /// Which count this is: the GPU may answer after its end.
        turn: u32,
        /// The last picture's moment, as the host said it, and from each to the next.
        last: Option<u64>,
        between: Vec<u64>,
        /// When this one was begun, and how long each took until the GPU was told all of it, and until that had done it.
        begun: u64,
        own: Vec<u64>,
        done: Vec<u64>,
        /// The first touch that no picture shows yet, and how old each was at those two moments of its picture.
        touch: Option<u64>,
        drawn: Vec<u64>,
        shown: Vec<u64>,
        is_finger: bool,
        is_lifted: bool,
    }

    /// A picture the GPU was given: the count's turn, its beginning, and the touch it shows.
    type Given = (w::GpuQueue, u32, u64, Option<u64>);

    thread_local! {
        static COUNTS: RefCell<Counts> = RefCell::default();
        static GIVEN: RefCell<(Vec<Given>, Option<Waker>)> = const { RefCell::new((Vec::new(), None)) };
    }

    /// Waits for the GPU. A task begun where a picture is drawn would start only once another has something to do, and its times
    /// be too long; this one is there from the start, and woken.
    pub(in crate::view) fn begins() {
        spawn_local(async {
            loop {
                let given = poll_fn(|cx| {
                    GIVEN.with_borrow_mut(|(given, wakes)| {
                        if given.is_empty() {
                            *wakes = Some(cx.waker().clone());
                            return Poll::Pending;
                        }
                        Poll::Ready(std::mem::take(given))
                    })
                });
                for given in given.await {
                    spawn_local(waits(given));
                }
            }
        });
    }

    async fn waits((queue, turn, begun, touch): Given) {
        queue.on_submitted_work_done().await;
        let now = clock();
        COUNTS.with_borrow_mut(|counts| {
            if counts.turn == turn {
                counts.done.push(now - begun);
                counts.shown.extend(touch.map(|touch| now - touch));
            }
        });
    }

    impl Counts {
        fn begins(&mut self, name: &str) {
            *self = Self {
                name: name.to_owned(),
                turn: self.turn + 1,
                ..Self::default()
            };
        }

        fn takes(&mut self, deed: Deed) {
            match deed {
                Deed::Move => {
                    if self.name.is_empty() {
                        self.begins("A finger");
                        self.is_finger = true;
                    }
                    self.touch.get_or_insert_with(clock);
                }
                Deed::Up(_) | Deed::Gone => self.is_lifted = self.is_finger,
                Deed::Down(_) => self.is_lifted = false,
            }
        }

        /// What it came to, if there was enough of it.
        fn ends(&mut self) -> Option<String> {
            let pictures = self.own.len();
            let mut said = format!("\x1b[1m{}\x1b[0m, {pictures} pictures\r\n", self.name);
            let mut line = |what: &str, times: &mut Vec<u64>| {
                times.sort_unstable();
                let Some(worst) = times.last() else { return };
                let (middle, most) = (times[times.len() / 2], times[times.len() * 99 / 100]);
                let [middle, most, worst] = [middle, most, *worst].map(|ns| ns as f64 / 1e6);
                let _ = write!(said, " {what:<21}{middle:6.1}{most:6.1}{worst:6.1}\r\n");
            };
            line("picture to picture", &mut self.between);
            line("until drawn", &mut self.own);
            line("until the GPU is done", &mut self.done);
            line("from touch: drawn", &mut self.drawn);
            line("from touch: GPU done", &mut self.shown);
            self.begins("");
            (pictures >= FEW).then_some(said)
        }
    }

    pub(in crate::view) fn told(number: u16, said: &[u8]) -> bool {
        if number != NUMBER {
            return false;
        }
        let came = COUNTS.with_borrow_mut(|counts| {
            let came = counts.ends().filter(|_| said.is_empty());
            counts.begins(&String::from_utf8_lossy(said));
            came
        });
        if let Some(came) = came {
            program::told(NUMBER, &came);
        }
        true
    }

    /// Whether one more picture is wanted for it, after which the count is over.
    pub(in crate::view) fn takes(input: &Input) -> bool {
        let Input::Pointer(pointer) = input else {
            return false;
        };
        COUNTS.with_borrow_mut(|counts| {
            counts.takes(pointer.deed);
            counts.is_lifted
        })
    }

    pub(in crate::view) fn frame(now: u64) {
        COUNTS.with_borrow_mut(|counts| {
            counts.begun = clock();
            // A finger that rests asks for no picture: the next is not late.
            let last = counts.last.replace(now).filter(|_| !counts.is_finger);
            let between = last.map(|last| now.saturating_sub(last));
            counts.between.extend(between);
        });
    }

    pub(in crate::view) fn drawn(gpu: &Gpu) {
        let now = clock();
        let (turn, begun, touch) = COUNTS.with_borrow_mut(|counts| {
            let (begun, touch) = (counts.begun, counts.touch.take());
            counts.own.push(now - begun);
            counts.drawn.extend(touch.map(|touch| now - touch));
            (counts.turn, begun, touch)
        });
        let wakes = GIVEN.with_borrow_mut(|(given, wakes)| {
            given.push((gpu.queue(), turn, begun, touch));
            wakes.take()
        });
        if let Some(wakes) = wakes {
            wakes.wake();
        }
    }

    /// Whether a finger's count is over now; then it was told.
    pub(in crate::view) fn is_over() -> bool {
        let came = COUNTS.with_borrow_mut(|counts| {
            let is_over = std::mem::take(&mut counts.is_lifted);
            if is_over { counts.ends() } else { None }
        });
        came.is_some_and(|came| {
            program::told(NUMBER, &came);
            true
        })
    }
}

pub(super) use counts::{begins, drawn, frame, is_over, takes, told};
