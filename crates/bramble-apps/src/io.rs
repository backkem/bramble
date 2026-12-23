//! What goes into the machine and what comes out of it, and the values it reports.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use bramble_keys::NodeId;
use bramble_state::Change;

use crate::{Invalid, Template, TemplateId};

/// What the node believes about a member's reachability, as gossip reports it. Health decides
/// only standing in and stepping back; it never moves placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Health {
    /// Heard from recently.
    Up,
    /// Not heard from for a while.
    Suspect,
    /// Not heard from for long, or never since this node learned of it.
    Down,
}

/// A replica on this box, as the machine names it to the host: a number, unique for the
/// machine's life (it starts again at 0 at boot, when the host has no replicas left).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReplicaId(u64);

impl ReplicaId {
    /// Wraps a number, as the host received it in [`Output::Start`].
    pub const fn from_u64(n: u64) -> Self {
        Self(n)
    }

    /// The number.
    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

impl fmt::Display for ReplicaId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "r{}", self.0)
    }
}

/// One entry of the shared map that may be desired state, as the host hands it over.
#[derive(Clone, PartialEq, Eq)]
pub struct Record {
    /// The map key. Keys that do not start with [`DESIRED_PREFIX`](crate::DESIRED_PREFIX)
    /// are ignored, so the host may pass every changed key.
    pub key: Vec<u8>,
    /// The value, or `None` for a tombstone (the app was deleted).
    pub value: Option<Vec<u8>>,
}

impl fmt::Debug for Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Record")
            .field("key_len", &self.key.len())
            .field("value_len", &self.value.as_ref().map(Vec::len))
            .finish()
    }
}

/// What a box's endpoint record in the shared map says, as the host decoded it: which box
/// published it (the owner of the key), for which app, the template of the ready replica it
/// names, and the incarnation the box was in when it published it. The address in it is the
/// host's business and is not handed over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// The box that published it.
    pub node: NodeId,
    /// The app.
    pub app: String,
    /// The template of the replica it names, or `None` if the record was withdrawn.
    pub template: Option<TemplateId>,
    /// The publishing box's incarnation when it wrote the record (0 for a withdrawn one). A
    /// record from an incarnation other than the one gossip knows the box to be in now names a
    /// replica that is gone with an earlier boot, and does not count.
    pub incarnation: u64,
}

/// What the host says about one of this box's replicas.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReplicaEvent {
    /// The host started it; it is not ready yet.
    Started,
    /// It is ready to serve, at this address: opaque bytes the machine puts in the endpoint
    /// it publishes, unchanged.
    Ready {
        /// Where the replica can be reached.
        address: Vec<u8>,
    },
    /// It could not be started, or it stopped by itself (crashed, exited). The host holds
    /// nothing of it any more.
    Failed,
}

impl fmt::Debug for ReplicaEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Started => f.write_str("Started"),
            Self::Ready { address } => f
                .debug_struct("Ready")
                .field("address_len", &address.len())
                .finish(),
            Self::Failed => f.write_str("Failed"),
        }
    }
}

/// One thing that happened, handed to [`Reconciler::handle`](crate::Reconciler::handle).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Input {
    /// Nothing happened but time passed. Call with this at
    /// [`Reconciler::next_deadline`](crate::Reconciler::next_deadline).
    Tick,
    /// The members of the mesh now, as this node's access core counts them. Replaces the set
    /// given before. A node takes part only while it is among them.
    Members(Vec<NodeId>),
    /// The members in reserve: those whose node facts state a label, low power or ephemeral (a
    /// phone, a browser tab; decision 0031). Placement takes them after the members of their
    /// site that are not (the crate docs say how). Replaces the set given before.
    Reserve(Vec<NodeId>),
    /// The site each member states in its node facts (a site label, as bytes), for members
    /// that state one. Placement spreads an app's replicas over the sites (the crate docs say
    /// how); a member not listed is at the site of no label. Replaces the sites given before.
    Sites(Vec<(NodeId, Vec<u8>)>),
    /// The members that state in their node facts that they run images by reference (decision
    /// 0070): an app whose image is an [`ImageRef`](crate::ImageRef) is placed only on them,
    /// apps by catalog name on every member as before. A hint for placement, not a promise: a
    /// member that states it and cannot run the image fails as any replica does, and the others
    /// stand in. Replaces the set given before; none until given.
    RunsImages(Vec<NodeId>),
    /// A member's health changed. A member starts `down` when this node learns of it.
    Health {
        /// The member.
        node: NodeId,
        /// Its health now.
        health: Health,
    },
    /// A member's incarnation as gossip knows it now (`bramble_gossip::Node::incarnation`):
    /// for another member, when it rises (the member booted again); for this node, when it
    /// learned it booted from older state.
    Incarnation {
        /// The member.
        node: NodeId,
        /// Its incarnation.
        incarnation: u64,
    },
    /// Entries of the shared map changed (or, after boot, every entry under the prefix).
    Desired(Vec<Record>),
    /// Endpoint records in the shared map changed (or, after boot, all of them), this box's
    /// own among them.
    Endpoints(Vec<Endpoint>),
    /// One of this box's replicas changed.
    Replica {
        /// The replica, as [`Output::Start`] named it.
        replica: ReplicaId,
        /// What happened to it.
        event: ReplicaEvent,
    },
    /// The owner applies desired state: a Deployment's JSON text. Gets exactly one [`Reply`].
    Apply {
        /// The caller's id for this request; the reply carries it.
        request: u64,
        /// The JSON text, kept in the map exactly as given.
        text: Vec<u8>,
    },
    /// The owner deletes an app. Gets exactly one [`Reply`].
    Delete {
        /// The caller's id for this request.
        request: u64,
        /// The app's name.
        name: String,
    },
    /// The owner asks how an app stands, as this node sees it: answered at once.
    Status {
        /// The caller's id for this request.
        request: u64,
        /// The app's name.
        name: String,
    },
    /// The answer to [`Output::Write`]: whether the shared map took the write, durably.
    Written {
        /// The request the write belongs to.
        request: u64,
        /// Whether the map took it.
        written: bool,
    },
}

/// How an app stands, as this node sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct AppStatus {
    /// How many replicas are wanted.
    pub replicas: u16,
    /// The template they should run.
    pub template: TemplateId,
    /// The boxes that should run one now, in placement order: the chosen boxes, with stand-ins
    /// for those this node does not count on now.
    pub placed: Vec<NodeId>,
    /// The boxes whose endpoint names a ready replica of the template, in order of node id.
    pub ready: Vec<NodeId>,
    /// The boxes whose endpoint names a ready replica of another template.
    pub older: Vec<NodeId>,
}

/// The answer to an apply, a delete or a status.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reply {
    /// The desired state is in the shared map, durably on this box. Every box reads it there.
    Applied,
    /// The delete is in the shared map.
    Deleted,
    /// How the app stands.
    Status(AppStatus),
    /// This node's map holds no app of that name.
    NotFound,
    /// Nothing was done.
    Refused(Error),
}

/// Something for people, tests and consumers to see.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// A replica of `app` on this box became ready.
    Ready {
        /// The app.
        app: String,
        /// Its template.
        template: TemplateId,
    },
    /// A replica of `app` on this box failed, for the `failures`-th time in a row for this
    /// template; it is started again after a backoff.
    Failed {
        /// The app.
        app: String,
        /// Its template.
        template: TemplateId,
        /// Failures in a row.
        failures: u32,
    },
    /// This box has failed to run `app` [`Config::give_up`] times in a row. It keeps trying,
    /// less often; the other boxes stand in for it once it has had no ready replica for the
    /// stand-in interval.
    CannotRun {
        /// The app.
        app: String,
        /// Its template.
        template: TemplateId,
    },
    /// This box runs `app` as a stand-in, for chosen boxes it does not count on now.
    StandIn {
        /// The app.
        app: String,
    },
    /// This box stopped a replica it no longer owes: the boxes that owe one have theirs ready.
    StepBack {
        /// The app.
        app: String,
    },
    /// No member states that it runs images by reference, so `app`, whose image is a reference,
    /// is placed nowhere (decision 0070). Said once, until a member that runs images is there or
    /// the app changes.
    Unplaced {
        /// The app.
        app: String,
        /// Its template.
        template: TemplateId,
    },
    /// Desired state in the map is not in the subset, so the app is not run. Every node reads
    /// the same text the same way and says the same.
    Refused {
        /// The map key's name.
        app: String,
        /// Why.
        why: String,
    },
}

/// Something for the caller to carry out, in the order given.
///
/// One call's outputs come in this order: `Publish` and `Withdraw`, then `Write`s, then
/// `Stop`s, then `Start`s, then `Reply`s, then `Event`s. So a box's endpoint for a new
/// template replaces the old one before the old replica stops, and an endpoint is withdrawn
/// before its replica stops.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Output {
    /// Publish this box's endpoint for `app` in the shared map, under the box's own key,
    /// replacing what it published before: a ready replica of `template` at `address`, written
    /// in `incarnation`.
    Publish {
        /// The app.
        app: String,
        /// The template of the ready replica.
        template: TemplateId,
        /// This box's incarnation, for the record.
        incarnation: u64,
        /// The address the host gave in [`ReplicaEvent::Ready`], unchanged.
        address: Vec<u8>,
    },
    /// Remove this box's endpoint for `app` from the shared map.
    Withdraw {
        /// The app.
        app: String,
    },
    /// Write this change of desired state to the shared map, then answer with
    /// [`Input::Written`].
    Write {
        /// The request it belongs to.
        request: u64,
        /// The change, for `bramble_state::Input::Write`.
        change: Change,
    },
    /// Stop this replica. No answer is needed; what the host says of it afterwards is ignored.
    Stop {
        /// The replica.
        replica: ReplicaId,
    },
    /// Start a replica of `app` that runs `template`, and say what becomes of it with
    /// [`Input::Replica`].
    Start {
        /// The new replica's name.
        replica: ReplicaId,
        /// The app.
        app: String,
        /// What to run.
        template: Template,
    },
    /// The reply to the request with this id.
    Reply {
        /// The request.
        request: u64,
        /// The reply.
        reply: Reply,
    },
    /// An event.
    Event(Event),
}

impl fmt::Debug for Output {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Publish {
                app,
                template,
                incarnation,
                address,
            } => f
                .debug_struct("Publish")
                .field("app", app)
                .field("template", template)
                .field("incarnation", incarnation)
                .field("address_len", &address.len())
                .finish(),
            Self::Withdraw { app } => f.debug_struct("Withdraw").field("app", app).finish(),
            Self::Write { request, change } => f
                .debug_struct("Write")
                .field("request", request)
                .field("change", change)
                .finish(),
            Self::Stop { replica } => f.debug_struct("Stop").field("replica", replica).finish(),
            Self::Start {
                replica,
                app,
                template,
            } => f
                .debug_struct("Start")
                .field("replica", replica)
                .field("app", app)
                .field("template", &template.id())
                .finish(),
            Self::Reply { request, reply } => f
                .debug_struct("Reply")
                .field("request", request)
                .field("reply", reply)
                .finish(),
            Self::Event(e) => f.debug_tuple("Event").field(e).finish(),
        }
    }
}

/// Why the machine could not boot, or why it refused a request.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The configuration is out of range.
    Config,
    /// The desired state is not in the subset ([`Deployment`](crate::Deployment)).
    Invalid(Invalid),
    /// Not an app name: 1 to 63 of `a-z 0-9 -`, a letter or digit at each end.
    Name,
    /// The shared map refused the write (it is full).
    Map,
    /// This node is not a member, so it cannot write desired state.
    NotMember,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config => f.write_str("the configuration is out of range"),
            Self::Invalid(why) => write!(f, "not a Deployment this mesh can run: {why}"),
            Self::Name => f.write_str("not an app name"),
            Self::Map => f.write_str("the shared map refused the write"),
            Self::NotMember => f.write_str("this node is not a member"),
        }
    }
}

impl core::error::Error for Error {}

/// The machine's settings. Times are in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// How long a box that should run an app must have been `down`, or without a ready
    /// replica, before the next box in placement order stands in for it.
    pub stand_in: u64,
    /// The wait before starting a failed replica again; doubled at each failure in a row.
    pub backoff: u64,
    /// The longest wait between starts.
    pub backoff_max: u64,
    /// After this many failures in a row the box says it cannot run the app
    /// ([`Event::CannotRun`]).
    pub give_up: u32,
}

impl Default for Config {
    /// Stand-ins after 30 s, a backoff from 1 s doubling to 30 s, and "cannot run" after three
    /// failures in a row.
    fn default() -> Self {
        Self {
            stand_in: 30_000,
            backoff: 1_000,
            backoff_max: 30_000,
            give_up: 3,
        }
    }
}

impl Config {
    pub(crate) fn check(&self) -> Result<(), Error> {
        let ok = self.stand_in > 0
            && self.backoff > 0
            && self.backoff_max >= self.backoff
            && self.give_up > 0;
        if ok { Ok(()) } else { Err(Error::Config) }
    }
}
