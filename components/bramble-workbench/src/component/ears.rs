//! A microphone for the programs of the guest: the page's, open while one of them listens.
//!
//! The guest has a device whose reads wait until there is sound, and a file. A program that wants to hear opens the device, writes
//! its process number to the file and reads: 16-bit samples, least byte first, 16,000 a second, one channel. A read has room
//! for a second of it (32 KB), or loses the rest; one of nothing is the end, whether the person ended it or nobody had a
//! microphone. It wants no more when its process ends. A nought in the file says that it only tries whether it could.

use std::cell::Cell;

use wasmshim_linux::devices::HidInfo;
use wasmshim_linux::vfs::{self, Ino};
use wasmshim_linux::{Kernel, Pid};
use wasmshim_linux_abi::structs::Timespec;

const DEVICE: &[u8] = b"/dev/hidraw0";
const ASKS: &str = "/run/microphone";
/// What one read takes at the most, a second: whoever reads has room for that. The device keeps 64 of what a page sends, a tenth
/// of a second each at the least.
const PIECE: usize = 32 * 1024;

/// What a look at the guest found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    /// A program tries whether there is a microphone.
    Tries,
    /// One wants to hear, the so-many-th of this machine.
    Wants(u32),
    /// It wants no more.
    Ends,
}

/// The device and the file.
pub(crate) struct Ears {
    device: u32,
    asks: Ino,
    /// Who listens; 0 for nobody.
    program: Cell<Pid>,
    count: Cell<u32>,
    /// When the page last said something of it, in milliseconds.
    pub(crate) last: Cell<u64>,
}

impl Ears {
    /// Gives the guest both, before its program runs.
    pub(crate) fn new(kernel: &mut Kernel) -> Result<Ears, String> {
        let device = kernel.attach_hid(HidInfo {
            name: "Microphone".into(),
            phys: "page".into(),
            bus: 0,
            vendor: 0,
            product: 0,
            descriptor: Vec::new(),
        });
        let now = Timespec::default();
        let vfs = &mut kernel.vfs;
        super::written(vfs, ASKS, b"")?;
        let found = |vfs: &vfs::Vfs, path| super::inode(vfs, path, true).map_err(super::errno);
        let asks = found(vfs, ASKS.as_bytes())?;
        // Whoever works in the guest may listen: the person says when.
        for ino in [asks, found(vfs, DEVICE)?] {
            vfs.chmod(ino, 0o666, now);
        }
        Ok(Ears {
            device,
            asks,
            program: Cell::new(0),
            count: Cell::new(0),
            last: Cell::new(0),
        })
    }

    /// After the guest ran: whether that changed something.
    pub(crate) fn look(&self, kernel: &mut Kernel, now: u64) -> Option<Change> {
        let program = self.program.get();
        if program != 0 {
            return (!kernel.has_thread(program, program)).then(|| {
                self.end(kernel);
                Change::Ends
            });
        }
        let mut asks = [0; 12];
        let long = kernel.vfs.read(self.asks, 0, &mut asks).unwrap_or(0);
        if long == 0 {
            return None;
        }
        let _ = kernel.vfs.truncate(self.asks, 0, Timespec::default());
        let asks = asks.get(..long)?;
        let program: Pid = std::str::from_utf8(asks).ok()?.trim().parse().ok()?;
        if program == 0 {
            return Some(Change::Tries);
        }
        kernel.has_thread(program, program).then(|| {
            self.program.set(program);
            self.count.set(self.count.get().wrapping_add(1));
            self.last.set(now);
            Change::Wants(self.count.get())
        })
    }

    /// Whether the program that was the `count`-th to want it still listens.
    pub(crate) fn is(&self, count: u32) -> bool {
        self.program.get() != 0 && self.count.get() == count
    }

    /// The program hears this.
    pub(crate) fn hear(&self, kernel: &mut Kernel, sound: &[u8]) {
        for piece in sound.chunks(PIECE) {
            kernel.hid_input(self.device, piece);
        }
    }

    /// Nobody listens any more, or is to: a read of nothing.
    pub(crate) fn end(&self, kernel: &mut Kernel) {
        self.program.set(0);
        kernel.hid_input(self.device, &[]);
    }
}
