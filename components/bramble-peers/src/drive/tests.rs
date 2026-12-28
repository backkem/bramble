//! Two peers moved by [`drive`] as a device moves them: each `next` and each task that drives a link is a task of its own,
//! polled only once woken, and the calls it has in flight are counted, with the task that polled them.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Wake;

use super::*;

/// What one place has in flight, and what it said.
#[derive(Default)]
struct Side {
    /// Datagrams that came and were not received yet.
    came: RefCell<VecDeque<(Vec<u8>, SocketAddr)>>,
    receiver: Cell<Option<Waker>>,
    timer: Cell<Option<(Instant, Waker)>>,
    /// The kinds of the calls begun and not dropped.
    flying: RefCell<Vec<&'static str>>,
    /// The tasks that polled one.
    tasks: RefCell<BTreeSet<usize>>,
    /// Done as a call that is not over is dropped: a cancelling waits, and the device runs meanwhile.
    as_it_waits: RefCell<Option<Box<dyn Fn()>>>,
    waited: Cell<u32>,
    said: RefCell<Vec<String>>,
    /// Sends take until this is false.
    stuck: Cell<bool>,
}

struct Net {
    now: Cell<Instant>,
    sides: [Side; 2],
}

fn address(i: usize) -> SocketAddr {
    ["127.0.0.1:1000", "127.0.0.2:2000"][i].parse().unwrap()
}

/// One call in flight at a side: `ready` is asked at each poll.
struct Call<F> {
    net: Rc<Net>,
    me: usize,
    kind: &'static str,
    over: bool,
    ready: F,
}

impl<F: Unpin> Call<F> {
    fn new(net: &Rc<Net>, me: usize, kind: &'static str, ready: F) -> Pin<Box<Self>> {
        net.sides[me].flying.borrow_mut().push(kind);
        let (net, over) = (net.clone(), false);
        Box::pin(Call {
            net,
            me,
            kind,
            over,
            ready,
        })
    }
}

impl<T, F: FnMut(&Net, &Waker) -> Option<T> + Unpin> Future for Call<F> {
    type Output = T;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let call = &mut *self;
        let task = cx.waker().data() as usize;
        (call.net.sides[call.me].tasks.borrow_mut()).insert(task);
        match (call.ready)(&call.net, cx.waker()) {
            Some(t) => {
                call.over = true;
                Poll::Ready(t)
            }
            None => Poll::Pending,
        }
    }
}

impl<F> Drop for Call<F> {
    fn drop(&mut self) {
        let side = &self.net.sides[self.me];
        let mut flying = side.flying.borrow_mut();
        let at = flying.iter().position(|k| *k == self.kind).unwrap();
        flying.remove(at);
        drop(flying);
        if !self.over
            && let Some(f) = side.as_it_waits.borrow().as_ref()
        {
            side.waited.set(side.waited.get() + 1);
            f();
        }
    }
}

struct Fake(Rc<Net>, usize);

impl Place for Fake {
    fn now(&self) -> Instant {
        self.0.now.get()
    }
    fn say(&self, words: &str) {
        self.0.sides[self.1].said.borrow_mut().push(words.into());
    }
    fn receive(&self) -> Boxed<Option<Datagram>> {
        let me = self.1;
        Call::new(&self.0, me, "receive", move |net: &Net, w: &Waker| {
            let side = &net.sides[me];
            side.receiver.set(Some(w.clone()));
            side.came.borrow_mut().pop_front().map(Some)
        })
    }
    /// Over at the second poll, as a call that had to wait.
    fn send(&self, to: SocketAddr, bytes: Vec<u8>) -> Boxed<()> {
        let me = self.1;
        let mut asked = false;
        Call::new(&self.0, me, "send", move |net: &Net, w: &Waker| {
            if !std::mem::replace(&mut asked, true) || net.sides[me].stuck.get() {
                w.wake_by_ref();
                return None;
            }
            let other = &net.sides[1 - me];
            if to == address(1 - me) {
                (other.came.borrow_mut()).push_back((bytes.clone(), address(me)));
                if let Some(w) = other.receiver.take() {
                    w.wake();
                }
            }
            Some(())
        })
    }
    fn wait_until(&self, at: Instant) -> Boxed<()> {
        let me = self.1;
        Call::new(&self.0, me, "timer", move |net: &Net, w: &Waker| {
            net.sides[me].timer.set(Some((at, w.clone())));
            (net.now.get() >= at).then_some(())
        })
    }
}

struct Flag(AtomicBool);

impl Wake for Flag {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// A task of the device.
struct Task<T> {
    work: Boxed<T>,
    flag: Arc<Flag>,
    waker: Waker,
}

impl<T> Task<T> {
    fn new(work: Boxed<T>) -> Self {
        let flag = Arc::new(Flag(AtomicBool::new(true)));
        let waker = Waker::from(flag.clone());
        Task { work, flag, waker }
    }

    /// Whether it was woken, and what it ended with.
    fn run(&mut self) -> (bool, Option<T>) {
        if !self.flag.0.swap(false, Ordering::Relaxed) {
            return (false, None);
        }
        match self
            .work
            .as_mut()
            .poll(&mut Context::from_waker(&self.waker))
        {
            Poll::Ready(t) => (true, Some(t)),
            Poll::Pending => (true, None),
        }
    }
}

/// The meeting's part of one peer.
struct Held {
    peer: Option<Rc<Wire<Fake>>>,
    next: Option<Task<Option<Event>>>,
    driver: Rc<RefCell<Option<Task<()>>>>,
    /// The channels that opened.
    open: usize,
    got: Vec<Vec<u8>>,
    ended: bool,
}

struct Device {
    net: Rc<Net>,
    held: [Held; 2],
}

impl Device {
    fn new() -> Device {
        // As wasm, the tests share a thread, and so what the one before left to be said.
        unsaid();
        let net = Rc::new(Net {
            now: Cell::new(Instant::now()),
            sides: [Side::default(), Side::default()],
        });
        let held = [0, 1].map(|i| {
            let link = Link::new(net.now.get(), address(i), &[], [0; 12]).unwrap();
            Held {
                peer: Some(Rc::new(Wire::new(Some((
                    link,
                    Fake(net.clone(), i),
                    Vec::new(),
                ))))),
                next: None,
                driver: Rc::default(),
                open: 0,
                got: Vec::new(),
                ended: false,
            }
        });
        Device { net, held }
    }

    fn peer(&self, i: usize) -> &Wire<Fake> {
        self.held[i].peer.as_ref().unwrap()
    }

    fn send(&self, i: usize, data: &[u8]) {
        self.peer(i).ask(|l| assert!(l.send(2, false, data)));
    }

    /// Runs what is woken, once each; whether anything was.
    fn run(&mut self) -> bool {
        let mut ran = false;
        for i in 0..2 {
            let held = &mut self.held[i];
            if let Some(peer) = &held.peer
                && held.next.is_none()
                && !held.ended
            {
                let (peer, driver) = (peer.clone(), held.driver.clone());
                held.next = Some(Task::new(Box::pin(async move {
                    peer.next(|work| *driver.borrow_mut() = Some(Task::new(work)))
                        .await
                })));
            }
            let (woken, event) = held.next.as_mut().map_or((false, None), Task::run);
            ran |= woken;
            if event.is_some() {
                held.next = None;
            }
            let mut driver = held.driver.borrow_mut();
            let (woken, over) = driver.as_mut().map_or((false, None), Task::run);
            ran |= woken;
            if over.is_some() {
                *driver = None;
            }
            drop(driver);
            match event {
                Some(Some(e)) => self.hear(i, e),
                Some(None) => self.held[i].ended = true,
                None => {}
            }
        }
        ran
    }

    fn hear(&mut self, i: usize, e: Event) {
        let ask = |f: &dyn Fn(&mut Link)| {
            if let Some(p) = &self.held[1 - i].peer {
                p.ask(f);
            }
        };
        match e {
            Event::Description { offer, sdp } => ask(&|l| {
                l.set_remote(offer, &sdp);
                if offer {
                    l.describe(false);
                }
            }),
            Event::Candidate(line) => ask(&|l| l.add_candidate(&line)),
            Event::ChannelOpen(_) => self.held[i].open += 1,
            Event::Message { data, .. } => self.held[i].got.push(data),
        }
    }

    /// Runs until nothing is woken, then lets the time of the next timer come.
    fn step(&mut self) {
        while self.run() {}
        let timers = self.net.sides.each_ref().map(|s| {
            let timer = s.timer.take();
            s.timer.set(timer.clone());
            timer
        });
        let Some(next) = timers.iter().flatten().map(|(at, _)| *at).min() else {
            return;
        };
        self.net.now.set(next.max(self.net.now.get()));
        for (side, timer) in self.net.sides.iter().zip(timers) {
            if let Some((at, waker)) = timer
                && at <= next
            {
                side.timer.set(None);
                waker.wake();
            }
        }
    }

    fn linked() -> Device {
        let mut d = Device::new();
        d.peer(0).ask(|l| l.describe(true));
        for _ in 0..2_000 {
            if d.held.iter().all(|h| h.open == 3) {
                return d;
            }
            d.step();
        }
        panic!("no link");
    }

    /// Everything a side's link held is let go: its task, its calls, its place.
    fn let_go(&self, i: usize) -> bool {
        self.held[i].driver.borrow().is_none() && self.net.sides[i].flying.borrow().is_empty()
    }
}

/// Every call of a link is polled by the one task that drives it, however many `next`s wait and return meanwhile: a
/// call that changes tasks ends the device on wasmtime 50 (decision 0067, section 11.16).
#[test]
fn a_link_is_moved_by_one_task_alone() {
    let mut d = Device::linked();
    for n in 0..200u8 {
        d.send(0, &[n; 1200]);
        d.send(1, &[n; 300]);
        d.step();
    }
    for _ in 0..50 {
        d.step();
    }
    let sent = |len| (0..200u8).map(|n| vec![n; len]).collect::<Vec<_>>();
    assert_eq!(d.held[1].got, sent(1200));
    assert_eq!(d.held[0].got, sent(300));
    for side in &d.net.sides {
        assert_eq!(side.tasks.borrow().len(), 1);
    }
}

/// What the meeting asks while a call of the link's waits (a timer put off is cancelled) is done, in order.
#[test]
fn what_is_asked_while_a_call_waits_is_done() {
    let mut d = Device::linked();
    let peer = Rc::downgrade(d.held[0].peer.as_ref().unwrap());
    let sent = Rc::new(Cell::new(0u8));
    let count = sent.clone();
    *d.net.sides[0].as_it_waits.borrow_mut() = Some(Box::new(move || {
        if let Some(peer) = peer.upgrade()
            && count.get() < 50
        {
            count.set(count.get() + 1);
            peer.ask(|l| assert!(l.send(2, false, &[count.get(); 900])));
        }
    }));
    for n in 0..100u8 {
        d.send(1, &[n; 500]);
        d.step();
    }
    for _ in 0..20 {
        d.step();
    }
    assert!(sent.get() > 0, "no call was dropped before its end");
    let all: Vec<_> = (1..=sent.get()).map(|n| vec![n; 900]).collect();
    assert_eq!(d.held[1].got, all);
}

/// A peer given up while it receives, sends and waits for the time, and while a `next` waits: the meeting drops the
/// `next` and then the peer; the task ends at once, its calls and its socket with it.
#[test]
fn a_peer_given_up_lets_everything_go() {
    let mut d = Device::linked();
    while d.run() {}
    d.net.sides[0].stuck.set(true);
    d.send(0, b"on its way");
    d.run();
    let mut flying = d.net.sides[0].flying.borrow().clone();
    flying.sort_unstable();
    assert_eq!(flying, ["receive", "send", "timer"]);
    assert!(d.held[0].next.is_some(), "no `next` waits");
    let holds = Rc::strong_count(&d.net);
    d.held[0].next = None;
    d.held[0].peer = None;
    // Nothing is cancelled in the drop itself, which may not wait; the task was woken by it.
    assert_eq!(d.net.sides[0].flying.borrow().len(), 3);
    let mut driver = d.held[0].driver.borrow_mut().take().unwrap();
    assert_eq!(driver.run(), (true, Some(())));
    drop(driver);
    assert!(d.let_go(0));
    // Its place, the socket in it, and three calls that held it.
    assert_eq!(Rc::strong_count(&d.net), holds - 4);
    assert!(!d.net.sides[0].said.borrow().join("\n").contains("unlinked"));
}

/// A peer given up before it opened says why, once, and one whose `next` was never asked has nothing to let go.
#[test]
fn a_peer_given_up_before_it_opened_says_so() {
    let mut d = Device::new();
    d.peer(0).ask(|l| l.describe(true));
    d.run();
    d.held[0].next = None;
    d.held[0].peer = None;
    while d.held[0].driver.borrow().is_some() {
        assert!(d.run());
    }
    assert!(d.let_go(0));
    let said = d.net.sides[0].said.borrow().join("\n");
    assert_eq!(said.matches("peers-unlinked").count(), 1, "{said}");

    let d = Device::new();
    let net = d.net.clone();
    drop(d);
    assert_eq!(Rc::strong_count(&net), 1);
    assert_eq!(unsaid().len(), 2);
}

/// A link that nobody answers ends by itself: its `next` returns none, its words are said once, and everything is let
/// go while the meeting still holds the peer.
#[test]
fn a_link_that_ends_lets_everything_go() {
    let mut d = Device::new();
    d.peer(0).ask(|l| l.describe(true));
    let born = d.net.now.get();
    // Its offer never arrives.
    d.held[1].ended = true;
    while !d.held[0].ended {
        assert!(d.net.now.get() < born + crate::GIVE_UP * 2);
        d.step();
    }
    assert!(d.let_go(0));
    drop(d.held[0].peer.take());
    assert!(unsaid().is_empty());
    let said = d.net.sides[0].said.borrow().join("\n");
    assert_eq!(said.matches("peers-unlinked").count(), 1, "{said}");
    assert_eq!(said.matches("peers-over").count(), 1, "{said}");
}
