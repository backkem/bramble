//! Objects of more than one chunk (decision 0072): their trees read back from the disk or
//! fetched (fills), gets handed out one chunk at a time (streams), puts cut as their bytes come
//! (uploads); and keeps the disk did not take, and refusals for room.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use bramble_state::Change;
use sha2::{Digest as _, Sha256};

use super::{
    Cursor, Fill, KeepFor, MAX_PUTS, MAX_STREAMS, Out, Pending, ReadFor, STATUSES, Store, Stream,
    Upload, Waiter, len64,
};
use crate::index::{Entry, encode_value, index_key};
use crate::message;
use crate::tree::{CHUNK, Tree};
use crate::{ContentType, Error, Event, Named, ObjectHash, Output, Reply};

/// A chunk's length, as a `usize`.
const CHUNK_LEN: usize = CHUNK as usize;

fn digest(hasher: &Sha256) -> ObjectHash {
    ObjectHash::from_bytes(hasher.clone().finalize().into())
}

impl Store {
    // ---- Fills: a tree read back from the disk, or fetched. ----

    /// Starts reading `hash`'s tree back from this disk, if its root is here and it was not
    /// read before: at boot, or for a copy left from before. A load fetches nothing; it gives
    /// up at the first file the disk lacks.
    pub(super) fn load(&mut self, hash: ObjectHash, out: &mut Out) {
        let Some(obj) = self.objects.get(&hash) else {
            return;
        };
        let Some(root) = obj.root else {
            return;
        };
        if obj.tried_load
            || obj.disk.is_some()
            || self.fills.contains_key(&hash)
            || !self.files.contains_key(&root)
        {
            return;
        }
        self.start_fill(hash, false, out);
    }

    /// Starts a fill of `hash`, or makes a load one that fetches.
    pub(super) fn start_fill(&mut self, hash: ObjectHash, fetch: bool, out: &mut Out) {
        if let Some(fill) = self.fills.get_mut(&hash) {
            fill.fetch |= fetch;
            self.fill_step(hash, out);
            return;
        }
        let Some(obj) = self.objects.get(&hash) else {
            return;
        };
        let Some(tree) = obj.root.and_then(|root| Tree::new(obj.size, root)) else {
            return;
        };
        let at = Cursor::start(&tree);
        self.fills.insert(
            hash,
            Fill {
                tree,
                at,
                claimed: BTreeSet::new(),
                unacked: 0,
                sources: BTreeSet::new(),
                waiting: false,
                fetch,
            },
        );
        self.fill_step(hash, out);
    }

    /// Takes a fill as far as it goes without waiting: chunks on the disk are claimed, a list on
    /// the disk is read, a file the disk lacks is fetched (or a load gives up), and a fill with
    /// every file kept is finished.
    pub(super) fn fill_step(&mut self, hash: ObjectHash, out: &mut Out) {
        loop {
            let Some(fill) = self.fills.get(&hash) else {
                return;
            };
            if fill.waiting {
                return;
            }
            if fill.at.done {
                if fill.unacked == 0 {
                    self.finish_fill(hash, out);
                }
                return;
            }
            let (level, i) = (fill.at.level, fill.at.next);
            let Some(file) = fill.tree.file(level, i) else {
                self.cancel_fill(hash, out);
                return;
            };
            let len = fill.tree.len(level, i);
            let fetch = fill.fetch;
            let present = self.files.contains_key(&file);
            let keeping = self.keeping.contains_key(&file);
            if level == 0 && (present || keeping) {
                let mut claim = false;
                if let Some(fill) = self.fills.get_mut(&hash) {
                    if present {
                        claim = fill.claimed.insert(file);
                    } else {
                        fill.unacked = fill.unacked.saturating_add(1);
                    }
                    let Fill { at, tree, .. } = fill;
                    at.advance(tree);
                }
                if claim {
                    self.claim(file);
                }
                if !present && let Some(k) = self.keeping.get_mut(&file) {
                    k.waiters.push(KeepFor::Fill(hash));
                }
                continue;
            }
            if level > 0 && present {
                if let Some(fill) = self.fills.get_mut(&hash) {
                    fill.waiting = true;
                }
                let read = self.read_id();
                self.reads
                    .insert(read, ReadFor::Fill { object: hash, file });
                out.reads.push(Output::Read {
                    read,
                    hash: file,
                    offset: 0,
                    len,
                });
                return;
            }
            if !fetch {
                self.load_failed(hash, out);
                return;
            }
            if let Some(fill) = self.fills.get_mut(&hash) {
                fill.waiting = true;
            }
            self.fetch_file(file, hash, len, Waiter::Fill(hash), out);
            return;
        }
    }

    /// A list a fill asked of the disk: its bytes, or `None` if the disk lacks it.
    pub(super) fn fill_read(
        &mut self,
        object: ObjectHash,
        file: ObjectHash,
        bytes: Option<Vec<u8>>,
        out: &mut Out,
    ) {
        match bytes {
            Some(b) if ObjectHash::of(&b) == file => self.fill_got(object, file, b, true, out),
            other => {
                if let Some(fill) = self.fills.get_mut(&object) {
                    fill.waiting = false;
                }
                self.lose_file(file, other.is_some(), out);
                self.fill_step(object, out);
            }
        }
    }

    /// The file at a fill's cursor, checked against its hash: read from this disk, or fetched
    /// (and then kept).
    pub(super) fn fill_got(
        &mut self,
        object: ObjectHash,
        file: ObjectHash,
        bytes: Vec<u8>,
        from_disk: bool,
        out: &mut Out,
    ) {
        let Some(fill) = self.fills.get_mut(&object) else {
            return;
        };
        let (level, i) = (fill.at.level, fill.at.next);
        if fill.at.done || fill.tree.file(level, i) != Some(file) {
            return;
        }
        fill.waiting = false;
        if level > 0 && fill.tree.take_list(level, i, &bytes).is_err() {
            // The lists do not fit the size the index names: not what was put. Given up.
            self.cancel_fill(object, out);
            if let Some(obj) = self.objects.get_mut(&object) {
                obj.tried_load = true;
            }
            if self.stalled.insert(object) {
                out.events.push(Event::Unavailable(object));
            }
            return;
        }
        let Fill { at, tree, .. } = fill;
        at.advance(tree);
        let present = from_disk || self.files.contains_key(&file);
        if present {
            let claim = self
                .fills
                .get_mut(&object)
                .is_some_and(|f| f.claimed.insert(file));
            if claim {
                self.claim(file);
            }
        } else {
            if let Some(fill) = self.fills.get_mut(&object) {
                fill.unacked = fill.unacked.saturating_add(1);
            }
            self.keep(file, bytes, KeepFor::Fill(object), out);
        }
        self.fill_step(object, out);
    }

    /// Every file of a fill is kept: the object is held, its tree with it.
    fn finish_fill(&mut self, hash: ObjectHash, out: &mut Out) {
        let Some(fill) = self.fills.remove(&hash) else {
            return;
        };
        let load = !fill.fetch;
        let held = self.objects.get(&hash).is_none_or(|o| o.disk.is_some());
        if held {
            for file in fill.claimed {
                self.release(file, out);
            }
        } else if let Some(obj) = self.objects.get_mut(&hash) {
            obj.disk = Some(obj.size);
            self.held_changes = self.held_changes.wrapping_add(1);
            obj.tree = Some(fill.tree);
            // A copy fetched, even in part: said. One read whole from this disk is not news.
            if !fill.sources.is_empty() && obj.refs > 0 {
                let mut notify: BTreeSet<_> = core::mem::take(&mut obj.hints);
                notify.extend(obj.origin);
                notify.extend(fill.sources);
                out.events.push(Event::Replicated(hash));
                for peer in notify {
                    if peer != self.id && self.links.contains_key(&peer) && self.is_member(&peer) {
                        out.notes.entry(peer).or_default().insert(hash);
                    }
                }
            }
        }
        self.want.remove(&hash);
        self.stalled.remove(&hash);
        self.dirty.insert(hash);
        self.loads_ended(load);
    }

    /// Ends a fill: what it claimed is let go, and the transfers no one else waits for.
    pub(super) fn cancel_fill(&mut self, hash: ObjectHash, out: &mut Out) {
        let Some(fill) = self.fills.remove(&hash) else {
            return;
        };
        for file in fill.claimed {
            self.release(file, out);
        }
        for t in self.transfers.values_mut() {
            t.fills.remove(&hash);
        }
        self.transfers.retain(|_, t| t.waited_for());
        self.loads_ended(!fill.fetch);
    }

    /// A load found a file the disk lacks: it is not held here, and is not read again.
    fn load_failed(&mut self, hash: ObjectHash, out: &mut Out) {
        self.cancel_fill(hash, out);
        if let Some(obj) = self.objects.get_mut(&hash) {
            obj.tried_load = true;
        }
        self.dirty.insert(hash);
    }

    /// Files nothing names wait while trees are read back; once the last load ends, they are
    /// looked at again.
    fn loads_ended(&mut self, was_load: bool) {
        if was_load && !self.fills.values().any(|f| !f.fetch) {
            self.all_dirty = true;
        }
    }

    // ---- Streams: a get handed out one chunk at a time. ----

    /// Starts waiting gets of large objects, up to [`MAX_STREAMS`] at once.
    pub(super) fn start_streams(&mut self, out: &mut Out) {
        while self.streams.len() < MAX_STREAMS {
            let Some((request, named, root)) = self.stream_queue.pop_front() else {
                return;
            };
            let held = self
                .objects
                .get(&named.hash)
                .filter(|o| o.disk.is_some())
                .and_then(|o| o.tree.clone());
            let Some(tree) = held.or_else(|| Tree::new(named.size, root)) else {
                out.reply(request, Reply::Unavailable(named.hash));
                continue;
            };
            let at = Cursor::start(&tree);
            self.streams.insert(
                request,
                Stream {
                    named,
                    tree,
                    at,
                    hasher: Sha256::new(),
                    head: false,
                    waiting: false,
                    asked: true,
                },
            );
            self.stream_step(request, out);
        }
    }

    fn stream_step(&mut self, request: u64, out: &mut Out) {
        let Some(s) = self.streams.get(&request) else {
            return;
        };
        if s.waiting || !s.asked || s.at.done {
            return;
        }
        let (level, i) = (s.at.level, s.at.next);
        let Some(file) = s.tree.file(level, i) else {
            self.stream_failed(request, out);
            return;
        };
        let len = s.tree.len(level, i);
        let object = s.named.hash;
        if let Some(s) = self.streams.get_mut(&request) {
            s.waiting = true;
        }
        if self.files.contains_key(&file) {
            let read = self.read_id();
            self.reads.insert(read, ReadFor::Stream { request, file });
            out.reads.push(Output::Read {
                read,
                hash: file,
                offset: 0,
                len,
            });
        } else {
            self.fetch_file(file, object, len, Waiter::Stream(request), out);
        }
    }

    pub(super) fn stream_read(
        &mut self,
        request: u64,
        file: ObjectHash,
        bytes: Option<Vec<u8>>,
        out: &mut Out,
    ) {
        match bytes {
            Some(b) if ObjectHash::of(&b) == file => self.stream_got(request, file, b, true, out),
            other => {
                if let Some(s) = self.streams.get_mut(&request) {
                    s.waiting = false;
                }
                self.lose_file(file, other.is_some(), out);
                self.stream_step(request, out);
            }
        }
    }

    /// The file at a stream's cursor, checked against its hash: a list is read into its tree, a
    /// chunk is handed out. The last chunk goes out only once the whole matches its hash.
    pub(super) fn stream_got(
        &mut self,
        request: u64,
        file: ObjectHash,
        bytes: Vec<u8>,
        _from_disk: bool,
        out: &mut Out,
    ) {
        let Some(s) = self.streams.get_mut(&request) else {
            return;
        };
        let (level, i) = (s.at.level, s.at.next);
        if s.at.done || s.tree.file(level, i) != Some(file) {
            return;
        }
        s.waiting = false;
        if level > 0 {
            if s.tree.take_list(level, i, &bytes).is_err() {
                self.stream_failed(request, out);
                return;
            }
            let Stream { at, tree, .. } = s;
            at.advance(tree);
            self.stream_step(request, out);
            return;
        }
        s.hasher.update(&bytes);
        let Stream { at, tree, .. } = s;
        at.advance(tree);
        if !s.head {
            s.head = true;
            out.reply(request, Reply::Head(s.named.clone()));
        }
        if s.at.done {
            if digest(&s.hasher) == s.named.hash {
                out.replies.push(Output::Part { request, bytes });
                self.end_stream(request, Some(Reply::End), out);
            } else {
                self.end_stream(request, Some(Reply::Cut), out);
            }
        } else {
            s.asked = false;
            out.replies.push(Output::Part { request, bytes });
        }
    }

    /// A stream's next file cannot be had: it ends, `Unavailable` before its head, `Cut` after.
    pub(super) fn stream_failed(&mut self, request: u64, out: &mut Out) {
        let reply = match self.streams.get(&request) {
            Some(s) if s.head => Reply::Cut,
            Some(s) => Reply::Unavailable(s.named.hash),
            None => return,
        };
        self.end_stream(request, Some(reply), out);
    }

    /// Ends a get of a large object, with `reply` (none for an abort), and starts the next.
    pub(super) fn end_stream(&mut self, request: u64, reply: Option<Reply>, out: &mut Out) {
        if self.streams.remove(&request).is_none() {
            self.stream_queue.retain(|(r, ..)| *r != request);
            return;
        }
        if let Some(reply) = reply {
            out.reply(request, reply);
        }
        for t in self.transfers.values_mut() {
            t.streams.retain(|r| *r != request);
        }
        self.transfers.retain(|_, t| t.waited_for());
        self.start_streams(out);
    }

    pub(super) fn get_more(&mut self, request: u64, out: &mut Out) {
        if let Some(s) = self.streams.get_mut(&request) {
            s.asked = true;
        }
        self.stream_step(request, out);
    }

    // ---- Uploads: a put cut into chunks as its bytes come. ----

    pub(super) fn put_start(
        &mut self,
        request: u64,
        key: Vec<u8>,
        size: u64,
        content_type: ContentType,
        hash: ObjectHash,
        out: &mut Out,
    ) {
        if index_key(&key).is_err() {
            out.reply(request, Reply::Refused(Error::Key));
            return;
        }
        if self.uploads.len() >= MAX_PUTS || self.uploads.contains_key(&request) {
            out.reply(request, Reply::Refused(Error::Busy));
            return;
        }
        self.uploads.insert(
            request,
            Upload {
                key,
                content_type,
                size,
                declared: hash,
                got: 0,
                buf: Vec::new(),
                hasher: Sha256::new(),
                chunks: Vec::new(),
                claimed: BTreeSet::new(),
                unacked: 0,
                tree: None,
            },
        );
        if size == 0 {
            self.upload_end(request, out);
        }
    }

    pub(super) fn put_bytes(&mut self, request: u64, bytes: &[u8], out: &mut Out) {
        let Some(u) = self.uploads.get_mut(&request) else {
            return;
        };
        if u.tree.is_some() {
            // Its last byte came already; it waits for its keeps.
            return;
        }
        let got = u.got.saturating_add(len64(bytes.len()));
        if got > u.size {
            self.abort_upload(request, out);
            out.reply(request, Reply::Refused(Error::Length));
            return;
        }
        u.got = got;
        u.hasher.update(bytes);
        let small = u.size <= u64::from(CHUNK);
        let ended = got == u.size;
        let mut rest = bytes;
        while !rest.is_empty() {
            let Some(u) = self.uploads.get_mut(&request) else {
                return;
            };
            if small {
                u.buf.extend_from_slice(rest);
                break;
            }
            let room = CHUNK_LEN.saturating_sub(u.buf.len());
            let Some((now, later)) = rest.split_at_checked(room.min(rest.len())) else {
                break;
            };
            u.buf.extend_from_slice(now);
            rest = later;
            if u.buf.len() >= CHUNK_LEN {
                let chunk = core::mem::take(&mut u.buf);
                self.upload_file(request, chunk, true, out);
            }
        }
        if ended {
            self.upload_end(request, out);
        }
    }

    /// Takes one file of an upload: a chunk (counted in its list) or a list. Claimed at once if
    /// the disk has it, else kept.
    fn upload_file(&mut self, request: u64, bytes: Vec<u8>, chunk: bool, out: &mut Out) {
        let file = ObjectHash::of(&bytes);
        let present = self.files.contains_key(&file);
        let Some(u) = self.uploads.get_mut(&request) else {
            return;
        };
        if chunk {
            u.chunks.push(file);
        }
        if present {
            if u.claimed.insert(file) {
                self.claim(file);
            }
        } else {
            u.unacked = u.unacked.saturating_add(1);
            self.keep(file, bytes, KeepFor::Upload(request), out);
        }
    }

    /// An upload's last byte has come: check the whole, and cut its lists.
    fn upload_end(&mut self, request: u64, out: &mut Out) {
        let Some(u) = self.uploads.get_mut(&request) else {
            return;
        };
        if digest(&u.hasher) != u.declared {
            self.abort_upload(request, out);
            out.reply(request, Reply::Refused(Error::Mismatch));
            return;
        }
        if u.size <= u64::from(CHUNK) {
            if let Some(u) = self.uploads.remove(&request) {
                self.put(request, u.key, u.buf, u.content_type, out);
            }
            return;
        }
        let last = core::mem::take(&mut u.buf);
        if !last.is_empty() {
            self.upload_file(request, last, true, out);
        }
        let Some(u) = self.uploads.get_mut(&request) else {
            return;
        };
        let chunks = core::mem::take(&mut u.chunks);
        let (tree, lists) = Tree::build(u.size, chunks);
        u.tree = Some(tree);
        for (_, bytes) in lists {
            self.upload_file(request, bytes, false, out);
        }
        self.upload_finish(request, out);
    }

    /// Every file of an upload is kept: the object is held here, and its index entry written.
    pub(super) fn upload_finish(&mut self, request: u64, out: &mut Out) {
        let ready = self
            .uploads
            .get(&request)
            .is_some_and(|u| u.tree.is_some() && u.unacked == 0);
        if !ready {
            return;
        }
        let Some(u) = self.uploads.remove(&request) else {
            return;
        };
        let Some(tree) = u.tree else {
            return;
        };
        let Ok(map_key) = index_key(&u.key) else {
            return;
        };
        let (hash, size, root) = (u.declared, u.size, tree.root());
        let obj = self
            .objects
            .entry(hash)
            .or_insert_with(|| super::Obj::new(size));
        obj.root = Some(root);
        obj.size = size;
        if obj.disk.is_some() {
            for file in u.claimed {
                self.release(file, out);
            }
        } else {
            obj.disk = Some(size);
            self.held_changes = self.held_changes.wrapping_add(1);
            obj.tree = Some(tree);
            self.want.remove(&hash);
            self.stalled.remove(&hash);
            self.cancel_fill(hash, out);
        }
        if self.refusing.remove(&hash).is_some() {
            self.refusal_news.insert(hash, false);
            self.changed_object(hash);
        }
        self.dirty.insert(hash);
        let named = Named {
            hash,
            size,
            content_type: u.content_type,
        };
        let entry = Entry {
            named,
            root: Some(root),
        };
        out.index.push(Output::Index {
            request,
            change: Change::put(map_key, encode_value(&entry)),
        });
        self.pending
            .insert(request, Pending::Put { key: u.key, hash });
    }

    /// Lets go of an upload and what it kept. No reply.
    pub(super) fn abort_upload(&mut self, request: u64, out: &mut Out) {
        if let Some(u) = self.uploads.remove(&request) {
            for file in u.claimed {
                self.release(file, out);
            }
        }
    }

    // ---- Keeps that fail, and refusals for room. ----

    pub(super) fn on_keep_failed(&mut self, file: ObjectHash, out: &mut Out) {
        let Some(keeping) = self.keeping.remove(&file) else {
            return;
        };
        for waiter in keeping.waiters {
            match waiter {
                KeepFor::SmallPut(request) => {
                    if self.small_puts.remove(&request).is_some() {
                        out.reply(request, Reply::Refused(Error::Full));
                    }
                }
                KeepFor::Copy(_) => {
                    let size = self
                        .objects
                        .get(&file)
                        .map_or(u64::from(keeping.size), |o| o.size);
                    self.refuse(file, size, out);
                }
                KeepFor::Fill(hash) => {
                    let Some(fill) = self.fills.get(&hash) else {
                        continue;
                    };
                    let kept: u64 = fill
                        .claimed
                        .iter()
                        .filter_map(|f| self.files.get(f))
                        .map(|f| u64::from(f.size))
                        .sum();
                    let size = self.objects.get(&hash).map_or(0, |o| o.size);
                    self.cancel_fill(hash, out);
                    self.refuse(hash, size.saturating_sub(kept), out);
                }
                KeepFor::Upload(request) => {
                    if self.uploads.contains_key(&request) {
                        self.abort_upload(request, out);
                        out.reply(request, Reply::Refused(Error::Full));
                    }
                }
            }
        }
    }

    /// This box refuses `hash` for room, short by `short_by` bytes: it says so to the members
    /// it is linked to, and passes itself over for the object.
    fn refuse(&mut self, hash: ObjectHash, short_by: u64, out: &mut Out) {
        if !self.objects.contains_key(&hash) || self.refusing.contains_key(&hash) {
            return;
        }
        self.refusing.insert(hash, short_by.max(1));
        self.refusal_news.insert(hash, true);
        out.events.push(Event::Refused(hash));
        self.changed_object(hash);
        self.want.remove(&hash);
        self.stalled.remove(&hash);
        if let Some(t) = self.transfers.get_mut(&hash) {
            t.keep = false;
            if !t.waited_for() {
                self.transfers.remove(&hash);
            }
        }
    }

    /// Withdraws the refusals that the bytes freed since could now fit.
    pub(super) fn withdraw_refusals(&mut self) {
        if self.refusing.is_empty() {
            self.freed = 0;
            return;
        }
        if self.freed == 0 {
            return;
        }
        let freed = self.freed;
        let fit: Vec<ObjectHash> = self
            .refusing
            .iter()
            .filter(|(_, short)| **short <= freed)
            .map(|(h, _)| *h)
            .collect();
        if fit.is_empty() {
            return;
        }
        self.freed = 0;
        for hash in fit {
            self.refusing.remove(&hash);
            self.refusal_news.insert(hash, false);
            self.changed_object(hash);
        }
    }

    /// Tells the linked members of refusals made or withdrawn, and a member newly linked of
    /// every refusal.
    pub(super) fn send_refusals(&mut self, out: &mut Out) {
        let news: Vec<(ObjectHash, bool)> = core::mem::take(&mut self.refusal_news)
            .into_iter()
            .collect();
        let fresh = core::mem::take(&mut self.refusal_peers);
        let peers: Vec<_> = self
            .links
            .keys()
            .filter(|p| self.is_member(p))
            .copied()
            .collect();
        for peer in peers {
            let items: Vec<(ObjectHash, bool)> = if fresh.contains(&peer) {
                let mut all: alloc::collections::BTreeMap<ObjectHash, bool> =
                    self.refusing.keys().map(|h| (*h, true)).collect();
                all.extend(news.iter().copied());
                all.into_iter().collect()
            } else {
                news.clone()
            };
            for chunk in items.chunks(STATUSES) {
                out.send(peer, message::refusals(chunk));
            }
        }
    }
}
