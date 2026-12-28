//! What moves a link: [`Wire`] is one peer connection as the meeting holds it, `drive` the one task that moves it,
//! [`Place`] what a device gives that task (a socket, a clock, stdout). No bindings here, so it is tested natively.

use std::cell::{Cell, RefCell};
use std::future::{Future, poll_fn};
use std::net::SocketAddr;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use crate::{Event, Link, Note};

/// How much later than its timer a link's deadline may be before the timer is another.
const PUT_OFF: Duration = Duration::from_millis(20);

/// A call in flight. Dropping it cancels it, which may wait.
pub(crate) type Boxed<T> = Pin<Box<dyn Future<Output = T>>>;

/// A name being looked up, with its port as a line says it, and the address found.
pub(crate) type Lookup = (String, Boxed<Option<SocketAddr>>);

/// A datagram, and where it came from.
pub(crate) type Datagram = (Vec<u8>, SocketAddr);

/// Where a link is: its socket and its clock. Dropped with the last call of it, the socket goes.
pub(crate) trait Place: 'static {
    /// The time.
    fn now(&self) -> Instant;
    /// Says one line. May wait.
    fn say(&self, words: &str);
    /// The next datagram; none once the socket failed.
    fn receive(&self) -> Boxed<Option<Datagram>>;
    /// Sends one datagram; one that cannot be sent now is lost, as on any network.
    fn send(&self, to: SocketAddr, bytes: Vec<u8>) -> Boxed<()>;
    /// Ends at `at`.
    fn wait_until(&self, at: Instant) -> Boxed<()>;
}

/// One peer: its link, and who waits for it to move. The link is never borrowed across a call that may wait: such a
/// call lets the device be given its frames meanwhile, and they ask for the link too.
struct State<P> {
    /// None once the meeting gave it up.
    link: RefCell<Option<Link>>,
    /// What [`drive`] is given, until the first `next` starts it.
    start: Cell<Option<Start<P>>>,
    driver: Cell<Option<Waker>>,
    next: Cell<Option<Waker>>,
    /// Its end is said, and a `next` may tell of it.
    said: Cell<bool>,
}

/// What [`drive`] is given.
struct Start<P> {
    place: P,
    lookups: Vec<Lookup>,
}

impl<P> State<P> {
    fn with<R>(&self, f: impl FnOnce(&mut Link) -> R) -> Option<R> {
        self.link.borrow_mut().as_mut().map(f)
    }

    /// Wakes a `next` that something waits for.
    fn tell(&self) {
        if self.with(|l| l.has_event() || (l.is_over() && self.said.get())) == Some(true)
            && let Some(w) = self.next.take()
        {
            w.wake();
        }
    }
}

/// One peer connection.
pub(crate) struct Wire<P: Place>(Rc<State<P>>);

thread_local! {
    /// The words of links dropped without a channel, to be said by an asynchronous call: writing to
    /// stdout may wait, and a resource's drop may not.
    static UNSAID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The words of links dropped without a channel since it was last asked.
pub(crate) fn unsaid() -> Vec<String> {
    UNSAID.with_borrow_mut(std::mem::take)
}

impl<P: Place> Drop for Wire<P> {
    /// Lets the link go; [`drive`] ends, and what it has in flight with it. (Dropping that here would trap: it cancels
    /// a call, which may wait; decision 0067, section 11.13.)
    fn drop(&mut self) {
        let link = self.0.link.take();
        // Given up by the meeting before it ended by itself: said once, as an end is.
        if let Some(link) = link
            && link.opened().is_none()
            && !self.0.said.get()
        {
            UNSAID.with_borrow_mut(|u| u.push(unlinked(&link)));
        }
        for w in [self.0.driver.take(), self.0.next.take()]
            .into_iter()
            .flatten()
        {
            w.wake();
        }
    }
}

impl<P: Place> Wire<P> {
    /// A peer of `link` at `place`, with the names of STUN servers to look up; none: a peer that is over already.
    pub(crate) fn new(made: Option<(Link, P, Vec<Lookup>)>) -> Self {
        let (link, start) = match made {
            Some((link, place, lookups)) => (Some(link), Some(Start { place, lookups })),
            None => (None, None),
        };
        Wire(Rc::new(State {
            link: RefCell::new(link),
            start: Cell::new(start),
            driver: Cell::new(None),
            next: Cell::new(None),
            said: Cell::new(false),
        }))
    }

    /// Does as the meeting asked, and lets [`drive`] send what that made.
    pub(crate) fn ask(&self, f: impl FnOnce(&mut Link)) {
        self.0.with(f);
        if let Some(w) = self.0.driver.take() {
            w.wake();
        }
        self.0.tell();
    }

    /// The next event; none once the link is over. The first call begins the task that moves the link, by `spawn`: a
    /// task of that call's, which goes on after it returned. (Given up before it returned, it takes the link with
    /// it; the meeting does that only as it gives up the peer.)
    pub(crate) async fn next(&self, spawn: impl FnOnce(Boxed<()>)) -> Option<Event> {
        if let Some(start) = self.0.start.take() {
            spawn(Box::pin(drive(self.0.clone(), start)));
        }
        poll_fn(|cx| {
            let found = self.0.with(|l| match l.poll_event() {
                None if !l.is_over() || !self.0.said.get() => None,
                event => Some(event),
            });
            match found {
                None => Poll::Ready(None),
                Some(Some(event)) => Poll::Ready(event),
                Some(None) => {
                    self.0.next.set(Some(cx.waker().clone()));
                    Poll::Pending
                }
            }
        })
        .await
    }
}

/// Addresses as a line says them: comma-separated, or `none`.
fn listed(addresses: &[SocketAddr]) -> String {
    if addresses.is_empty() {
        return "none".to_owned();
    }
    let all: Vec<String> = addresses.iter().map(SocketAddr::to_string).collect();
    all.join(",")
}

/// What a link that ended, or was dropped, without a channel says: what each side offered, and
/// why that may be.
fn unlinked(link: &Link) -> String {
    let why = if link.heard().is_empty() {
        "it heard no address it can use: a browser offers only an mDNS name, and is learnt from \
         its checks, which reach the box only from an address its grant names (--way-out: \
         `loopback` for a browser on this machine, the LAN's prefix for one on the LAN)"
    } else {
        "no pair of these candidates worked before the link ended. Behind routers that each give \
         every destination a port of its own, at both ends, a link needs a relay server (TURN), \
         which a box does not have; an address the box's grant does not name (--way-out) is \
         neither reached nor heard"
    };
    format!(
        "peers-unlinked offered={} heard={}: {why}",
        listed(link.offered()),
        listed(link.heard())
    )
}

fn counters(c: crate::Counters) -> String {
    format!(
        "sent={} sent-bytes={} received={} received-bytes={}",
        c.sent, c.sent_bytes, c.received, c.received_bytes
    )
}

/// What a link has in flight.
struct Flight<P> {
    place: P,
    /// The socket failed: it receives no more, and ICE gives the link up in time.
    deaf: bool,
    receiving: Option<Boxed<Option<Datagram>>>,
    sending: Option<Boxed<()>>,
    timer: Option<(Instant, Boxed<()>)>,
    /// Names of STUN servers being looked up.
    lookups: Vec<Lookup>,
    opened: bool,
}

/// Moves a link until it is over or given up: its socket, its timer, its lookups and its words. It is one task, begun
/// by the first `next` and going on after that returned, and what it has in flight never leaves it. A call that one
/// `next` began and the following one waited for is taken from a task that its answer may already have woken, and
/// wasmtime 50 ends the device over that ("delivering non-present event"; decision 0067, section 11.16).
async fn drive<P: Place>(state: Rc<State<P>>, start: Start<P>) {
    let mut flight = Flight {
        place: start.place,
        deaf: false,
        receiving: None,
        sending: None,
        timer: None,
        lookups: start.lookups,
        opened: false,
    };
    poll_fn(|cx| poll_drive(&state, &mut flight, cx)).await;
    for words in unsaid() {
        flight.place.say(&words);
    }
}

/// What the link has to say since it was last asked, and whether it is over.
fn news(link: &mut Link, opened: &mut bool) -> (Vec<String>, bool) {
    let mut said = Vec::new();
    while let Some(note) = link.poll_note() {
        said.push(match note {
            Note::Reflexive {
                server,
                mapped,
                candidate,
            } => format!(
                "peers-gathered server={server} mapped={mapped} candidate={}",
                candidate.map_or_else(|| "same".to_owned(), |l| l.replace(' ', "_"))
            ),
            Note::Silent { server } => format!(
                "peers-ungathered server={server} tries={}: no answer; the link does \
                 without it",
                crate::STUN_TRIES
            ),
        });
    }
    if !*opened && let Some((after, c)) = link.opened() {
        *opened = true;
        said.push(format!(
            "peers-open after-ms={} {}",
            after.as_millis(),
            counters(c)
        ));
    }
    if link.is_over() {
        if link.opened().is_none() {
            said.push(unlinked(link));
        }
        said.push(format!("peers-over {}", counters(link.counters())));
    }
    (said, link.is_over())
}

/// Does all that can be done now; ready once there is nothing more to do for this link.
fn poll_drive<P: Place>(state: &State<P>, s: &mut Flight<P>, cx: &mut Context<'_>) -> Poll<()> {
    // First, so that what is asked while a call below waits is not missed.
    state.driver.set(Some(cx.waker().clone()));
    loop {
        let Some((said, over)) = state.with(|l| news(l, &mut s.opened)) else {
            return Poll::Ready(());
        };
        if over {
            state.said.set(true);
        }
        for words in said {
            s.place.say(&words);
        }
        state.tell();
        if over {
            return Poll::Ready(());
        }
        let mut moved = false;
        let mut i = 0;
        while let Some((name, lookup)) = s.lookups.get_mut(i) {
            if let Poll::Ready(found) = lookup.as_mut().poll(cx) {
                s.place.say(&match found {
                    Some(at) => format!("peers-looked-up server={name} address={at}"),
                    None => format!(
                        "peers-ungathered server={name} lookup=failed: the name found no \
                         address; the link does without it"
                    ),
                });
                state.with(|l| l.server_known(found));
                // The lookup is over: its finished future goes.
                drop(s.lookups.remove(i));
                moved = true;
            } else {
                i += 1;
            }
        }
        if s.sending.is_none()
            && let Some((to, bytes)) = state.with(Link::poll_transmit).flatten()
        {
            s.sending = Some(s.place.send(to, bytes));
        }
        if let Some(f) = s.sending.as_mut()
            && f.as_mut().poll(cx).is_ready()
        {
            s.sending = None;
            moved = true;
        }
        if s.receiving.is_none() && !s.deaf {
            s.receiving = Some(s.place.receive());
        }
        if let Some(f) = s.receiving.as_mut()
            && let Poll::Ready(r) = f.as_mut().poll(cx)
        {
            s.receiving = None;
            moved = true;
            match r {
                Some((data, from)) => {
                    let now = s.place.now();
                    state.with(|l| l.receive(now, from, &data));
                }
                None => s.deaf = true,
            }
        }
        let Some(deadline) = state.with(|l| l.deadline()) else {
            continue;
        };
        // A deadline that was put off takes its timer with it, or that would wake the box for
        // nothing; but for a little, or every datagram of many would cost a timer (decision 0110).
        let stands = |at: Instant| at <= deadline && deadline.duration_since(at) < PUT_OFF;
        if !s.timer.as_ref().is_some_and(|(at, _)| stands(*at)) {
            s.timer = Some((deadline, s.place.wait_until(deadline)));
        }
        if let Some((_, f)) = s.timer.as_mut()
            && f.as_mut().poll(cx).is_ready()
        {
            s.timer = None;
            let now = s.place.now();
            state.with(|l| l.timeout(now));
            moved = true;
        }
        if !moved {
            return Poll::Pending;
        }
    }
}

#[cfg(test)]
mod tests;
