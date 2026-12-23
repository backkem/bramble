//! The glue: `bramble-http-exports`' exports, each request handed whole to the host's
//! `bramble:http-fetch/fetch` and each WebSocket's messages to its `bramble:http-fetch/socket`.
//! Compiled for wasm only.

// `export!` and the generated imports need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use bramble_http_exports::{
    Answer, Conn, ErrorCode, Exports, HostSocket, Later, OpenError, Way, Whole,
};
use bramble_http_wire::{Form, Message, Target, bounds};

mod host {
    wit_bindgen::generate!({
        world: "bramble:http-fetch/fetch-host@0.1.0",
        path: "wit",
        generate_all,
    });
}

use host::bramble::http_fetch::fetch;
use host::bramble::http_fetch::socket::{self, Refusal};

/// To the host, whole. It names no tunnel (decision 0091): a tab has no TCP, so its
/// `bramble:http/tunnel` answers `not-here`, which the edge says as `no-tunnels-here`.
struct Fetch;

impl Way for Fetch {
    /// Unused: the host is handed the request, not its head.
    const FORM: Form = Form::Absolute;

    async fn open(_target: &Target) -> Result<Conn, ErrorCode> {
        // No connection of its own: requests go whole (`exchange`), WebSockets by `socket`.
        Err(ErrorCode::HttpRequestDenied)
    }

    async fn exchange(request: Whole) -> Result<Answer, ErrorCode> {
        let url = request.target.absolute();
        match fetch::send(request.method, url, request.fields, request.body).await {
            Ok(a) if a.body.len() > bounds::ANSWER_BODY => {
                Err(ErrorCode::HttpResponseBodySize(None))
            }
            Ok(a) => Ok(Answer {
                status: a.status,
                fields: a.fields,
                body: a.body,
            }),
            Err(words) => Err(ErrorCode::InternalError(Some(words))),
        }
    }

    async fn socket(
        url: String,
        protocols: Vec<String>,
    ) -> Option<Result<Rc<dyn HostSocket>, OpenError>> {
        Some(match socket::open(url, protocols).await {
            Ok((id, protocol)) => Ok(Rc::new(Socket { id, protocol }) as Rc<dyn HostSocket>),
            Err(Refusal::Status(status)) => Err(OpenError::Refused(status)),
            Err(Refusal::Failed(words)) => {
                Err(OpenError::Failed(ErrorCode::InternalError(Some(words))))
            }
        })
    }
}

/// A WebSocket the host carries, by its number.
struct Socket {
    id: u32,
    protocol: Option<String>,
}

impl HostSocket for Socket {
    fn protocol(&self) -> Option<String> {
        self.protocol.clone()
    }

    fn send(&self, message: Message) -> Later<Result<(), ErrorCode>> {
        let (id, m) = (self.id, theirs(message));
        Box::pin(async move {
            if socket::send(id, m).await {
                Ok(())
            } else {
                Err(ErrorCode::ConnectionTerminated)
            }
        })
    }

    fn receive(&self) -> Later<Option<Message>> {
        let id = self.id;
        Box::pin(async move {
            socket::receive(id).await.map(|m| match m {
                socket::Message::Text(t) => Message::Text(t),
                socket::Message::Binary(b) => Message::Binary(b),
            })
        })
    }

    fn closed(&self) -> Option<(u16, String)> {
        socket::closed(self.id)
    }

    fn close(&self, code: u16, reason: String) -> Later<()> {
        let id = self.id;
        Box::pin(async move { socket::close(id, code, reason).await })
    }
}

fn theirs(message: Message) -> socket::Message {
    match message {
        Message::Text(t) => socket::Message::Text(t),
        Message::Binary(b) => socket::Message::Binary(b),
    }
}

type Component = Exports<Fetch>;

bramble_http_exports::bindings::export!(Component with_types_in bramble_http_exports::bindings);
