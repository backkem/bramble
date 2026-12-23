//! Desired state: a subset of the Kubernetes `apps/v1` Deployment, read from its JSON text.
//!
//! Everything the subset does not know is refused, named by its path, unless its value asks
//! for nothing (`null`, `{}` or `[]`): a Deployment that asks for a rolling-update strategy or a
//! resource limit is not taken, so nobody believes it is honoured.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crate::codec::{TEMPLATE, sha256, write_hex};
use crate::image::{ImageRef, is_reference};
use crate::json::{self, Value};

/// The most replicas a Deployment may ask for.
pub const MAX_REPLICAS: u16 = 16;
/// The longest desired state, in bytes: the shared map's value cap.
pub const MAX_DESIRED: usize = bramble_state::MAX_VALUE;
/// The longest app name: a DNS label.
pub const MAX_NAME: usize = 63;
/// The longest image name.
pub const MAX_IMAGE: usize = 255;
/// The most environment variables, and the most arguments, of the container.
pub const MAX_ENV: usize = 64;
/// The most ports of the container.
pub const MAX_PORTS: usize = 16;
/// The most labels (or annotations) on one object.
pub const MAX_LABELS: usize = 32;
/// The annotation that states an app's LAN name (decision 0030): a DNS label, the name its
/// visitors ask for on a site's LAN as `<name>.local`.
pub const LAN_NAME: &str = "bramble/lan-name";
/// The annotation that marks a **made app** (decision 0077): the app that applied it under its
/// app grant. Written by the node that took the apply, never by the app.
pub const MADE_BY: &str = "bramble/made-by";

/// A desired app: a Deployment in the subset this crate reads, from its JSON text.
///
/// The subset, exactly (every other field is refused unless it is `null`, `{}` or `[]`):
///
/// ```text
/// apiVersion: "apps/v1"                      required
/// kind: "Deployment"                         required
/// metadata.name                              required; a DNS label: 1 to 63 of a-z 0-9 -,
///                                            a letter or digit at each end
/// metadata.namespace                         "default", or absent
/// metadata.labels, metadata.annotations      string to string, at most 32 each; kept, not acted on,
///                                            but for the annotation `bramble/lan-name`: the
///                                            app's LAN name, a DNS label (decision 0030), and
///                                            `bramble/made-by`, a made app's maker (decision 0077)
/// spec.replicas                              an integer 0 to 16; 1 if absent
/// spec.selector.matchLabels                  required, not empty; each label must be on the template
/// spec.template.metadata.labels              required, not empty
/// spec.template.spec.containers              exactly one:
///   .name                                    required; a DNS label
///   .image                                   required; 1 to 255 bytes of printable ASCII, no spaces;
///                                            one that starts with sha256: is an image reference,
///                                            sha256: and 64 lower-case hex digits (decision 0070)
///   .args                                    strings, at most 64
///   .env[] .name, .value                     at most 64; a name of letters, digits, - . _ (not a
///                                            digit first); a value, "" if absent
///   .ports[] .containerPort, .protocol, .name   at most 16; a port 1 to 65535; TCP (default) or UDP;
///                                            a name of at most 15 of a-z 0-9 -
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deployment {
    name: String,
    /// The LAN name the annotation [`LAN_NAME`] states, if it states one.
    lan_name: Option<String>,
    replicas: u16,
    template: Template,
    labels: Labels,
}

/// Labels and annotations, by name.
type Map = BTreeMap<String, String>;

/// What a Deployment says that no replica runs and nothing places or routes by: its labels, its
/// annotations, its selector and its template's labels. Kept so that a node can hold the
/// Deployment of a **made app** to a closed shape and read its mark ([`MADE_BY`], decision 0077).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Labels {
    /// `metadata.labels`.
    pub labels: BTreeMap<String, String>,
    /// `metadata.annotations`.
    pub annotations: BTreeMap<String, String>,
    /// `spec.selector.matchLabels`.
    pub selector: BTreeMap<String, String>,
    /// `spec.template.metadata.labels`.
    pub template: BTreeMap<String, String>,
}

/// What every replica of an app runs: the one container of the Deployment's pod template.
/// Two templates are the same if their [`TemplateId`]s are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    container: String,
    image: String,
    args: Vec<String>,
    env: Vec<(String, String)>,
    ports: Vec<Port>,
    id: TemplateId,
}

/// A port the container listens on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    /// The port number, 1 to 65535.
    pub number: u16,
    /// TCP or UDP.
    pub protocol: Protocol,
    /// The port's name, if it has one.
    pub name: Option<String>,
}

/// A port's protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Protocol {
    /// TCP: the default.
    Tcp,
    /// UDP.
    Udp,
}

/// The identity of a [`Template`]: SHA-256 over a prefix and the template's canonical encoding
/// (`docs/protocol.md`, "Apps"). Displays as 64 lowercase hex digits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TemplateId([u8; 32]);

impl TemplateId {
    /// Wraps 32 bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The 32 bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for TemplateId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_hex(f, &self.0)
    }
}

impl fmt::Debug for TemplateId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TemplateId(")?;
        write_hex(f, self.0.get(..4).unwrap_or_default())?;
        f.write_str("…)")
    }
}

/// Why desired state was refused: every problem found, in the order of the text, and the
/// paths of the fields outside the subset. The same text gives the same refusal on every node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid {
    unsupported: Vec<String>,
    problems: Vec<String>,
}

impl Invalid {
    fn one(problem: String) -> Self {
        Self {
            unsupported: Vec::new(),
            problems: alloc::vec![problem],
        }
    }

    /// The paths of fields outside the subset that ask for something, such as
    /// `spec.strategy` or `spec.template.spec.containers[0].resources`.
    pub fn unsupported(&self) -> &[String] {
        &self.unsupported
    }

    /// Every other problem, in words.
    pub fn problems(&self) -> &[String] {
        &self.problems
    }
}

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        if !self.unsupported.is_empty() {
            f.write_str("not supported: ")?;
            f.write_str(&self.unsupported.join(", "))?;
            first = false;
        }
        for p in &self.problems {
            if !first {
                f.write_str("; ")?;
            }
            f.write_str(p)?;
            first = false;
        }
        Ok(())
    }
}

impl core::error::Error for Invalid {}

impl Deployment {
    /// Reads a Deployment from its JSON text, or says why not. Never panics, whatever the
    /// bytes; the text is at most [`MAX_DESIRED`] bytes and nests at most 16 deep.
    pub fn parse(text: &[u8]) -> Result<Self, Invalid> {
        if text.len() > MAX_DESIRED {
            return Err(Invalid::one(format!(
                "{} bytes; desired state is at most {MAX_DESIRED}",
                text.len()
            )));
        }
        let value = json::parse(text)
            .map_err(|e| Invalid::one(format!("not JSON: {} at byte {}", e.what, e.at)))?;
        let mut check = Check::default();
        let deployment = check.deployment(&value);
        match deployment {
            Some(d) if check.is_clean() => Ok(d),
            _ => Err(Invalid {
                unsupported: check.unsupported,
                problems: check.problems,
            }),
        }
    }

    /// The app's name (`metadata.name`).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// How many replicas are wanted.
    pub fn replicas(&self) -> u16 {
        self.replicas
    }

    /// What each replica runs.
    pub fn template(&self) -> &Template {
        &self.template
    }

    /// The app's **LAN name** (decision 0030): the one label its visitors ask for on a site's
    /// LAN, as `<lan name>.local`. The annotation [`LAN_NAME`] if the Deployment states one,
    /// else the app's own name. It changes nothing a replica runs: it is not in the template.
    pub fn lan_name(&self) -> &str {
        self.lan_name.as_deref().unwrap_or(&self.name)
    }

    /// Its labels, annotations and selector, as written: kept, and acted on by nothing but the
    /// annotations [`LAN_NAME`] and [`MADE_BY`].
    pub fn labels(&self) -> &Labels {
        &self.labels
    }

    /// The app that made this one under its app grant (decision 0077): the annotation
    /// [`MADE_BY`], if the Deployment carries it.
    pub fn made_by(&self) -> Option<&str> {
        self.labels.annotations.get(MADE_BY).map(String::as_str)
    }
}

impl Template {
    /// The container's name.
    pub fn container(&self) -> &str {
        &self.container
    }

    /// The image: a name the host resolves to component bytes, or an image reference.
    pub fn image(&self) -> &str {
        &self.image
    }

    /// The image as a reference (decision 0070), if it is one: then the box runs the bytes the
    /// store holds under it, and only a member that states it runs images is placed it.
    pub fn image_ref(&self) -> Option<ImageRef> {
        ImageRef::parse(&self.image)
    }

    /// The arguments, in order.
    pub fn args(&self) -> &[String] {
        &self.args
    }

    /// The environment, as (name, value) in the order written.
    pub fn env(&self) -> &[(String, String)] {
        &self.env
    }

    /// The ports.
    pub fn ports(&self) -> &[Port] {
        &self.ports
    }

    /// The template's identity.
    pub fn id(&self) -> TemplateId {
        self.id
    }

    /// The canonical encoding the id is taken over (`docs/protocol.md`, "Apps").
    pub fn encode(&self) -> Vec<u8> {
        encode(
            &self.container,
            &self.image,
            &self.args,
            &self.env,
            &self.ports,
        )
    }
}

fn put_str(out: &mut Vec<u8>, s: &str) {
    // Every string here is bounded by the desired state's 16 KiB.
    let len = u16::try_from(s.len()).unwrap_or(u16::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn put_count(out: &mut Vec<u8>, n: usize) {
    out.extend_from_slice(&u16::try_from(n).unwrap_or(u16::MAX).to_be_bytes());
}

fn encode(
    container: &str,
    image: &str,
    args: &[String],
    env: &[(String, String)],
    ports: &[Port],
) -> Vec<u8> {
    let mut out = alloc::vec![1u8];
    put_str(&mut out, container);
    put_str(&mut out, image);
    put_count(&mut out, args.len());
    for a in args {
        put_str(&mut out, a);
    }
    put_count(&mut out, env.len());
    for (n, v) in env {
        put_str(&mut out, n);
        put_str(&mut out, v);
    }
    put_count(&mut out, ports.len());
    for p in ports {
        out.extend_from_slice(&p.number.to_be_bytes());
        out.push(match p.protocol {
            Protocol::Tcp => 1,
            Protocol::Udp => 2,
        });
        match &p.name {
            None => out.push(0),
            Some(n) => {
                out.push(1);
                put_str(&mut out, n);
            }
        }
    }
    out
}

/// The walk over the parsed text: what it found wrong, in order.
#[derive(Default)]
struct Check {
    unsupported: Vec<String>,
    problems: Vec<String>,
}

type Members = [(String, Value)];

impl Check {
    fn is_clean(&self) -> bool {
        self.unsupported.is_empty() && self.problems.is_empty()
    }

    fn problem(&mut self, p: String) {
        self.problems.push(p);
    }

    /// The members of an object at `path`, after noting every member not in `known` that asks
    /// for something.
    fn object<'v>(&mut self, path: &str, v: &'v Value, known: &[&str]) -> Option<&'v Members> {
        let Value::Object(members) = v else {
            self.problem(format!("{path} must be an object, not {}", v.kind()));
            return None;
        };
        for (name, value) in members {
            if !known.contains(&name.as_str()) && !value.is_empty() {
                self.unsupported.push(join(path, name));
            }
        }
        Some(members)
    }

    fn get<'v>(members: &'v Members, name: &str) -> Option<&'v Value> {
        members
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v)
            .filter(|v| !matches!(v, Value::Null))
    }

    fn string(&mut self, path: &str, v: Option<&Value>, required: bool) -> Option<String> {
        match v {
            Some(Value::Str(s)) => Some(s.clone()),
            Some(other) => {
                self.problem(format!("{path} must be a string, not {}", other.kind()));
                None
            }
            None => {
                if required {
                    self.problem(format!("{path} is required"));
                }
                None
            }
        }
    }

    fn integer(&mut self, path: &str, v: &Value, min: u32, max: u32) -> Option<u32> {
        let n = match v {
            Value::Number(text) => parse_int(text),
            _ => None,
        };
        match n {
            Some(n) if (min..=max).contains(&n) => Some(n),
            _ => {
                self.problem(format!("{path} must be an integer from {min} to {max}"));
                None
            }
        }
    }

    fn labels(&mut self, path: &str, v: Option<&Value>, values: bool) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        let Some(v) = v else {
            return out;
        };
        let Value::Object(members) = v else {
            self.problem(format!("{path} must be an object, not {}", v.kind()));
            return out;
        };
        if members.len() > MAX_LABELS {
            self.problem(format!("{path} has more than {MAX_LABELS} entries"));
            return out;
        }
        for (k, v) in members {
            let at = join(path, k);
            let Value::Str(s) = v else {
                self.problem(format!("{at} must be a string, not {}", v.kind()));
                continue;
            };
            if !label_key(k) {
                self.problem(format!("{at}: not a label key"));
            } else if values && !label_value(s) {
                self.problem(format!(
                    "{at}: a label value is at most 63 of letters, digits, - _ ., a letter or \
                     digit at each end"
                ));
            } else {
                out.insert(k.clone(), s.clone());
            }
        }
        out
    }

    fn deployment(&mut self, root: &Value) -> Option<Deployment> {
        let top = self.object("", root, &["apiVersion", "kind", "metadata", "spec"])?;
        let api = self.string("apiVersion", Self::get(top, "apiVersion"), true);
        if api.as_ref().is_some_and(|a| a != "apps/v1") {
            self.problem("apiVersion must be \"apps/v1\"".into());
        }
        let kind = self.string("kind", Self::get(top, "kind"), true);
        if kind.as_ref().is_some_and(|k| k != "Deployment") {
            self.problem("kind must be \"Deployment\"".into());
        }
        let name = self.metadata(Self::get(top, "metadata"));
        let spec = match Self::get(top, "spec") {
            Some(v) => self.spec(v),
            None => {
                self.problem("spec is required".into());
                None
            }
        };
        let (replicas, template, selector, template_labels) = spec?;
        let (name, labels, annotations) = name?;
        let lan_name = annotations.get(LAN_NAME).cloned();
        Some(Deployment {
            name,
            lan_name,
            replicas,
            template,
            labels: Labels {
                labels,
                annotations,
                selector,
                template: template_labels,
            },
        })
    }

    /// The app's name, its labels and its annotations.
    fn metadata(&mut self, v: Option<&Value>) -> Option<(String, Map, Map)> {
        let Some(v) = v else {
            self.problem("metadata is required".into());
            return None;
        };
        let m = self.object(
            "metadata",
            v,
            &["name", "namespace", "labels", "annotations"],
        )?;
        let name = self.string("metadata.name", Self::get(m, "name"), true);
        if let Some(ns) = self.string("metadata.namespace", Self::get(m, "namespace"), false)
            && ns != "default"
        {
            self.problem("metadata.namespace must be \"default\", or absent".into());
        }
        let labels = self.labels("metadata.labels", Self::get(m, "labels"), true);
        let annotations = self.labels("metadata.annotations", Self::get(m, "annotations"), false);
        let lan_name = annotations.get(LAN_NAME).cloned();
        if lan_name.as_ref().is_some_and(|n| !dns_label(n, MAX_NAME)) {
            self.problem(format!(
                "metadata.annotations.{LAN_NAME} must be 1 to 63 of a-z 0-9 -, a letter or digit \
                 at each end"
            ));
        }
        let name = name?;
        if !dns_label(&name, MAX_NAME) {
            self.problem(
                "metadata.name must be 1 to 63 of a-z 0-9 -, a letter or digit at each end".into(),
            );
            return None;
        }
        Some((name, labels, annotations))
    }

    fn spec(&mut self, v: &Value) -> Option<(u16, Template, Map, Map)> {
        let s = self.object("spec", v, &["replicas", "selector", "template"])?;
        let replicas = match Self::get(s, "replicas") {
            None => Some(1),
            Some(v) => self
                .integer("spec.replicas", v, 0, u32::from(MAX_REPLICAS))
                .and_then(|n| u16::try_from(n).ok()),
        };
        let selector = match Self::get(s, "selector") {
            None => {
                self.problem("spec.selector is required".into());
                None
            }
            Some(v) => self
                .object("spec.selector", v, &["matchLabels"])
                .map(|sel| {
                    self.labels(
                        "spec.selector.matchLabels",
                        Self::get(sel, "matchLabels"),
                        true,
                    )
                }),
        };
        if selector.as_ref().is_some_and(BTreeMap::is_empty) {
            self.problem("spec.selector.matchLabels is required and not empty".into());
        }
        let Some(tv) = Self::get(s, "template") else {
            self.problem("spec.template is required".into());
            return None;
        };
        let t = self.object("spec.template", tv, &["metadata", "spec"])?;
        let labels = match Self::get(t, "metadata") {
            Some(m) => self
                .object("spec.template.metadata", m, &["labels"])
                .map(|m| {
                    self.labels(
                        "spec.template.metadata.labels",
                        Self::get(m, "labels"),
                        true,
                    )
                })
                .unwrap_or_default(),
            None => BTreeMap::new(),
        };
        if labels.is_empty() {
            self.problem("spec.template.metadata.labels is required and not empty".into());
        }
        if let Some(sel) = &selector {
            for (k, v) in sel {
                if labels.get(k) != Some(v) {
                    self.problem(format!(
                        "spec.selector.matchLabels.{k} does not match the template's labels"
                    ));
                }
            }
        }
        let template = match Self::get(t, "spec") {
            Some(ps) => self.pod_spec(ps),
            None => {
                self.problem("spec.template.spec is required".into());
                None
            }
        };
        Some((replicas?, template?, selector?, labels))
    }

    fn pod_spec(&mut self, v: &Value) -> Option<Template> {
        let path = "spec.template.spec";
        let ps = self.object(path, v, &["containers"])?;
        let containers = match Self::get(ps, "containers") {
            Some(Value::Array(c)) if c.len() == 1 => c,
            Some(Value::Array(_)) | None => {
                self.problem(format!("{path}.containers must hold exactly one container"));
                return None;
            }
            Some(other) => {
                self.problem(format!(
                    "{path}.containers must be an array, not {}",
                    other.kind()
                ));
                return None;
            }
        };
        let cv = containers.first()?;
        let path = "spec.template.spec.containers[0]";
        let c = self.object(path, cv, &["name", "image", "args", "env", "ports"])?;
        let container = self.string(&join(path, "name"), Self::get(c, "name"), true);
        if container.as_ref().is_some_and(|n| !dns_label(n, MAX_NAME)) {
            self.problem(format!(
                "{path}.name must be 1 to 63 of a-z 0-9 -, a letter or digit at each end"
            ));
        }
        let image = self.string(&join(path, "image"), Self::get(c, "image"), true);
        if image.as_ref().is_some_and(|i| {
            i.is_empty() || i.len() > MAX_IMAGE || !i.bytes().all(|b| (0x21..=0x7e).contains(&b))
        }) {
            self.problem(format!(
                "{path}.image must be 1 to 255 bytes of printable ASCII without spaces"
            ));
        } else if image
            .as_ref()
            .is_some_and(|i| is_reference(i) && ImageRef::parse(i).is_none())
        {
            self.problem(format!(
                "{path}.image starts with sha256: and must then be 64 lower-case hex digits"
            ));
        }
        let args = self.args(path, Self::get(c, "args"));
        let env = self.env(path, Self::get(c, "env"));
        let ports = self.ports(path, Self::get(c, "ports"));
        let (container, image) = (container?, image?);
        let id = TemplateId(sha256(&[
            TEMPLATE,
            &encode(&container, &image, &args, &env, &ports),
        ]));
        Some(Template {
            container,
            image,
            args,
            env,
            ports,
            id,
        })
    }

    fn array<'v>(&mut self, path: &str, v: Option<&'v Value>, max: usize) -> &'v [Value] {
        match v {
            None => &[],
            Some(Value::Array(a)) if a.len() <= max => a,
            Some(Value::Array(_)) => {
                self.problem(format!("{path} has more than {max} entries"));
                &[]
            }
            Some(other) => {
                self.problem(format!("{path} must be an array, not {}", other.kind()));
                &[]
            }
        }
    }

    fn args(&mut self, path: &str, v: Option<&Value>) -> Vec<String> {
        let path = join(path, "args");
        let mut out = Vec::new();
        for (n, a) in self.array(&path, v, MAX_ENV).iter().enumerate() {
            match a {
                Value::Str(s) => out.push(s.clone()),
                other => self.problem(format!(
                    "{path}[{n}] must be a string, not {}",
                    other.kind()
                )),
            }
        }
        out
    }

    fn env(&mut self, path: &str, v: Option<&Value>) -> Vec<(String, String)> {
        let path = join(path, "env");
        let mut out: Vec<(String, String)> = Vec::new();
        for (n, e) in self.array(&path, v, MAX_ENV).iter().enumerate() {
            let at = format!("{path}[{n}]");
            let Some(m) = self.object(&at, e, &["name", "value"]) else {
                continue;
            };
            let name = self.string(&join(&at, "name"), Self::get(m, "name"), true);
            let value = self
                .string(&join(&at, "value"), Self::get(m, "value"), false)
                .unwrap_or_default();
            let Some(name) = name else {
                continue;
            };
            if !env_name(&name) {
                self.problem(format!(
                    "{at}.name must be letters, digits, - . _, not a digit first"
                ));
            } else if out.iter().any(|(n, _)| *n == name) {
                self.problem(format!("{at}.name {name:?} is given twice"));
            } else {
                out.push((name, value));
            }
        }
        out
    }

    fn ports(&mut self, path: &str, v: Option<&Value>) -> Vec<Port> {
        let path = join(path, "ports");
        let mut out: Vec<Port> = Vec::new();
        for (n, p) in self.array(&path, v, MAX_PORTS).iter().enumerate() {
            let at = format!("{path}[{n}]");
            let Some(m) = self.object(&at, p, &["containerPort", "protocol", "name"]) else {
                continue;
            };
            let number = match Self::get(m, "containerPort") {
                Some(v) => self
                    .integer(&join(&at, "containerPort"), v, 1, 65_535)
                    .and_then(|n| u16::try_from(n).ok()),
                None => {
                    self.problem(format!("{at}.containerPort is required"));
                    None
                }
            };
            let protocol =
                match self.string(&join(&at, "protocol"), Self::get(m, "protocol"), false) {
                    None => Some(Protocol::Tcp),
                    Some(p) if p == "TCP" => Some(Protocol::Tcp),
                    Some(p) if p == "UDP" => Some(Protocol::Udp),
                    Some(_) => {
                        self.problem(format!("{at}.protocol must be \"TCP\" or \"UDP\""));
                        None
                    }
                };
            let name = self.string(&join(&at, "name"), Self::get(m, "name"), false);
            if name.as_ref().is_some_and(|n| !dns_label(n, 15)) {
                self.problem(format!(
                    "{at}.name must be 1 to 15 of a-z 0-9 -, a letter or digit at each end"
                ));
            }
            if let (Some(number), Some(protocol)) = (number, protocol) {
                if out
                    .iter()
                    .any(|q| q.number == number && q.protocol == protocol)
                {
                    self.problem(format!("{at}: port {number} is given twice"));
                }
                out.push(Port {
                    number,
                    protocol,
                    name,
                });
            }
        }
        out
    }
}

fn join(path: &str, name: &str) -> String {
    if path.is_empty() {
        name.to_string()
    } else {
        format!("{path}.{name}")
    }
}

/// A non-negative integer written plainly (no fraction or exponent), up to `u32::MAX`.
fn parse_int(text: &str) -> Option<u32> {
    if text.is_empty() || text.len() > 10 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if text.len() > 1 && text.starts_with('0') {
        return None;
    }
    text.parse().ok()
}

/// 1 to `max` of `a-z 0-9 -`, a letter or digit at each end.
pub(crate) fn dns_label(s: &str, max: usize) -> bool {
    let b = s.as_bytes();
    let ok = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    !b.is_empty()
        && b.len() <= max
        && b.iter().all(|c| ok(c) || *c == b'-')
        && b.first().is_some_and(ok)
        && b.last().is_some_and(ok)
}

fn label_key(s: &str) -> bool {
    !s.is_empty() && s.len() <= 253 && s.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

fn label_value(s: &str) -> bool {
    let b = s.as_bytes();
    let ok = |c: &u8| c.is_ascii_alphanumeric();
    b.is_empty()
        || (b.len() <= 63
            && b.iter().all(|c| ok(c) || matches!(c, b'-' | b'_' | b'.'))
            && b.first().is_some_and(ok)
            && b.last().is_some_and(ok))
}

fn env_name(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 253
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_'))
        && !b.first().is_some_and(u8::is_ascii_digit)
}
