//! The machine: one node's part of the object store.

mod large;

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec::Vec;
use core::fmt;

use bramble_keys::NodeId;
use bramble_state::{Change, Time};
use sha2::Sha256;

use crate::index::{Entry, check_key, decode_value, encode_value, index_key, object_key};
use crate::list::page;
use crate::message::{
    self, HEADER, MAX_MESSAGE, Message, OFFER_ITEM, PIECE, STATUS_ITEM, Want, answer_cost,
};
use crate::place::{by_site, rank, reserve_last, walk};
use crate::tree::{CHUNK, Tree};
use crate::{
    Config, ContentType, Error, Event, Health, IndexRecord, Input, List, Listing, Named,
    ObjectHash, Output, Reply, Shortage,
};

/// Fetch messages a node keeps unanswered on one link, and fetches it serves at once per link.
pub(crate) const WINDOW: usize = 2;
/// Copies being fetched at once, and the bytes they may add up to (one is always allowed). A
/// copy of an object of more than one chunk counts one chunk: it fetches one file at a time.
const MAX_TRANSFERS: usize = 64;
const TRANSFER_BYTES: u64 = 4 << 20;
/// Gets waiting at once, of any size.
const MAX_GETS: usize = 64;
/// Gets of objects of more than one chunk handing out bytes at once; more wait, holding none.
const MAX_STREAMS: usize = 4;
/// Puts started with [`Input::PutStart`] taken at once; a fifth is refused [`Error::Busy`].
pub const MAX_PUTS: usize = 4;
/// Peers remembered per object as holding it, while this node lacks it.
const MAX_HINTS: usize = 8;
/// Objects not in the index yet for which such peers are remembered.
const MAX_EARLY: usize = 4_096;
/// Hashes per offer, and items per status or refusals message, that fit one message.
const OFFERS: usize = (MAX_MESSAGE - HEADER) / OFFER_ITEM;
const STATUSES: usize = (MAX_MESSAGE - HEADER) / STATUS_ITEM;

/// One node's part of the object store: which objects it holds and owes, its links and its
/// transfers. A sans-IO state machine: see the crate docs for the rules.
#[derive(Clone)]
pub struct Store {
    config: Config,
    id: NodeId,
    now: u64,
    /// The members, this node among them; empty while it is not one.
    members: BTreeSet<NodeId>,
    /// The members in reserve (decision 0031).
    reserve: BTreeSet<NodeId>,
    /// The site each member states, for those that state one.
    sites: BTreeMap<NodeId, Vec<u8>>,
    /// Members believed `down`, and since when.
    down: BTreeMap<NodeId, u64>,
    /// Members `down` for at least the stand-in interval.
    long_down: BTreeSet<NodeId>,
    /// Members passed over now (decision 0063): reported `down`, or not heard of for
    /// [`Config::unheard`] since this node learned of them.
    missing: BTreeSet<NodeId>,
    /// The members the **covering** boxes skip: the missing ones that are not long down, as of
    /// the last instant that has passed, and none while this box is out of touch.
    covered: BTreeSet<NodeId>,
    /// The instant of a change to health not yet taken into `covered`.
    health_at: Option<u64>,
    /// The index: object key to the current object, its size and its content type.
    index: BTreeMap<Vec<u8>, Named>,
    /// Every object the index refers to or this box holds.
    objects: BTreeMap<ObjectHash, Obj>,
    /// Every file on this box's disk, as far as the machine knows: its size, and how many
    /// objects of more than one chunk (held, being copied or being put) name it.
    files: BTreeMap<ObjectHash, File>,
    /// Files handed to the disk and not answered yet, and what waits for each.
    keeping: BTreeMap<ObjectHash, Keeping>,
    /// Held objects nothing refers to, by the moment the grace period ends.
    garbage: BTreeSet<(u64, ObjectHash)>,
    /// Peers that offered objects this node does not know of yet.
    early: BTreeMap<ObjectHash, BTreeSet<NodeId>>,
    links: BTreeMap<NodeId, Link>,
    /// Files being fetched.
    transfers: BTreeMap<ObjectHash, Transfer>,
    /// Objects of more than one chunk whose tree this box is reading from its disk or fetching.
    fills: BTreeMap<ObjectHash, Fill>,
    /// Objects this node should hold and lacks, not being fetched yet.
    want: BTreeSet<ObjectHash>,
    /// Objects this node should hold and no linked peer had; tried again on a change.
    stalled: BTreeSet<ObjectHash>,
    /// Objects this box refuses for room (decision 0072), with the bytes it was short by.
    refusing: BTreeMap<ObjectHash, u64>,
    /// Bytes this box has let go since it last withdrew a refusal.
    freed: u64,
    /// Refusals made or withdrawn, to tell every linked member.
    refusal_news: BTreeMap<ObjectHash, bool>,
    /// Peers whose link came up, to be told every refusal.
    refusal_peers: BTreeSet<NodeId>,
    /// Puts and deletes waiting for their index write.
    pending: BTreeMap<u64, Pending>,
    /// Puts of one chunk waiting for their keep: the key and the entry to write.
    small_puts: BTreeMap<u64, (Vec<u8>, Named)>,
    /// Puts started with [`Input::PutStart`].
    uploads: BTreeMap<u64, Upload>,
    /// The puts made here, by object, until the object is safe.
    unsafe_puts: BTreeMap<ObjectHash, UnsafePuts>,
    /// [`Store::held_changes`].
    held_changes: u64,
    /// Gets of objects of one chunk waiting for a read or a transfer: what the index named when
    /// each was asked.
    gets: BTreeMap<u64, Named>,
    /// Gets of objects of more than one chunk handing out bytes, and those waiting to.
    streams: BTreeMap<u64, Stream>,
    stream_queue: VecDeque<(u64, Named, ObjectHash)>,
    reads: BTreeMap<u64, ReadFor>,
    next_read: u64,
    /// Objects to look at again before the call ends, or all of them.
    dirty: BTreeSet<ObjectHash>,
    all_dirty: bool,
}

/// The keys an object that is not safe yet was put under here: what [`Event::Safe`] will name. A
/// box alone may run for months without one safe object, so a put that was said to be short leaves
/// nothing but the object and one key, however often the same bytes are put.
#[derive(Clone, Default)]
struct UnsafePuts {
    /// Keys not said to be short.
    keys: BTreeSet<Vec<u8>>,
    /// The last key that was.
    short: Option<Vec<u8>>,
}

impl UnsafePuts {
    /// Every key kept, each once.
    fn all(mut self) -> BTreeSet<Vec<u8>> {
        self.keys.extend(self.short);
        self.keys
    }
}

#[derive(Clone)]
struct Obj {
    /// How many index keys name this object.
    refs: u32,
    /// Its size, as the index says.
    size: u64,
    /// The root of its chunk list, for an object of more than one chunk.
    root: Option<ObjectHash>,
    /// The node that last wrote an index entry naming it.
    origin: Option<NodeId>,
    /// Its size on this box's disk, if held whole.
    disk: Option<u64>,
    /// Its tree, while held (an object of more than one chunk).
    tree: Option<Tree>,
    /// Its tree was read from this disk and was not whole: not read again.
    tried_load: bool,
    /// While held and named by no key: since when.
    unref_since: Option<u64>,
    /// Peers that said they hold it, while this box lacks it.
    hints: BTreeSet<NodeId>,
}

impl Obj {
    fn new(size: u64) -> Self {
        Self {
            refs: 0,
            size,
            root: None,
            origin: None,
            disk: None,
            tree: None,
            tried_load: false,
            unref_since: None,
            hints: BTreeSet::new(),
        }
    }
}

#[derive(Clone, Copy)]
struct File {
    size: u32,
    claims: u32,
}

#[derive(Clone)]
struct Keeping {
    size: u32,
    waiters: Vec<KeepFor>,
}

/// What waits for a keep.
#[derive(Clone, Copy)]
enum KeepFor {
    /// A put of one chunk, to write its index entry.
    SmallPut(u64),
    /// A copy of an object of one chunk, fetched from this source.
    Copy(Option<NodeId>),
    /// A fill of this object.
    Fill(ObjectHash),
    /// A put started with [`Input::PutStart`].
    Upload(u64),
}

#[derive(Clone, Default)]
struct Link {
    /// Objects the peer said it holds, over this link.
    holds: BTreeSet<ObjectHash>,
    /// Objects the peer said it lacks; not offered again until something changes.
    lacks: BTreeSet<ObjectHash>,
    /// Objects this box told the peer it did not hold, lacking them or not being a holder of
    /// them then; it tells the peer once it holds one as a holder.
    denied: BTreeSet<ObjectHash>,
    /// Objects the peer refuses for room (decision 0072).
    refuses: BTreeSet<ObjectHash>,
    /// Objects offered and not answered yet, and when. An offer unanswered for the patience
    /// (the peer did not count this node a member yet, say) is made again.
    asked: BTreeMap<ObjectHash, u64>,
    /// When each unanswered fetch was sent, oldest first.
    fetches: VecDeque<u64>,
    /// Fetches from the peer being answered, in order.
    serving: VecDeque<Serve>,
}

#[derive(Clone)]
struct Serve {
    seq: u64,
    items: Vec<(ObjectHash, u32, Slot)>,
}

#[derive(Clone)]
enum Slot {
    Waiting,
    Ready(Option<Vec<u8>>),
}

#[derive(Clone)]
enum ReadFor {
    Get(u64),
    Serve {
        peer: NodeId,
        seq: u64,
        item: usize,
    },
    Fill {
        object: ObjectHash,
        file: ObjectHash,
    },
    Stream {
        request: u64,
        file: ObjectHash,
    },
}

#[derive(Clone)]
enum Pending {
    Put { key: Vec<u8>, hash: ObjectHash },
    Delete,
}

/// A file being fetched, and what waits for it.
#[derive(Clone)]
struct Transfer {
    /// The object it is fetched for: its sources are the object's.
    object: ObjectHash,
    size: u32,
    /// The bytes so far, from the start.
    buf: Vec<u8>,
    /// How far pieces have been asked for from the current source.
    requested: u32,
    source: Option<NodeId>,
    /// Peers that lacked it, or gave bytes that did not match.
    tried: BTreeSet<NodeId>,
    /// Whether this box keeps it as its copy of an object of one chunk (the file is the object).
    keep: bool,
    /// Gets of objects of one chunk waiting for it.
    gets: Vec<u64>,
    /// Fills waiting for it.
    fills: BTreeSet<ObjectHash>,
    /// Streams waiting for it.
    streams: Vec<u64>,
}

impl Transfer {
    fn new(object: ObjectHash, size: u32) -> Self {
        Self {
            object,
            size,
            buf: Vec::new(),
            requested: 0,
            source: None,
            tried: BTreeSet::new(),
            keep: false,
            gets: Vec::new(),
            fills: BTreeSet::new(),
            streams: Vec::new(),
        }
    }

    fn waited_for(&self) -> bool {
        self.keep || !self.gets.is_empty() || !self.fills.is_empty() || !self.streams.is_empty()
    }
}

/// A walk over an object's tree, its lists from the root down and then its chunks, in order.
#[derive(Clone)]
struct Cursor {
    level: usize,
    next: u64,
    done: bool,
}

impl Cursor {
    fn start(tree: &Tree) -> Self {
        let level = if tree.is_known() { 0 } else { tree.top() };
        Self {
            level,
            next: 0,
            done: false,
        }
    }

    fn advance(&mut self, tree: &Tree) {
        self.next = self.next.saturating_add(1);
        if self.next >= tree.count(self.level) {
            if self.level == 0 {
                self.done = true;
            } else {
                self.level = self.level.saturating_sub(1);
                self.next = 0;
            }
        }
    }
}

/// An object of more than one chunk whose tree this box reads from its disk (a load) or
/// fetches (a copy it owes), claiming each file as it has it.
#[derive(Clone)]
struct Fill {
    tree: Tree,
    at: Cursor,
    /// Files claimed for it, each once.
    claimed: BTreeSet<ObjectHash>,
    /// Keeps for it not answered yet.
    unacked: u32,
    /// Peers it fetched from.
    sources: BTreeSet<NodeId>,
    /// A read or a transfer is outstanding for the file at the cursor.
    waiting: bool,
    /// Whether it fetches what is not on the disk (a copy this box owes); a load gives up.
    fetch: bool,
}

/// A get of an object of more than one chunk.
#[derive(Clone)]
struct Stream {
    named: Named,
    tree: Tree,
    at: Cursor,
    hasher: Sha256,
    /// The head has been answered.
    head: bool,
    /// A read or a transfer is outstanding.
    waiting: bool,
    /// The consumer asked for the next part.
    asked: bool,
}

/// A put started with [`Input::PutStart`].
#[derive(Clone)]
struct Upload {
    key: Vec<u8>,
    content_type: ContentType,
    size: u64,
    declared: ObjectHash,
    got: u64,
    /// The chunk being filled; the whole object if it is one chunk.
    buf: Vec<u8>,
    hasher: Sha256,
    /// The hashes of the chunks cut so far.
    chunks: Vec<ObjectHash>,
    claimed: BTreeSet<ObjectHash>,
    unacked: u32,
    /// Its last byte has come and its lists are cut: the tree.
    tree: Option<Tree>,
}

/// The outputs of one call, gathered by kind and put in the documented order at the end.
#[derive(Default)]
struct Out {
    disk: Vec<Output>,
    reads: Vec<Output>,
    index: Vec<Output>,
    replies: Vec<Output>,
    sends: Vec<Output>,
    events: Vec<Event>,
    offers: BTreeMap<NodeId, BTreeSet<ObjectHash>>,
    notes: BTreeMap<NodeId, BTreeSet<ObjectHash>>,
}

impl Out {
    fn reply(&mut self, request: u64, reply: Reply) {
        self.replies.push(Output::Reply { request, reply });
    }

    fn send(&mut self, peer: NodeId, bytes: Vec<u8>) {
        self.sends.push(Output::Send { peer, bytes });
    }
}

fn len32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn len64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

impl Store {
    /// Boots the store of node `id`, whose disk holds these files (hash and size, in any
    /// order): objects of one chunk, and the chunks and lists of larger ones. Nothing else is
    /// needed: what the node holds and owes follows from its files and the index, which the
    /// host hands over next ([`Input::Index`]), with the members. The lists of the objects the
    /// index names are read back from the disk ([`Output::Read`]).
    ///
    /// Fails only with [`Error::Config`].
    pub fn boot<I>(config: Config, id: NodeId, held: I, now: Time) -> Result<Self, Error>
    where
        I: IntoIterator<Item = (ObjectHash, u32)>,
    {
        config.check()?;
        let mut objects = BTreeMap::new();
        let mut files = BTreeMap::new();
        for (hash, size) in held {
            let mut obj = Obj::new(u64::from(size));
            obj.disk = Some(u64::from(size));
            objects.insert(hash, obj);
            files.insert(hash, File { size, claims: 0 });
        }
        Ok(Self {
            config,
            id,
            now: now.as_millis(),
            members: BTreeSet::new(),
            reserve: BTreeSet::new(),
            sites: BTreeMap::new(),
            down: BTreeMap::new(),
            long_down: BTreeSet::new(),
            missing: BTreeSet::new(),
            covered: BTreeSet::new(),
            health_at: None,
            index: BTreeMap::new(),
            objects,
            files,
            keeping: BTreeMap::new(),
            garbage: BTreeSet::new(),
            early: BTreeMap::new(),
            links: BTreeMap::new(),
            transfers: BTreeMap::new(),
            fills: BTreeMap::new(),
            want: BTreeSet::new(),
            stalled: BTreeSet::new(),
            refusing: BTreeMap::new(),
            freed: 0,
            refusal_news: BTreeMap::new(),
            refusal_peers: BTreeSet::new(),
            pending: BTreeMap::new(),
            small_puts: BTreeMap::new(),
            uploads: BTreeMap::new(),
            unsafe_puts: BTreeMap::new(),
            held_changes: 0,
            gets: BTreeMap::new(),
            streams: BTreeMap::new(),
            stream_queue: VecDeque::new(),
            reads: BTreeMap::new(),
            next_read: 0,
            dirty: BTreeSet::new(),
            all_dirty: true,
        })
    }

    /// Handles one input at time `now` and returns what to do, in order.
    pub fn handle(&mut self, now: Time, input: Input) -> Vec<Output> {
        self.now = self.now.max(now.as_millis());
        let mut out = Out::default();
        self.take_health();
        self.run_timers();
        match input {
            Input::Tick => {}
            Input::Members(members) => self.on_members(members),
            Input::Reserve(reserve) => self.on_reserve(reserve),
            Input::Sites(sites) => self.on_sites(sites),
            Input::Health { node, health } => self.on_health(node, health),
            Input::PeerUp(peer) => self.peer_up(peer),
            Input::PeerDown(peer) => self.peer_down(peer),
            Input::Message { peer, bytes } => self.message(peer, &bytes, &mut out),
            Input::Index(records) => self.on_index(records),
            Input::Indexed { request, written } => self.on_indexed(request, written, &mut out),
            Input::Loaded { read, bytes } => self.on_loaded(read, bytes, &mut out),
            Input::Kept(file) => self.on_kept(file, &mut out),
            Input::KeepFailed(file) => self.on_keep_failed(file, &mut out),
            Input::Put {
                request,
                key,
                bytes,
                content_type,
            } => self.put(request, key, bytes, content_type, &mut out),
            Input::PutStart {
                request,
                key,
                size,
                content_type,
                hash,
            } => self.put_start(request, key, size, content_type, hash, &mut out),
            Input::PutBytes { request, bytes } => self.put_bytes(request, &bytes, &mut out),
            Input::PutAbort { request } => self.abort_upload(request, &mut out),
            Input::Get { request, key } => self.get(request, &key, &mut out),
            Input::GetMore { request } => self.get_more(request, &mut out),
            Input::GetAbort { request } => self.end_stream(request, None, &mut out),
            Input::Delete { request, key } => self.delete(request, key, &mut out),
            Input::Stat { request, key } => self.stat(request, &key, &mut out),
            Input::List { request, list } => {
                let reply = match self.list(&list) {
                    Ok(listing) => Reply::Listed(listing),
                    Err(e) => Reply::Refused(e),
                };
                out.reply(request, reply);
            }
        }
        self.settle(&mut out);
        self.finish(out)
    }

    /// When to call [`handle`](Self::handle) with [`Input::Tick`] if nothing else happens
    /// first: the end of a grace period, a holder `down` long enough to stand in for, a member
    /// not heard of for long enough to pass over, the instant after a change to health (to take
    /// it in), or a fetch unanswered for the patience.
    pub fn next_deadline(&self) -> Option<Time> {
        let grace = self.garbage.first().map(|(t, _)| *t);
        let stand_in = self
            .down
            .iter()
            .filter(|(m, _)| !self.long_down.contains(*m))
            .map(|(_, since)| since.saturating_add(self.config.stand_in))
            .min();
        let unheard = self
            .down
            .iter()
            .filter(|(m, _)| !self.missing.contains(*m))
            .map(|(_, since)| since.saturating_add(self.config.unheard))
            .min();
        let patience = self
            .links
            .values()
            .flat_map(|l| l.fetches.front().into_iter().chain(l.asked.values()))
            .map(|t| t.saturating_add(self.config.patience))
            .min();
        // The instant after a change to health, to take it in.
        let health = self.health_at.map(|t| t.saturating_add(1));
        [grace, stand_in, unheard, health, patience]
            .into_iter()
            .flatten()
            .min()
            .map(Time::from_millis)
    }

    /// This node's id.
    pub fn node_id(&self) -> NodeId {
        self.id
    }

    /// Whether this box holds the object whole, as far as the machine knows.
    pub fn holds(&self, hash: &ObjectHash) -> bool {
        self.objects.get(hash).is_some_and(|o| o.disk.is_some())
    }

    /// The objects this box holds whole, as far as the machine knows, ascending by hash.
    pub fn held(&self) -> impl Iterator<Item = &ObjectHash> + '_ {
        self.objects
            .iter()
            .filter(|(_, o)| o.disk.is_some())
            .map(|(h, _)| h)
    }

    /// A count that moves whenever [`held`](Self::held) may have: who keeps what that said asks
    /// again only once this is another.
    pub fn held_changes(&self) -> u64 {
        self.held_changes
    }

    /// How many objects put here since the start are not safe yet: their wanted copies
    /// ([`Config::copies`]) were not confirmed by the boxes that hold them.
    pub fn unconfirmed(&self) -> usize {
        self.unsafe_puts.len()
    }

    /// How many objects this box should hold a copy of and does not hold whole: those it is
    /// fetching, is about to fetch, or found at no linked peer.
    pub fn owed(&self) -> usize {
        let fetching = self.transfers.iter().filter(|(_, t)| t.keep);
        let filling = self.fills.iter().filter(|(_, f)| f.fetch);
        let owed: BTreeSet<&ObjectHash> = self
            .want
            .iter()
            .chain(&self.stalled)
            .chain(fetching.map(|(h, _)| h))
            .chain(filling.map(|(h, _)| h))
            .collect();
        owed.len()
    }

    /// Whether this box refuses the object for room now (decision 0072, section 11): a copy of
    /// it did not fit its disk, and it has not freed as many bytes since. Its linked members
    /// pass it over in that object's placement.
    pub fn refuses(&self, hash: &ObjectHash) -> bool {
        self.refusing.contains_key(hash)
    }

    /// The object bytes the machine holds in memory now: the files being fetched and the
    /// chunks of puts being cut. At most 4 MiB of copies (one more file always
    /// allowed), one chunk per get of a large object being handed out (four at once), and
    /// one chunk per put being taken ([`MAX_PUTS`]); gets of objects of one chunk add their
    /// object each, as before decision 0072. The trees of held objects (32 bytes per chunk)
    /// are not object bytes and are not counted.
    pub fn buffered(&self) -> u64 {
        let transfers: u64 = self.transfers.values().map(|t| len64(t.buf.len())).sum();
        let uploads: u64 = self.uploads.values().map(|u| len64(u.buf.len())).sum();
        transfers.saturating_add(uploads)
    }

    /// What the index names under `key` now.
    pub fn current(&self, key: &[u8]) -> Option<&Named> {
        self.index.get(key)
    }

    /// One page of the current objects under a prefix, as this node's index names them now:
    /// what [`Input::List`] answers, without a request. Fails with [`Error::List`] if the
    /// request is out of range ([`List`]).
    ///
    /// The work is bounded by the page: at most `limit + 1` searches of the index, however
    /// large it is and however many keys a common prefix rolls up.
    pub fn list(&self, list: &List) -> Result<Listing, Error> {
        list.check()?;
        Ok(page(&self.index, list))
    }

    // ---- Placement. ----

    /// Whether `member` refuses `hash` for room, as this box knows.
    fn member_refuses(&self, member: &NodeId, hash: &ObjectHash) -> bool {
        if *member == self.id {
            self.refusing.contains_key(hash)
        } else {
            self.links
                .get(member)
                .is_some_and(|l| l.refuses.contains(hash))
        }
    }

    fn refused_by_any(&self, hash: &ObjectHash) -> bool {
        self.refusing.contains_key(hash) || self.links.values().any(|l| l.refuses.contains(hash))
    }

    /// The boxes that hold `hash`, each once, in this order: the first `copies` members in
    /// placement order, those in reserve after the others, spread over sites (chosen); the first
    /// `copies` of them that have not been `down` for the stand-in interval, spread the same way
    /// (active); and the first `copies` that are not missing now (covering, decision 0063). A
    /// member that refuses the object for room is passed over in all three (decision 0072).
    fn holders(&self, hash: &ObjectHash) -> Vec<NodeId> {
        let copies = usize::from(self.config.copies);
        let mut ranked = reserve_last(rank(hash, &self.members), &self.reserve);
        if self.refused_by_any(hash) {
            ranked.retain(|m| !self.member_refuses(m, hash));
        }
        let mut holders = walk(by_site(&ranked, &self.sites), copies, |_| true);
        let mut add = |boxes: Vec<NodeId>| {
            for b in boxes {
                if !holders.contains(&b) {
                    holders.push(b);
                }
            }
        };
        if !self.long_down.is_empty() {
            add(walk(by_site(&ranked, &self.sites), copies, |m| {
                !self.long_down.contains(m)
            }));
        }
        if !self.covered.is_empty() {
            add(walk(by_site(&ranked, &self.sites), copies, |m| {
                !self.covered.contains(m) && !self.long_down.contains(m)
            }));
        }
        holders
    }

    /// Takes the changes to health of an instant that has passed into `covered`: the missing
    /// members that are not long down, if this box is in touch, with some other member not
    /// `down` in its view. A box that sees every other member `down` (it slept, it is cut off
    /// alone, it has just booted) covers for nobody: its view is what is stale, and it could
    /// fetch nothing anyway; the first heartbeat it hears names every member it can reach.
    /// Reports of one instant are taken together, as gossip makes them (a box that wakes hears
    /// every member `down`, then every one `up`, each in one call), so a view that is half
    /// updated never moves a copy.
    fn take_health(&mut self) {
        if self.health_at.is_none_or(|t| t >= self.now) {
            return;
        }
        self.health_at = None;
        let in_touch = self
            .members
            .iter()
            .any(|m| *m != self.id && !self.down.contains_key(m));
        let covered: BTreeSet<NodeId> = if in_touch {
            self.missing
                .iter()
                .filter(|m| !self.long_down.contains(*m))
                .copied()
                .collect()
        } else {
            BTreeSet::new()
        };
        if covered != self.covered {
            self.covered = covered;
            self.changed_view();
        }
    }

    /// Whether this box is a holder of `hash` in its own view.
    fn is_holder(&self, hash: &ObjectHash) -> bool {
        self.holders(hash).contains(&self.id)
    }

    fn is_member(&self, peer: &NodeId) -> bool {
        self.members.contains(peer)
    }

    // ---- Members, health, links. ----

    fn changed_view(&mut self) {
        self.all_dirty = true;
        // What peers said they hold was said in the view before: a holder then may have let its
        // copy go since, for this box's own confirmation. Counting it after this box leaves
        // placement would let both copies go (decision 0031, finding 1). Asked again.
        for link in self.links.values_mut() {
            link.lacks.clear();
            link.holds.clear();
            link.asked.clear();
        }
        for t in self.transfers.values_mut() {
            t.tried.clear();
        }
        let stalled = core::mem::take(&mut self.stalled);
        self.want.extend(stalled);
    }

    /// The placement of one object changed (a member refused it or withdrew a refusal): what
    /// peers said of it is asked again, as for a change of view.
    fn changed_object(&mut self, hash: ObjectHash) {
        for link in self.links.values_mut() {
            link.lacks.remove(&hash);
            link.holds.remove(&hash);
            link.asked.remove(&hash);
        }
        if self.stalled.remove(&hash) {
            self.want.insert(hash);
        }
        self.dirty.insert(hash);
    }

    fn on_members(&mut self, members: Vec<NodeId>) {
        let mut set: BTreeSet<NodeId> = members.into_iter().collect();
        if !set.contains(&self.id) {
            set.clear();
        }
        if set == self.members {
            return;
        }
        let now = self.now;
        for m in &set {
            if *m != self.id && !self.members.contains(m) {
                self.down.entry(*m).or_insert(now);
            }
        }
        self.down.retain(|m, _| set.contains(m));
        self.long_down.retain(|m| set.contains(m));
        self.missing.retain(|m| set.contains(m));
        self.health_at = Some(now);
        for (peer, link) in &mut self.links {
            if !set.contains(peer) {
                *link = Link::default();
            }
        }
        self.members = set;
        self.changed_view();
    }

    fn on_reserve(&mut self, reserve: Vec<NodeId>) {
        let set: BTreeSet<NodeId> = reserve.into_iter().collect();
        if set != self.reserve {
            self.reserve = set;
            self.changed_view();
        }
    }

    fn on_sites(&mut self, sites: Vec<(NodeId, Vec<u8>)>) {
        let sites: BTreeMap<NodeId, Vec<u8>> = sites.into_iter().collect();
        if sites != self.sites {
            self.sites = sites;
            self.changed_view();
        }
    }

    fn on_health(&mut self, node: NodeId, health: Health) {
        if node == self.id || !self.members.contains(&node) {
            return;
        }
        self.health_at = Some(self.now);
        match health {
            Health::Down => {
                let now = self.now;
                self.down.entry(node).or_insert(now);
                // Heard of, and `down`: passed over once this instant has passed (decision
                // 0063).
                self.missing.insert(node);
            }
            Health::Up | Health::Suspect => {
                self.down.remove(&node);
                self.missing.remove(&node);
                if self.long_down.remove(&node) {
                    self.changed_view();
                }
            }
        }
    }

    fn peer_up(&mut self, peer: NodeId) {
        if peer == self.id {
            return;
        }
        self.forget_link(&peer);
        let refused = self
            .links
            .insert(peer, Link::default())
            .map(|l| l.refuses)
            .unwrap_or_default();
        for hash in refused {
            self.changed_object(hash);
        }
        if !self.refusing.is_empty() {
            self.refusal_peers.insert(peer);
        }
        // A peer met again may have what it lacked before.
        for t in self.transfers.values_mut() {
            t.tried.remove(&peer);
        }
        self.all_dirty = true;
        let stalled = core::mem::take(&mut self.stalled);
        self.want.extend(stalled);
    }

    fn peer_down(&mut self, peer: NodeId) {
        self.forget_link(&peer);
        if let Some(link) = self.links.remove(&peer) {
            for hash in link.refuses {
                self.changed_object(hash);
            }
        }
    }

    /// Transfers from `peer` resume elsewhere, from where they got to.
    fn forget_link(&mut self, peer: &NodeId) {
        for t in self.transfers.values_mut() {
            if t.source == Some(*peer) {
                t.source = None;
                t.requested = len32(t.buf.len());
            }
        }
    }

    fn run_timers(&mut self) {
        let now = self.now;
        let stand_in = self.config.stand_in;
        let newly: Vec<NodeId> = self
            .down
            .iter()
            .filter(|(m, since)| {
                !self.long_down.contains(*m) && now >= since.saturating_add(stand_in)
            })
            .map(|(m, _)| *m)
            .collect();
        let unheard = self.config.unheard;
        let passed: Vec<NodeId> = self
            .down
            .iter()
            .filter(|(m, since)| !self.missing.contains(*m) && now >= since.saturating_add(unheard))
            .map(|(m, _)| *m)
            .collect();
        if !passed.is_empty() {
            self.missing.extend(passed);
            self.health_at = Some(now);
        }
        if !newly.is_empty() {
            self.long_down.extend(newly);
            self.health_at = Some(now);
            self.changed_view();
        }
        while let Some(&(at, hash)) = self.garbage.first() {
            if at > now {
                break;
            }
            self.garbage.pop_first();
            self.dirty.insert(hash);
        }
        let patience = self.config.patience;
        for link in self.links.values_mut() {
            let expired: Vec<ObjectHash> = link
                .asked
                .iter()
                .filter(|(_, at)| now >= at.saturating_add(patience))
                .map(|(h, _)| *h)
                .collect();
            for hash in expired {
                link.asked.remove(&hash);
                self.dirty.insert(hash);
            }
        }
        let late: Vec<NodeId> = self
            .links
            .iter()
            .filter(|(_, l)| {
                l.fetches
                    .front()
                    .is_some_and(|t| now >= t.saturating_add(patience))
            })
            .map(|(p, _)| *p)
            .collect();
        for peer in late {
            if let Some(link) = self.links.get_mut(&peer) {
                link.fetches.clear();
            }
            for t in self.transfers.values_mut() {
                if t.source == Some(peer) {
                    t.tried.insert(peer);
                    t.source = None;
                    t.requested = len32(t.buf.len());
                }
            }
        }
    }

    // ---- The index. ----

    fn on_index(&mut self, records: Vec<IndexRecord>) {
        for record in records {
            let Some(key) = object_key(&record.key) else {
                continue;
            };
            let new = record.value.as_deref().and_then(|v| decode_value(v).ok());
            // The whole entry is replaced, content type and all: last-writer-wins settled it
            // as one value, so a change of type alone is a change like any other.
            let old = self.index.get(key).map(|n| n.hash);
            if let Some(hash) = old {
                self.unref(hash);
            }
            match new {
                Some(entry) => {
                    let Entry { named, root } = entry;
                    let (hash, size) = (named.hash, named.size);
                    self.index.insert(key.to_vec(), named);
                    self.reference(hash, size, root, record.writer);
                }
                None => {
                    self.index.remove(key);
                }
            }
        }
    }

    fn reference(&mut self, hash: ObjectHash, size: u64, root: Option<ObjectHash>, writer: NodeId) {
        let early = self.early.remove(&hash);
        let on_disk = root.is_none() && self.files.contains_key(&hash);
        let obj = self.objects.entry(hash).or_insert_with(|| Obj::new(size));
        obj.refs = obj.refs.saturating_add(1);
        if on_disk && obj.disk.is_none() {
            // On the disk already, as a file of a larger object this box holds.
            obj.disk = Some(size);
            self.held_changes = self.held_changes.wrapping_add(1);
        }
        obj.size = size;
        obj.root = root;
        obj.origin = Some(writer);
        // A new entry names it: a peer that said it lacked it may have forgotten it since, and
        // with it what it told this box. Asked again, an earlier offer unanswered or not.
        for link in self.links.values_mut() {
            link.lacks.remove(&hash);
            link.asked.remove(&hash);
        }
        if let Some(early) = early {
            // Each of them offered it before this box knew it, and was told it was not held.
            for peer in &early {
                if let Some(link) = self.links.get_mut(peer) {
                    link.denied.insert(hash);
                }
            }
            obj.hints.extend(early.into_iter().take(MAX_HINTS));
        }
        if let Some(since) = obj.unref_since.take() {
            self.garbage
                .remove(&(since.saturating_add(self.config.grace), hash));
        }
        self.dirty.insert(hash);
    }

    fn unref(&mut self, hash: ObjectHash) {
        if let Some(obj) = self.objects.get_mut(&hash) {
            obj.refs = obj.refs.saturating_sub(1);
        }
        self.dirty.insert(hash);
    }

    // ---- Requests. ----

    fn put(
        &mut self,
        request: u64,
        key: Vec<u8>,
        bytes: Vec<u8>,
        content_type: ContentType,
        out: &mut Out,
    ) {
        let Ok(map_key) = index_key(&key) else {
            out.reply(request, Reply::Refused(Error::Key));
            return;
        };
        let size = len64(bytes.len());
        let hash = ObjectHash::of(&bytes);
        if size > u64::from(CHUNK) {
            self.put_start(request, key, size, content_type, hash, out);
            self.put_bytes(request, &bytes, out);
            return;
        }
        let named = Named {
            hash,
            size,
            content_type,
        };
        let on_disk = self.files.contains_key(&hash);
        let obj = self.objects.entry(hash).or_insert_with(|| Obj::new(size));
        if obj.disk.is_none() {
            if on_disk {
                // On the disk already, as a file of a larger object this box holds.
                obj.disk = Some(size);
                self.held_changes = self.held_changes.wrapping_add(1);
            } else {
                if let Some(t) = self.transfers.remove(&hash) {
                    self.deliver(hash, t, &bytes, out);
                }
                self.want.remove(&hash);
                self.stalled.remove(&hash);
                self.dirty.insert(hash);
                self.small_puts.insert(request, (key, named));
                self.keep(hash, bytes, KeepFor::SmallPut(request), out);
                return;
            }
        }
        self.dirty.insert(hash);
        out.index.push(Output::Index {
            request,
            change: Change::put(map_key, encode_value(&Entry { named, root: None })),
        });
        self.pending.insert(request, Pending::Put { key, hash });
    }

    fn delete(&mut self, request: u64, key: Vec<u8>, out: &mut Out) {
        let Ok(map_key) = index_key(&key) else {
            out.reply(request, Reply::Refused(Error::Key));
            return;
        };
        if !self.index.contains_key(&key) {
            out.reply(request, Reply::NotFound);
            return;
        }
        out.index.push(Output::Index {
            request,
            change: Change::delete(map_key),
        });
        self.pending.insert(request, Pending::Delete);
    }

    fn on_indexed(&mut self, request: u64, written: bool, out: &mut Out) {
        let Some(pending) = self.pending.remove(&request) else {
            return;
        };
        if !written {
            out.reply(request, Reply::Refused(Error::Index));
            return;
        }
        match pending {
            Pending::Put { key, hash } => {
                out.reply(request, Reply::Stored(hash));
                self.unsafe_puts.entry(hash).or_default().keys.insert(key);
                self.dirty.insert(hash);
            }
            Pending::Delete => out.reply(request, Reply::Deleted),
        }
    }

    fn get(&mut self, request: u64, key: &[u8], out: &mut Out) {
        if check_key(key).is_err() {
            out.reply(request, Reply::Refused(Error::Key));
            return;
        }
        let waiting = self
            .gets
            .len()
            .saturating_add(self.streams.len())
            .saturating_add(self.stream_queue.len());
        if waiting >= MAX_GETS {
            out.reply(request, Reply::Refused(Error::Busy));
            return;
        }
        let Some(named) = self.index.get(key).cloned() else {
            out.reply(request, Reply::NotFound);
            return;
        };
        let (hash, size) = (named.hash, named.size);
        if let Some(root) = self.objects.get(&hash).and_then(|o| o.root) {
            self.stream_queue.push_back((request, named, root));
            self.start_streams(out);
            return;
        }
        let size = u32::try_from(size).unwrap_or(CHUNK);
        self.gets.insert(request, named);
        if self.holds(&hash) {
            let read = self.read_id();
            self.reads.insert(read, ReadFor::Get(request));
            out.reads.push(Output::Read {
                read,
                hash,
                offset: 0,
                len: size,
            });
        } else {
            self.get_remote(request, hash, size, out);
        }
    }

    /// What the index names under `key`, at once: no read, no fetch.
    fn stat(&mut self, request: u64, key: &[u8], out: &mut Out) {
        if check_key(key).is_err() {
            out.reply(request, Reply::Refused(Error::Key));
            return;
        }
        let reply = match self.index.get(key) {
            Some(named) => Reply::Named(named.clone()),
            None => Reply::NotFound,
        };
        out.reply(request, reply);
    }

    /// Answers get `request` with `bytes`, which match the hash it was asked for, and the
    /// content type the index named with it.
    fn found(&mut self, request: u64, bytes: Vec<u8>, out: &mut Out) {
        if let Some(named) = self.gets.remove(&request) {
            let reply = Reply::Found {
                hash: named.hash,
                content_type: named.content_type,
                bytes,
            };
            out.reply(request, reply);
        }
    }

    fn read_id(&mut self) -> u64 {
        let id = self.next_read;
        self.next_read = self.next_read.wrapping_add(1);
        id
    }

    /// Fetches an object of one chunk for a get: joins a transfer of it, or starts one (kept,
    /// if this box should hold it).
    fn get_remote(&mut self, request: u64, hash: ObjectHash, size: u32, out: &mut Out) {
        if let Some(t) = self.transfers.get_mut(&hash) {
            t.gets.push(request);
            return;
        }
        let keep = self.is_holder(&hash) && !self.keeping.contains_key(&hash);
        if keep {
            self.want.remove(&hash);
            self.stalled.remove(&hash);
        }
        let mut t = Transfer::new(hash, size);
        t.keep = keep;
        t.gets.push(request);
        self.transfers.insert(hash, t);
        self.choose_source(hash, out);
    }

    fn on_loaded(&mut self, read: u64, bytes: Option<Vec<u8>>, out: &mut Out) {
        let Some(purpose) = self.reads.remove(&read) else {
            return;
        };
        match purpose {
            ReadFor::Get(request) => {
                let Some((hash, size)) = self.gets.get(&request).map(|n| (n.hash, n.size)) else {
                    return;
                };
                match bytes {
                    Some(b) if ObjectHash::of(&b) == hash => self.found(request, b, out),
                    _ => {
                        // The copy here is gone or damaged: let it go, and fetch the object.
                        self.lose_file(hash, true, out);
                        let size = u32::try_from(size).unwrap_or(CHUNK);
                        self.get_remote(request, hash, size, out);
                    }
                }
            }
            ReadFor::Serve { peer, seq, item } => {
                let Some(link) = self.links.get_mut(&peer) else {
                    return;
                };
                let Some(serve) = link.serving.iter_mut().find(|s| s.seq == seq) else {
                    return;
                };
                let Some((hash, _, slot)) = serve.items.get_mut(item) else {
                    return;
                };
                let hash = *hash;
                let bytes = bytes.filter(|b| !b.is_empty() && len32(b.len()) <= PIECE);
                let missing = bytes.is_none();
                *slot = Slot::Ready(bytes);
                if missing && self.files.contains_key(&hash) {
                    // The disk does not have it after all.
                    self.lose_file(hash, false, out);
                }
                self.flush(peer, out);
            }
            ReadFor::Fill { object, file } => self.fill_read(object, file, bytes, out),
            ReadFor::Stream { request, file } => self.stream_read(request, file, bytes, out),
        }
    }

    /// A file on this disk is gone or does not match its hash: let go of it (with a drop, if
    /// it may still be there), and of every object that named it.
    fn lose_file(&mut self, file: ObjectHash, drop: bool, out: &mut Out) {
        if self.files.remove(&file).is_none() {
            return;
        }
        if drop {
            out.disk.push(Output::Drop(file));
        }
        if let Some(obj) = self.objects.get_mut(&file)
            && obj.root.is_none()
            && obj.disk.take().is_some()
        {
            self.held_changes = self.held_changes.wrapping_add(1);
            self.dirty.insert(file);
        }
        let hit: Vec<ObjectHash> = self
            .objects
            .iter()
            .filter(|(_, o)| {
                o.tree
                    .as_ref()
                    .is_some_and(|t| t.files().contains_key(&file))
            })
            .map(|(h, _)| *h)
            .collect();
        for hash in hit {
            let tree = self.objects.get_mut(&hash).and_then(|o| {
                o.disk = None;
                o.tree.take()
            });
            self.held_changes = self.held_changes.wrapping_add(1);
            if let Some(tree) = tree {
                for f in tree.files().into_keys() {
                    self.release(f, out);
                }
            }
            self.dirty.insert(hash);
        }
        let fills: Vec<ObjectHash> = self
            .fills
            .iter()
            .filter(|(_, f)| f.claimed.contains(&file))
            .map(|(h, _)| *h)
            .collect();
        for hash in fills {
            self.cancel_fill(hash, out);
            self.dirty.insert(hash);
        }
    }

    // ---- Files on the disk. ----

    /// Whether `file` is held as an object of one chunk.
    fn small_held(&self, file: &ObjectHash) -> bool {
        self.objects
            .get(file)
            .is_some_and(|o| o.root.is_none() && o.disk.is_some())
    }

    fn claim(&mut self, file: ObjectHash) {
        if let Some(f) = self.files.get_mut(&file) {
            f.claims = f.claims.saturating_add(1);
        }
    }

    /// One claim on `file` fewer: dropped if nothing names it any more.
    fn release(&mut self, file: ObjectHash, out: &mut Out) {
        let unclaimed = match self.files.get_mut(&file) {
            Some(f) => {
                f.claims = f.claims.saturating_sub(1);
                f.claims == 0
            }
            None => false,
        };
        if unclaimed && !self.small_held(&file) {
            self.drop_file(file, out);
        }
    }

    fn drop_file(&mut self, file: ObjectHash, out: &mut Out) {
        if let Some(f) = self.files.remove(&file) {
            self.freed = self.freed.saturating_add(u64::from(f.size));
            out.disk.push(Output::Drop(file));
        }
    }

    /// Hands `bytes` to the disk under `file` for `waiter`, or adds the waiter to a keep of it
    /// already on its way.
    fn keep(&mut self, file: ObjectHash, bytes: Vec<u8>, waiter: KeepFor, out: &mut Out) {
        if let Some(k) = self.keeping.get_mut(&file) {
            k.waiters.push(waiter);
            return;
        }
        let size = len32(bytes.len());
        self.keeping.insert(
            file,
            Keeping {
                size,
                waiters: alloc::vec![waiter],
            },
        );
        out.disk.push(Output::Keep { hash: file, bytes });
    }

    fn on_kept(&mut self, file: ObjectHash, out: &mut Out) {
        let Some(keeping) = self.keeping.remove(&file) else {
            return;
        };
        self.files.entry(file).or_insert(File {
            size: keeping.size,
            claims: 0,
        });
        for waiter in keeping.waiters {
            match waiter {
                KeepFor::SmallPut(request) => {
                    let Some((key, named)) = self.small_puts.remove(&request) else {
                        continue;
                    };
                    let Ok(map_key) = index_key(&key) else {
                        continue;
                    };
                    let hash = named.hash;
                    let obj = self
                        .objects
                        .entry(hash)
                        .or_insert_with(|| Obj::new(named.size));
                    obj.disk = Some(named.size);
                    self.held_changes = self.held_changes.wrapping_add(1);
                    self.dirty.insert(hash);
                    out.index.push(Output::Index {
                        request,
                        change: Change::put(map_key, encode_value(&Entry { named, root: None })),
                    });
                    self.pending.insert(request, Pending::Put { key, hash });
                }
                KeepFor::Copy(source) => self.copied(file, source, out),
                KeepFor::Fill(hash) => {
                    let claim = match self.fills.get_mut(&hash) {
                        Some(fill) => {
                            fill.unacked = fill.unacked.saturating_sub(1);
                            fill.claimed.insert(file)
                        }
                        None => false,
                    };
                    if claim {
                        self.claim(file);
                    }
                    self.fill_step(hash, out);
                }
                KeepFor::Upload(request) => {
                    let claim = match self.uploads.get_mut(&request) {
                        Some(upload) => {
                            upload.unacked = upload.unacked.saturating_sub(1);
                            upload.claimed.insert(file)
                        }
                        None => false,
                    };
                    if claim {
                        self.claim(file);
                    }
                    self.upload_finish(request, out);
                }
            }
        }
        if self.files.get(&file).is_some_and(|f| f.claims == 0) && !self.small_held(&file) {
            self.drop_file(file, out);
        }
    }

    /// A copy of an object of one chunk is durable here: held, and said.
    fn copied(&mut self, file: ObjectHash, source: Option<NodeId>, out: &mut Out) {
        let Some(obj) = self.objects.get_mut(&file) else {
            return;
        };
        if obj.disk.is_some() || obj.refs == 0 {
            return;
        }
        obj.disk = Some(obj.size);
        self.held_changes = self.held_changes.wrapping_add(1);
        let mut notify: BTreeSet<NodeId> = core::mem::take(&mut obj.hints);
        notify.extend(obj.origin);
        notify.extend(source);
        out.events.push(Event::Replicated(file));
        for peer in notify {
            if peer != self.id && self.links.contains_key(&peer) && self.is_member(&peer) {
                out.notes.entry(peer).or_default().insert(file);
            }
        }
        self.dirty.insert(file);
    }

    // ---- Messages. ----

    fn message(&mut self, peer: NodeId, bytes: &[u8], out: &mut Out) {
        if !self.links.contains_key(&peer) || !self.is_member(&peer) {
            return;
        }
        let Ok(message) = Message::decode(bytes) else {
            return;
        };
        match message {
            Message::Offer(hashes) => self.on_offer(peer, hashes, out),
            Message::Status(items) => self.on_status(peer, items),
            Message::Fetch(wants) => self.on_fetch(peer, wants, out),
            Message::Data(items) => self.on_data(peer, items, out),
            Message::Refusals(items) => self.on_refusals(peer, items),
        }
    }

    /// The peer holds these: say which this box holds and keeps, and remember the peer as a
    /// source for the others.
    ///
    /// The peer counts "held" toward letting its own copy go, so a box says it only of a copy it
    /// is a holder of in its own view: a copy it will let go itself is "not held" (decision 0031,
    /// finding 1). It says "held" once it holds it as a holder, however the copy came: by a
    /// transfer, or by a put of its own while its transfer was under way. The peer offers it
    /// to no box that said "not held" until something changes, and keeps its own copy while it
    /// counts too few holders.
    fn on_offer(&mut self, peer: NodeId, hashes: Vec<ObjectHash>, out: &mut Out) {
        let mut items = Vec::with_capacity(hashes.len());
        let grace = self.config.grace;
        let now = self.now;
        for hash in hashes {
            let held = self.holds(&hash);
            let keeps = held && self.is_holder(&hash);
            items.push((hash, keeps));
            if !keeps
                && self.objects.contains_key(&hash)
                && let Some(link) = self.links.get_mut(&peer)
            {
                link.denied.insert(hash);
            }
            match self.objects.get_mut(&hash) {
                Some(obj) => {
                    if held {
                        // A copy confirmed is kept a full grace period more, even if nothing
                        // here names it yet: the index entry that does may be on its way.
                        if let Some(since) = obj.unref_since {
                            obj.unref_since = Some(now);
                            self.garbage.remove(&(since.saturating_add(grace), hash));
                            self.garbage.insert((now.saturating_add(grace), hash));
                        }
                    } else if obj.hints.len() < MAX_HINTS {
                        obj.hints.insert(peer);
                    }
                    // An offer is no confirmation: the peer offers what it holds and is not a
                    // holder of, and lets it go once the holders have it. Two boxes leaving
                    // placement at once counted each other's offer and both let go (decision
                    // 0031, finding 1). Only a status answering this box's offer confirms.
                    if let Some(link) = self.links.get_mut(&peer) {
                        link.lacks.remove(&hash);
                    }
                    for t in self.transfers.values_mut() {
                        if t.object == hash {
                            t.tried.remove(&peer);
                        }
                    }
                    if self.stalled.remove(&hash) {
                        self.want.insert(hash);
                    }
                    self.dirty.insert(hash);
                }
                None => {
                    if self.early.len() < MAX_EARLY || self.early.contains_key(&hash) {
                        let hints = self.early.entry(hash).or_default();
                        if hints.len() < MAX_HINTS {
                            hints.insert(peer);
                        }
                    }
                }
            }
        }
        out.send(peer, message::status(&items));
    }

    fn on_status(&mut self, peer: NodeId, items: Vec<(ObjectHash, bool)>) {
        for (hash, held) in items {
            let Some(obj) = self.objects.get_mut(&hash) else {
                continue;
            };
            if held && obj.disk.is_none() && obj.hints.len() < MAX_HINTS {
                obj.hints.insert(peer);
            }
            let Some(link) = self.links.get_mut(&peer) else {
                return;
            };
            link.asked.remove(&hash);
            if held {
                link.holds.insert(hash);
                link.lacks.remove(&hash);
                for t in self.transfers.values_mut() {
                    if t.object == hash {
                        t.tried.remove(&peer);
                    }
                }
                if self.stalled.remove(&hash) {
                    self.want.insert(hash);
                }
            } else {
                link.lacks.insert(hash);
                link.holds.remove(&hash);
            }
            self.dirty.insert(hash);
        }
    }

    /// The peer refuses these objects for room, or withdraws its refusal (decision 0072): for
    /// each, it is passed over, or counted again, in that object's placement.
    fn on_refusals(&mut self, peer: NodeId, items: Vec<(ObjectHash, bool)>) {
        let mut changed = Vec::new();
        for (hash, refused) in items {
            if !self.objects.contains_key(&hash) {
                continue;
            }
            let Some(link) = self.links.get_mut(&peer) else {
                return;
            };
            let moved = if refused {
                link.refuses.insert(hash)
            } else {
                link.refuses.remove(&hash)
            };
            if moved {
                changed.push(hash);
            }
        }
        for hash in changed {
            self.changed_object(hash);
        }
    }

    /// Answers a fetch, once every piece has been read from disk. A peer keeps at most
    /// [`WINDOW`] fetches unanswered; more are dropped.
    fn on_fetch(&mut self, peer: NodeId, wants: Vec<Want>, out: &mut Out) {
        let Some(link) = self.links.get(&peer) else {
            return;
        };
        if link.serving.len() >= WINDOW {
            return;
        }
        // Ids are never reused, so a read answered after its link was replaced fills nothing.
        let seq = self.read_id();
        let mut items = Vec::with_capacity(wants.len());
        let mut reads = Vec::new();
        for (n, want) in wants.into_iter().enumerate() {
            let disk = self.files.get(&want.hash).map(|f| f.size);
            match disk {
                Some(size) if want.offset < size => {
                    let len = want.len.min(size.saturating_sub(want.offset));
                    reads.push((n, want.hash, want.offset, len));
                    items.push((want.hash, want.offset, Slot::Waiting));
                }
                _ => items.push((want.hash, want.offset, Slot::Ready(None))),
            }
        }
        for (item, hash, offset, len) in reads {
            let read = self.read_id();
            self.reads.insert(read, ReadFor::Serve { peer, seq, item });
            out.reads.push(Output::Read {
                read,
                hash,
                offset,
                len,
            });
        }
        if let Some(link) = self.links.get_mut(&peer) {
            link.serving.push_back(Serve { seq, items });
        }
        self.flush(peer, out);
    }

    /// Sends every answer at the front of the peer's queue whose pieces are all read.
    fn flush(&mut self, peer: NodeId, out: &mut Out) {
        let Some(link) = self.links.get_mut(&peer) else {
            return;
        };
        while link.serving.front().is_some_and(|s| {
            s.items
                .iter()
                .all(|(_, _, slot)| matches!(slot, Slot::Ready(_)))
        }) {
            let Some(serve) = link.serving.pop_front() else {
                break;
            };
            let items: Vec<(ObjectHash, u32, Option<Vec<u8>>)> = serve
                .items
                .into_iter()
                .map(|(hash, offset, slot)| match slot {
                    Slot::Ready(bytes) => (hash, offset, bytes),
                    Slot::Waiting => (hash, offset, None),
                })
                .collect();
            out.send(peer, message::data(&items));
        }
    }

    fn on_data(
        &mut self,
        peer: NodeId,
        items: Vec<(ObjectHash, u32, Option<Vec<u8>>)>,
        out: &mut Out,
    ) {
        if let Some(link) = self.links.get_mut(&peer) {
            link.fetches.pop_front();
        }
        let mut done = Vec::new();
        for (hash, offset, bytes) in items {
            let Some(t) = self.transfers.get_mut(&hash) else {
                continue;
            };
            let have = len64(t.buf.len());
            match bytes {
                None => {
                    if t.source == Some(peer) {
                        t.tried.insert(peer);
                        t.source = None;
                        t.requested = len32(t.buf.len());
                    }
                }
                Some(bytes) => {
                    let start = u64::from(offset);
                    let end = start.saturating_add(len64(bytes.len()));
                    if start <= have && end > have && end <= u64::from(t.size) {
                        // Content addressed: any source's bytes at an offset are the same, so
                        // the part not held yet is taken whoever sent it.
                        let skip = usize::try_from(have.saturating_sub(start)).unwrap_or(0);
                        t.buf
                            .extend_from_slice(bytes.get(skip..).unwrap_or_default());
                        t.requested = t.requested.max(len32(t.buf.len()));
                    } else if start > have && t.source == Some(peer) {
                        t.requested = len32(t.buf.len());
                    }
                }
            }
            if len64(t.buf.len()) == u64::from(t.size) {
                done.push(hash);
            }
        }
        for hash in done {
            self.complete(hash, out);
        }
    }

    /// A transfer has every byte: check them, then hand them to what waits for them, or start
    /// again from another source.
    fn complete(&mut self, file: ObjectHash, out: &mut Out) {
        let Some(mut t) = self.transfers.remove(&file) else {
            return;
        };
        if ObjectHash::of(&t.buf) != file {
            if let Some(source) = t.source.take() {
                t.tried.insert(source);
            }
            t.buf.clear();
            t.requested = 0;
            self.transfers.insert(file, t);
            self.choose_source(file, out);
            return;
        }
        let bytes = core::mem::take(&mut t.buf);
        let source = t.source;
        let keep = t.keep;
        for fill in &t.fills {
            if let Some(f) = self.fills.get_mut(fill) {
                f.sources.extend(source);
            }
        }
        self.deliver(file, t, &bytes, out);
        let keep = keep
            && self
                .objects
                .get(&file)
                .is_some_and(|o| o.refs > 0 && o.disk.is_none());
        if !keep {
            return;
        }
        if self.files.contains_key(&file) {
            self.copied(file, source, out);
        } else {
            self.keep(file, bytes, KeepFor::Copy(source), out);
        }
    }

    /// Hands a file's bytes, checked, to the gets, streams and fills that wait for it.
    fn deliver(&mut self, file: ObjectHash, t: Transfer, bytes: &[u8], out: &mut Out) {
        for get in t.gets {
            self.found(get, bytes.to_vec(), out);
        }
        for request in t.streams {
            self.stream_got(request, file, bytes.to_vec(), false, out);
        }
        for fill in t.fills {
            self.fill_got(fill, file, bytes.to_vec(), false, out);
        }
    }

    // ---- Transfers. ----

    /// Fetches `file` of `object` for `waiter`: joins a transfer of it, or starts one.
    fn fetch_file(
        &mut self,
        file: ObjectHash,
        object: ObjectHash,
        size: u32,
        waiter: Waiter,
        out: &mut Out,
    ) {
        let t = self
            .transfers
            .entry(file)
            .or_insert_with(|| Transfer::new(object, size));
        match waiter {
            Waiter::Fill(hash) => {
                t.fills.insert(hash);
            }
            Waiter::Stream(request) => t.streams.push(request),
        }
        self.choose_source(file, out);
    }

    /// Picks the next source for a transfer that has none: peers that said they hold its
    /// object, then the object's holders in placement order, then the node that wrote it to the
    /// index, then any linked member. With none left, its gets are answered `Unavailable`, its
    /// streams end, and a copy this box owes waits for a change.
    fn choose_source(&mut self, file: ObjectHash, out: &mut Out) {
        let Some(t) = self.transfers.get(&file) else {
            return;
        };
        if t.source.is_some() {
            return;
        }
        if t.size == 0 {
            self.complete(file, out);
            return;
        }
        let object = t.object;
        let tried = t.tried.clone();
        let mut order: Vec<NodeId> = Vec::new();
        if let Some(obj) = self.objects.get(&object) {
            order.extend(obj.hints.iter().copied());
            order.extend(self.holders(&object));
            order.extend(obj.origin);
        }
        order.extend(self.links.keys().copied());
        let pick = order.into_iter().find(|p| {
            *p != self.id && self.links.contains_key(p) && self.is_member(p) && !tried.contains(p)
        });
        match pick {
            Some(peer) => {
                let mut fills = Vec::new();
                if let Some(t) = self.transfers.get_mut(&file) {
                    t.source = Some(peer);
                    t.requested = len32(t.buf.len());
                    fills.extend(t.fills.iter().copied());
                }
                self.stalled.remove(&file);
                for fill in fills {
                    self.stalled.remove(&fill);
                }
            }
            None => {
                let Some(t) = self.transfers.get_mut(&file) else {
                    return;
                };
                let gets = core::mem::take(&mut t.gets);
                let streams = core::mem::take(&mut t.streams);
                let fills: Vec<ObjectHash> = core::mem::take(&mut t.fills).into_iter().collect();
                // A copy this box owes keeps the bytes it has, until a source turns up; one
                // with none waits among the stalled, without a transfer.
                let keep = t.keep;
                if !keep || t.buf.is_empty() {
                    self.transfers.remove(&file);
                }
                for get in gets {
                    self.gets.remove(&get);
                    out.reply(get, Reply::Unavailable(object));
                }
                for request in streams {
                    self.stream_failed(request, out);
                }
                for fill in fills {
                    if let Some(f) = self.fills.get_mut(&fill) {
                        f.waiting = false;
                    }
                    if self.stalled.insert(fill) {
                        out.events.push(Event::Unavailable(fill));
                    }
                }
                if keep && self.stalled.insert(file) {
                    out.events.push(Event::Unavailable(file));
                }
            }
        }
    }

    /// Starts transfers of copies this box owes, within the bounds.
    fn start_transfers(&mut self, out: &mut Out) {
        loop {
            let mut kept: Vec<u64> = self
                .transfers
                .values()
                .filter(|t| t.keep)
                .map(|t| u64::from(t.size))
                .collect();
            kept.extend(
                self.fills
                    .iter()
                    .filter(|(h, f)| f.fetch && !self.stalled.contains(*h))
                    .map(|_| u64::from(CHUNK)),
            );
            if kept.len() >= MAX_TRANSFERS {
                return;
            }
            let Some(hash) = self.want.pop_first() else {
                return;
            };
            let Some(obj) = self.objects.get(&hash) else {
                continue;
            };
            if obj.refs == 0 || obj.disk.is_some() || self.keeping.contains_key(&hash) {
                continue;
            }
            let chunked = obj.root.is_some();
            if !chunked && let Some(t) = self.transfers.get_mut(&hash) {
                t.keep = true;
                continue;
            }
            if chunked
                && let Some(fill) = self.fills.get(&hash)
                && fill.fetch
            {
                // Under way, or stalled until a source turned up: it goes on from where it
                // stopped.
                if !fill.waiting {
                    self.fill_step(hash, out);
                }
                continue;
            }
            let size = if chunked { u64::from(CHUNK) } else { obj.size };
            let total: u64 = kept.iter().sum();
            if !kept.is_empty() && total.saturating_add(size) > TRANSFER_BYTES {
                self.want.insert(hash);
                return;
            }
            if chunked {
                self.start_fill(hash, true, out);
                continue;
            }
            let size = u32::try_from(obj.size).unwrap_or(CHUNK);
            let mut t = Transfer::new(hash, size);
            t.keep = true;
            self.transfers.insert(hash, t);
            self.choose_source(hash, out);
        }
    }

    /// Sends fetches for the transfers with a source, within each link's window.
    fn pump(&mut self, out: &mut Out) {
        let budget = MAX_MESSAGE.saturating_sub(HEADER);
        let peers: Vec<NodeId> = self.links.keys().copied().collect();
        for peer in peers {
            loop {
                if self
                    .links
                    .get(&peer)
                    .is_none_or(|l| l.fetches.len() >= WINDOW)
                {
                    break;
                }
                let mut wants = Vec::new();
                let mut cost = 0usize;
                'fill: for (hash, t) in &mut self.transfers {
                    if t.source != Some(peer) {
                        continue;
                    }
                    while t.requested < t.size {
                        let left = budget.saturating_sub(cost).saturating_sub(answer_cost(0));
                        let room = len32(left).min(PIECE);
                        if room == 0 || wants.len() >= usize::from(u16::MAX) {
                            break 'fill;
                        }
                        let len = room.min(t.size.saturating_sub(t.requested));
                        wants.push(Want {
                            hash: *hash,
                            offset: t.requested,
                            len,
                        });
                        cost = cost.saturating_add(answer_cost(len));
                        t.requested = t.requested.saturating_add(len);
                    }
                }
                if wants.is_empty() {
                    break;
                }
                let now = self.now;
                if let Some(link) = self.links.get_mut(&peer) {
                    link.fetches.push_back(now);
                }
                out.send(peer, message::fetch(&wants));
            }
        }
    }

    // ---- Looking at objects again. ----

    /// After every input: looks again at every object that may need something, then starts
    /// transfers, sends fetches, offers, confirmations and refusals.
    fn settle(&mut self, out: &mut Out) {
        // A round can mark objects again (an empty object kept at once, say): a few rounds
        // settle them, and anything left is looked at by the next call.
        for round in 0..4 {
            if round > 0 && !self.all_dirty && self.dirty.is_empty() {
                break;
            }
            let hashes: Vec<ObjectHash> = if core::mem::take(&mut self.all_dirty) {
                self.dirty.clear();
                self.objects.keys().copied().collect()
            } else {
                core::mem::take(&mut self.dirty).into_iter().collect()
            };
            for hash in hashes {
                self.sweep(hash, out);
            }
            let sourceless: Vec<ObjectHash> = self
                .transfers
                .iter()
                .filter(|(_, t)| t.source.is_none())
                .map(|(h, _)| *h)
                .collect();
            for hash in sourceless {
                self.choose_source(hash, out);
            }
            self.start_transfers(out);
            self.withdraw_refusals();
        }
        self.pump(out);
        for (peer, hashes) in core::mem::take(&mut out.offers) {
            let hashes: Vec<ObjectHash> = hashes.into_iter().collect();
            for chunk in hashes.chunks(OFFERS) {
                out.send(peer, message::offer(chunk));
            }
        }
        for (peer, hashes) in core::mem::take(&mut out.notes) {
            let items: Vec<(ObjectHash, bool)> = hashes.into_iter().map(|h| (h, true)).collect();
            for chunk in items.chunks(STATUSES) {
                out.send(peer, message::status(chunk));
            }
        }
        self.send_refusals(out);
    }

    /// What one object needs now.
    fn sweep(&mut self, hash: ObjectHash, out: &mut Out) {
        let member = !self.members.is_empty();
        let Some(obj) = self.objects.get(&hash) else {
            return;
        };
        let held = obj.disk.is_some();
        let since = obj.unref_since;
        let chunked = obj.root.is_some();
        if obj.refs == 0 {
            self.want.remove(&hash);
            self.stalled.remove(&hash);
            if let Some(t) = self.transfers.get_mut(&hash) {
                t.keep = false;
                if !t.waited_for() {
                    self.transfers.remove(&hash);
                }
            }
            self.cancel_fill(hash, out);
            if !held {
                self.forget(hash);
                return;
            }
            if !chunked && self.files.get(&hash).is_some_and(|f| f.claims > 0) {
                // A file a held tree names (a chunk, kept at boot as an object of its own):
                // no object of its own, and nothing to drop.
                if let Some(obj) = self.objects.get_mut(&hash) {
                    obj.disk = None;
                    self.held_changes = self.held_changes.wrapping_add(1);
                }
                if let Some(since) = since {
                    self.garbage
                        .remove(&(since.saturating_add(self.config.grace), hash));
                }
                self.forget(hash);
                return;
            }
            let grace = self.config.grace;
            let now = self.now;
            match since {
                None => {
                    if let Some(obj) = self.objects.get_mut(&hash) {
                        obj.unref_since = Some(now);
                    }
                    self.garbage.insert((now.saturating_add(grace), hash));
                }
                // While trees are read back from the disk, a file of this disk may yet be
                // named by one of them.
                Some(since)
                    if member
                        && now >= since.saturating_add(grace)
                        && !self.fills.values().any(|f| !f.fetch) =>
                {
                    self.drop_copy(hash, out);
                }
                Some(_) => {}
            }
            return;
        }
        let all = self.holders(&hash);
        let mine = all.contains(&self.id);
        if !held {
            if self.keeping.contains_key(&hash) {
                // Its keep is on its way.
                return;
            }
            if mine {
                let running = if chunked {
                    self.fills.get(&hash).is_some_and(|f| f.fetch)
                } else {
                    self.transfers.get(&hash).is_some_and(|t| t.keep)
                };
                if !running && !self.stalled.contains(&hash) {
                    self.want.insert(hash);
                }
                if chunked && !self.fills.contains_key(&hash) {
                    self.load(hash, out);
                }
            } else {
                // Put here and let go at once, before its index entry was written, because
                // enough holders already had it: the put is safe once they still say so.
                if self.unsafe_puts.contains_key(&hash) {
                    let confirmed = all
                        .iter()
                        .filter(|p| self.links.get(p).is_some_and(|l| l.holds.contains(&hash)))
                        .count();
                    if confirmed >= usize::from(self.config.copies) {
                        self.say_safe(hash, out);
                    }
                }
                self.want.remove(&hash);
                self.stalled.remove(&hash);
                if let Some(t) = self.transfers.get_mut(&hash) {
                    t.keep = false;
                    if !t.waited_for() {
                        self.transfers.remove(&hash);
                    }
                }
                if chunked {
                    if self.fills.get(&hash).is_some_and(|f| f.fetch) {
                        self.cancel_fill(hash, out);
                    }
                    self.load(hash, out);
                }
            }
            return;
        }
        self.want.remove(&hash);
        self.stalled.remove(&hash);
        if mine {
            // Held, and a holder of it now: tell the peers it said otherwise to.
            for (peer, link) in &mut self.links {
                if link.denied.remove(&hash) {
                    out.notes.entry(*peer).or_default().insert(hash);
                }
            }
        }
        let mut holders = all.clone();
        holders.retain(|h| *h != self.id);
        let waiting = self.unsafe_puts.contains_key(&hash);
        let mut confirmed = 0usize;
        for peer in &holders {
            let Some(link) = self.links.get_mut(peer) else {
                continue;
            };
            if link.holds.contains(&hash) {
                confirmed = confirmed.saturating_add(1);
            } else if (!mine || waiting)
                && !link.asked.contains_key(&hash)
                && !link.lacks.contains(&hash)
            {
                link.asked.insert(hash, self.now);
                out.offers.entry(*peer).or_default().insert(hash);
            }
        }
        let copies = usize::from(self.config.copies);
        if waiting && confirmed.saturating_add(1) >= copies {
            self.say_safe(hash, out);
        } else if waiting && member && all.len() < copies && confirmed == holders.len() {
            // Fewer members than `copies` could hold it (each that is `down` or unlinked is
            // among them), and each of them does: it cannot become safe while the others lack
            // room, or while there are no others (decision 0072).
            let of = if self.refused_by_any(&hash) {
                Shortage::Room
            } else {
                Shortage::Members
            };
            if let Some(puts) = self.unsafe_puts.get_mut(&hash) {
                for key in core::mem::take(&mut puts.keys) {
                    puts.short = Some(key.clone());
                    out.events.push(Event::Short { key, hash, of });
                }
            }
        }
        if member && !mine && confirmed >= copies {
            self.drop_copy(hash, out);
        }
    }

    /// The puts of `hash` made here are safe: each key kept of them is said, and forgotten.
    fn say_safe(&mut self, hash: ObjectHash, out: &mut Out) {
        for key in self.unsafe_puts.remove(&hash).unwrap_or_default().all() {
            out.events.push(Event::Safe { key, hash });
        }
    }

    fn drop_copy(&mut self, hash: ObjectHash, out: &mut Out) {
        let Some(obj) = self.objects.get_mut(&hash) else {
            return;
        };
        if obj.disk.take().is_none() {
            return;
        }
        self.held_changes = self.held_changes.wrapping_add(1);
        if let Some(since) = obj.unref_since.take() {
            self.garbage
                .remove(&(since.saturating_add(self.config.grace), hash));
        }
        let unreferenced = obj.refs == 0;
        let tree = obj.tree.take();
        let chunked = obj.root.is_some();
        match tree {
            Some(tree) => {
                for file in tree.files().into_keys() {
                    self.release(file, out);
                }
            }
            None if !chunked && self.files.get(&hash).is_none_or(|f| f.claims == 0) => {
                self.drop_file(hash, out);
            }
            None => {}
        }
        out.events.push(Event::Dropped(hash));
        for link in self.links.values_mut() {
            link.denied.remove(&hash);
        }
        self.unsafe_puts.remove(&hash);
        if unreferenced {
            self.forget(hash);
        }
    }

    /// Forgets an object nothing refers to and this box does not hold.
    fn forget(&mut self, hash: ObjectHash) {
        self.objects.remove(&hash);
        self.unsafe_puts.remove(&hash);
        if self.refusing.remove(&hash).is_some() {
            self.refusal_news.insert(hash, false);
        }
        for link in self.links.values_mut() {
            link.holds.remove(&hash);
            link.denied.remove(&hash);
            link.lacks.remove(&hash);
            link.asked.remove(&hash);
            link.refuses.remove(&hash);
        }
    }

    /// Puts one call's outputs in order.
    fn finish(&mut self, out: Out) -> Vec<Output> {
        let mut outputs = out.disk;
        outputs.extend(out.reads);
        outputs.extend(out.index);
        outputs.extend(out.replies);
        outputs.extend(out.sends);
        outputs.extend(out.events.into_iter().map(Output::Event));
        outputs
    }
}

/// What a fetched file is for, besides an object of one chunk.
#[derive(Clone, Copy)]
enum Waiter {
    Fill(ObjectHash),
    Stream(u64),
}

impl fmt::Debug for Store {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Store")
            .field("id", &self.id)
            .field("index", &self.index.len())
            .field(
                "held",
                &self.objects.values().filter(|o| o.disk.is_some()).count(),
            )
            .field("files", &self.files.len())
            .field("transfers", &self.transfers.len())
            .field("fills", &self.fills.len())
            .field("streams", &self.streams.len())
            .field("uploads", &self.uploads.len())
            .field("waiting", &self.want.len())
            .field("stalled", &self.stalled.len())
            .field("refusing", &self.refusing.len())
            .field("links", &self.links.len())
            .finish_non_exhaustive()
    }
}
