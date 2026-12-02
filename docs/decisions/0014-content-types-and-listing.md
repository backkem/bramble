# 0014. Content types and listing: what a static site needs from the store

Status: accepted for the store-and-app ladder, before the first app (`PLAN.md`, "The store and
app ladder": a static site served from the store by two replicas). Amends 0011 (the index
entry) and 0013 (the store interface) where marked there. The formats are in
`docs/protocol.md` ("The index", "Listing", and under "Store interface", "Listing").

## Context

A static site is a stateless component that reads files from the store over the HTTP interface
(0013) and serves them. Two things stood in its way, and in the way of ordinary S3 tools: every
object came back as `application/octet-stream`, and nothing could ask what a bucket holds. This
rung adds the smallest honest version of each: a content type on every object, kept in its index
entry, and a listing of the index, both in the protocol crate first and then through the node's
HTTP interface and the client device.

## Decisions

### The content type is part of the index entry

The index value becomes version 2: the hash and size as before, then the content type (a
length byte and the type), then a count of further fields (0 as written now). Nothing has
shipped, so version 1 is not read any more: no two formats are carried. The golden vector for
the index value was regenerated on purpose; the message vectors and the long run's hash did not
move (the long run hashes messages and disks, and neither changed).

**What a content type is.** 1 to 255 bytes of printable ASCII in the shape `type/subtype` with
optional `; name=value` parameters (tokens, or a quoted value), as RFC 9110 writes a media
type. 255, because the length is one byte and RFC 6838 caps type and subtype at 127 characters
each, which with a charset parameter is more than any real type needs. Printable ASCII only, so
no tab, line end or byte that could break an HTTP field or a journal line. Kept exactly as given:
case is not folded, so `Text/HTML` and `text/html` differ, as two byte strings do; a reader
that compares types should fold case itself. A put that names none has
`application/octet-stream`, S3's default; over HTTP a `PUT` without `Content-Type` gets it, and
one whose `Content-Type` is not in this shape is refused (`400 InvalidArgument`) rather than
stored as given or silently replaced: a client that sent a type believes it was kept.

**Room for more, without designing it.** After the content type comes a field count and fields
(tag, `u16` length, bytes; tags strictly ascending). A reader checks their shape and skips them,
so a later node can add a field (user metadata, a modification time) whose entries an earlier
node still reads; a field a reader must understand to serve the object correctly would take a
new version instead. Each value still has exactly one encoding: the fields are part of it.

Not chosen: a version 3 for each future field (every reader would lose the entries of every
newer writer during an upgrade, and a mesh upgrades one box at a time); the content type outside
the entry, under a key of its own (two writes that last-writer-wins would settle apart: see
below); case-folding the type (one more rule a reader must know, for a gain no client needs).

### Consequences for last-writer-wins and the grace period

- **The type is settled with the bytes.** The map's last writer wins over the whole value, so a
  key's type and hash always come from one write. Two writes that did not see each other, one
  changing the type and the other the bytes, keep one of them whole; never the type of one with
  the bytes of the other (`a_split_settles_the_type_with_its_bytes`, and in the simulator
  `a-type-and-its-bytes`).
- **The same bytes with another type is a new version of the key, and one object.** It is an
  index write like any put; the object, named by its hash, is already where placement wants it,
  so no object bytes move (`a_type_changed_alone_moves_no_bytes` counts zero data messages). The
  putting box keeps its own copy until two holders confirm theirs, as for any put.
- **The grace period never takes bytes the winner names.** Bytes are referred to by hash. A
  change of type alone moves the key's reference from the hash to the same hash, so the object
  is never unnamed and no grace period starts; I16 and I17 check it in every store scenario.

### Listing reads the node's own index

`Input::List` (and the pure `Store::list`) answers one page of the current objects whose keys
start with a prefix, in byte order of the key, each with its hash, size and content type; with a
delimiter, keys are rolled up into common prefixes as S3 rolls them up. The store machine
already held the whole index in memory (0011), so a listing is a range scan of a `BTreeMap` it
has: nothing new is kept, and the shared map needed no new way to be read.

- **A page** is at most 1,000 entries (S3's own `max-keys` bound); an object and a common prefix
  count alike. A page ends with `next`, the key of the first entry it did not hold, or nothing
  when the listing is complete; the next page starts at that key. Since `next` is always a real
  key, a continuation token is just its hex (at most 502 characters), and needs no state on the
  node.
- **The work is bounded by the page, not by the index.** Each entry is one search of the index.
  After a common prefix the scan jumps to the least string greater than every string that starts
  with it (the prefix without its trailing `0xff` bytes, its last byte raised), so a folder of a
  million keys costs one search. A page costs at most 1,001 searches and at most 1,000 matches of
  a delimiter of at most 32 bytes against a key of at most 250.
- **This node's view.** A listing reads what this node's index holds now. On a node that has not
  caught up (cut off, just restarted, on the small side of a split) it lags, exactly as a get
  does; the simulator's `listing-both-sides-of-a-split` shows each side listing its own view
  during a split and both after the heal. A listing is never a cluster-wide answer.
- **Pages are not a snapshot.** A key current from the first page to the last is listed exactly
  once, in order; one written or deleted between pages may or may not be. S3 says the same.

Not chosen: a listing kept in the shared map (an index of the index, written on every put);
cursors held by the node (state per client, with expiry, for no gain when the key itself is a
cursor); asking the replica for a range of its map (the store consumer already has the index).

### What a bucket is

A bucket is a name, not a thing: the first segment of an object key (0013). Nothing creates or
stores one, so listing a bucket that no key names answers an empty list (`200`, `KeyCount` 0),
not an error. A bucket exists, for a reader, exactly while some key starts with it.

S3 tools expect otherwise: a bucket that was never created answers `404 NoSuchBucket` to a
listing and to `HeadBucket`, which most tools call before anything else (0013's list, item 6),
and `aws s3 ls s3://typo` reports the typo instead of an empty bucket. Answering `NoSuchBucket`
for a bucket no key names would turn an emptied bucket into a missing one, and a bucket made
by `CreateBucket` needs a record of it in the shared map: a bucket operation, left for when
tools need it. `HeadBucket` stays `501`.

### Listing over HTTP: S3's `ListObjectsV2`

`GET /<bucket>?list-type=2` with `prefix`, `delimiter`, `max-keys` (more than 1,000 is taken as
1,000, as S3 does), `continuation-token` (which wins over `start-after`, as in S3),
`start-after` and `encoding-type=url`, answered with S3's `ListBucketResult`. `fetch-owner` is
taken and ignored; any other parameter (`marker`, ListObjects version 1) is `501`. A
continuation token that is not one this node could have given (not hex, longer than a key, or
for another bucket) is `400 InvalidArgument`, S3's code for it. A listing takes one of the
interface's four rooms (0013) until its answer is written: a page is at most about 1.4 MB of
XML (1,000 keys of 246 `&` each, escaped), so the rooms bound the interface at about 6 MiB.

**Keys that XML cannot carry.** Object keys are arbitrary bytes after percent-decoding. With
`encoding-type=url` (which botocore, under the AWS CLI and boto3, adds to listings by default)
every key is percent-encoded, every byte but `A-Z a-z 0-9 - . _ ~ /`, and any key lists.
Without it, keys are
written as XML text with `& < > " '` escaped; a key that is not UTF-8, or holds a control
character (tab and line ends among them: an XML parser would normalize them and hand back a
different key) or `U+FFFE`/`U+FFFF`, makes the whole page `400 InvalidArgument`, naming
`encoding-type=url`. Not chosen: skipping such a key (a listing that silently leaves keys out),
or writing it percent-encoded alone (the client could not tell which keys were encoded).

**Left out of the answer:** `LastModified` (no modification time is kept: below), `Owner`, and
the content type (not part of S3's listing; a `HEAD` gives it). Tools that print a listing
(`aws s3 ls`, `rclone ls`) show `LastModified`, and sync tools compare it; which of them accept
a listing without it was not tried here (no S3 tool was run against the interface).

### The client device and the owner

The client device gains `list <id> <addr> /<bucket>` with `prefix=`, `delimiter=`, `max-keys=`,
`start-after=` and `pages=all` (follow `NextContinuationToken` to the last page, one answer line
per page), always asking `encoding-type=url` and reporting each key and common prefix as the node
encoded it; and `type=` on a `put`, and `type` in the answer line of a `GET` or `HEAD`. The
owner's `object-make` and `object-put` take an optional content type, `object-get` reports it,
and `object-list <prefix> <page> [<delimiter>]` prints every page at once, so that the
simulator's scripts play on wasmnet.

## Proof

**Protocol crate** (`bramble-store`, natively and as wasm): laws for the entry (a value with any
hash, size, content type and fields reads back as written; a put writes exactly the document's
value; any bytes, and any flip, cut or extension of a valid value, read as exactly what an
independent reader written from `docs/protocol.md` makes of them, or as no entry; a content type
is taken exactly when the document's grammar allows it) and for listing (pages of any size cover
every key under any prefix exactly once, in order, rolled up at a delimiter as an independent
model of S3's rule rolls them; every object carries its entry's hash, size and type; the last
page and only it says there is no more; any request in or out of range is answered at once,
never a panic). Examples: a type changed alone moves no bytes; a split settles a type with its
bytes; a site listed by pages and folders; a listing is this node's view. Golden vectors: the
index value, regenerated.

**Seeded simulator.** Scripts give a put a content type and list (`ListObjects`, every page at
once, checked as it goes). A new invariant:

| | Invariant | When it is checked |
|---|---|---|
| I19 | Listings: a listing's keys rise strictly across its pages, each object as its node's index names it; and once the map has been still for its bound and every running member holds the same map, every running member lists exactly the current objects that map names, with the same hash, size and type (read from the map by the document's rules, not by the crate), by pages of a size that differs from node to node, under a prefix, and rolled up at `/` as the document defines common prefixes | every scripted page; once per still stretch, and at the end |

| Scenario | Nodes | What happens |
|---|---|---|
| `listing-both-sides-of-a-split` | 6 | a small site with two folders; a split; each half adds a folder and lists its own view, by pages of two, rolled up and not; after the heal every box lists both folders, by pages of 1 to 6 |
| `a-type-and-its-bytes` | 6 | two keys; in a split, one side changes a key's type (same bytes), the other its bytes, and the reverse for the other key; after the heal every box reads one write of each, whole |

10,000 RNG seeds spread over the 35 scenarios: 0 failed, in 29.7 s on 24 threads (28.3 s for
the 33 before). I19 runs in every store scenario, so the eight earlier ones check listings
too. Found by the simulator while writing I19: its first version took the map's entries in the
replica's tree order (by key hash) as the truth, and failed every store scenario at every seed;
the truth is now sorted by key. The listings themselves never failed.

**Mutations**, each a one-line change to `bramble-store`, run over the matrix, then reverted:

| | Mutation | Caught by | Where (10,000 seeds spread) | First caught |
|---|---|---|---|---|
| T1 | The type left out of what last-writer-wins settles: a new index entry that names the same hash as the old one is ignored (`on_index`) | I19 (`n3's listing … is site/other as 2869efeb (2000 bytes, text/plain); the map gives … text/markdown`); the crate examples `a_type_changed_alone_moves_no_bytes` and `a_split_settles_the_type_with_its_bytes` | `a-type-and-its-bytes`, 210 of 285 seeds (inferred for the others: at those seeds the writes that changed the bytes won both keys, so no box was left holding a change of type alone) | seed 34 |
| L1 | A page boundary that drops a key: `next` is the first key not in the page with a zero byte appended, so the next page starts just after it | I19 (`n0's listing (pages of 1) … entry 1 of 16 is photos/02; the map gives photos/01`), the script's expectation in `listing-both-sides-of-a-split` (`n2 listed [site/css/, site/img/, site/left/]`); the crate example `a_listing_pages_in_key_order_and_rolls_up_folders` | all ten store scenarios, every seed | seed 25 (the first store seed of the spread) |

(The crate's test run stops at the first failing test binary, the examples, so the laws were
not reached under either mutation.)

**On wasmnet** (`scenarios/tests/http.rs`, `http-a-small-site`, three boxes and a client
device): at 3 s the client puts six files through n0, an HTML page (`text/html;
charset=utf-8`), two stylesheets under `css/`, two images under `img/`, and an icon with no type.
At 6 s it lists them through n1 rolled up at `/` (`favicon.ico`, `index.html`, and the common
prefixes `css/` and `img/`, in one page), through n2 by pages of two (three pages, every key
once, in order, `IsTruncated` true, true, false), one folder a key a page, after a key
(`start-after`), and a bucket no key names (`200`, no entries). At 8 s it reads every file back
through n2 (`200`, the body's hash equal to the `ETag`, the type as put, the icon
`application/octet-stream`) and asks each `HEAD` through n1 (the same types). At RNG seeds 1 and
2, each run twice with identical journals, captures and disks. The earlier HTTP, object, state
and node scenarios stay green, and the cross-level checks (`pull-the-plug`,
`read-from-either`) still find the same keys safe and the same objects read in both simulators.

## What was not done, and what each would take

- **Ranges** (`Range: bytes=…`, `206 Partial Content`, `Accept-Ranges`), for media and resumable
  downloads: the machine's reads already take an offset and a length, and a fetch moves pieces.
  A get would gain an offset and a length, read or fetch only the pieces it needs, and check
  them against the hash only when the whole object passes through, which a range does not: a
  range read from a box that holds the object would be checked by reading it whole, and one
  fetched from another box would need per-piece hashes (a manifest, as chunking needs).
- **User metadata** (`x-amz-meta-*`): a field of the entry (tag and bytes), bounded (S3 allows 2
  KB), returned on `GET` and `HEAD`. The entry format has room for it; what it needs is the
  bound, the encoding of name and value pairs, and the decision that a metadata change, like a
  type change, is a new version of the key.
- **Modification times** (`LastModified`, `If-Modified-Since`): a field of the entry, written by
  the putting node from its own clock. Clocks differ between boxes, so the time would be the
  writer's word, not an order (last-writer-wins stays the map's logical clock); listings and
  `HEAD` would carry it, and sync tools could use it.
- **Bucket operations** (`CreateBucket`, `HeadBucket`, `ListBuckets`): a record per bucket in the
  shared map, and the decision of what an empty bucket is.
- **A cluster-wide listing**, one that waits until the node has caught up: needs a notion of
  "caught up", which a map that is merged, not agreed, does not have.

## Open questions

- **What the static site still lacks.** Routing: a request for `example/` reaching a replica
  (the routing rung). An index document and error pages (`/` to `index.html`): the app's own
  logic, or a convention of the store interface. Caching headers (`ETag` is there;
  `If-None-Match` answers `304`; `Cache-Control` would be metadata). Ranges, for anything larger
  than a page. And read-only public access with authenticated writes (0013, "Authentication").
- **`NoSuchBucket`.** Whether to keep "a bucket is a name" or record buckets, once a tool needs
  `HeadBucket` to say yes or no.
- **Case in content types.** Kept as given; a reader that compares must fold case. Whether the
  interface should fold `type/subtype` on the way in.
