//! A compile-time record: the WASI binding types and futures that karyon's bounds reach are
//! `Send + Sync`, except an async import call's future, which is `Send` only (`wit-bindgen`
//! 0.61.1, `wasip3` 0.8.0). If a binding update takes that away, this module stops compiling and
//! says which type.
//!
//! karyon asks for `Send + Sync` on its `Runtime`, `Transport`, `TransportListener` and
//! `ByteStream`, and for `Send` on spawned futures and on the sleep future. A component has one
//! thread, so wit-bindgen can and does declare its handles `Send + Sync`
//! (`unsafe impl`s in `wit_bindgen::rt::async_support`). Decision 0005 has the details.

use wasip3::clocks::monotonic_clock;
use wasip3::sockets::types::{ErrorCode, IpSocketAddress, TcpSocket};
use wit_bindgen::{FutureReader, StreamReader, StreamWriter};

fn both<T: Send + Sync>(_: &T) {}
fn send<T: Send>(_: &T) {}

/// Never called: it only has to type-check.
#[allow(dead_code)]
fn wasi_types_are_send_and_sync(
    socket: TcpSocket,
    address: IpSocketAddress,
    mut bytes_in: StreamReader<u8>,
    mut bytes_out: StreamWriter<u8>,
    accepted: StreamReader<TcpSocket>,
    sent: FutureReader<Result<(), ErrorCode>>,
) {
    both(&socket);
    both(&bytes_in);
    both(&bytes_out);
    both(&accepted);
    both(&sent);
    both(&monotonic_clock::wait_for(1));
    both(&monotonic_clock::wait_until(1));
    // The future of an async import call (a subtask) is `Send` but not `Sync`: it holds its
    // lowered parameters as a `*mut u8` (`ParamsLower` in the generated code). Enough for a
    // future karyon awaits; a `ByteStream` that kept one inside would not be `Sync`.
    send(&socket.connect(address));
    both(&bytes_in.read(Vec::new()));
    both(&bytes_out.write_all(Vec::new()));
}
