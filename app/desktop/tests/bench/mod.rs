//! A workbench that is made up: a program at a terminal behind the requests of `bramble-workbench` (`GET /screen`, `POST /keys` and the
//! rest), on the loopback address. The program writes what is typed, and at Enter a new line. What it was given is kept.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// What it was given.
#[derive(Clone, Debug, Default)]
pub struct Given {
    /// What was typed, one request after the other.
    pub typed: Vec<u8>,
    /// The sizes, in order.
    pub sizes: Vec<String>,
    /// What was said, as bytes of 16-bit samples, and to which program that listens.
    pub sounds: Vec<(u32, Vec<u8>)>,
    /// The programs that no more comes for.
    pub over: Vec<u32>,
    /// How often its screen was asked for.
    pub joins: usize,
    /// What the requests said of where they are from; a program says nothing.
    pub origins: Vec<String>,
}

/// When it is echoed, and what it is.
type Typed = (Instant, Vec<u8>);

#[derive(Default)]
struct Is {
    given: Mutex<Given>,
    /// What it wrote since it was begun, and whom it writes to.
    screens: Mutex<(Vec<u8>, Vec<TcpStream>)>,
    /// It is there, and can hear.
    there: AtomicBool,
    hears: AtomicBool,
    /// The first who asks for its size or whether it hears is told that it was not reached.
    missed: [AtomicBool; 2],
    /// Its echo comes so much later, in milliseconds.
    late: std::sync::atomic::AtomicU64,
    /// What it writes when this line is entered.
    when: Mutex<Vec<(String, Vec<u8>)>>,
    line: Mutex<Vec<u8>>,
    /// What was typed and is to be echoed then, in the order in which it came.
    echoes: Mutex<Option<Sender<Typed>>>,
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The workbench, for as long as it is had.
pub struct Bench {
    port: u16,
    is: Arc<Is>,
}

impl Bench {
    /// Begins one, whose program can hear or not.
    pub fn new(hears: bool) -> Self {
        let door = TcpListener::bind("127.0.0.1:0").expect("a port of the loopback address");
        let port = door.local_addr().expect("its address").port();
        let is = Arc::new(Is::default());
        is.there.store(true, Ordering::SeqCst);
        is.hears.store(hears, Ordering::SeqCst);
        let (echoes, typed) = channel::<Typed>();
        *lock(&is.echoes) = Some(echoes);
        let its = Arc::clone(&is);
        thread::spawn(move || {
            for (at, keys) in typed {
                thread::sleep(at.saturating_duration_since(Instant::now()));
                its.writes(&echo(&keys));
                its.entered(&keys);
            }
        });
        let its = Arc::clone(&is);
        thread::spawn(move || {
            for asked in door.incoming().flatten() {
                let its = Arc::clone(&its);
                thread::spawn(move || its.answer(asked));
            }
        });
        Self { port, is }
    }

    /// Its port.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// What it is to be shown by who asks it; it answers nobody else.
    pub const KEY: &str = "4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b";

    /// Says in this directory, as a box does in its own, where it is and what opens it.
    ///
    /// # Panics
    /// If that cannot be written.
    pub fn says_in(&self, dir: &std::path::Path) {
        use std::io::Write as _;
        std::fs::create_dir_all(dir).expect("a directory");
        let mut file = std::fs::OpenOptions::new();
        file.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
        let file = file.open(dir.join("workbench-key"));
        let port = self.port;
        write!(file.expect("its file"), "{}\n{port}\n{port}\n", Self::KEY).expect("what is in it");
    }

    /// The program writes this.
    pub fn writes(&self, bytes: &[u8]) {
        self.is.writes(bytes);
    }

    /// When this line is entered it writes that.
    pub fn when(&self, line: &str, writes: &[u8]) {
        lock(&self.is.when).push((line.to_owned(), writes.to_vec()));
    }

    /// It is gone, or there again with nothing on its screen: the one before it is lost.
    pub fn is_there(&self, on: bool) {
        self.is.there.store(on, Ordering::SeqCst);
        let mut screens = lock(&self.is.screens);
        let was = std::mem::take(&mut *screens);
        was.1
            .iter()
            .for_each(|one| drop(one.shutdown(Shutdown::Both)));
    }

    /// Its echo comes so much later from now on.
    pub fn is_late(&self, by: Duration) {
        self.is.late.store(by.as_millis() as u64, Ordering::SeqCst);
    }

    /// What it was given till now.
    pub fn given(&self) -> Given {
        lock(&self.is.given).clone()
    }

    /// Waits until it was given something that is so.
    ///
    /// # Panics
    /// If that does not come.
    pub fn until(&self, what: &str, is: impl Fn(&Given) -> bool) -> Given {
        let since = Instant::now();
        loop {
            let given = self.given();
            if is(&given) {
                return given;
            }
            assert!(
                since.elapsed() < Duration::from_secs(20),
                "waited for {what} in vain: {given:?}"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Is {
    fn writes(&self, bytes: &[u8]) {
        let (all, to) = &mut *lock(&self.screens);
        all.extend_from_slice(bytes);
        to.retain_mut(|one| one.write_all(bytes).is_ok());
    }

    fn entered(&self, typed: &[u8]) {
        let mut line = lock(&self.line);
        for &key in typed {
            if key == 3 {
                line.clear();
                continue;
            }
            if key != b'\r' {
                line.push(key);
                continue;
            }
            let entered = std::mem::take(&mut *line);
            for (of, writes) in lock(&self.when).iter() {
                if of.as_bytes() == entered {
                    self.writes(writes);
                }
            }
        }
    }

    fn answer(&self, mut asked: TcpStream) {
        let _ = asked.set_nodelay(true);
        let mut read = Vec::new();
        let mut piece = [0; 4096];
        let (head, body) = loop {
            let Ok(more @ 1..) = asked.read(&mut piece) else {
                return;
            };
            read.extend_from_slice(&piece[..more]);
            let end = read.windows(4).position(|four| four == b"\r\n\r\n");
            if let Some(end) = end {
                break (
                    String::from_utf8_lossy(&read[..end]).into_owned(),
                    read.split_off(end + 4),
                );
            }
        };
        let mut body = body;
        let field = |name: &str| {
            let of = |line: &str| {
                let (is, value) = line.split_once(':')?;
                is.eq_ignore_ascii_case(name)
                    .then(|| value.trim().to_owned())
            };
            head.lines().find_map(of)
        };
        let long = field("content-length")
            .and_then(|long| long.parse().ok())
            .unwrap_or(0);
        while body.len() < long {
            let Ok(more @ 1..) = asked.read(&mut piece) else {
                return;
            };
            body.extend_from_slice(&piece[..more]);
        }
        let says = |asked: &mut TcpStream, status: &str, words: &str| {
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{words}",
                words.len()
            );
            let _ = asked.write_all(head.as_bytes());
        };
        if field("authorization") != Some(format!("Bearer {}", Bench::KEY)) {
            return says(&mut asked, "403 Forbidden", "no key");
        }
        if !self.there.load(Ordering::SeqCst) {
            return says(&mut asked, "502 Bad Gateway", "The workbench is starting.");
        }
        let mut given = lock(&self.given);
        given
            .origins
            .extend(field("origin").into_iter().chain(field("sec-fetch-site")));
        let mut words = head.split(' ');
        let (method, path) = (
            words.next().unwrap_or_default(),
            words.next().unwrap_or_default(),
        );
        match (method, path) {
            ("GET", "/screen") => {
                given.joins += 1;
                drop(given);
                let (all, to) = &mut *lock(&self.screens);
                let head = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n";
                if asked.write_all(&[head, &all[..]].concat()).is_ok() {
                    to.push(asked);
                }
            }
            ("POST", "/keys") => {
                given.typed.extend_from_slice(&body);
                // While nothing else is given: the next request may be there as soon as this one is answered.
                if let Some(echoes) = &*lock(&self.echoes) {
                    let late = Duration::from_millis(self.late.load(Ordering::SeqCst));
                    let _ = echoes.send((Instant::now() + late, body));
                }
                drop(given);
                says(&mut asked, "204 No Content", "");
            }
            ("POST", "/size") if !self.missed[0].swap(true, Ordering::SeqCst) => {
                says(&mut asked, "502 Bad Gateway", "not reached");
            }
            ("POST", "/size") => {
                given
                    .sizes
                    .push(String::from_utf8_lossy(&body).into_owned());
                says(&mut asked, "204 No Content", "");
            }
            ("GET", "/hears") if !self.missed[1].swap(true, Ordering::SeqCst) => {
                says(&mut asked, "502 Bad Gateway", "not reached");
            }
            ("GET", "/hears") if self.hears.load(Ordering::SeqCst) => {
                says(&mut asked, "200 OK", "What you say stays here.");
            }
            (_, path) if path.starts_with("/hears/") => {
                let count = path["/hears/".len()..].parse().unwrap_or(0);
                match method {
                    "DELETE" => given.over.push(count),
                    _ => given.sounds.push((count, body)),
                }
                says(&mut asked, "204 No Content", "");
            }
            _ => says(&mut asked, "404 Not Found", "nothing here"),
        }
    }
}

/// What a line editor of the simplest kind writes when this is typed.
fn echo(typed: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for &key in typed {
        match key {
            b'\r' => out.extend(b"\r\n"),
            0x7f => out.extend(b"\x08 \x08"),
            b' '..=0x7e | 0x80.. => out.push(key),
            _ => {}
        }
    }
    out
}
