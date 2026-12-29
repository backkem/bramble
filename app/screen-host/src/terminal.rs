//! A view that is a terminal with its program at the other end of a connection (`bramble:tty`, decision 0120).
//!
//! Such a view reaches one port of this machine's loopback address, the one its caller names, and nothing else: it is opened
//! by a [`Host`](crate::Host) made for that ([`Host::reaching`](crate::Host::reaching)). Any other host refuses it by name, as it
//! does all that want a connection.

use crate::state::State;
use crate::view::Word;
use std::net::SocketAddr;
use std::sync::Arc;
use wasmtime::Result;
use wasmtime::component::{Component, HasSelf, Instance, Linker};
use wasmtime_wasi::WasiCtxBuilder;
use wasmtime_wasi::sockets::SocketAddrUse;

pub(crate) mod bindings {
    #![allow(missing_docs, unreachable_pub)]
    wasmtime::component::bindgen!({
        inline: "package bramble:terminal-host; world around { import bramble:tty/around@0.1.0; export bramble:tty/seen@0.1.0; }",
        path: "../../wit/tty",
        world: "bramble:terminal-host/around",
        imports: { default: trappable },
        exports: { default: async | store },
    });
}
use bindings::Around;
use bindings::bramble::tty::around;
/// Where a terminal's program is, and what there is to say of it.
pub use bindings::bramble::tty::around::{Place as Program, Word as Said};

/// Says where the program is now.
pub(crate) type Where = Arc<dyn Fn() -> Option<Program> + Send + Sync>;

/// The export by which a terminal says what stands on its screen.
const SEEN: &str = "bramble:tty/seen@0.1.0";

/// What stands on a terminal's screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    /// The rows in sight, a line for each.
    pub rows: String,
    /// The addresses that are linked to there.
    pub links: Vec<String>,
}

/// The part of a view that says what stands there, if it is a terminal.
pub(crate) fn seen(
    component: &Component,
    instance: &Instance,
    store: impl wasmtime::AsContextMut<Data = State>,
) -> Result<Option<Around>> {
    match component.get_export_index(None, SEEN) {
        Some(_) => Around::new(store, instance).map(Some),
        None => Ok(None),
    }
}

/// What such a view may import beside what any may.
pub(crate) fn link(linker: &mut Linker<State>) -> Result<()> {
    wasmtime_wasi::p3::sockets::add_to_linker(linker)?;
    around::add_to_linker::<_, HasSelf<State>>(linker, |state| state)
}

/// Lets it connect to where its program is, as that is said at each time, and do nothing else with a socket.
pub(crate) fn lets(wasi: &mut WasiCtxBuilder, at: &Where) {
    let at = Arc::clone(at);
    wasi.allow_tcp(true)
        .allow_udp(false)
        .allow_ip_name_lookup(false)
        .socket_addr_check(move |to: SocketAddr, what| {
            let is = match what {
                SocketAddrUse::TcpConnect => {
                    to.ip().is_loopback() && at().is_some_and(|at| at.port == to.port())
                }
                // Its own end of that, which has no address until then. To listen there is asked by itself.
                SocketAddrUse::TcpBind => to.ip().is_unspecified() && to.port() == 0,
                _ => false,
            };
            Box::pin(async move { is })
        });
}

impl around::Host for State {
    fn at(&mut self) -> Result<Option<Program>> {
        Ok(self.program.as_ref().and_then(|at| at()))
    }

    fn say(&mut self, word: Said) -> Result<()> {
        self.tell(Word::Program(word));
        Ok(())
    }
}
