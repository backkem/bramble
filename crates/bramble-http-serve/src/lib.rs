//! HTTP served by a component on the sockets of its own device: what an app needs to answer, and no more.
//!
//! [`serve`] takes one function from a request to its answer and calls it for each visitor, many at once: a listener, a
//! task for each connection, one request each, then the connection ends. The bounds are here, so that no app has to think of them: how
//! many visitors at once, how long a request may take to arrive and an answer to be taken, how large a request may be.
//! Heads are read and written by `bramble-http-wire`.
//!
//! It looks after no name and no key: who may ask is decided before a request comes here, by the access core.

use std::future::{IntoFuture as _, poll_fn};
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::task::Poll;

use bramble_http_wire::{Request, answer_head, bounds, request_upto};
use wasip3::clocks::monotonic_clock;
use wasip3::sockets::types::{
    IpAddressFamily, IpSocketAddress, Ipv4SocketAddress, Ipv6SocketAddress, TcpSocket,
};
use wit_bindgen::{StreamReader, StreamResult, StreamWriter};

/// The port an app's `Deployment` names.
const PORT: u16 = 8080;
/// The most visitors at once; one more is closed at once.
const VISITORS: usize = 64;
/// How long a request may take to arrive, and each piece of an answer to be taken, in ms.
const WIRE: u64 = 15_000;
/// How much of an answer is sent at once.
pub const PIECE: usize = 64 * 1024;

/// An answer's status, its fields and its body.
pub type Reply = (u16, Vec<(String, Vec<u8>)>, Vec<u8>);

/// An answer as it is sent: a long one may be read a piece at a time, as it leaves.
pub struct Said {
    /// Its status.
    pub status: u16,
    /// Its fields.
    pub fields: Vec<(String, Vec<u8>)>,
    /// How long its body is.
    pub length: usize,
    /// Its body, piece by piece.
    pub body: Box<dyn Iterator<Item = Vec<u8>>>,
}

impl From<Reply> for Said {
    fn from((status, fields, body): Reply) -> Said {
        let length = body.len();
        let piece = move |at: usize| body.get(at..length.min(at + PIECE)).map(<[u8]>::to_vec);
        Said {
            status,
            fields,
            length,
            body: Box::new((0..length).step_by(PIECE).map_while(piece)),
        }
    }
}

type Task = Pin<Box<dyn Future<Output = ()>>>;

/// [`serve_upto`] for requests with a body of 1 MiB at most.
///
/// # Errors
/// Always, once it returns: a box starts an ended app again.
pub async fn serve<F: AsyncFn(Request, Vec<u8>) -> Reply + 'static>(
    answer: F,
) -> Result<(), &'static str> {
    serve_upto(bounds::LARGE_BODY, async move |request, body| {
        answer(request, body).await.into()
    })
    .await
}

/// Serves with `answer` until the listener ends, and says why it did. A request's body is `most` bytes at most.
///
/// # Errors
/// Always, once it returns: a box starts an ended app again.
pub async fn serve_upto<F: AsyncFn(Request, Vec<u8>) -> Said + 'static>(
    most: usize,
    answer: F,
) -> Result<(), &'static str> {
    let answer = Rc::new(answer);
    // A box asks its apps by IPv6, and a device beside its workbench by IPv4.
    let (_open, incoming): (Vec<_>, Vec<_>) = [IpAddressFamily::Ipv6, IpAddressFamily::Ipv4]
        .into_iter()
        .filter_map(listen)
        .unzip();
    let mut accepting: Vec<_> = incoming.into_iter().map(|l| Box::pin(accept(l))).collect();
    if accepting.is_empty() {
        return Err("no listener");
    }
    let mut visitors: Vec<Task> = Vec::new();
    poll_fn(|cx| {
        accepting.retain_mut(|taking| {
            while let Poll::Ready((rest, socket)) = taking.as_mut().poll(cx) {
                let Some(socket) = socket else {
                    return false;
                };
                if visitors.len() < VISITORS {
                    visitors.push(Box::pin(visitor(socket, most, Rc::clone(&answer))));
                }
                taking.set(accept(rest));
            }
            true
        });
        visitors.retain_mut(|v| v.as_mut().poll(cx).is_pending());
        if accepting.is_empty() && visitors.is_empty() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    Err("the listener ended")
}

/// At every address of one kind that this machine has, or none if it cannot: the socket, which listens for as long as it
/// is kept, and who comes.
fn listen(family: IpAddressFamily) -> Option<(TcpSocket, StreamReader<TcpSocket>)> {
    let listener = TcpSocket::create(family).ok()?;
    listener.set_listen_backlog_size(64).ok()?;
    listener
        .bind(match family {
            IpAddressFamily::Ipv4 => IpSocketAddress::Ipv4(Ipv4SocketAddress {
                port: PORT,
                address: (0, 0, 0, 0),
            }),
            IpAddressFamily::Ipv6 => IpSocketAddress::Ipv6(Ipv6SocketAddress {
                port: PORT,
                flow_info: 0,
                address: (0, 0, 0, 0, 0, 0, 0, 0),
                scope_id: 0,
            }),
        })
        .ok()?;
    let incoming = listener.listen().ok()?;
    Some((listener, incoming))
}

async fn accept(
    mut incoming: StreamReader<TcpSocket>,
) -> (StreamReader<TcpSocket>, Option<TcpSocket>) {
    let next = incoming.next().await;
    (incoming, next)
}

/// Serves one request.
async fn visitor<F: AsyncFn(Request, Vec<u8>) -> Said>(
    socket: TcpSocket,
    most: usize,
    answer: Rc<F>,
) {
    let (mut rx, _received) = socket.receive();
    let (mut tx, reader) = wasip3::wit_stream::new::<u8>();
    let sent = socket.send(reader);
    // A long one has longer to arrive.
    let whole = WIRE + most as u64 / 100;
    let asked = within(whole, read(&mut rx, most))
        .await
        .unwrap_or(Err((408, "the request took too long")));
    let mut bare = false;
    let said = match asked {
        Ok(Some((request, body))) => {
            bare = request.method == "HEAD";
            answer(request, body).await
        }
        Ok(None) => return,
        Err((status, why)) => plain(status, why).into(),
    };
    let head = answer_head(said.status, &said.fields, said.length);
    bare |= matches!(said.status, 204 | 304);
    let body = said.body.take(if bare { 0 } else { usize::MAX });
    write(&mut tx, head, body).await;
    drop(tx);
    drop(within(WIRE, sent.into_future()).await);
}

/// An answer of one line of words.
pub fn plain(status: u16, why: &str) -> Reply {
    let kind = (
        "Content-Type".to_owned(),
        b"text/plain; charset=utf-8".to_vec(),
    );
    (status, vec![kind], format!("{why}\n").into_bytes())
}

/// One request, whole; `None` if the visitor left before one.
async fn read(
    rx: &mut StreamReader<u8>,
    most: usize,
) -> Result<Option<(Request, Vec<u8>)>, (u16, &'static str)> {
    let mut buf = Vec::new();
    let mut head = None;
    loop {
        if head.is_none() {
            head = request_upto(&buf, most).map_err(|r| (r.status, r.why))?;
        }
        if let Some((request, at)) = &head
            && let Some(body) = buf.get(*at..at.saturating_add(request.length))
        {
            return Ok(Some((request.clone(), body.to_vec())));
        }
        let (status, chunk) = rx.read(Vec::with_capacity(64 * 1024)).await;
        buf.extend_from_slice(&chunk);
        if chunk.is_empty() && matches!(status, StreamResult::Dropped) {
            return Ok(None);
        }
    }
}

/// Sends the answer, a piece at a time: [`WIRE`] is for each, so a large file may go down a slow line.
async fn write(tx: &mut StreamWriter<u8>, head: Vec<u8>, body: impl Iterator<Item = Vec<u8>>) {
    for piece in std::iter::once(head).chain(body) {
        match within(WIRE, tx.write_all(piece)).await {
            Some(left) if left.is_empty() => {}
            _ => return,
        }
    }
}

/// `future`'s output, or `None` if `ms` pass first.
async fn within<T>(ms: u64, future: impl Future<Output = T>) -> Option<T> {
    let (mut future, mut timer) = (
        pin!(future),
        pin!(monotonic_clock::wait_for(ms * 1_000_000)),
    );
    poll_fn(|cx| match future.as_mut().poll(cx) {
        Poll::Ready(v) => Poll::Ready(Some(v)),
        Poll::Pending => timer.as_mut().poll(cx).map(|()| None),
    })
    .await
}

/// Whether one of a request's `If-None-Match` fields holds `tag`: who asks has it already, and a `304` is enough.
pub fn known<'a>(fields: impl Iterator<Item = &'a [u8]>, tag: &str) -> bool {
    fields.filter_map(|f| std::str::from_utf8(f).ok()).any(|f| {
        f.split(',')
            .map(|t| t.trim().trim_start_matches("W/"))
            .any(|t| t == "*" || t.trim_matches('"') == tag)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_leaves_in_pieces_and_is_whole() {
        for length in [0, 1, PIECE - 1, PIECE, PIECE + 1, 3 * PIECE] {
            let body: Vec<u8> = (0..length).map(|i| i as u8).collect();
            let said = Said::from((200, Vec::new(), body.clone()));
            assert_eq!(said.length, length);
            let pieces: Vec<_> = said.body.collect();
            assert!(pieces.iter().all(|p| !p.is_empty() && p.len() <= PIECE));
            assert!(pieces.concat() == body);
        }
    }

    #[test]
    fn a_tag_is_known_again() {
        let known = |f: &str| known([f.as_bytes()].into_iter(), "ab");
        assert!(known("\"ab\"") && known("\"x\", W/\"ab\"") && known("*"));
        assert!(!known("\"a\"") && !known(""));
    }
}
