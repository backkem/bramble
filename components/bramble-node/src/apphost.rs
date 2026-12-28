//! The app host (decision 0017): the box's app replicas as devices on its app segment, started
//! and stopped as the reconciler asks, and watched until they serve. No I/O: the host hands this
//! what the fabric and the probes answered, and carries out the [`Effect`]s it returns.
//!
//! ```text
//!  reconciler ──start (app, template)──▶ app host ──ReplicaStart (name, image, address, …)──▶ fabric
//!            ◀── started · ready · failed ──        ◀── created, or why not; phases when polled ──
//!                                                    ──probe: a TCP connect to the first port──▶ replica
//! ```
//!
//! - **Addresses.** Each replica gets an address of the box's subnet that no replica of this box
//!   holds, from a range of [`HOSTS`] hosts starting at [`FIRST_HOST`] (hosts below it are left to
//!   devices placed by hand), handed out in turn so that an address freed is not given again
//!   until the range comes round. Its gateway is the box's router, host 1.
//! - **Names.** `<app>-<incarnation>-<replica>`: unique on the box across boots (the incarnation
//!   is raised at every boot), so a replica left from before a crash is never mistaken for a new
//!   one. The fabric puts the segment's name in front for the device's name.
//! - **Readiness.** A replica is `started` once the fabric took it, and `ready` once a TCP
//!   connection to its first port, from this node through the box's router, is accepted: probed
//!   every [`PROBE_EVERY`] ms, each connect given [`PROBE_TIME`] ms. A replica not ready within
//!   [`READY_TIME`] ms is `failed` and removed. A first port that is UDP cannot be probed: the
//!   replica is ready once the fabric says it runs. A template without ports is refused: there is
//!   nothing to tell it serves.
//! - **Liveness.** The fabric is asked for the box's replicas every [`POLL_EVERY`] ms while it
//!   has any: a replica the fabric no longer runs (it trapped, its program returned, it was
//!   stopped from outside, it is gone) is `failed`. A device the fabric lists that this host does
//!   not know (one left from before a crash of this box) is removed at once.
//! - **At boot** the host asks the fabric what it runs before it starts anything, and removes
//!   whatever is there: replicas are gone with the box, as the reconciler assumes.
//! - **What a replica is told** (decision 0018). After the template's environment, the host adds
//!   the replica's own facts under [`FACTS`], as Kubernetes tells a pod its name and its node:
//!   `app.bramble.app` (the app), `app.bramble.replica` (its name on this box),
//!   `app.bramble.node` (this box's node id), if the node's config names it,
//!   `app.bramble.store` (where it reaches this box's store interface), and if the box states
//!   one, `app.bramble.site` (its site label, decision 0026; the noticeboard records it, 0028),
//!   if the out side takes this box's apps' requests out, `app.bramble.out` (where; decision
//!   0075),
//!   and its **key** (decision 0052): `app.bramble.access-key-id` (its name) and
//!   `app.bramble.secret-access-key` (32 bytes of the box's random source, in hex), which this
//!   box's store interface takes for the bucket named as the app, to read and write, while the
//!   replica runs, and from no one else. A template whose
//!   environment sets a key under [`FACTS`] is refused: the facts are the host's to tell.
//! - **Images by reference** (decision 0070). A replica whose image is an image reference
//!   (`sha256:<hex>`) waits for its image: unless the fabric keeps it for this box already, the
//!   host reads the image, one object at `_images/<hex>` (decision 0072), through this node's own
//!   store as a client of the store interface would read it in parts (under tokens with
//!   [`FETCH_BIT`]): its size first, then its parts in order, hashed as they come. No constant
//!   bounds an image: the host gathers it whole to hand it over, and reserves its size first, so
//!   that a size this node cannot hold (past its address space or its memory limit) is refused
//!   in words before any part is read, the node running on. The whole is checked against the
//!   name and handed to the fabric (`image-fetch`, then
//!   `image-supplied`); every replica waiting for it is then asked of the fabric as any other.
//!   One read serves every replica of the image that waits. A read that fails fails those
//!   replicas, by a reason the reconciler's backoff answers: `image-absent` (the store names no
//!   such object), `image-unavailable` (named, but no reachable box gives the bytes, or they
//!   stopped half way), `image-mismatch` (bytes that are not those of the name) or
//!   `image-refused` (more than this node can hold, or the fabric's host would not take them,
//!   `why` the words). The
//!   host releases an image once no replica of this box names it.
//! - **Bounds.** At most [`MAX_REPLICAS`] replicas at once; a start past that is `failed`.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{Ipv6Addr, SocketAddr};

use bramble_appnet::{Kind, Prefix};
use bramble_apps::{ImageRef, Protocol, ReplicaEvent, Template};
use bramble_gossip::Time;
use bramble_keys::NodeId;
use sha2::{Digest as _, Sha256};

use crate::clients::ClientId;
use crate::host::Effect;
use crate::lines::event_line;
use crate::objects::ClientOp;
use crate::s3::Answer;

/// The bit that marks the app host's own reads of the store (images by reference, decision 0070)
/// among the tokens of the store's clients.
pub const FETCH_BIT: u64 = 1 << 63;

/// The bit that marks the probes' connection ids apart from the store interface's and the
/// layer 7 router's.
pub const PROBE_BIT: ClientId = 1 << 61;
/// The most replicas a box runs at once.
pub const MAX_REPLICAS: usize = 8;
/// The first host number of the box's subnet handed to replicas.
pub const FIRST_HOST: u32 = 0x1_0000;
/// How many host numbers, from [`FIRST_HOST`], replicas are given.
pub const HOSTS: u32 = 0x1_0000;
/// How often a replica that is not ready yet is probed, in ms.
pub const PROBE_EVERY: u64 = 200;
/// How long one probe's connect may take, in ms.
pub const PROBE_TIME: u64 = 300;
/// How long a replica may take to become ready, in ms; then it is `failed`.
pub const READY_TIME: u64 = 30_000;
/// How often the fabric is asked what it runs, while the box has replicas, in ms.
pub const POLL_EVERY: u64 = 1_000;
/// How long a replica that is stopped keeps running, so that requests already sent to it are
/// answered, in ms. A replica left from before a crash is removed at once.
pub const DRAIN: u32 = 1_000;
/// The prefix of the config keys the host sets for every replica: its facts.
pub const FACTS: &str = "app.bramble.";

/// What the fabric is asked to make: one replica, a device on the box's app segment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplicaSpec {
    /// Its name on this box (`<app>-<incarnation>-<replica>`).
    pub name: String,
    /// The image: a name the fabric resolves to a component and its settings.
    pub image: String,
    /// Its address, and the length of the box's subnet.
    pub address: (Ipv6Addr, u8),
    /// Its gateway: the box's router on the segment.
    pub gateway: Ipv6Addr,
    /// The first port the template lists, for the image's settings.
    pub port: u16,
    /// The template's environment, in order, then the replica's facts (under [`FACTS`]): the
    /// fabric's settings for the replica.
    pub env: Vec<(String, String)>,
    /// The template's arguments.
    pub args: Vec<String>,
}

/// A replica's phase as the fabric reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Phase {
    /// Asked for; not created yet.
    Starting,
    /// It runs.
    Running,
    /// It does not run any more, and why.
    Failed(String),
}

/// What the app host asks of the node in one call: effects for the glue, and what became of
/// replicas, for the reconciler.
pub(crate) struct Ctx {
    pub(crate) now: Time,
    /// The box's subnet, once it knows its mesh.
    pub(crate) subnet: Option<Prefix>,
    pub(crate) effects: Vec<Effect>,
    pub(crate) reports: Vec<(u64, ReplicaEvent)>,
    /// Why a replica of an app failed, in words, by the app.
    pub(crate) whys: Vec<(String, String)>,
    /// Reads of the store, each answered by [`AppHost::read`] with its token.
    pub(crate) reads: Vec<(u64, ClientOp)>,
}

impl Ctx {
    pub(crate) fn new(now: Time, subnet: Option<Prefix>) -> Ctx {
        Ctx {
            now,
            subnet,
            effects: Vec::new(),
            reports: Vec::new(),
            whys: Vec::new(),
            reads: Vec::new(),
        }
    }

    fn line(&mut self, kind: &str, fields: &[(&str, String)]) {
        self.effects.push(Effect::Print(event_line(kind, fields)));
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    /// Waiting for the box's first answer from the fabric, before which nothing is started.
    Held,
    /// Waiting for its image by reference to be read and handed to the fabric.
    Image,
    /// Asked of the fabric, not answered yet.
    Asked,
    /// The fabric took it; probed until it serves.
    Starting {
        /// The probe in flight, and when it gives up.
        probe: Option<(ClientId, u64)>,
        /// When the next probe goes.
        next: u64,
    },
    Ready,
}

struct Replica {
    app: String,
    /// Its key's secret, 64 hex digits; the key's id is its name.
    secret: String,
    name: String,
    template: Template,
    address: Ipv6Addr,
    port: u16,
    kind: Kind,
    state: State,
    /// When it was asked for.
    since: u64,
}

/// The box's replicas.
pub(crate) struct AppHost {
    /// The box has an app network: replicas can be started.
    on: bool,
    /// The fabric answered once: what it listed then is removed, and starts may go.
    cleared: bool,
    replicas: BTreeMap<u64, Replica>,
    /// The next host number to try, counted from [`FIRST_HOST`].
    next_host: u32,
    next_probe: u64,
    /// When the fabric is asked next; `None` while a poll is out or nothing needs one.
    poll_at: Option<u64>,
    polling: bool,
    /// Where replicas reach this box's store interface, if they are told.
    store: Option<SocketAddr>,
    /// This box's node id.
    node: NodeId,
    /// The site label this box states, if it states one.
    site: Option<String>,
    /// The most linear memory the node may grow to, if its embedder sets a limit.
    memory: Option<u64>,
    /// Where the out side takes the replicas' requests out, if it does (decision 0075).
    out: Option<SocketAddr>,
    /// Images by reference being read from the store, for the replicas that wait for them.
    fetches: BTreeMap<ImageRef, Fetch>,
    /// Images by reference the fabric keeps for this box.
    supplied: BTreeSet<ImageRef>,
    /// The box's own devices whose image is a reference (decision 0091: the sign-in device).
    devices: Vec<Device>,
    next_read: u64,
}

/// An image by reference being read: its size, then its parts in order.
struct Fetch {
    /// The read in flight; `None` while the fabric is handed the bytes.
    read: Option<u64>,
    /// The image's size, once the store said it.
    size: Option<u64>,
    bytes: Vec<u8>,
    /// The SHA-256 of the bytes so far, a part at a time: no one instant hashes it all.
    hash: Sha256,
    /// When to ask the store for the next part, in ms: a millisecond after the last came, so
    /// that each part is read, checked and hashed in an instant of its own (a part read from the
    /// box's own disk comes back in the same instant it is asked for).
    more_at: Option<u64>,
    /// When the read began, in ms.
    since: u64,
}

/// A device of the box's own whose image is a reference (decision 0091: the sign-in device): read
/// from the store and handed to the fabric as a replica's image is, then started by its role.
struct Device {
    role: String,
    image: ImageRef,
    state: DeviceState,
    /// How long to wait after the next failure, in ms.
    backoff: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeviceState {
    /// Its image is read, or the device started, at this time (ms), once the fabric answered.
    Waiting(u64),
    /// Its image is being read and handed over.
    Image,
    /// The fabric was asked to start it.
    Started,
}

/// How long a device whose image could not be read waits first, and at most, in ms.
const DEVICE_BACKOFF: (u64, u64) = (10_000, 300_000);

/// Why reading an image failed: the reason, and the words that go with it.
type Failed = (&'static str, Option<String>);

impl AppHost {
    /// The app host of a box; `on` if the box has an app network. One that is on asks the
    /// fabric at once what it runs. Its replicas are told `store` and `node`.
    pub(crate) fn new(on: bool, store: Option<SocketAddr>, node: NodeId, now: Time) -> AppHost {
        AppHost {
            store,
            node,
            site: None,
            memory: None,
            out: None,
            on,
            cleared: !on,
            replicas: BTreeMap::new(),
            next_host: 0,
            next_probe: 0,
            poll_at: on.then_some(now.as_millis()),
            polling: false,
            fetches: BTreeMap::new(),
            supplied: BTreeSet::new(),
            next_read: 0,
            devices: Vec::new(),
        }
    }

    /// Whether `token` is one of the app host's reads of the store.
    pub(crate) fn reads(token: u64) -> bool {
        token & FETCH_BIT != 0
    }

    /// An image it reads must fit in what is left of `memory`, if its embedder sets a limit.
    pub(crate) fn with_memory(mut self, memory: Option<u64>) -> AppHost {
        self.memory = memory;
        self
    }

    /// Its replicas are also told the site label this box states, if it states one.
    pub(crate) fn with_site(mut self, site: Option<String>) -> AppHost {
        self.site = site;
        self
    }

    /// Its replicas are also told where the out side takes their requests out, if it takes
    /// them (decision 0075): `app.bramble.out`.
    pub(crate) fn with_out(mut self, out: Option<SocketAddr>) -> AppHost {
        self.out = out;
        self
    }

    /// The box's device of `role` whose image is the reference `image`, if it has one (decision
    /// 0091): once the fabric has answered, the image is read from the store and handed over as a
    /// replica's is, and the device is started (`Effect::StartDevice`). A read that fails is said
    /// (`device-image-failed`) and tried again, after 10 s and then twice as long each time, up
    /// to 5 min.
    pub(crate) fn with_device(mut self, device: Option<(String, ImageRef)>) -> AppHost {
        self.devices.extend(device.map(|(role, image)| Device {
            role,
            image,
            state: DeviceState::Waiting(0),
            backoff: DEVICE_BACKOFF.0,
        }));
        self
    }

    /// The keys of the replicas this box runs now (decision 0052), by id: each one's secret and
    /// the bucket it is for, the bucket named as its app. A replica that stops, fails or is
    /// removed takes its key with it.
    pub(crate) fn keys(&self) -> BTreeMap<String, (String, String)> {
        self.replicas
            .values()
            .map(|r| (r.name.clone(), (r.secret.clone(), r.app.clone())))
            .collect()
    }

    /// Whether `id` is a probe's connection.
    pub(crate) fn owns(id: ClientId) -> bool {
        id & PROBE_BIT != 0
    }

    /// Starts replica `id` of `app`, running `template`; `incarnation` names it apart from
    /// those of earlier boots, and `secret` is its key's (decision 0052).
    pub(crate) fn start(
        &mut self,
        cx: &mut Ctx,
        id: u64,
        app: &str,
        template: Template,
        (incarnation, secret): (u64, [u8; 32]),
    ) {
        let name = format!("{app}-{incarnation}-{id}");
        let refuse = |cx: &mut Ctx, why: String| {
            cx.whys.push((app.to_owned(), why.clone()));
            cx.line(
                "replica-failed",
                &[
                    ("app", app.to_owned()),
                    ("replica", name.clone()),
                    ("reason", why),
                ],
            );
            cx.reports.push((id, ReplicaEvent::Failed));
        };
        if !self.on {
            return refuse(cx, "this box has no app network".to_owned());
        }
        let Some(subnet) = cx.subnet else {
            return refuse(cx, "this box knows no mesh yet".to_owned());
        };
        if self.replicas.len() >= MAX_REPLICAS {
            return refuse(cx, format!("this box runs {MAX_REPLICAS} replicas already"));
        }
        if let Some((key, _)) = template.env().iter().find(|(k, _)| k.starts_with(FACTS)) {
            return refuse(
                cx,
                format!("the environment sets {key}: keys under {FACTS} are the host's to tell"),
            );
        }
        let Some(first) = template.ports().first() else {
            return refuse(
                cx,
                "the template lists no port: nothing tells it serves".to_owned(),
            );
        };
        let (port, kind) = (
            first.number,
            match first.protocol {
                Protocol::Udp => Kind::Socket,
                _ => Kind::Http,
            },
        );
        let Some(address) = self.address(subnet) else {
            return refuse(cx, "no free address".to_owned());
        };
        let now = cx.now.as_millis();
        let replica = Replica {
            app: app.to_owned(),
            secret: secret.iter().map(|b| format!("{b:02x}")).collect(),
            name,
            template,
            address,
            port,
            kind,
            state: State::Held,
            since: now,
        };
        self.replicas.insert(id, replica);
        if self.cleared {
            self.ask(cx, id);
        }
    }

    /// The next free address of the range, in turn.
    fn address(&mut self, subnet: Prefix) -> Option<Ipv6Addr> {
        for _ in 0..HOSTS {
            let host = FIRST_HOST.checked_add(self.next_host)?;
            self.next_host = (self.next_host + 1) % HOSTS;
            let address = subnet.host(host)?;
            if self.replicas.values().all(|r| r.address != address) {
                return Some(address);
            }
        }
        None
    }

    /// Asks the fabric for replica `id`; first, if its image is a reference the fabric does not
    /// keep, reads the image (or waits for the read under way).
    fn ask(&mut self, cx: &mut Ctx, id: u64) {
        let Some(image) = self.replicas.get(&id).map(|r| r.template.image_ref()) else {
            return;
        };
        if let Some(image) = image
            && !self.supplied.contains(&image)
        {
            if let Some(r) = self.replicas.get_mut(&id) {
                r.state = State::Image;
            }
            self.fetch(cx, image);
            return;
        }
        let Some(r) = self.replicas.get_mut(&id) else {
            return;
        };
        let Some(gateway) = cx.subnet.and_then(|s| s.host(1)) else {
            return;
        };
        r.state = State::Asked;
        let mut env = r.template.env().to_vec();
        env.push((format!("{FACTS}app"), r.app.clone()));
        env.push((format!("{FACTS}replica"), r.name.clone()));
        env.push((format!("{FACTS}node"), self.node.to_string()));
        if let Some(store) = self.store {
            env.push((format!("{FACTS}store"), store.to_string()));
        }
        if let Some(site) = &self.site {
            env.push((format!("{FACTS}site"), site.clone()));
        }
        if let Some(out) = self.out {
            env.push((format!("{FACTS}out"), out.to_string()));
        }
        env.push((format!("{FACTS}access-key-id"), r.name.clone()));
        env.push((format!("{FACTS}secret-access-key"), r.secret.clone()));
        cx.line(
            "replica-start",
            &[
                ("app", r.app.clone()),
                ("replica", r.name.clone()),
                ("image", r.template.image().to_owned()),
                (
                    "address",
                    SocketAddr::new(r.address.into(), r.port).to_string(),
                ),
            ],
        );
        cx.effects.push(Effect::ReplicaStart(ReplicaSpec {
            name: r.name.clone(),
            image: r.template.image().to_owned(),
            address: (r.address, bramble_appnet::SUBNET_LEN),
            gateway,
            port: r.port,
            env,
            args: r.template.args().to_vec(),
        }));
        if self.poll_at.is_none() && !self.polling {
            self.poll_at = Some(cx.now.as_millis().saturating_add(POLL_EVERY));
        }
    }

    /// Reads `image` from the store, unless a read of it is under way.
    fn fetch(&mut self, cx: &mut Ctx, image: ImageRef) {
        if self.fetches.contains_key(&image) {
            return;
        }
        let token = self.read_token();
        cx.reads.push((token, ClientOp::Stream(image.key())));
        let fetch = Fetch {
            read: Some(token),
            size: None,
            bytes: Vec::new(),
            hash: Sha256::new(),
            more_at: None,
            since: cx.now.as_millis(),
        };
        self.fetches.insert(image, fetch);
    }

    /// Whether a device of the box's own waits for `image` to be read.
    fn device_waits(&self, image: &ImageRef) -> bool {
        self.devices
            .iter()
            .any(|d| d.state == DeviceState::Image && d.image == *image)
    }

    /// The devices that wait for `image` are started, now that the fabric keeps it.
    fn start_devices(&mut self, cx: &mut Ctx, image: &ImageRef) {
        for d in self
            .devices
            .iter_mut()
            .filter(|d| d.state == DeviceState::Image && d.image == *image)
        {
            d.state = DeviceState::Started;
            d.backoff = DEVICE_BACKOFF.0;
            cx.effects.push(Effect::StartDevice(d.role.clone()));
        }
    }

    /// The devices that wait for `image` could not have it: each says so and waits to try again.
    fn devices_failed(&mut self, cx: &mut Ctx, image: &ImageRef, reason: &str, why: Option<&str>) {
        let now = cx.now.as_millis();
        let mut lines = Vec::new();
        for d in self
            .devices
            .iter_mut()
            .filter(|d| d.state == DeviceState::Image && d.image == *image)
        {
            d.state = DeviceState::Waiting(now.saturating_add(d.backoff));
            let mut fields = vec![
                ("role", d.role.clone()),
                ("image", d.image.to_string()),
                ("reason", reason.to_owned()),
            ];
            fields.extend(why.map(|w| ("why", w.to_owned())));
            fields.push(("again-ms", d.backoff.to_string()));
            d.backoff = d.backoff.saturating_mul(2).min(DEVICE_BACKOFF.1);
            lines.push(fields);
        }
        for fields in lines {
            cx.line("device-image-failed", &fields);
        }
    }

    /// Stops replica `id`: the fabric removes it after [`DRAIN`].
    pub(crate) fn stop(&mut self, cx: &mut Ctx, id: u64) {
        let Some(r) = self.replicas.remove(&id) else {
            return;
        };
        if let State::Starting {
            probe: Some((probe, _)),
            ..
        } = r.state
        {
            cx.effects.push(Effect::ClientDrop { client: probe });
        }
        cx.line(
            "replica-stop",
            &[("app", r.app.clone()), ("replica", r.name.clone())],
        );
        if !matches!(r.state, State::Held | State::Image) {
            cx.effects.push(Effect::ReplicaStop {
                name: r.name,
                grace: DRAIN,
            });
        }
        self.let_go(cx, r.template.image_ref());
    }

    /// The store answered one of the app host's reads: the next part is asked for, or the image
    /// is whole, checked and handed to the fabric, or the replicas waiting for it fail.
    pub(crate) fn read(&mut self, cx: &mut Ctx, token: u64, answer: Answer) {
        let Some(image) = self
            .fetches
            .iter()
            .find(|(_, f)| f.read == Some(token))
            .map(|(image, _)| image.clone())
        else {
            return;
        };
        let streaming = matches!(answer, Answer::Head { .. } | Answer::Part(_));
        if self.waiting(&image).is_empty() && !self.device_waits(&image) {
            // Nothing waits for it any more: the read ends here.
            self.fetches.remove(&image);
            if streaming {
                cx.reads.push((token, ClientOp::GetAbort));
            }
            return;
        }
        let next = match self.fetches.get_mut(&image) {
            Some(fetch) => step(fetch, &image, answer, self.memory),
            None => return,
        };
        match next {
            Ok(step @ (Step::Size(_) | Step::More)) => {
                if let Step::Size(size) = step {
                    cx.line(
                        "image-fetch",
                        &[("image", image.to_string()), ("size", size.to_string())],
                    );
                }
                if let Some(fetch) = self.fetches.get_mut(&image) {
                    fetch.more_at = Some(cx.now.as_millis().saturating_add(1));
                }
            }
            Ok(Step::Whole(bytes)) => cx.effects.push(Effect::ImageSupply {
                image: image.to_string(),
                bytes,
            }),
            Err((reason, why)) => {
                self.fetches.remove(&image);
                if streaming {
                    // A stream begun: the store lets it go.
                    cx.reads.push((token, ClientOp::GetAbort));
                }
                self.fail_waiting(cx, &image, reason, why.as_deref());
                self.devices_failed(cx, &image, reason, why.as_deref());
            }
        }
    }

    /// The fabric answered the hand-over of `image`: the replicas waiting for it are asked of
    /// the fabric, or fail with its words.
    pub(crate) fn supplied(&mut self, cx: &mut Ctx, image: &str, result: Result<(), String>) {
        let Some(image) = ImageRef::parse(image) else {
            return;
        };
        let Some(fetch) = self.fetches.remove(&image) else {
            return;
        };
        match result {
            Ok(()) => {
                let size = fetch.size.unwrap_or(0);
                let took = cx.now.as_millis().saturating_sub(fetch.since);
                cx.line(
                    "image-supplied",
                    &[
                        ("image", image.to_string()),
                        ("size", size.to_string()),
                        ("after-ms", took.to_string()),
                    ],
                );
                self.supplied.insert(image.clone());
                let waiting = self.waiting(&image);
                for id in &waiting {
                    self.ask(cx, *id);
                }
                self.start_devices(cx, &image);
                if waiting.is_empty() {
                    self.let_go(cx, Some(image));
                }
            }
            Err(why) => {
                self.fail_waiting(cx, &image, "image-refused", Some(&why));
                self.devices_failed(cx, &image, "image-refused", Some(&why));
            }
        }
    }

    /// The replicas that wait for `image`.
    fn waiting(&self, image: &ImageRef) -> Vec<u64> {
        self.replicas
            .iter()
            .filter(|(_, r)| r.state == State::Image)
            .filter(|(_, r)| r.template.image_ref().as_ref() == Some(image))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Every replica waiting for `image` fails, for `reason`.
    fn fail_waiting(&mut self, cx: &mut Ctx, image: &ImageRef, reason: &str, why: Option<&str>) {
        for id in self.waiting(image) {
            self.fail_why(cx, id, reason, why, false);
        }
    }

    /// The fabric need no longer keep `image` if no replica of this box names it.
    fn let_go(&mut self, cx: &mut Ctx, image: Option<ImageRef>) {
        let Some(image) = image else {
            return;
        };
        let named = self
            .replicas
            .values()
            .any(|r| r.template.image_ref().as_ref() == Some(&image))
            || self.devices.iter().any(|d| d.image == image);
        if !named && self.supplied.remove(&image) {
            cx.effects.push(Effect::ImageRelease(image.to_string()));
        }
    }

    fn read_token(&mut self) -> u64 {
        self.next_read = self.next_read.wrapping_add(1);
        FETCH_BIT | (self.next_read & (FETCH_BIT - 1))
    }

    /// The fabric answered a start.
    pub(crate) fn started(&mut self, cx: &mut Ctx, name: &str, result: Result<(), String>) {
        let Some((&id, r)) = self.replicas.iter_mut().find(|(_, r)| r.name == name) else {
            return;
        };
        if r.state != State::Asked {
            return;
        }
        match result {
            Ok(()) => {
                let now = cx.now.as_millis();
                r.state = State::Starting {
                    probe: None,
                    next: now.saturating_add(PROBE_EVERY),
                };
                cx.reports.push((id, ReplicaEvent::Started));
            }
            Err(why) => self.fail(cx, id, &why, false),
        }
    }

    /// The fabric's replicas on this box, by name, and their phases.
    pub(crate) fn polled(&mut self, cx: &mut Ctx, listed: Result<Vec<(String, Phase)>, String>) {
        self.polling = false;
        let listed = match listed {
            Ok(listed) => listed,
            Err(why) => {
                // Nothing is known of what runs. The first time, starts go ahead all the same
                // (a fabric that cannot list cannot hold anything from before either).
                cx.line("replica-poll-failed", &[("reason", why)]);
                if !self.cleared {
                    self.cleared = true;
                    self.ask_held(cx);
                }
                self.schedule(cx);
                return;
            }
        };
        let now = cx.now.as_millis();
        // What the fabric runs that this host does not know: left from before.
        for (name, _) in &listed {
            if !self.replicas.values().any(|r| r.name == *name) {
                cx.line("replica-orphan", &[("replica", name.clone())]);
                cx.effects.push(Effect::ReplicaStop {
                    name: name.clone(),
                    grace: 0,
                });
            }
        }
        if !self.cleared {
            self.cleared = true;
            self.ask_held(cx);
        }
        let ids: Vec<u64> = self.replicas.keys().copied().collect();
        for id in ids {
            let Some(r) = self.replicas.get_mut(&id) else {
                continue;
            };
            if matches!(r.state, State::Held | State::Image | State::Asked) {
                continue;
            }
            let phase = listed.iter().find(|(n, _)| *n == r.name).map(|(_, p)| p);
            match phase {
                None => self.fail(cx, id, "the fabric no longer runs it", false),
                Some(Phase::Failed(why)) => {
                    let why = why.clone();
                    self.fail(cx, id, &why, true);
                }
                Some(Phase::Running) if r.kind == Kind::Socket => {
                    if matches!(r.state, State::Starting { .. }) {
                        r.state = State::Ready;
                        let (address, port, name, app) =
                            (r.address, r.port, r.name.clone(), r.app.clone());
                        ready_line(cx, &app, &name, address, port, now.saturating_sub(r.since));
                        cx.reports.push((
                            id,
                            ReplicaEvent::Ready {
                                address: address_bytes(Kind::Socket, address, port),
                            },
                        ));
                    }
                }
                _ => {}
            }
        }
        self.schedule(cx);
    }

    /// Asks the fabric for every replica held until its first answer.
    fn ask_held(&mut self, cx: &mut Ctx) {
        let held: Vec<u64> = self
            .replicas
            .iter()
            .filter(|(_, r)| r.state == State::Held)
            .map(|(id, _)| *id)
            .collect();
        for id in held {
            self.ask(cx, id);
        }
    }

    /// Asks the fabric again in [`POLL_EVERY`], while there is anything to watch.
    fn schedule(&mut self, cx: &Ctx) {
        self.poll_at = (!self.replicas.is_empty() || !self.cleared)
            .then(|| cx.now.as_millis().saturating_add(POLL_EVERY));
    }

    /// A probe connected: the replica serves.
    pub(crate) fn connected(&mut self, cx: &mut Ctx, probe: ClientId) {
        cx.effects.push(Effect::ClientDrop { client: probe });
        let Some((&id, r)) = self.replicas.iter_mut().find(
            |(_, r)| matches!(r.state, State::Starting { probe: Some((p, _)), .. } if p == probe),
        ) else {
            return;
        };
        r.state = State::Ready;
        let now = cx.now.as_millis();
        let (address, port, kind) = (r.address, r.port, r.kind);
        let (name, app) = (r.name.clone(), r.app.clone());
        ready_line(cx, &app, &name, address, port, now.saturating_sub(r.since));
        cx.reports.push((
            id,
            ReplicaEvent::Ready {
                address: address_bytes(kind, address, port),
            },
        ));
    }

    /// A probe could not connect: another follows.
    pub(crate) fn connect_failed(&mut self, cx: &mut Ctx, probe: ClientId) {
        cx.effects.push(Effect::ClientDrop { client: probe });
        let now = cx.now.as_millis();
        for r in self.replicas.values_mut() {
            if let State::Starting {
                probe: p @ Some(_),
                next,
            } = &mut r.state
                && p.is_some_and(|(id, _)| id == probe)
            {
                *p = None;
                *next = now.saturating_add(PROBE_EVERY);
            }
        }
    }

    /// Time passed: probes go out or time out, replicas that take too long fail, the fabric is
    /// asked what it runs.
    pub(crate) fn tick(&mut self, cx: &mut Ctx) {
        let now = cx.now.as_millis();
        let ids: Vec<u64> = self.replicas.keys().copied().collect();
        for id in ids {
            let Some(r) = self.replicas.get_mut(&id) else {
                continue;
            };
            let State::Starting { probe, next } = &mut r.state else {
                continue;
            };
            if now >= r.since.saturating_add(READY_TIME) {
                self.fail(cx, id, "not ready in time", true);
                continue;
            }
            if let Some((p, until)) = *probe
                && now >= until
            {
                cx.effects.push(Effect::ClientDrop { client: p });
                *probe = None;
                *next = now.saturating_add(PROBE_EVERY);
            }
            if probe.is_none() && now >= *next && r.kind == Kind::Http {
                self.next_probe = self.next_probe.wrapping_add(1);
                let p = PROBE_BIT | (self.next_probe & (PROBE_BIT - 1));
                *probe = Some((p, now.saturating_add(PROBE_TIME)));
                cx.effects.push(Effect::ClientConnect {
                    client: p,
                    from: None,
                    watched: false,
                    to: SocketAddr::new(r.address.into(), r.port),
                });
            }
        }
        if self.poll_at.is_some_and(|at| now >= at) {
            self.poll_at = None;
            self.polling = true;
            cx.effects.push(Effect::ReplicaPoll);
        }
        // The box's own devices by reference, once the fabric answered: each image read, or the
        // device started if the fabric keeps it already.
        if self.cleared {
            for i in 0..self.devices.len() {
                let Some(d) = self.devices.get_mut(i) else {
                    continue;
                };
                let DeviceState::Waiting(at) = d.state else {
                    continue;
                };
                if now < at {
                    continue;
                }
                d.state = DeviceState::Image;
                let image = d.image.clone();
                if self.supplied.contains(&image) {
                    self.start_devices(cx, &image);
                } else {
                    cx.line(
                        "device-image",
                        &[("role", d.role.clone()), ("image", image.to_string())],
                    );
                    self.fetch(cx, image);
                }
            }
        }
        // Images being read: the next part of each, or the read let go if nothing waits for it.
        let due: Vec<ImageRef> = self
            .fetches
            .iter()
            .filter(|(_, f)| f.more_at.is_some_and(|at| now >= at))
            .map(|(image, _)| image.clone())
            .collect();
        for image in due {
            let wanted = !self.waiting(&image).is_empty() || self.device_waits(&image);
            let Some(fetch) = self.fetches.get_mut(&image) else {
                continue;
            };
            fetch.more_at = None;
            let Some(token) = fetch.read else {
                continue;
            };
            if wanted {
                cx.reads.push((token, ClientOp::GetMore));
            } else {
                self.fetches.remove(&image);
                cx.reads.push((token, ClientOp::GetAbort));
            }
        }
    }

    /// When to call [`tick`](Self::tick).
    pub(crate) fn next_deadline(&self) -> Option<Time> {
        let replicas = self.replicas.values().filter_map(|r| match r.state {
            State::Starting { probe, next } => Some(
                probe
                    .map_or(next, |(_, until)| until)
                    .min(r.since.saturating_add(READY_TIME)),
            ),
            _ => None,
        });
        let fetches = self.fetches.values().filter_map(|f| f.more_at);
        let devices = self.devices.iter().filter_map(|d| match d.state {
            DeviceState::Waiting(at) if self.cleared => Some(at),
            _ => None,
        });
        replicas
            .chain(self.poll_at)
            .chain(fetches)
            .chain(devices)
            .min()
            .map(Time::from_millis)
    }

    /// Replica `id` failed: it is removed, and the reconciler told.
    fn fail(&mut self, cx: &mut Ctx, id: u64, reason: &str, remove: bool) {
        self.fail_why(cx, id, reason, None, remove);
    }

    /// The same, with words that go with the reason (`why=`).
    fn fail_why(&mut self, cx: &mut Ctx, id: u64, reason: &str, why: Option<&str>, remove: bool) {
        let Some(r) = self.replicas.remove(&id) else {
            return;
        };
        if let State::Starting {
            probe: Some((p, _)),
            ..
        } = r.state
        {
            cx.effects.push(Effect::ClientDrop { client: p });
        }
        let words = why.map_or(reason.to_owned(), |why| format!("{reason}: {why}"));
        cx.whys.push((r.app.clone(), words));
        let mut fields = vec![
            ("app", r.app.clone()),
            ("replica", r.name.clone()),
            ("reason", reason.to_owned()),
        ];
        if let Some(why) = why {
            fields.push(("why", why.to_owned()));
        }
        cx.line("replica-failed", &fields);
        if remove {
            cx.effects.push(Effect::ReplicaStop {
                name: r.name,
                grace: 0,
            });
        }
        cx.reports.push((id, ReplicaEvent::Failed));
        self.let_go(cx, r.template.image_ref());
    }
}

/// What one answer of the store gives a read of an image.
enum Step {
    /// The image's size, its room reserved: its first part is asked for next.
    Size(u64),
    /// A part: the next is asked for.
    More,
    /// The image, whole and checked against its name.
    Whole(Vec<u8>),
}

/// The store's `answer` to `fetch`'s read of `image`: an object of one chunk comes whole
/// (`Found`), a larger one as its head and then its parts, and `End` once they all came and the
/// whole matched its hash.
fn step(
    fetch: &mut Fetch,
    image: &ImageRef,
    answer: Answer,
    memory: Option<u64>,
) -> Result<Step, Failed> {
    match answer {
        Answer::Found { bytes, .. } => {
            fetch.size = Some(bytes.len() as u64);
            fetch.hash.update(&bytes);
            fetch.bytes = bytes;
            whole(fetch, image)
        }
        Answer::Head { size, .. } if fetch.size.is_none() => {
            fetch.bytes = room(size, memory)?;
            fetch.size = Some(size);
            Ok(Step::Size(size))
        }
        Answer::Part(bytes) if fetch.size.is_some() => {
            let size = fetch.size.unwrap_or(0);
            let have = (fetch.bytes.len() as u64).saturating_add(bytes.len() as u64);
            if have > size {
                return Err((
                    "image-unavailable",
                    Some("more bytes than its size".to_owned()),
                ));
            }
            fetch.hash.update(&bytes);
            fetch.bytes.extend_from_slice(&bytes);
            Ok(Step::More)
        }
        Answer::End if fetch.size == Some(fetch.bytes.len() as u64) => whole(fetch, image),
        Answer::NotFound => Err(("image-absent", None)),
        Answer::Unavailable(_) | Answer::Cut => Err(("image-unavailable", None)),
        Answer::Refused(refusal) => Err(("image-unavailable", Some(format!("{refusal:?}")))),
        _ => Err(("image-unavailable", None)),
    }
}

/// What an image's room leaves free of a memory limit, for the rest of the node's work while
/// the image is read: its parts as they come, and what else it does meanwhile.
const HEADROOM: u64 = 4 << 20;

/// Room for an image of `size` bytes, reserved whole before its first part: a size this node
/// cannot hold is refused in words, never a fault. Past its address space, or past what the
/// allocator gets, `try_reserve` says so; past a memory limit its embedder sets (`memory`), which
/// the fabric enforces by faulting the device, the node says so first, from its linear memory's
/// size now.
fn room(size: u64, memory: Option<u64>) -> Result<Vec<u8>, Failed> {
    let refused = || {
        Err((
            "image-refused",
            Some(format!("{size} bytes: more than this node can hold")),
        ))
    };
    if let Some(limit) = memory
        && size.saturating_add(HEADROOM) > limit.saturating_sub(linear_memory())
    {
        return refused();
    }
    let mut bytes = Vec::new();
    match usize::try_from(size) {
        Ok(n) if bytes.try_reserve_exact(n).is_ok() => Ok(bytes),
        _ => refused(),
    }
}

/// The node's linear memory now, in bytes.
#[cfg(target_arch = "wasm32")]
fn linear_memory() -> u64 {
    (core::arch::wasm32::memory_size::<0>() as u64).saturating_mul(64 << 10)
}

/// The node's linear memory now: natively (the node's tests), nothing is counted.
#[cfg(not(target_arch = "wasm32"))]
fn linear_memory() -> u64 {
    0
}

/// The image's bytes, all read: checked against its name and handed over.
fn whole(fetch: &mut Fetch, image: &ImageRef) -> Result<Step, Failed> {
    let hash: [u8; 32] = std::mem::take(&mut fetch.hash).finalize().into();
    if ImageRef::of_digest(&hash) != *image {
        return Err(("image-mismatch", None));
    }
    fetch.read = None;
    Ok(Step::Whole(std::mem::take(&mut fetch.bytes)))
}

fn ready_line(cx: &mut Ctx, app: &str, name: &str, address: Ipv6Addr, port: u16, took: u64) {
    cx.line(
        "replica-ready",
        &[
            ("app", app.to_owned()),
            ("replica", name.to_owned()),
            ("address", SocketAddr::new(address.into(), port).to_string()),
            ("after-ms", took.to_string()),
        ],
    );
}

/// The address a ready replica hands the reconciler, which puts it in the endpoint unchanged:
/// its kind (1 HTTP, 2 socket), its address and its port, 19 bytes.
pub(crate) fn address_bytes(kind: Kind, address: Ipv6Addr, port: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(19);
    out.push(match kind {
        Kind::Socket => 2,
        _ => 1,
    });
    out.extend_from_slice(&address.octets());
    out.extend_from_slice(&port.to_be_bytes());
    out
}

/// The kind, address and port in [`address_bytes`]' bytes.
pub(crate) fn parse_address(bytes: &[u8]) -> Option<(Kind, Ipv6Addr, u16)> {
    let (kind, rest) = bytes.split_first()?;
    let (address, port) = rest.split_first_chunk::<16>()?;
    let port: [u8; 2] = port.try_into().ok()?;
    let kind = match kind {
        1 => Kind::Http,
        2 => Kind::Socket,
        _ => return None,
    };
    Some((kind, Ipv6Addr::from(*address), u16::from_be_bytes(port)))
}

#[cfg(test)]
mod image_tests {
    use super::*;

    /// A size this node cannot hold is refused in words before any part is read, whatever it is:
    /// no constant of ours, only what memory can take.
    #[test]
    fn an_image_larger_than_this_node_can_hold_is_refused_in_words() {
        let image = ImageRef::of(b"any");
        let mut fetch = Fetch {
            read: Some(1),
            size: None,
            bytes: Vec::new(),
            hash: Sha256::new(),
            more_at: None,
            since: 0,
        };
        let head = |size| Answer::Head {
            hash: bramble_store::ObjectHash::of(b"any"),
            size,
            content_type: bramble_store::ContentType::default(),
        };
        for size in [u64::MAX, 5 << 50] {
            match step(&mut fetch, &image, head(size), None) {
                Err((reason, Some(why))) => {
                    assert_eq!(reason, "image-refused");
                    assert_eq!(why, format!("{size} bytes: more than this node can hold"));
                }
                _ => panic!("{size} taken"),
            }
            assert!(fetch.size.is_none() && fetch.bytes.capacity() == 0);
        }
        // Past the old bound of 16 MiB: taken, its room reserved.
        assert!(matches!(
            step(&mut fetch, &image, head(17 << 20), None),
            Ok(Step::Size(_))
        ));
        assert!(fetch.bytes.capacity() >= 17 << 20);
        // Under a limit its embedder sets: what does not fit beside the headroom is refused.
        let mut fetch = Fetch {
            read: Some(1),
            size: None,
            bytes: Vec::new(),
            hash: Sha256::new(),
            more_at: None,
            since: 0,
        };
        // 24 MiB beside what the node's memory is now (nothing, natively; the test's own, as wasm).
        let limit = Some(linear_memory() + (24 << 20));
        assert!(matches!(
            step(&mut fetch, &image, head(21 << 20), limit),
            Err(("image-refused", Some(_)))
        ));
        assert!(matches!(
            step(&mut fetch, &image, head(19 << 20), limit),
            Ok(Step::Size(_))
        ));
    }
}

#[cfg(test)]
mod device_tests {
    use super::*;

    fn node() -> NodeId {
        bramble_keys::SecretKey::from_bytes(&[3; 32]).node_id()
    }

    /// A device of the box's own by reference (decision 0091): read once the fabric answered,
    /// started once handed over, and a read that fails said and tried again later.
    #[test]
    fn a_device_by_reference_is_read_then_started_and_tried_again() {
        let bytes = b"the sign-in device".to_vec();
        let image = ImageRef::of(&bytes);
        let at = |ms| Time::from_millis(ms);
        let mut host = AppHost::new(true, None, node(), at(0))
            .with_device(Some(("sign-in".to_owned(), image.clone())));
        // Nothing before the fabric's first answer.
        let mut cx = Ctx::new(at(0), None);
        host.tick(&mut cx);
        assert!(cx.reads.is_empty() && host.next_deadline().is_none());
        host.polled(&mut cx, Ok(Vec::new()));
        assert_eq!(host.next_deadline(), Some(at(0)));
        // Read; the store has no such object yet: said, and tried again after 10 s.
        let mut cx = Ctx::new(at(5), None);
        host.tick(&mut cx);
        let [(token, ClientOp::Stream(_))] = cx.reads[..] else {
            panic!("one read: {:?}", cx.reads.len());
        };
        host.read(&mut cx, token, Answer::NotFound);
        let said: Vec<String> = cx
            .effects
            .iter()
            .filter_map(|e| match e {
                Effect::Print(l) => Some(l.clone()),
                _ => None,
            })
            .collect();
        assert!(
            said.iter()
                .any(|l| l.starts_with("device-image role=sign-in"))
        );
        assert!(said.iter().any(|l| {
            l.starts_with("device-image-failed role=sign-in")
                && l.contains("reason=image-absent")
                && l.contains("again-ms=10000")
        }));
        assert_eq!(host.next_deadline(), Some(at(10_005)));
        // Then the object is there: handed over, and the device started.
        let mut cx = Ctx::new(at(10_005), None);
        host.tick(&mut cx);
        let [(token, ClientOp::Stream(_))] = cx.reads[..] else {
            panic!("a read again");
        };
        host.read(
            &mut cx,
            token,
            Answer::Found {
                hash: bramble_store::ObjectHash::of(&bytes),
                content_type: bramble_store::ContentType::default(),
                bytes: bytes.clone(),
            },
        );
        assert!(
            cx.effects.iter().any(
                |e| matches!(e, Effect::ImageSupply { image: i, .. } if *i == image.to_string())
            )
        );
        let mut cx = Ctx::new(at(10_006), None);
        host.supplied(&mut cx, &image.to_string(), Ok(()));
        assert!(
            cx.effects
                .iter()
                .any(|e| matches!(e, Effect::StartDevice(r) if r == "sign-in"))
        );
        // Kept: no replica names it, but the device does.
        assert!(
            !cx.effects
                .iter()
                .any(|e| matches!(e, Effect::ImageRelease(_)))
        );
        assert!(host.next_deadline().is_none_or(|t| t > at(10_006)));
    }
}
