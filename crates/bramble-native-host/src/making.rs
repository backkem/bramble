//! What the box's owner brought is made machine code beside the running box (decision 0119, section 5).
//!
//! The box's one thread serves its mesh, and a workbench's code takes from seconds to minutes. So one thread more makes it,
//! one component after another and a piece at a time, and says how far it is ([`Making`]); the loop (`pace`) says that on
//! the console, to the embedder and to the node, which starts a device once its code is there. What is made for the
//! next start of the box ([`Handle::makes`](crate::Handle::makes)) goes the same way.
//!
//! **Given up** at the end of the piece that is being made: each was kept by itself, so whoever makes it again goes on
//! from there. A box that stops does not wait for that end; one started again in the same process does before it makes
//! anything, so there is never more than one piece in work, and that one is not made twice.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use wasmnet_host::CoreModules;
use wasmnet_host::wasmtime::Engine;
use wasmnet_host::wasmtime::component::Component;

use crate::compile::Machine;
use crate::devenv::Part;
use crate::pace::Input;

/// How far a device that the box's owner brought is with being made ready.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Making {
    /// Which: `workbench`, or `beside-<name>` for one beside it.
    pub device: String,
    /// It is for the box's next start ([`Handle::makes`](crate::Handle::makes)), and the box goes on with what it has.
    pub next: bool,
    /// How far.
    pub step: Step,
}

/// See [`Making::step`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// So many of all the pieces of its code are ready. What is no piece is counted as one.
    Pieces {
        /// Those that are.
        done: usize,
        /// All of them.
        all: usize,
    },
    /// All of them. The box starts the device now, unless it is for the next start.
    Ready,
    /// The box runs without it, and why.
    Failed(String),
}

impl Making {
    /// The console's line.
    pub(crate) fn line(&self) -> String {
        let mut line = format!("host making component={}", self.device);
        if self.next {
            line.push_str(" next=yes");
        }
        let _ = match &self.step {
            Step::Pieces { done, all } => write!(line, " done={done} of={all}"),
            Step::Ready => write!(line, " ready"),
            Step::Failed(why) => write!(line, " failed={why:?}"),
        };
        line
    }

    /// What the node is typed of it, which starts the device and says on its page how far it is: nothing of what
    /// is for the next start.
    pub(crate) fn typed(&self) -> Option<String> {
        let said = match &self.step {
            _ if self.next => return None,
            Step::Pieces { done, all } => format!("{done} {all}"),
            Step::Ready => "ready".to_owned(),
            Step::Failed(why) => format!("failed {}", why.replace(['\r', '\n'], " ")),
        };
        Some(format!("making {} {said}", self.device))
    }
}

/// What the thread says to the box's loop.
pub(crate) struct Said {
    /// Of which order it is ([`Maker::order`]).
    pub(crate) order: u64,
    pub(crate) making: Making,
    /// With [`Step::Ready`]: the component, and the console's line of how long it took.
    pub(crate) made: Option<(Component, String)>,
}

/// Held by who makes something: one at a time in a process, whichever box it is for.
static MAKES: Mutex<()> = Mutex::new(());

struct Order {
    number: u64,
    device: String,
    next: bool,
    part: Part,
    modules: CoreModules,
    given_up: Arc<AtomicBool>,
}

/// The thread, for as long as the box runs. Dropped, all it was to make is given up.
pub(crate) struct Maker {
    orders: Sender<Order>,
    given_up: BTreeMap<u64, Arc<AtomicBool>>,
    last: u64,
}

impl Maker {
    /// One that makes code for `engine` by `machine`, and says so `to` the loop.
    pub(crate) fn new(
        engine: Engine,
        machine: Arc<dyn Machine>,
        to: Sender<Input>,
    ) -> Result<Maker, String> {
        let (orders, taken) = channel::<Order>();
        let work = move || {
            for order in taken {
                make(&engine, &*machine, &order, &to);
            }
        };
        let thread = std::thread::Builder::new().name("making".to_owned());
        thread
            .spawn(work)
            .map_err(|e| format!("no thread to make a workbench ready: {e}"))?;
        Ok(Maker {
            orders,
            given_up: BTreeMap::new(),
            last: 0,
        })
    }

    /// Has `part` made after what was ordered before, its pieces into `modules`; and the order's number.
    pub(crate) fn order(
        &mut self,
        device: &str,
        next: bool,
        part: Part,
        modules: CoreModules,
    ) -> u64 {
        self.last += 1;
        let given_up = Arc::<AtomicBool>::default();
        self.given_up.insert(self.last, Arc::clone(&given_up));
        // The thread ends only after this.
        let _ = self.orders.send(Order {
            number: self.last,
            device: device.to_owned(),
            next,
            part,
            modules,
            given_up,
        });
        self.last
    }

    /// Gives this order up.
    pub(crate) fn gives_up(&mut self, order: u64) {
        if let Some(given_up) = self.given_up.remove(&order) {
            given_up.store(true, Ordering::Relaxed);
        }
    }

    /// Whether the order still stands.
    pub(crate) fn wants(&self, order: u64) -> bool {
        self.given_up.contains_key(&order)
    }
}

impl Drop for Maker {
    fn drop(&mut self) {
        for given_up in self.given_up.values() {
            given_up.store(true, Ordering::Relaxed);
        }
    }
}

fn make(engine: &Engine, machine: &dyn Machine, order: &Order, to: &Sender<Input>) {
    let say = |step, made| {
        let making = Making {
            device: order.device.clone(),
            next: order.next,
            step,
        };
        // Nobody listens once the box stopped.
        let _ = to.send(Input::Making(Box::new(Said {
            order: order.number,
            making,
            made,
        })));
    };
    let given_up = || order.given_up.load(Ordering::Relaxed);
    let (bytes, pieces) = order.part.sizes();
    let all = pieces + 1;
    let made = || -> Result<(Component, bool), String> {
        let read = order.part.component().map_err(|e| e.to_string())?;
        let (component, cached) = machine.component(engine, &read)?;
        drop(read);
        let find = |name: &str| match given_up() {
            true => Err(std::io::Error::other("given up")),
            false => order.part.piece(name),
        };
        let ready = |pieces: usize| {
            let done = (pieces + 1).min(all);
            say(Step::Pieces { done, all }, None);
        };
        let loaded = machine.pieces(&order.modules, engine, &component, &find, &ready)?;
        Ok((component, cached && loaded))
    };
    if given_up() {
        return;
    }
    say(Step::Pieces { done: 0, all }, None);
    let _alone = MAKES.lock().unwrap_or_else(PoisonError::into_inner);
    if given_up() {
        return;
    }
    let started = Instant::now();
    let made = made();
    if given_up() {
        return;
    }
    match made {
        Ok((component, cached)) => {
            let pieces = match pieces {
                0 => String::new(),
                n => format!(" pieces={n}"),
            };
            let line = format!(
                "host compiled component={} bytes={bytes}{pieces} ms={} cached={}",
                order.device,
                started.elapsed().as_millis(),
                if cached { "yes" } else { "no" }
            );
            say(Step::Ready, Some((component, line)));
        }
        Err(why) => say(Step::Failed(why), None),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc::Receiver;
    use std::time::Duration;

    use super::*;
    use crate::compile::Compiler;

    /// A component's file that imports as many core modules, empty but for a letter each, and carries them.
    fn file(letters: &[u8]) -> PathBuf {
        use sha2::{Digest as _, Sha256};
        let pieces: Vec<_> = (letters.iter())
            .map(|letter| {
                // A custom section of that name.
                let bytes = [b"\0asm\x01\0\0\0\0\x02\x01".as_slice(), &[*letter]].concat();
                let hash = Sha256::digest(&bytes);
                let hash: String = hash.iter().map(|b| format!("{b:02x}")).collect();
                (format!("code-{hash}"), bytes)
            })
            .collect();
        // The type of a module without imports and exports, then an import of it for each.
        let mut imports = vec![u8::try_from(pieces.len()).unwrap()];
        for (name, _) in &pieces {
            imports.extend([0, u8::try_from(name.len()).unwrap()]);
            imports.extend(name.as_bytes());
            imports.extend([0, 0x11, 0]);
        }
        let length = u16::try_from(imports.len()).unwrap();
        let mut all = b"\0asm\x0d\0\x01\0\x03\x03\x01\x50\0\x0a".to_vec();
        all.extend([(length & 0x7f) as u8 | 0x80, (length >> 7) as u8]);
        all.extend(imports);
        for (name, bytes) in &pieces {
            all.extend(bramble_devenv::piece_head(name, bytes.len() as u64).unwrap());
            all.extend(bytes);
        }
        let file = std::env::temp_dir().join(format!("making-{}.wasm", std::process::id()));
        std::fs::write(&file, all).unwrap();
        file
    }

    fn said(from: &Receiver<Input>) -> Said {
        match from.recv_timeout(Duration::from_secs(60)) {
            Ok(Input::Making(said)) => *said,
            _ => panic!("nothing was said"),
        }
    }

    /// Each piece is said, what was given up says no more, and what was made of it is there for the next.
    #[test]
    fn pieces_are_counted_given_up_and_gone_on_with() {
        let two = file(b"ab");
        let part = Part::open(&two).unwrap();
        let cache = std::env::temp_dir().join(format!("making-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        let (to, from) = channel();
        let engine = Engine::default();
        let maker = |machine| Maker::new(engine.clone(), machine, to.clone()).unwrap();

        // Without a cache, every piece is made.
        let mut one = maker(Arc::new(Compiler::open(None)));
        let order = one.order("workbench", false, part.clone(), CoreModules::new());
        let steps: Vec<_> = (0..4).map(|_| said(&from)).collect();
        assert!(steps.iter().all(|s| s.order == order));
        let lines: Vec<_> = (steps.iter()).map(|s| s.making.typed().unwrap()).collect();
        assert_eq!(
            lines,
            [
                "making workbench 0 3",
                "making workbench 1 3",
                "making workbench 2 3",
                "making workbench ready"
            ]
        );
        let (_, line) = steps[3].made.as_ref().unwrap();
        assert!(line.contains(" pieces=2 ") && line.ends_with(" cached=no"));

        // Given up before the thread came to it.
        let mut one = maker(Arc::new(Compiler::open(Some(cache.clone()))));
        let first = one.order("beside-a", true, part.clone(), CoreModules::new());
        let second = one.order("beside-b", true, part.clone(), CoreModules::new());
        one.gives_up(second);
        assert!(one.wants(first) && !one.wants(second));
        let steps: Vec<_> = (0..4).map(|_| said(&from)).collect();
        assert_eq!(steps[3].making.step, Step::Ready);
        assert_eq!(steps[1].making.typed(), None);
        assert_eq!(
            steps[1].making.line(),
            "host making component=beside-a next=yes done=1 of=3"
        );

        // Another box finds all of it, and nothing was said of what was given up.
        let mut one = maker(Arc::new(Compiler::open(Some(cache.clone()))));
        one.order("workbench", false, part, CoreModules::new());
        let steps = [said(&from), said(&from)];
        assert_eq!(steps[0].making.step, Step::Pieces { done: 0, all: 3 });
        assert!(steps[1].made.as_ref().unwrap().1.ends_with(" cached=yes"));

        let _ = std::fs::remove_file(&two);
        let _ = std::fs::remove_dir_all(&cache);
    }
}
