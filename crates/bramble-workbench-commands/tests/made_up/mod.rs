//! A box and a development environment that are made up: an HTTP server on the loopback address that writes down what it is asked.

use std::collections::VecDeque;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

/// What was asked: the method and the path as one, and the bytes that came with it.
#[derive(Clone, Debug)]
pub(crate) struct Asked {
    pub(crate) line: String,
    pub(crate) hash: String,
    pub(crate) body: Vec<u8>,
}

/// An answer: its status, a head's further lines, its bytes.
pub(crate) type Answer = (u16, String, Vec<u8>);

pub(crate) fn says(status: u16, body: &str) -> Answer {
    (status, String::new(), body.as_bytes().to_vec())
}

pub(crate) struct Server {
    pub(crate) port: u16,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl Server {
    /// Answers by what `of` says to each request, the number of times that line was asked before beside it.
    pub(crate) fn new(of: impl Fn(&Asked, usize) -> Answer + Send + 'static) -> Server {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked: Arc<Mutex<Vec<Asked>>> = Arc::default();
        let all = Arc::clone(&asked);
        std::thread::spawn(move || {
            for from in listener.incoming() {
                let mut from = from.unwrap();
                let Some(one) = read(&mut from) else { continue };
                let before = all
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|a| a.line == one.line)
                    .count();
                let (status, head, body) = of(&one, before);
                all.lock().unwrap().push(one);
                let length = body.len();
                let head = format!(
                    "HTTP/1.1 {status} So\r\nConnection: close\r\nContent-Length: {length}\r\n{head}\r\n"
                );
                let _ = from.write_all(&[head.as_bytes(), &body].concat());
            }
        });
        Server { port, asked }
    }

    pub(crate) fn asked(&self) -> VecDeque<Asked> {
        self.asked.lock().unwrap().drain(..).collect()
    }
}

fn read(from: &mut TcpStream) -> Option<Asked> {
    let mut from = BufReader::new(from);
    let mut line = String::new();
    from.read_line(&mut line).ok()?;
    let line = line.rsplit_once(' ')?.0.to_owned();
    let (mut length, mut hash) = (0, String::new());
    loop {
        let mut head = String::new();
        from.read_line(&mut head).ok()?;
        let Some((name, value)) = head.trim_end().split_once(": ") else {
            break;
        };
        match &*name.to_ascii_lowercase() {
            "content-length" => length = value.parse().ok()?,
            "x-amz-content-sha256" => value.clone_into(&mut hash),
            "expect" => from
                .get_mut()
                .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")
                .ok()?,
            _ => {}
        }
    }
    let mut body = vec![0; length];
    from.read_exact(&mut body).ok()?;
    Some(Asked { line, hash, body })
}

/// A directory of a test's own under cargo's.
pub(crate) fn place(name: &str) -> PathBuf {
    let place = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&place);
    std::fs::create_dir_all(&place).unwrap();
    place
}

/// What it said: its exit code, its words for whoever asked, and those beside them.
pub(crate) fn ran(command: &mut Command) -> (i32, String, String) {
    let Output {
        status,
        stdout,
        stderr,
    } = command.output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (status.code().unwrap_or(-1), text(stdout), text(stderr))
}
