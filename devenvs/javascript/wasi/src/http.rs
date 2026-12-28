//! `wasi:http` 0.2's types for one engine: requests handed in whole, answers kept for whoever handed them in, and no
//! request out.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::Wasi;
use crate::bindings::exports::wasi::http::{outgoing_handler, types};
use crate::bindings::exports::wasi::io::{poll, streams};
use crate::io::{InStream, OutStream, Pollable};

type Entries = Vec<(String, Vec<u8>)>;

/// A field name as `wasi:http` keeps it: lower case, a token.
fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

fn value_ok(value: &[u8]) -> bool {
    !value.iter().any(|b| matches!(b, b'\r' | b'\n' | 0))
}

/// A `fields` resource: request or answer headers.
pub struct Fields {
    entries: RefCell<Entries>,
    immutable: bool,
}

impl Fields {
    fn of(entries: Entries, immutable: bool) -> Self {
        Self {
            entries: RefCell::new(entries),
            immutable,
        }
    }

    fn change(&self, name: &str, values: &[Vec<u8>]) -> Result<String, types::HeaderError> {
        if self.immutable {
            return Err(types::HeaderError::Immutable);
        }
        if !name_ok(name) || !values.iter().all(|v| value_ok(v)) {
            return Err(types::HeaderError::InvalidSyntax);
        }
        Ok(name.to_ascii_lowercase())
    }
}

impl types::GuestFields for Fields {
    fn new() -> Self {
        Self::of(Vec::new(), false)
    }

    fn from_list(entries: Entries) -> Result<types::Fields, types::HeaderError> {
        let mut kept = Vec::with_capacity(entries.len());
        for (name, value) in entries {
            if !name_ok(&name) || !value_ok(&value) {
                return Err(types::HeaderError::InvalidSyntax);
            }
            kept.push((name.to_ascii_lowercase(), value));
        }
        Ok(types::Fields::new(Self::of(kept, false)))
    }

    fn get(&self, name: String) -> Vec<Vec<u8>> {
        let name = name.to_ascii_lowercase();
        self.entries
            .borrow()
            .iter()
            .filter(|(n, _)| *n == name)
            .map(|(_, v)| v.clone())
            .collect()
    }

    fn has(&self, name: String) -> bool {
        let name = name.to_ascii_lowercase();
        self.entries.borrow().iter().any(|(n, _)| *n == name)
    }

    fn set(&self, name: String, value: Vec<Vec<u8>>) -> Result<(), types::HeaderError> {
        let name = self.change(&name, &value)?;
        let mut entries = self.entries.borrow_mut();
        entries.retain(|(n, _)| *n != name);
        entries.extend(value.into_iter().map(|v| (name.clone(), v)));
        Ok(())
    }

    fn delete(&self, name: String) -> Result<(), types::HeaderError> {
        let name = self.change(&name, &[])?;
        self.entries.borrow_mut().retain(|(n, _)| *n != name);
        Ok(())
    }

    fn append(&self, name: String, value: Vec<u8>) -> Result<(), types::HeaderError> {
        let name = self.change(&name, std::slice::from_ref(&value))?;
        self.entries.borrow_mut().push((name, value));
        Ok(())
    }

    fn entries(&self) -> Entries {
        self.entries.borrow().clone()
    }

    fn clone(&self) -> types::Fields {
        types::Fields::new(Self::of(self.entries.borrow().clone(), false))
    }
}

fn method_of(word: &str) -> types::Method {
    match word {
        "GET" => types::Method::Get,
        "HEAD" => types::Method::Head,
        "POST" => types::Method::Post,
        "PUT" => types::Method::Put,
        "DELETE" => types::Method::Delete,
        "CONNECT" => types::Method::Connect,
        "OPTIONS" => types::Method::Options,
        "TRACE" => types::Method::Trace,
        "PATCH" => types::Method::Patch,
        other => types::Method::Other(other.to_owned()),
    }
}

/// An `incoming-request`: whole, as it was handed in.
pub struct Request {
    method: String,
    path_with_query: String,
    authority: Option<String>,
    headers: Entries,
    body: RefCell<Option<Vec<u8>>>,
}

impl Request {
    pub(crate) fn new(
        method: String,
        path_with_query: String,
        authority: Option<String>,
        headers: Entries,
        body: Vec<u8>,
    ) -> Self {
        Self {
            method,
            path_with_query,
            authority,
            headers: headers
                .into_iter()
                .map(|(n, v)| (n.to_ascii_lowercase(), v))
                .collect(),
            body: RefCell::new(Some(body)),
        }
    }
}

impl types::GuestIncomingRequest for Request {
    fn method(&self) -> types::Method {
        method_of(&self.method)
    }

    fn path_with_query(&self) -> Option<String> {
        Some(self.path_with_query.clone())
    }

    fn scheme(&self) -> Option<types::Scheme> {
        Some(types::Scheme::Http)
    }

    fn authority(&self) -> Option<String> {
        self.authority.clone()
    }

    fn headers(&self) -> types::Fields {
        types::Fields::new(Fields::of(self.headers.clone(), true))
    }

    fn consume(&self) -> Result<types::IncomingBody, ()> {
        let body = self.body.borrow_mut().take().ok_or(())?;
        Ok(types::IncomingBody::new(Body(RefCell::new(Some(body)))))
    }
}

/// An `incoming-body`: its stream can be taken once.
pub struct Body(RefCell<Option<Vec<u8>>>);

impl types::GuestIncomingBody for Body {
    fn stream(&self) -> Result<streams::InputStream, ()> {
        let bytes = self.0.borrow_mut().take().ok_or(())?;
        Ok(streams::InputStream::new(InStream::new(bytes)))
    }

    fn finish(_this: types::IncomingBody) -> types::FutureTrailers {
        types::FutureTrailers::new(Trailers(Cell::new(false)))
    }
}

/// `future-trailers`: none, at once; taken once.
pub struct Trailers(Cell<bool>);

impl types::GuestFutureTrailers for Trailers {
    fn subscribe(&self) -> poll::Pollable {
        poll::Pollable::new(Pollable::Ready)
    }

    #[allow(clippy::type_complexity)]
    fn get(&self) -> Option<Result<Result<Option<types::Trailers>, types::ErrorCode>, ()>> {
        if self.0.replace(true) {
            Some(Err(()))
        } else {
            Some(Ok(Ok(None)))
        }
    }
}

/// What an `outgoing-response` holds, shared with its body and its body's stream, and kept
/// for whoever asked once set on the outparam.
pub struct Response {
    pub(crate) status: Cell<u16>,
    pub(crate) headers: RefCell<Entries>,
    pub(crate) body: RefCell<Vec<u8>>,
    /// Its `outgoing-body` was given out.
    body_given: Cell<bool>,
    /// Its body was finished.
    pub(crate) complete: Cell<bool>,
}

impl Response {
    fn new(headers: Entries) -> Self {
        Self {
            status: Cell::new(200),
            headers: RefCell::new(headers),
            body: RefCell::new(Vec::new()),
            body_given: Cell::new(false),
            complete: Cell::new(false),
        }
    }

    fn body(this: &Rc<Self>) -> Result<types::OutgoingBody, ()> {
        if this.body_given.replace(true) {
            return Err(());
        }
        Ok(types::OutgoingBody::new(OutBody(this.clone())))
    }
}

/// The headers a constructor is handed, taken from their resource.
fn entries_of(fields: types::Fields) -> Entries {
    fields.into_inner::<Fields>().entries.into_inner()
}

/// An `outgoing-response`.
pub struct OutResponse(Rc<Response>);

impl types::GuestOutgoingResponse for OutResponse {
    fn new(headers: types::Headers) -> Self {
        Self(Rc::new(Response::new(entries_of(headers))))
    }

    fn status_code(&self) -> u16 {
        self.0.status.get()
    }

    fn set_status_code(&self, status_code: u16) -> Result<(), ()> {
        if !(100..=999).contains(&status_code) {
            return Err(());
        }
        self.0.status.set(status_code);
        Ok(())
    }

    fn headers(&self) -> types::Fields {
        types::Fields::new(Fields::of(self.0.headers.borrow().clone(), true))
    }

    fn body(&self) -> Result<types::OutgoingBody, ()> {
        Response::body(&self.0)
    }
}

/// An `outgoing-body`, of an answer or of a request.
pub struct OutBody(Rc<Response>);

impl types::GuestOutgoingBody for OutBody {
    fn write(&self) -> Result<streams::OutputStream, ()> {
        Ok(streams::OutputStream::new(OutStream::body(self.0.clone())))
    }

    fn finish(
        this: types::OutgoingBody,
        _trailers: Option<types::Trailers>,
    ) -> Result<(), types::ErrorCode> {
        this.into_inner::<OutBody>().0.complete.set(true);
        Ok(())
    }
}

/// A `response-outparam`: setting it keeps the answer for whoever asked.
pub struct Outparam;

impl types::GuestResponseOutparam for Outparam {
    fn set(
        _param: types::ResponseOutparam,
        response: Result<types::OutgoingResponse, types::ErrorCode>,
    ) {
        match response {
            Ok(r) => crate::answered(r.into_inner::<OutResponse>().0),
            Err(code) => {
                let line = format!("serve: the engine answered with an error: {code:?}\n");
                crate::output(crate::Output::Stderr, line.as_bytes());
            }
        }
    }
}

/// An `outgoing-request`: it can be built, never sent.
pub struct OutRequest {
    method: RefCell<types::Method>,
    path_with_query: RefCell<Option<String>>,
    scheme: RefCell<Option<types::Scheme>>,
    authority: RefCell<Option<String>>,
    message: Rc<Response>,
}

impl types::GuestOutgoingRequest for OutRequest {
    fn new(headers: types::Headers) -> Self {
        Self {
            method: RefCell::new(types::Method::Get),
            path_with_query: RefCell::new(None),
            scheme: RefCell::new(None),
            authority: RefCell::new(None),
            message: Rc::new(Response::new(entries_of(headers))),
        }
    }

    fn body(&self) -> Result<types::OutgoingBody, ()> {
        Response::body(&self.message)
    }

    fn method(&self) -> types::Method {
        self.method.borrow().clone()
    }

    fn set_method(&self, method: types::Method) -> Result<(), ()> {
        *self.method.borrow_mut() = method;
        Ok(())
    }

    fn path_with_query(&self) -> Option<String> {
        self.path_with_query.borrow().clone()
    }

    fn set_path_with_query(&self, path_with_query: Option<String>) -> Result<(), ()> {
        *self.path_with_query.borrow_mut() = path_with_query;
        Ok(())
    }

    fn scheme(&self) -> Option<types::Scheme> {
        self.scheme.borrow().clone()
    }

    fn set_scheme(&self, scheme: Option<types::Scheme>) -> Result<(), ()> {
        *self.scheme.borrow_mut() = scheme;
        Ok(())
    }

    fn authority(&self) -> Option<String> {
        self.authority.borrow().clone()
    }

    fn set_authority(&self, authority: Option<String>) -> Result<(), ()> {
        *self.authority.borrow_mut() = authority;
        Ok(())
    }

    fn headers(&self) -> types::Fields {
        types::Fields::new(Fields::of(self.message.headers.borrow().clone(), true))
    }
}

/// `request-options`: kept, never used.
#[derive(Default)]
pub struct Options {
    connect: Cell<Option<u64>>,
    first_byte: Cell<Option<u64>>,
    between_bytes: Cell<Option<u64>>,
}

impl types::GuestRequestOptions for Options {
    fn new() -> Self {
        Self::default()
    }

    fn connect_timeout(&self) -> Option<u64> {
        self.connect.get()
    }

    fn set_connect_timeout(&self, duration: Option<u64>) -> Result<(), ()> {
        self.connect.set(duration);
        Ok(())
    }

    fn first_byte_timeout(&self) -> Option<u64> {
        self.first_byte.get()
    }

    fn set_first_byte_timeout(&self, duration: Option<u64>) -> Result<(), ()> {
        self.first_byte.set(duration);
        Ok(())
    }

    fn between_bytes_timeout(&self) -> Option<u64> {
        self.between_bytes.get()
    }

    fn set_between_bytes_timeout(&self, duration: Option<u64>) -> Result<(), ()> {
        self.between_bytes.set(duration);
        Ok(())
    }
}

/// An `incoming-response`: never made, since no request goes out.
pub struct InResponse;

impl types::GuestIncomingResponse for InResponse {
    fn status(&self) -> u16 {
        0
    }

    fn headers(&self) -> types::Fields {
        types::Fields::new(Fields::of(Vec::new(), true))
    }

    fn consume(&self) -> Result<types::IncomingBody, ()> {
        Err(())
    }
}

/// A `future-incoming-response`: never made, since no request goes out.
pub struct FutureResponse;

impl types::GuestFutureIncomingResponse for FutureResponse {
    fn subscribe(&self) -> poll::Pollable {
        poll::Pollable::new(Pollable::Ready)
    }

    #[allow(clippy::type_complexity)]
    fn get(&self) -> Option<Result<Result<types::IncomingResponse, types::ErrorCode>, ()>> {
        Some(Err(()))
    }
}

impl types::Guest for Wasi {
    type Fields = Fields;
    type IncomingRequest = Request;
    type OutgoingRequest = OutRequest;
    type RequestOptions = Options;
    type ResponseOutparam = Outparam;
    type IncomingResponse = InResponse;
    type IncomingBody = Body;
    type FutureTrailers = Trailers;
    type OutgoingResponse = OutResponse;
    type OutgoingBody = OutBody;
    type FutureIncomingResponse = FutureResponse;

    fn http_error_code(_err: types::IoErrorBorrow<'_>) -> Option<types::ErrorCode> {
        None
    }
}

impl outgoing_handler::Guest for Wasi {
    fn handle(
        _request: types::OutgoingRequest,
        _options: Option<types::RequestOptions>,
    ) -> Result<types::FutureIncomingResponse, types::ErrorCode> {
        Err(types::ErrorCode::HttpRequestDenied)
    }
}
