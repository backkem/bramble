//! What a box knows of its mesh, as state an embedder draws (decision 0092): the apps the mesh
//! runs and the name a browser on this machine opens each by, the boxes, the objects this box
//! holds, and the port opened for the machine's browser.
//!
//! With [`Settings::overview`](crate::Settings::overview) on, the host asks its node `overview`
//! and `objects` once it booted and again whenever a line of the node says that something of them
//! may have changed, at the box's next step and at most three times a second, and calls
//! [`Console::overview`](crate::Console::overview) when what it was answered differs from what it
//! last gave. Each call gives the whole state: an embedder keeps the last one and draws it. The
//! answers to the host's own asking are not said on the console.
//!
//! **It is this box's view.** A box it is not linked to is as it last heard it; an app is ready
//! where this box's own layer 7 router would send a request now. Nothing is asked of another box.

use std::collections::{BTreeMap, VecDeque};
use std::net::SocketAddr;
use std::time::{Duration, Instant, SystemTime};

/// How long after one asking the next waits, at least.
pub(crate) const LOOK_EVERY: Duration = Duration::from_millis(300);

/// How long after one asking the next comes by itself while a box is to run an app and does not.
const SHORT_EVERY: Duration = Duration::from_secs(5);

/// The box's view of its mesh.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Overview {
    /// The apps the mesh's desired state wants, by name. Empty for a box in no mesh.
    pub apps: Vec<App>,
    /// The boxes that are members, this one first, then by node id. Empty for a box in no mesh.
    pub boxes: Vec<Peer>,
    /// The objects on this box.
    pub objects: Objects,
    /// The port opened for this machine's browser ([`Settings::localhost`](crate::Settings::localhost)).
    pub browser: Browser,
    /// Whether the box left its mesh for good.
    pub left: Left,
}

impl Overview {
    /// What a browser on this machine opens `app` by: `http://noticeboard.localhost:47080/`.
    /// `None` while the port is not open, or for an app no name leads to.
    pub fn url(&self, app: &App) -> Option<String> {
        match (&self.browser, &app.host) {
            (Browser::Open(at), Some(host)) => Some(format!("http://{host}:{}/", at.port())),
            _ => None,
        }
    }
}

/// An app of the mesh.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct App {
    /// Its name: its Deployment's (`board`).
    pub name: String,
    /// The host a browser on this machine names it by, `noticeboard.localhost`: the name it states
    /// for people (its LAN name), or its own. `None`: it serves no HTTP, or another app has
    /// both names.
    pub host: Option<String>,
    /// How many replicas its Deployment wants.
    pub wanted: u16,
    /// The boxes whose replica this box's router would send a request to now, by node id. None
    /// while it starts, or while the boxes that run it are away.
    pub ready: Vec<String>,
    /// The boxes it is placed on now, by node id: each is to run a replica, and starts one if it
    /// runs none. Empty with replicas wanted: no box of the mesh can run it.
    pub placed: Vec<String>,
    /// Why **this box** does not run the replica it is to run, in its node's words, since its last
    /// one was ready: `image-absent`, `image-refused: <why>`, `not ready in time`. It tries again
    /// by itself. What failed on another box is not known here (decision 0092).
    pub failed: Option<String>,
}

impl App {
    /// Whether it answers now: a replica is ready somewhere this box reaches.
    pub fn opens(&self) -> bool {
        self.host.is_some() && !self.ready.is_empty()
    }

    /// The boxes that are to run it and do not yet: starting it, failing to, or away (their
    /// [`Peer::state`]). None of them and nothing ready: it is not running, and will not.
    pub fn starting(&self) -> impl Iterator<Item = &str> {
        let placed = self.placed.iter().filter(|n| !self.ready.contains(n));
        placed.map(String::as_str)
    }
}

/// A box of the mesh, as this one sees it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Peer {
    /// Its node id, 64 hex digits.
    pub node: String,
    /// It is this box.
    pub own: bool,
    /// The name it gives itself (decision 0093), if it gives one: plain text of at most 32
    /// characters that keeps the rule of [`Name`](crate::Name). **Nobody checked it**: two boxes may
    /// have one name, and a box may take another's. Show it as text beside the start of `node`, and
    /// tell boxes apart by `node` alone. A box of an older release has none.
    pub name: Option<String>,
    /// Its health.
    pub state: State,
    /// Since when this box has seen it so, by the machine's clock. `None`: it was so when this run
    /// first looked, and since when is not known.
    pub since: Option<SystemTime>,
    /// It said it comes and goes (a phone, a browser's tab: in reserve, decision 0031), so that it
    /// is away is no fault.
    pub reserve: bool,
    /// How app traffic goes to it. `None`: no way was needed or found yet, as between boxes of one
    /// LAN, which reach each other without one, and for this box itself.
    pub way: Option<Way>,
    /// The apps whose replicas it runs and this box could send a request to, by name.
    pub apps: Vec<String>,
}

/// A box's health, as this box's node judges it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum State {
    /// It is heard.
    Up,
    /// It was not heard for a few seconds.
    Suspect,
    /// It is not heard, or said it was leaving. Also a box not heard yet in this run.
    #[default]
    Down,
}

/// How a box at another place is reached (the node's `path` lines, decision 0025).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Way {
    /// By a tunnel of the two.
    Direct,
    /// Through this box, by its node id.
    Through(String),
    /// Not from here, now.
    None,
}

/// Whether the box left its mesh for good
/// ([`Handle::leave_for_good`](crate::Handle::leave_for_good)).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Left {
    /// It did not.
    #[default]
    No,
    /// It was asked to, and its node refused, in these words. It is a member as before.
    Refused(String),
    /// It is no member and can never be one again under its key: it left, or was removed. The
    /// node's words. Stop it and [`forget`](crate::forget()) to join a mesh anew.
    Gone(String),
}

/// The objects on this box. **Not here: how many of the mesh's objects are short of their
/// copies.** No box knows it: a box hears who holds an object while it is copied, and forgets it
/// with the link (decision 0092, "What the node does not know").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Objects {
    /// How many files of objects its disk holds.
    pub held: u64,
    /// Their bytes.
    pub bytes: u64,
    /// Objects written through this box since it started that no second box has confirmed yet:
    /// losing this box now may lose them.
    pub unsafe_here: u64,
    /// Objects this box is to hold a copy of and does not yet hold whole.
    pub owed: u64,
}

/// The port opened for this machine's browser.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Browser {
    /// None was asked for.
    #[default]
    Off,
    /// Asked for, and not open yet: the box's router opens it, once there is one.
    Opening,
    /// Open at this loopback address, and at the same port of `::1` where the machine has it.
    Open(SocketAddr),
    /// Refused, at `127.0.0.1` or at `::1`: why, in words for the box's owner (`port 47080 is in use
    /// by another program`). The box's router tries again by itself, at most a minute later each
    /// time, and this is [`Browser::Open`] once it could (decision 0092).
    Refused(String),
}

/// What the box's router last said of its listener at one of the port's two addresses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Listener {
    #[default]
    Asked,
    Open(SocketAddr),
    /// The machine has no such address: no IPv6.
    Absent,
    Refused(String),
}

/// What the host makes of a line of the node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    /// For the console.
    Say,
    /// The answer to the host's own asking.
    Own,
}

/// What the host keeps to give an [`Overview`]: the last one given, what it is asking and when it
/// may ask again.
pub(crate) struct View {
    on: bool,
    shown: Overview,
    next: Overview,
    /// The `overview` and `objects` lines typed and not yet answered, whose they are: the node
    /// answers lines in their order.
    asked: VecDeque<Heard>,
    /// How many answers of the host's own are outstanding.
    own: usize,
    /// Which of [`ASKED`] may have another answer than the last.
    dirty: [bool; 2],
    /// The ways and the failures the node's lines said, by node id and by app.
    ways: BTreeMap<String, Way>,
    failed: BTreeMap<String, String>,
    /// The port at `127.0.0.1` and at `::1`.
    port: [Listener; 2],
    given: bool,
    last: Option<Instant>,
}

impl View {
    pub(crate) fn new(on: bool, browser: bool) -> View {
        let shown = Overview {
            browser: if browser {
                Browser::Opening
            } else {
                Browser::Off
            },
            ..Overview::default()
        };
        View {
            on,
            next: shown.clone(),
            shown,
            asked: VecDeque::new(),
            own: 0,
            dirty: [false; 2],
            ways: BTreeMap::new(),
            failed: BTreeMap::new(),
            port: <[Listener; 2]>::default(),
            given: false,
            last: None,
        }
    }

    /// A line the owner typed for the node: its answer, if it is one of the two, is the owner's.
    pub(crate) fn typed(&mut self, line: &str) {
        if self.on && ASKED.contains(&line.split(' ').find(|w| !w.is_empty()).unwrap_or("")) {
            self.asked.push_back(Heard::Say);
        }
    }

    /// A line the node wrote.
    pub(crate) fn heard(&mut self, line: &str, now: SystemTime) -> Heard {
        if !self.on {
            return Heard::Say;
        }
        let kind = line.split(' ').next().unwrap_or("");
        if kind != "reply" {
            for (dirty, kinds) in self.dirty.iter_mut().zip(CHANGES) {
                *dirty |= kinds.contains(&kind);
            }
            self.said(kind, line);
            return Heard::Say;
        }
        let command = field(line, "command").unwrap_or("");
        if !ASKED.contains(&command) {
            // An `enter`, a `join`, an `app-apply`: what it changed is said by a line of its own,
            // but for a box that is a mesh of one.
            self.dirty[0] = true;
            if let ("leave", Some(why)) = (command, field(line, "refused")) {
                self.next.left = Left::Refused(plain(why));
            }
            return Heard::Say;
        }
        let whose = self.asked.pop_front().unwrap_or(Heard::Say);
        if whose == Heard::Own {
            self.own = self.own.saturating_sub(1);
            if field(line, "refused").is_none() {
                self.take(command, line, now);
            }
        }
        whose
    }

    /// What a line of the node's own says that its answers do not.
    fn said(&mut self, kind: &str, line: &str) {
        let get = |key: &str| field(line, key).map(plain);
        match (kind, get("app"), get("peer")) {
            ("replica-failed" | "app-cannot-run", Some(app), _) => {
                let why: Vec<String> = [get("reason"), get("why")].into_iter().flatten().collect();
                if !why.is_empty() {
                    self.failed.insert(app, why.join(": "));
                }
            }
            ("replica-ready", Some(app), _) => {
                self.failed.remove(&app);
            }
            ("path", _, Some(peer)) => {
                let way = match (get("via").as_deref(), get("relay")) {
                    (Some("direct"), _) => Way::Direct,
                    (Some("relay"), Some(by)) => Way::Through(by),
                    _ => Way::None,
                };
                self.ways.insert(peer, way);
            }
            ("removed", ..) => {
                self.next.left = Left::Gone(get("words").unwrap_or_default());
            }
            _ => {}
        }
    }

    /// The box's router said of the port what `kind` and `fields` say, if it is of the port.
    pub(crate) fn router(&mut self, kind: &str, fields: &[(String, String)]) {
        let get = |key: &str| {
            fields
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };
        let Some(at) = get("listen").and_then(|a| a.parse::<SocketAddr>().ok()) else {
            return;
        };
        let said = match kind {
            "uplink-forward-listening" => Listener::Open(at),
            // With `from` it is one connection that was refused, not the port.
            "uplink-forward-refused" if get("from").is_none() => refused(
                at,
                get("error").or(get("reason")).unwrap_or("no reason given"),
            ),
            _ => return,
        };
        self.port[usize::from(at.is_ipv6())] = said;
        // One port at two addresses: with another program at either, a name would lead to it, so
        // neither is offered.
        self.next.browser = match &self.port {
            [Listener::Refused(why), _] | [_, Listener::Refused(why)] => {
                Browser::Refused(why.clone())
            }
            [Listener::Open(at), Listener::Open(_) | Listener::Absent] => Browser::Open(*at),
            _ => Browser::Opening,
        };
    }

    /// The lines to type to the node now, if it is time to look again.
    pub(crate) fn look(&mut self, now: Instant) -> Vec<&'static str> {
        // Another box takes over from one that is down by its own clock, and nothing says so here.
        let short = self.next.apps.iter().any(|a| a.starting().next().is_some());
        if short && self.last.is_none_or(|l| now >= l + SHORT_EVERY) {
            self.dirty[0] = true;
        }
        let due = self.last.is_none_or(|l| now >= l + LOOK_EVERY);
        if !self.on || self.own > 0 || !due {
            return Vec::new();
        }
        let asked = ASKED.iter().zip(std::mem::take(&mut self.dirty));
        let asked: Vec<&str> = asked.filter(|(_, dirty)| *dirty).map(|(a, _)| *a).collect();
        if !asked.is_empty() {
            self.last = Some(now);
            self.own = asked.len();
            self.asked.extend(asked.iter().map(|_| Heard::Own));
        }
        asked
    }

    /// The state to give, if it is another than the last given.
    pub(crate) fn changed(&mut self) -> Option<&Overview> {
        // What two answers give together is given once both came.
        if !self.on || self.own > 0 || (self.given && self.shown == self.next) {
            return None;
        }
        self.given = true;
        self.shown = self.next.clone();
        Some(&self.shown)
    }

    fn take(&mut self, command: &str, line: &str, now: SystemTime) {
        let count = |key: &str| field(line, key).and_then(|v| v.parse().ok()).unwrap_or(0);
        if command == "objects" {
            self.next.objects = Objects {
                held: count("held"),
                bytes: count("bytes"),
                unsafe_here: count("unsafe"),
                owed: count("owed"),
            };
            return;
        }
        let mut apps: Vec<App> = items(line, "apps").filter_map(app).collect();
        // A failure is of an app this box is to run, while it does not.
        let own = items(line, "boxes")
            .next()
            .and_then(|i| i.split('/').next());
        for app in &mut apps {
            let runs = own.is_some_and(|own| app.ready.iter().any(|n| n == own));
            let away = own.is_some_and(|own| !app.placed.iter().any(|n| n == own));
            if !runs && (!away || app.placed.is_empty()) {
                app.failed = self.failed.get(&app.name).cloned();
            }
        }
        let first = self.next.boxes.is_empty();
        self.next.boxes = items(line, "boxes")
            .enumerate()
            .filter_map(|(n, item)| {
                let mut parts = item.split('/');
                let node = parts.next()?.to_owned();
                let state = match parts.next()? {
                    "up" => State::Up,
                    "suspect" => State::Suspect,
                    _ => State::Down,
                };
                let (mut reserve, mut name) = (false, None);
                for part in parts {
                    match part.strip_prefix("name=") {
                        Some(text) => name = Some(crate::name::said(text)),
                        None => reserve |= part == "reserve",
                    }
                }
                let before = self.next.boxes.iter().find(|b| b.node == node);
                let since = match before {
                    Some(b) if b.state == state => b.since,
                    // Not known of the first look; after it, a box that is new or has changed
                    // did so now.
                    _ => (!first).then_some(now),
                };
                let runs = apps.iter().filter(|a| a.ready.contains(&node));
                Some(Peer {
                    own: n == 0,
                    state,
                    since,
                    reserve,
                    name,
                    way: self.ways.get(&node).cloned(),
                    apps: runs.map(|a| a.name.clone()).collect(),
                    node,
                })
            })
            .collect();
        self.next.apps = apps;
    }
}

/// The node's commands the host asks with.
const ASKED: [&str; 2] = ["overview", "objects"];

/// The kinds of the node's lines after which the answer to each may be another.
const CHANGES: [&[&str]; 2] = [
    &[
        "booted",
        "joined",
        "removed",
        "member-added",
        "member-removed",
        "health",
        "changed",
        "named",
        "endpoint-live",
        "path",
        "replica-start",
        "replica-failed",
        "replica-ready",
        "app-cannot-run",
        "app-stand-in",
        "app-step-back",
    ],
    &[
        "booted",
        "member-added",
        "member-removed",
        "health",
        "stored",
        "safe",
        "replicated",
        "dropped",
        "unavailable",
    ],
];

/// `<name>/<host's label or ->/<wanted>/<ready>/<placed>`, each of the two `<node>+<node>` or empty.
fn app(item: &str) -> Option<App> {
    let mut parts = item.split('/');
    let (name, label, wanted) = (parts.next()?, parts.next()?, parts.next()?);
    let mut nodes = || -> Vec<String> {
        let on = parts.next().unwrap_or("").split('+');
        on.filter(|n| !n.is_empty()).map(str::to_owned).collect()
    };
    Some(App {
        name: name.to_owned(),
        host: (label != "-").then(|| format!("{label}.localhost")),
        wanted: wanted.parse().ok()?,
        ready: nodes(),
        placed: nodes(),
        failed: None,
    })
}

/// The items of a line's list `key`, separated by commas; none for `none`.
fn items<'a>(line: &'a str, key: &str) -> impl Iterator<Item = &'a str> {
    field(line, key)
        .unwrap_or("none")
        .split(',')
        .filter(|i| !i.is_empty() && *i != "none")
}

/// The value of `key` in a line (`... key=value ...`).
pub(crate) fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split(' ')
        .find_map(|word| word.trim_end().strip_prefix(key)?.strip_prefix('='))
}

/// A field's value as the node had it: a line carries a space, and any other byte that is not
/// printable, as `\xNN`.
fn plain(value: &str) -> String {
    let mut out = Vec::new();
    let mut rest = value.as_bytes();
    while let Some((&b, after)) = rest.split_first() {
        let hex = after.strip_prefix(b"x").and_then(|h| h.get(..2));
        let byte = hex
            .filter(|_| b == b'\\')
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(byte.unwrap_or(b));
        rest = match byte {
            Some(_) => after.get(3..).unwrap_or_default(),
            None => after,
        };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What the system's `word` for refusing the listener at `at` means, in words for the box's owner.
/// `::1` the machine does not have (IPv6 off for the address, or the system without it) is told from
/// `::1` taken by that word, and is no refusal: no other program can be there either.
fn refused(at: SocketAddr, word: &str) -> Listener {
    let port = at.port();
    Listener::Refused(match word {
        "address-not-bindable" | "not-supported" if at.is_ipv6() => return Listener::Absent,
        "address-in-use" => format!("port {port} is in use by another program"),
        "host-denied" => {
            format!("port {port} is not one this program may open: the system keeps it")
        }
        word => format!("port {port} could not be opened ({word})"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aa";
    const B: &str = "bb";

    fn at(s: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(s)
    }

    /// One asking, answered with these.
    fn answered(v: &mut View, now: Instant, s: u64, overview: &str) {
        assert_eq!(v.look(now), ASKED);
        assert_eq!(
            v.heard(&format!("reply command=overview {overview}"), at(s)),
            Heard::Own
        );
        assert_eq!(v.changed(), None, "half an answer is not given");
        let objects = "reply command=objects held=3 bytes=40 unsafe=1 owed=2";
        assert_eq!(v.heard(objects, at(s)), Heard::Own);
    }

    #[test]
    fn a_box_is_shown_by_the_name_it_gives_itself() {
        let mut v = View::new(true, false);
        let t = Instant::now();
        v.heard("booted node=aa stored=no", at(0));
        let boxes = format!("boxes={A}/up/reserve/name=Zo%C3%AB%2Fa%2Cb%25,{B}/up apps=none");
        answered(&mut v, t, 0, &boxes);
        let o = v.changed().unwrap();
        let of = |b: &Peer| (b.name.clone(), b.reserve);
        assert_eq!(of(&o.boxes[0]), (Some("Zo\u{eb}/a,b%".to_owned()), true));
        assert_eq!(of(&o.boxes[1]), (None, false));
        // Another name is a reason to look again.
        v.heard("named node=bb name=attic", at(1));
        let boxes = format!("boxes={A}/up,{B}/up/name=attic apps=none");
        v.dirty = [true; 2];
        answered(&mut v, t + LOOK_EVERY, 1, &boxes);
        let o = v.changed().unwrap();
        assert_eq!(of(&o.boxes[1]), (Some("attic".to_owned()), false));
    }

    #[test]
    fn a_change_is_asked_about_and_given_once() {
        let mut v = View::new(true, true);
        let t = Instant::now();
        assert!(v.look(t).is_empty(), "nothing was said yet");
        assert_eq!(v.heard("booted node=aa stored=no", at(0)), Heard::Say);
        let one = format!("boxes={A}/up,{B}/down/reserve apps=board/noticeboard/2/{A}/{A}+{B}");
        answered(&mut v, t, 0, &one);
        let o = v.changed().expect("the first state").clone();
        assert_eq!(o.browser, Browser::Opening);
        assert_eq!(
            o.objects,
            Objects {
                held: 3,
                bytes: 40,
                unsafe_here: 1,
                owed: 2
            }
        );
        let board = &o.apps[0];
        assert_eq!(
            (board.name.as_str(), board.host.as_deref(), board.wanted),
            ("board", Some("noticeboard.localhost"), 2)
        );
        assert!(board.opens());
        assert_eq!(board.starting().collect::<Vec<_>>(), [B]);
        assert_eq!(o.url(board), None, "the port is not open yet");
        assert_eq!((o.boxes[0].own, o.boxes[0].state), (true, State::Up));
        assert_eq!(o.boxes[0].apps, ["board"]);
        assert!(!o.boxes[1].own && o.boxes[1].reserve);
        assert_eq!(o.boxes[1].since, None, "so when the run first looked");
        assert_eq!(v.changed(), None, "given once");

        // The other box came up, and runs the second replica: since now.
        assert_eq!(v.heard("health node=bb state=up", at(9)), Heard::Say);
        assert!(v.look(t).is_empty(), "not again at once");
        let later = t + LOOK_EVERY;
        let two = format!("boxes={A}/up,{B}/up/reserve apps=board/noticeboard/2/{A}+{B}/{A}+{B}");
        answered(&mut v, later, 9, &two);
        let o = v.changed().expect("another state").clone();
        assert_eq!(o.boxes[1].since, Some(at(9)));
        assert_eq!(o.boxes[0].since, None);
        assert_eq!(o.apps[0].ready, [A, B]);
    }

    #[test]
    fn the_owners_own_asking_is_said_and_takes_nothing() {
        let mut v = View::new(true, false);
        let t = Instant::now();
        v.typed("overview");
        v.heard("booted node=aa stored=no", at(0));
        assert_eq!(v.look(t), ASKED);
        let line = "reply command=overview boxes=none apps=none";
        assert_eq!(v.heard(line, at(0)), Heard::Say, "typed first");
        assert_eq!(v.heard(line, at(0)), Heard::Own);
        // A host that shows nothing asks nothing and hides nothing.
        let mut off = View::new(false, false);
        off.typed("objects");
        off.heard("booted node=aa stored=no", at(0));
        assert!(off.look(t).is_empty());
        assert_eq!(off.heard(line, at(0)), Heard::Say);
        assert_eq!(off.changed(), None);
    }

    #[test]
    fn the_port_is_open_where_the_router_says() {
        let mut v = View::new(true, true);
        let f = |k: &str, w: &str| (k.to_owned(), w.to_owned());
        assert_eq!(
            v.changed().map(|o| o.browser.clone()),
            Some(Browser::Opening)
        );
        let four = f("listen", "127.0.0.1:47080");
        let six = f("listen", "[::1]:47080");
        let (listening, not) = ("uplink-forward-listening", "uplink-forward-refused");
        let mut said = |kind: &str, fields: &[(String, String)]| {
            v.router(kind, fields);
            v.changed().map(|o| o.browser.clone())
        };
        let open = Some(Browser::Open(SocketAddr::from(([127, 0, 0, 1], 47_080))));
        let shut = |why: &str| Some(Browser::Refused(why.to_owned()));
        let word = |w: &str| [six.clone(), f("reason", "host-bind"), f("error", w)];
        // Another program at `::1`: no port, though `127.0.0.1` listens.
        assert_eq!(said(listening, std::slice::from_ref(&four)), None);
        let used = shut("port 47080 is in use by another program");
        assert_eq!(said(not, &word("address-in-use")), used);
        // It let go; the router tried again.
        assert_eq!(said(listening, std::slice::from_ref(&six)), open);
        // What the system keeps, and what it has no word of ours for.
        let kept = shut("port 47080 is not one this program may open: the system keeps it");
        assert_eq!(said(not, &[six.clone(), f("reason", "host-denied")]), kept);
        let other = shut("port 47080 could not be opened (out-of-memory)");
        assert_eq!(said(not, &word("out-of-memory")), other);
        // No `::1` on this machine: `127.0.0.1` alone. No `127.0.0.1` is a refusal.
        assert_eq!(said(not, &word("address-not-bindable")), open);
        assert_eq!(said(not, &word("not-supported")), None);
        let mut lacking = word("address-not-bindable");
        lacking[0] = four.clone();
        let none = shut("port 47080 could not be opened (address-not-bindable)");
        assert_eq!(said(not, &lacking), none);
        v.router(listening, &[four]);
        let o = v.changed().expect("open").clone();
        let app = App {
            host: Some("noticeboard.localhost".into()),
            ..App::default()
        };
        assert_eq!(
            o.url(&app).as_deref(),
            Some("http://noticeboard.localhost:47080/")
        );
        assert!(!app.opens(), "no replica is ready");
        // One connection refused says nothing of the port.
        v.router(
            "uplink-forward-refused",
            &[
                f("listen", "127.0.0.1:47080"),
                f("from", "127.0.0.1:5000"),
                f("reason", "forwards-full"),
            ],
        );
        assert_eq!(v.changed(), None);
    }

    #[test]
    fn why_an_app_does_not_run_how_a_box_is_reached_and_why_none_was_left() {
        let mut v = View::new(true, false);
        let t = Instant::now();
        v.heard("booted node=aa stored=no", at(0));
        v.heard("path peer=bb via=relay relay=cc tunnel=p-1", at(0));
        let failed = "replica-failed app=board replica=board-1-1 reason=image-refused why=it\\x20imports\\x20a\\x20disk";
        v.heard(failed, at(0));
        // This box is to run it, and its last words are why it does not.
        answered(&mut v, t, 0, "boxes=aa/up,bb/up apps=board/board/1//aa");
        let o = v.changed().expect("a state").clone();
        let why = "image-refused: it imports a disk";
        assert_eq!(o.apps[0].failed.as_deref(), Some(why));
        assert_eq!(o.apps[0].starting().collect::<Vec<_>>(), [A]);
        assert_eq!(o.boxes[1].way, Some(Way::Through("cc".into())));
        assert_eq!(o.left, Left::No);
        // While one is short, it is asked again with nothing said.
        assert!(v.look(t + LOOK_EVERY).is_empty());
        assert_eq!(v.look(t + SHORT_EVERY), ["overview"]);
        // Placed on the other box since: what failed here is no longer why.
        let moved = "reply command=overview boxes=aa/up,bb/up apps=board/board/1//bb";
        assert_eq!(v.heard(moved, at(5)), Heard::Own);
        assert_eq!(v.changed().expect("moved").apps[0].failed, None);

        let refused = "reply command=leave refused=not\\x20a\\x20member\\x20of\\x20the\\x20mesh";
        assert_eq!(v.heard(refused, at(6)), Heard::Say);
        let left = v.changed().map(|o| o.left.clone());
        assert_eq!(left, Some(Left::Refused("not a member of the mesh".into())));
        v.heard("removed mesh=ab words=taken\\x20back", at(7));
        let left = v.changed().map(|o| o.left.clone());
        assert_eq!(left, Some(Left::Gone("taken back".into())));
        assert_eq!(plain("a\\x2fb\\x"), "a/b\\x");
    }
}
