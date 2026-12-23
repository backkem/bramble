//! A line (`spec/hook.md`, section 3): one per answer a point carries out, in one text.
//!
//! ```text
//! access <yes|no> point=<point> principal=<who> [instance=<instance>] [for=<user>] [under=<id>]
//!   action=<action> resource=<reference> [by=<id>] [code=<code> missing=<what>] [cut=yes]
//! ```
//!
//! (One line, ended by a line feed.) A value holds printable ASCII but space, `%` and `=`; every
//! other byte is `%XX`, upper-case hex. A line is at most [`MAX_LINE`] bytes, its line feed
//! included; a longer resource is cut at a whole character and ends `%E2%80%A6`. Never in a line:
//! a value, a credential's bytes, a request's query or body.

use alloc::format;
use alloc::string::String;

use crate::hook::{Named, NamedId, Point, Principal};
use crate::model::{Caller, PrincipalKind, PrincipalRef, hex, hex16};
use crate::view::View;

/// The longest line, its line feed included.
pub(crate) const MAX_LINE: usize = 1_024;

/// The ellipsis a cut resource ends with, escaped.
const ELLIPSIS: &str = "%E2%80%A6";

/// `c` as a value writes it.
fn escape_char(c: char, out: &mut String) {
    if c.is_ascii_graphic() && c != '%' && c != '=' {
        out.push(c);
        return;
    }
    let mut buf = [0u8; 4];
    for b in c.encode_utf8(&mut buf).bytes() {
        out.push_str(&format!("%{b:02X}"));
    }
}

/// `s` as a value writes it.
pub(crate) fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        escape_char(c, &mut out);
    }
    out
}

/// A scope's name in the view, if it has one.
fn scope_name(view: &View, id: [u8; 32]) -> Option<&str> {
    view.names
        .iter()
        .find(|((kind, scope, _), ids)| {
            kind == "scope" && scope.is_none() && ids.as_slice() == [id]
        })
        .map(|((_, _, name), _)| name.as_str())
}

/// A principal as a line names it: `<kind>:<name>#<first 16 hex digits of its id>`, its kind
/// `user`, `service` or `node`, a service's name as `<scope>/<name>`, `-` for a name the view
/// does not hold; a principal of another mesh as `foreign:<its mesh's 16>#<its 16>`.
pub(crate) fn principal(view: &View, p: PrincipalRef) -> String {
    if p.mesh != view.mesh {
        return format!("foreign:{}#{}", hex16(&p.mesh.0), hex16(&p.id.0));
    }
    let id = hex16(&p.id.0);
    let Some(entry) = view.principals.get(&p.id) else {
        return format!("principal:-#{id}");
    };
    let name = entry.name.as_deref().unwrap_or("-");
    match entry.kind {
        PrincipalKind::User => format!("user:{name}#{id}"),
        PrincipalKind::Service if view.members.contains(&p.id) => format!("node:{name}#{id}"),
        PrincipalKind::Service => {
            let scope = entry
                .scope
                .and_then(|s| scope_name(view, s.0))
                .unwrap_or("-");
            format!("service:{scope}/{name}#{id}")
        }
    }
}

/// The same, in parts, for showing.
pub(crate) fn shown(view: &View, p: PrincipalRef) -> Principal {
    let mut shown = Principal {
        kind: "foreign",
        scope: None,
        name: None,
        id: hex16(&p.id.0),
    };
    if p.mesh != view.mesh {
        return shown;
    }
    let Some(entry) = view.principals.get(&p.id) else {
        shown.kind = "principal";
        return shown;
    };
    shown.name.clone_from(&entry.name);
    shown.kind = match entry.kind {
        PrincipalKind::User => "user",
        PrincipalKind::Service if view.members.contains(&p.id) => "node",
        PrincipalKind::Service => {
            let scope = entry.scope.and_then(|s| scope_name(view, s.0));
            shown.scope = scope.map(String::from);
            "service"
        }
    };
    shown
}

/// Who acts, as a line names it.
pub(crate) fn caller(view: &View, c: Caller) -> String {
    match c {
        Caller::Anyone => String::from("anyone"),
        Caller::Principal(p) => principal(view, p),
    }
}

/// A resource as a point named it, as `spec/model.md`, section 3, writes a reference, without
/// `bramble://<mesh>/`: `<scope>/<kind>/<id or name>[/<subresource>]`; `user/…`, `group/…`,
/// `scope/…`, and `mesh` for the kinds in no scope. Not escaped.
pub(crate) fn reference(named: &Named<'_>) -> String {
    let id = match named.id {
        NamedId::Text(t) => String::from(t),
        NamedId::Bytes(b) => hex(&b),
    };
    let mut out = match (named.kind, named.scope) {
        ("mesh", _) => String::from("mesh"),
        (kind, None) => format!("{kind}/{id}"),
        (kind, Some(scope)) => format!("{scope}/{kind}/{id}"),
    };
    if let Some(sub) = named.subresource {
        out.push('/');
        out.push_str(sub);
    }
    out
}

/// The parts of one line.
pub(crate) struct Line<'a> {
    pub(crate) yes: bool,
    pub(crate) point: Point,
    pub(crate) principal: &'a str,
    pub(crate) instance: Option<&'a str>,
    pub(crate) on_behalf_of: Option<&'a str>,
    pub(crate) under: Option<&'a str>,
    pub(crate) action: &'a str,
    pub(crate) reference: &'a str,
    pub(crate) by: Option<&'a str>,
    pub(crate) refused: Option<(&'a str, &'a str)>,
}

impl Line<'_> {
    /// The line's text, its line feed included.
    pub(crate) fn text(&self) -> String {
        let mut head = format!(
            "access {} point={} principal={}",
            if self.yes { "yes" } else { "no" },
            self.point.name(),
            escape(self.principal)
        );
        for (key, value) in [
            ("instance", self.instance),
            ("for", self.on_behalf_of),
            ("under", self.under),
        ] {
            if let Some(v) = value {
                head.push_str(&format!(" {key}={}", escape(v)));
            }
        }
        head.push_str(&format!(" action={} resource=", escape(self.action)));
        let mut tail = String::new();
        if let Some(by) = self.by {
            tail.push_str(&format!(" by={}", escape(by)));
        }
        if let Some((code, missing)) = self.refused {
            tail.push_str(&format!(
                " code={} missing={}",
                escape(code),
                escape(missing)
            ));
        }
        let resource = escape(self.reference);
        let whole = head
            .len()
            .saturating_add(resource.len())
            .saturating_add(tail.len())
            .saturating_add(1);
        if whole <= MAX_LINE {
            return format!("{head}{resource}{tail}\n");
        }
        // Cut the resource at a whole character, so that the line with its ellipsis and
        // `cut=yes` is at most MAX_LINE.
        let room = MAX_LINE
            .saturating_sub(head.len())
            .saturating_sub(tail.len())
            .saturating_sub(ELLIPSIS.len())
            .saturating_sub(" cut=yes\n".len());
        let mut cut = String::new();
        let mut one = String::new();
        for c in self.reference.chars() {
            one.clear();
            escape_char(c, &mut one);
            if cut.len().saturating_add(one.len()) > room {
                break;
            }
            cut.push_str(&one);
        }
        format!("{head}{cut}{ELLIPSIS}{tail} cut=yes\n")
    }
}
