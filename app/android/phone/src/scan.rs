//! The camera looking for a join code (decision 0090): its pictures on the screen and to the
//! reader of codes, until a code of ours is read, the owner leaves, or it cannot go on.
//!
//! The camera is open only while the app is in front. What it sees is kept nowhere, and what it reads is in no
//! line: a join code is a secret. A code that is another's is said to be one, and the look goes on.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use screens::{Scan, Seen, Standing};

use home::join::is_code;
use home::node::{Node, Turn};

/// How often it is looked whether the look is to go on.
const EVERY: Duration = Duration::from_millis(100);
/// How long it is said that a code was another's.
const SAID: Duration = Duration::from_secs(3);
/// How long the app may be out of the front before the look is given up.
const AWAY: Duration = Duration::from_secs(60);
/// How long until a camera that was lost is opened again, and how often that is done.
const AGAIN: Duration = Duration::from_millis(500);
const LOST: u32 = 3;
/// The least time between two pictures on the screen: some fifteen a second.
const SHOWS: Duration = Duration::from_millis(60);

/// What is heard while the camera looks.
#[derive(Debug)]
pub enum Heard {
    /// The texts of the codes in a picture, at least one.
    Read(Vec<String>),
    /// The camera sees no more, and why.
    Lost(String),
}

/// What the owner sees of the look.
pub struct Sight {
    node: Arc<Node>,
    turn: Turn,
    /// It, and when it had its last picture.
    now: Mutex<(Scan, Option<Instant>)>,
}

impl Sight {
    /// Of the look that `turn` asked for.
    pub fn new(node: &Arc<Node>, turn: Turn) -> Sight {
        Sight {
            node: Arc::clone(node),
            turn,
            now: Mutex::default(),
        }
    }

    /// The camera sees this: upright rows of `width` pixels.
    pub fn sees(&self, width: usize, grey: &[u8]) {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        if now.1.is_some_and(|last| last.elapsed() < SHOWS) {
            return;
        }
        let Some(seen) = u32::try_from(width)
            .ok()
            .and_then(|width| Seen::new(width, grey))
        else {
            return;
        };
        now.0.seen = Some(seen);
        now.1 = Some(Instant::now());
        self.shows(&now.0);
    }

    fn other(&self, other: bool) {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        if now.0.other != other {
            now.0.other = other;
            self.shows(&now.0);
        }
    }

    fn shows(&self, scan: &Scan) {
        self.node
            .goes(self.turn, Some(Standing::Scanning(scan.clone())));
    }

    fn refused(&self, why: &str) {
        self.ends(Standing::Refused(why.into()));
    }

    fn ends(&self, standing: Standing) {
        self.node.goes(self.turn, Some(standing));
    }
}

/// Looks until it has read a code of ours: its text, the camera closed. None when the owner has left, the app
/// has been out of the front for long, or no camera is to be had, which is then said. `here` says whether the
/// app is in front, asked ten times a second; `open` opens the camera, which is closed by being dropped, and says why it
/// cannot in words for the owner, or as another end of it; what comes of it is `heard`.
pub fn find<C>(
    sight: &Sight,
    mut here: impl FnMut() -> bool,
    heard: &Receiver<Heard>,
    mut open: impl FnMut() -> Result<C, Standing>,
) -> Option<String> {
    let mut camera: Option<C> = None;
    let mut lost = 0;
    let mut not_before = Instant::now();
    let mut away: Option<Instant> = None;
    let mut other: Option<Instant> = None;
    while sight.node.asks(sight.turn) {
        if here() {
            away = None;
            if camera.is_none() && Instant::now() >= not_before {
                match open() {
                    Ok(opened) => camera = Some(opened),
                    Err(standing) => {
                        sight.ends(standing);
                        return None;
                    }
                }
            }
        } else {
            camera = None;
            if away.get_or_insert_with(Instant::now).elapsed() > AWAY {
                sight.node.goes(sight.turn, None);
                return None;
            }
        }
        match heard.recv_timeout(EVERY) {
            Ok(Heard::Read(texts)) => {
                if let Some(code) = texts.into_iter().find(|text| is_code(text)) {
                    // Closed before anything else is done.
                    drop(camera);
                    return Some(code);
                }
                other = Some(Instant::now());
                sight.other(true);
            }
            // Android takes it from an app that leaves the front.
            Ok(Heard::Lost(_)) if !here() => camera = None,
            Ok(Heard::Lost(why)) => {
                camera = None;
                lost += 1;
                if lost >= LOST {
                    sight.refused(&format!("The camera stopped: {why}. Scan again."));
                    return None;
                }
                not_before = Instant::now() + AGAIN;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return None,
        }
        if other.is_some_and(|since| since.elapsed() > SAID) {
            other = None;
            sight.other(false);
        }
    }
    None
}

/// How many degrees a camera's pictures are to be turned clockwise to stand on the screen as it is held: `sensor` is what they
/// want on a phone held as it was made to be, and `screen` how far the screen's picture is turned from that, clockwise too.
/// Of a camera at the phone's back, which turns with it.
pub fn turned(sensor: u32, screen: u32) -> u32 {
    (sensor + 360 - screen % 360) % 360
}

/// The rows of a picture `width` wide turned clockwise by `turn` degrees, a quarter's multiple, and how wide
/// they are then.
pub fn upright<'a>(
    rows: impl Iterator<Item = &'a [u8]>,
    width: usize,
    turn: u32,
) -> (usize, Vec<u8>) {
    let rows: Vec<&[u8]> = rows.collect();
    let column = |x: usize| rows.iter().filter_map(move |row| row.get(x).copied());
    match turn % 360 {
        90 => {
            let grey = (0..width).flat_map(|x| column(x).rev()).collect();
            (rows.len(), grey)
        }
        180 => {
            let row = |row: &&'a [u8]| row.iter().rev().copied().collect::<Vec<u8>>();
            (width, rows.iter().rev().flat_map(row).collect())
        }
        270 => (rows.len(), (0..width).rev().flat_map(column).collect()),
        _ => (width, rows.concat()),
    }
}

/// What there is to say of a camera and its pictures: all that is heard of a phone that is not at hand.
#[derive(Debug)]
pub struct Told {
    began: Instant,
    /// How a frame lies in what the camera gave, and when the first came.
    first: Option<([usize; 3], Duration)>,
    read: Option<Duration>,
}

impl Told {
    /// From when the camera was allowed.
    pub fn new() -> Told {
        Told {
            began: Instant::now(),
            first: None,
            read: None,
        }
    }

    /// A frame of `width` by `height` came, a row every `stride` bytes. Whether it is the first.
    pub fn frame(&mut self, width: usize, height: usize, stride: usize) -> bool {
        let first = self.first.is_none();
        if first {
            self.first = Some(([width, height, stride], self.began.elapsed()));
        }
        first
    }

    /// A code was read, ours or not.
    pub fn read(&mut self) {
        self.read.get_or_insert_with(|| self.began.elapsed());
    }

    /// All of it, the frames turned by `turn` degrees if a camera was open.
    pub fn says(&self, turn: Option<u32>) -> String {
        let s = |at: Duration| format!("{:.1} s", at.as_secs_f32());
        let first = match self.first {
            None => "no picture came".to_owned(),
            Some(([width, height, stride], at)) => format!(
                "pictures of {width} by {height}, rows of {stride} bytes, the first after {}",
                s(at)
            ),
        };
        let turn = turn.map_or("never open".to_owned(), |turn| format!("turned {turn}"));
        let read = self.read.map_or("no code read".to_owned(), |at| {
            format!("a code read after {}", s(at))
        });
        format!(
            "camera: {turn}, {first}, {read}, over after {}",
            s(self.began.elapsed())
        )
    }
}

impl Default for Told {
    fn default() -> Told {
        Told::new()
    }
}

#[cfg(target_os = "android")]
pub(crate) use phone::scan;

#[cfg(target_os = "android")]
mod phone {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc::channel;
    use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

    use camera::{Camera, Error, Event, Facing, Want};
    use codereader::{Picture, Reader};
    use framework::android::app::Activity;
    use framework::android::view::Display;
    use jrt::{Env, Method};
    use oxidroid_activity::Priority;
    use screens::Standing;

    use super::{Heard, Sight, Told, find, turned, upright};
    use crate::permission::{self, front};
    use home::node::Turn;

    const PERMISSION: &str = "android.permission.CAMERA";
    /// Lying, as cameras have them: a join code has some eight pixels a module in it when it fills the place
    /// to aim at, and the reader needs three.
    const SIZE: (u32, u32) = (640, 480);

    /// One look at a time: two would take the camera from each other.
    static LOOKS: Mutex<()> = Mutex::new(());

    fn log(line: &str) {
        oxidroid_activity::log(Priority::Info, &format!("scan: {line}"));
    }

    fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
        what.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The code the camera read, if it did; else what came of it is said. The camera is asked for first, unless
    /// it is allowed. On a thread attached to Java's runtime, and not the main one.
    pub(crate) fn scan(env: &mut Env<'_>, activity: &Activity, turn: Turn) -> Option<String> {
        let _one = LOOKS.lock().unwrap_or_else(PoisonError::into_inner);
        let node = crate::phone::node();
        let sight = Arc::new(Sight::new(node, turn));
        match permission::ask(env, activity, PERMISSION, &|| {
            log("the camera is asked for")
        }) {
            Ok(true) => {}
            Ok(false) => {
                log("the camera is not allowed");
                sight.ends(no_camera(Error::NotAllowed));
                return None;
            }
            Err(e) => {
                sight.refused(&format!("The camera could not be asked for: {e}."));
                return None;
            }
        }
        let told = Arc::new(Mutex::new(Told::new()));
        let sensor: Arc<OnceLock<u32>> = Arc::default();
        // How the phone is held, looked at while the camera is open: Android says nothing where it goes from one side to the other.
        let screen = Arc::new(AtomicU32::new(held(env, activity).unwrap_or(0)));
        let (says, heard) = channel();
        let (found, reads) = (says.clone(), Arc::clone(&told));
        let reader = Reader::new(move |texts| {
            if !texts.is_empty() {
                lock(&reads).read();
                let _ = found.send(Heard::Read(texts));
            }
        });
        let reader = match reader {
            Ok(reader) => Arc::new(reader),
            Err(e) => {
                sight.refused(&format!("No thread to read codes on: {e}."));
                return None;
            }
        };
        let open = || {
            let (sight, reader, says) = (Arc::clone(&sight), Arc::clone(&reader), says.clone());
            // Known once the camera is open; frames before that are let go.
            let (sensor_is, told) = (Arc::clone(&sensor), Arc::clone(&told));
            let screen = Arc::clone(&screen);
            let sink = move |event: Event<'_>| match event {
                Event::Frame(frame) => {
                    let Some(sensor) = sensor_is.get() else {
                        return;
                    };
                    let turn = turned(*sensor, screen.load(Ordering::Relaxed));
                    if lock(&told).frame(frame.width(), frame.height(), frame.stride()) {
                        log("the first picture");
                    }
                    let (width, grey) = upright(frame.rows(), frame.width(), turn);
                    sight.sees(width, &grey);
                    if let Some(picture) = Picture::new(width, grey.len() / width.max(1), grey) {
                        reader.look(picture);
                    }
                }
                Event::Lost(why) => {
                    let _ = says.send(Heard::Lost(format!("{why:?}")));
                }
            };
            let want = Want {
                facing: Facing::Back,
                size: SIZE,
            };
            let camera = Camera::open(want, sink).map_err(|e| {
                log(&format!("the camera did not open: {e}"));
                no_camera(e)
            })?;
            let (size, turn) = (camera.size(), camera.turn());
            let _ = sensor.set(turn);
            log(&format!("the camera is open: {size:?}, turned {turn}"));
            Ok(Open(Some(camera)))
        };
        let mut was = screen.load(Ordering::Relaxed);
        let here = || {
            if let Some(now) = held(env, activity).filter(|now| *now != was) {
                was = now;
                screen.store(now, Ordering::Relaxed);
                log(&format!("the screen is turned {now}"));
            }
            front::here()
        };
        let code = find(&sight, here, &heard, open);
        let fared = reader.fared();
        node.tell(&format!(
            "{}; pictures looked at: {}, given up: {}",
            lock(&told).says(sensor.get().copied()),
            fared.looked,
            fared.panicked + fared.left,
        ));
        code
    }

    /// How far the screen's picture is turned from how the phone was made to be held, clockwise in degrees; none if Android
    /// does not say.
    fn held(env: &mut Env<'_>, activity: &Activity) -> Option<u32> {
        // `Display.getRotation()`: `Surface.ROTATION_0` and the three after it.
        static ROTATION: Method = Method::new("getRotation");
        let turns = env.frame(4, |env| {
            let display = activity.get_display(env)?;
            env.call::<Display, _, i32>(&display, &ROTATION, ())
        });
        u32::try_from(turns.ok()?).ok().map(|turns| turns % 4 * 90)
    }

    /// Why there is no camera, for the owner.
    fn no_camera(e: Error) -> Standing {
        let why = match e {
            Error::NotAllowed => return Standing::NoCamera,
            Error::None => "This phone has no camera to scan with.",
            Error::InUse => "Another app has the camera. Close it and scan again.",
            Error::Disabled => "Cameras are turned off on this phone.",
            e => &format!("The camera did not open: {e}."),
        };
        Standing::Refused(why.into())
    }

    /// An open camera that says when it is closed: after Android's service let it go.
    struct Open(Option<Camera>);

    impl Drop for Open {
        fn drop(&mut self) {
            drop(self.0.take());
            log("the camera is closed");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::mpsc::{Sender, channel};

    use super::*;

    const CODE: &str = "BRAMBLE-JOIN:MADEUP HTTPS://RELAY.EXAMPLE";

    fn node() -> Arc<Node> {
        Arc::new(Node::new(
            screens::Here::Phone,
            Box::new(|| {}),
            Box::new(|_| {}),
        ))
    }

    fn mesh(node: &Node) -> Standing {
        node.state(false, false, 0).mesh
    }

    /// What a camera does once it is open.
    type Does = Box<dyn FnOnce(&Sight, &Sender<Heard>)>;

    /// A camera that writes when it is opened and closed, and does something once it is.
    struct Made(Rc<RefCell<Vec<&'static str>>>);

    impl Drop for Made {
        fn drop(&mut self) {
            self.0.borrow_mut().push("closed");
        }
    }

    /// What is found by a look of an app that is in front as `here` says, with cameras that each do the next of
    /// `does` as they are opened; what became of them; and what is shown at the end.
    fn found(
        here: impl FnMut() -> bool,
        mut does: Vec<Does>,
    ) -> (Option<String>, Vec<&'static str>, Standing) {
        let node = node();
        let turn = node.begins(Standing::Scanning(Scan::default()));
        let sight = Sight::new(&node, turn);
        let (says, heard) = channel();
        let did = Rc::new(RefCell::new(Vec::new()));
        does.reverse();
        let code = find(&sight, here, &heard, || {
            let next = does.pop().ok_or(Standing::NoCamera)?;
            did.borrow_mut().push("open");
            next(&sight, &says);
            Ok(Made(Rc::clone(&did)))
        });
        let did = did.borrow().clone();
        (code, did, mesh(&node))
    }

    fn read(texts: &[&str]) -> Heard {
        Heard::Read(texts.iter().map(|&text| text.to_owned()).collect())
    }

    #[test]
    fn it_looks_until_it_has_ours() {
        let (code, did, shown) = found(
            || true,
            vec![Box::new(|sight, says| {
                sight.sees(2, &[1, 2, 3, 4]);
                let _ = says.send(read(&["https://example.org"]));
                let _ = says.send(read(&["another's", CODE]));
            })],
        );
        assert_eq!(code.as_deref(), Some(CODE));
        assert_eq!(did, ["open", "closed"]);
        let Standing::Scanning(scan) = shown else {
            panic!("{shown:?}");
        };
        assert!(scan.other && scan.seen.is_some(), "{scan:?}");
    }

    /// A code of a later Bramble is not another's: the look ends with it, and the ceremony says what it is.
    #[test]
    fn it_takes_a_code_of_a_later_bramble() {
        let later = "BRAMBLE-JOIN:AIBAEAQC HTTPS://RELAY.EXAMPLE";
        let (code, did, _) = found(
            || true,
            vec![Box::new(move |_, says| {
                let _ = says.send(read(&[later]));
            })],
        );
        assert_eq!(code.as_deref(), Some(later));
        assert_eq!(did, ["open", "closed"]);
    }

    #[test]
    fn who_leaves_has_it_closed() {
        let (code, did, shown) = found(|| true, vec![Box::new(|sight, _| sight.node.leaves())]);
        assert_eq!((code, shown), (None, Standing::Unknown));
        assert_eq!(did, ["open", "closed"]);
    }

    /// Out of the front the camera is closed, and it is opened again after.
    #[test]
    fn it_is_open_only_in_front() {
        let asked = std::cell::Cell::new(0);
        // Asked once a round: in front, away for three, and back.
        let here = || {
            asked.set(asked.get() + 1);
            !(2..5).contains(&asked.get())
        };
        let (code, did, _) = found(
            here,
            vec![
                Box::new(|_, _| {}),
                Box::new(|_, says| {
                    let _ = says.send(read(&[CODE]));
                }),
            ],
        );
        assert_eq!(code.as_deref(), Some(CODE));
        assert_eq!(did, ["open", "closed", "open", "closed"]);
    }

    #[test]
    fn a_camera_that_is_lost_is_opened_again() {
        let lost = || -> Does {
            Box::new(|_, says| {
                let _ = says.send(Heard::Lost("Taken".to_owned()));
            })
        };
        let (code, did, shown) = found(|| true, vec![lost(), lost(), lost()]);
        assert_eq!((code, did.len()), (None, 6));
        let why = "The camera stopped: Taken. Scan again.";
        assert_eq!(shown, Standing::Refused(why.into()));
        // None to be had: said as it is.
        let (_, did, shown) = found(|| true, vec![lost()]);
        assert_eq!(did, ["open", "closed"]);
        assert_eq!(shown, Standing::NoCamera);
    }

    /// What a camera of so many pixels, its rows further apart than they are long, makes of an upright `scene`
    /// that is to be turned by `turn` to stand.
    fn taken(
        scene: &[u8],
        (wide, high): (usize, usize),
        turn: u32,
    ) -> (Vec<u8>, (usize, usize), usize) {
        let (width, height) = match turn {
            90 | 270 => (high, wide),
            _ => (wide, high),
        };
        let stride = width + 24;
        // Between the rows lies whatever was there.
        let mut bytes = vec![0xA5; stride * height];
        for (i, light) in scene.iter().enumerate() {
            let (x, y) = (i % wide, i / wide);
            let (x, y) = match turn {
                90 => (y, height - 1 - x),
                180 => (width - 1 - x, height - 1 - y),
                270 => (width - 1 - y, x),
                _ => (x, y),
            };
            bytes[y * stride + x] = *light;
        }
        (bytes, (width, height), stride)
    }

    /// However the camera sits in the phone, and whatever it makes of the size asked for: what is shown and read
    /// is the scene as it stands, and a code in the place to aim at is read.
    #[test]
    fn a_scene_stands_however_the_camera_sits() {
        let owner = [0x5a; 32];
        let text =
            bramble_owner::encode_join_code(&[0x17; 32], &owner, "https://relay.example").unwrap();
        let code = bramble_qr::encode(&text).unwrap();
        for (wide, high) in [(480, 640), (720, 1280), (1080, 1440), (600, 600)] {
            // It fills the place to aim at, some 0.68 of the lesser side; a mark at the scene's upper left.
            let side = usize::from(code.size()) + 8;
            let module = wide * 68 / 100 / side;
            let (left, top) = ((wide - side * module) / 2, (high - side * module) / 2);
            let light = |at: usize| {
                let (x, y) = (at % wide, at / wide);
                let module = |at: usize, from: usize| at.checked_sub(from).map(|d| d / module);
                match (module(x, left), module(y, top)) {
                    (Some(x), Some(y)) if x < side && y < side => {
                        match code.dark(x as i32 - 4, y as i32 - 4) {
                            true => 20,
                            false => 235,
                        }
                    }
                    _ if x < 8 && y < 8 => 250,
                    _ => 120,
                }
            };
            let scene: Vec<u8> = (0..wide * high).map(light).collect();
            for turn in [0, 90, 180, 270] {
                let (bytes, size, stride) = taken(&scene, (wide, high), turn);
                let frame = camera::Grey::new(&bytes, size, stride, 0).unwrap();
                let (width, grey) = upright(frame.rows(), frame.width(), turn);
                assert_eq!((width, grey.len() / width), (wide, high), "turned {turn}");
                assert!(
                    grey == scene,
                    "{wide} by {high}, turned {turn}: another scene"
                );
                assert!(Seen::new(width as u32, &grey).is_some());
                let (says, heard) = channel();
                let reader = codereader::Reader::new(move |texts| {
                    let _ = says.send(texts);
                })
                .unwrap();
                reader.look(codereader::Picture::new(width, high, grey).unwrap());
                let read = heard.recv_timeout(Duration::from_secs(20)).unwrap();
                assert_eq!(read, [text.as_str()], "{wide} by {high}, turned {turn}");
            }
        }
    }

    /// Held upright, on its left side, upside down and on its right side, by a camera that sits as most do and by one that
    /// sits the other way: the phone goes one way round and the scene on its screen stands.
    #[test]
    fn a_scene_stands_however_the_phone_is_held() {
        for (sensor, turns) in [(90, [90, 0, 270, 180]), (270, [270, 180, 90, 0])] {
            for (screen, turn) in [0, 90, 180, 270].into_iter().zip(turns) {
                assert_eq!(turned(sensor, screen), turn, "{sensor}, {screen}");
            }
        }
    }

    #[test]
    fn it_tells_of_a_camera_that_is_not_at_hand() {
        let mut told = Told::new();
        let nothing = told.says(None);
        assert!(nothing.starts_with("camera: never open, no picture came, no code read, over"));
        assert!(told.frame(1280, 720, 1344));
        assert!(!told.frame(1280, 720, 1344));
        told.read();
        let says = told.says(Some(90));
        let all = "camera: turned 90, pictures of 1280 by 720, rows of 1344 bytes, the first after 0.0 s, \
                   a code read after 0.0 s, over after 0.0 s";
        assert_eq!(says, all);
    }

    #[test]
    fn it_stands_upright() {
        // Two rows of three.
        let rows = || [&[1, 2, 3][..], &[4, 5, 6]].into_iter();
        assert_eq!(upright(rows(), 3, 0), (3, vec![1, 2, 3, 4, 5, 6]));
        assert_eq!(upright(rows(), 3, 90), (2, vec![4, 1, 5, 2, 6, 3]));
        assert_eq!(upright(rows(), 3, 180), (3, vec![6, 5, 4, 3, 2, 1]));
        assert_eq!(upright(rows(), 3, 270), (2, vec![3, 6, 2, 5, 1, 4]));
    }
}
