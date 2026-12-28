//! `wasi:io` 0.2: pollables, errors and streams, all in memory.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use crate::bindings::exports::wasi::io::{error, poll, streams};
use crate::{Output, Wasi, http};

/// What an output stream takes at once, as `check-write` says. codelib's engine writes bodies
/// in slices of 4,096 bytes through `blocking-write-and-flush`, whatever this says.
const WRITE_BUDGET: u64 = 64 * 1024;

/// The most bytes an answer's body may hold; a write past it fails.
pub(crate) const MAX_BODY: usize = 1024 * 1024;

/// A pollable: ready at once, or at a time of the monotonic clock.
pub enum Pollable {
    Ready,
    Timer(u64),
}

impl Pollable {
    fn is_ready(&self) -> bool {
        match self {
            Pollable::Ready => true,
            Pollable::Timer(when) => crate::now() >= *when,
        }
    }
}

impl poll::GuestPollable for Pollable {
    fn ready(&self) -> bool {
        self.is_ready()
    }

    fn block(&self) {
        if let Pollable::Timer(when) = self {
            crate::wait_until(*when);
        }
    }
}

impl poll::Guest for Wasi {
    type Pollable = Pollable;

    fn poll(in_: Vec<poll::PollableBorrow<'_>>) -> Vec<u32> {
        // The interface traps on an empty list.
        assert!(!in_.is_empty(), "wasi:io/poll.poll of no pollables");
        loop {
            let ready: Vec<u32> = in_
                .iter()
                .enumerate()
                .filter(|(_, p)| p.get::<Pollable>().is_ready())
                .filter_map(|(i, _)| u32::try_from(i).ok())
                .collect();
            if !ready.is_empty() {
                return ready;
            }
            // Only timers are ever not ready.
            let earliest = in_
                .iter()
                .filter_map(|p| match p.get::<Pollable>() {
                    Pollable::Timer(when) => Some(*when),
                    Pollable::Ready => None,
                })
                .min();
            // One that is not ready is a timer, so there is an earliest.
            crate::wait_until(earliest.unwrap_or_default());
        }
    }
}

/// An I/O error: what went wrong, in words.
pub struct IoError(pub String);

impl error::GuestError for IoError {
    fn to_debug_string(&self) -> String {
        self.0.clone()
    }
}

impl error::Guest for Wasi {
    type Error = IoError;
}

fn failed(why: &str) -> streams::StreamError {
    streams::StreamError::LastOperationFailed(error::Error::new(IoError(why.to_owned())))
}

/// An input stream of bytes all known in advance: closed once read.
pub struct InStream {
    bytes: RefCell<VecDeque<u8>>,
}

impl InStream {
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        Self {
            bytes: RefCell::new(bytes.into()),
        }
    }

    fn take(&self, len: u64) -> Result<Vec<u8>, streams::StreamError> {
        let mut bytes = self.bytes.borrow_mut();
        if bytes.is_empty() {
            return Err(streams::StreamError::Closed);
        }
        let n = usize::try_from(len).unwrap_or(usize::MAX).min(bytes.len());
        Ok(bytes.drain(..n).collect())
    }
}

impl streams::GuestInputStream for InStream {
    fn read(&self, len: u64) -> Result<Vec<u8>, streams::StreamError> {
        self.take(len)
    }

    fn blocking_read(&self, len: u64) -> Result<Vec<u8>, streams::StreamError> {
        self.take(len)
    }

    fn skip(&self, len: u64) -> Result<u64, streams::StreamError> {
        self.take(len)
            .map(|b| u64::try_from(b.len()).unwrap_or(u64::MAX))
    }

    fn blocking_skip(&self, len: u64) -> Result<u64, streams::StreamError> {
        self.skip(len)
    }

    fn subscribe(&self) -> poll::Pollable {
        poll::Pollable::new(Pollable::Ready)
    }
}

/// Where an output stream's bytes go.
pub enum OutStream {
    /// The engine's stdout or stderr.
    Output(Output),
    /// An answer's body (or a request out's, which goes nowhere).
    Body(Rc<http::Response>, Cell<bool>),
}

impl OutStream {
    pub(crate) fn body(response: Rc<http::Response>) -> Self {
        OutStream::Body(response, Cell::new(false))
    }

    fn put(&self, bytes: &[u8]) -> Result<(), streams::StreamError> {
        match self {
            OutStream::Output(to) => {
                crate::output(*to, bytes);
                Ok(())
            }
            OutStream::Body(response, broken) => {
                if broken.get() {
                    return Err(streams::StreamError::Closed);
                }
                let mut body = response.body.borrow_mut();
                if body.len().saturating_add(bytes.len()) > MAX_BODY {
                    broken.set(true);
                    return Err(failed("the answer's body is larger than 1 MiB"));
                }
                body.extend_from_slice(bytes);
                Ok(())
            }
        }
    }
}

impl streams::GuestOutputStream for OutStream {
    fn check_write(&self) -> Result<u64, streams::StreamError> {
        Ok(WRITE_BUDGET)
    }

    fn write(&self, contents: Vec<u8>) -> Result<(), streams::StreamError> {
        self.put(&contents)
    }

    fn blocking_write_and_flush(&self, contents: Vec<u8>) -> Result<(), streams::StreamError> {
        self.put(&contents)
    }

    fn flush(&self) -> Result<(), streams::StreamError> {
        Ok(())
    }

    fn blocking_flush(&self) -> Result<(), streams::StreamError> {
        Ok(())
    }

    fn subscribe(&self) -> poll::Pollable {
        poll::Pollable::new(Pollable::Ready)
    }

    fn write_zeroes(&self, len: u64) -> Result<(), streams::StreamError> {
        let n = usize::try_from(len).unwrap_or(usize::MAX).min(MAX_BODY + 1);
        self.put(&vec![0; n])
    }

    fn blocking_write_zeroes_and_flush(&self, len: u64) -> Result<(), streams::StreamError> {
        self.write_zeroes(len)
    }

    fn splice(
        &self,
        src: streams::InputStreamBorrow<'_>,
        len: u64,
    ) -> Result<u64, streams::StreamError> {
        let bytes = src.get::<InStream>().take(len)?;
        self.put(&bytes)?;
        Ok(u64::try_from(bytes.len()).unwrap_or(u64::MAX))
    }

    fn blocking_splice(
        &self,
        src: streams::InputStreamBorrow<'_>,
        len: u64,
    ) -> Result<u64, streams::StreamError> {
        self.splice(src, len)
    }
}

impl streams::Guest for Wasi {
    type InputStream = InStream;
    type OutputStream = OutStream;
}
