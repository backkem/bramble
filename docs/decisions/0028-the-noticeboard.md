# 0028. The noticeboard: the second app, and the first that writes

Status: accepted for rung O6 ("The opening-up ladder", `PLAN.md`). Builds on 0011 to 0014 (the
store, over HTTP, its two acknowledgements, listing), 0015 to 0018 (the app network, the
reconciler, the app host, Pages), 0023 ("For other rungs": a note written with `PUT` to a key the
page chooses) and 0026 (site labels, the spread, the `sites` harness). The app's rules are in
`apps/noticeboard` (its crate docs); a note's bytes, its keys and the board's JSON are in
`docs/protocol.md` ("The noticeboard").

## Context

The playground (decision 0022) shows three boxes keeping a small shared noticeboard: a visitor
adds a note, pulls a plug, cuts the two places apart, adds a note on each side and joins them
again. Pages only reads. This rung is the app that writes, and what writing showed: every note
is its own key, so two sides of a split both add and nothing is merged; the app never knows where
its copies are or how many the mesh wants, and says a note is copied only when the store has said
so.

```text
 a visitor ──PUT /notes/<id>, GET /notes──▶ any box's layer 7 router ──▶ a replica of "board"
                                                                            │ HEAD, PUT, list, GET
                                                                            ▼
                                                          its own box's store interface (0013)
   bucket board:   notes/<id>    a note's bytes (below), the key the visitor chose
                   copied/<id>   an empty object: the store has said safe for this note
```

## Decisions

### The app serves its own page and takes the writes

`bramble-app-noticeboard` in `apps/noticeboard/`, config `app.bramble-app-noticeboard.*`, built
and composed like Pages (`compositions/bramble-app-noticeboard.wac`, world
`bramble:node/app-noticeboard`, image `board:1` in the scenarios). It answers `GET /` with a
small page built into it, `GET /notes` with the board as JSON and `PUT /notes/<id>` with a note.
*Not chosen*: Pages serving the page and the noticeboard only the writes. Two apps for one board,
two Deployments to apply, and the page would still need the app's JSON; the page is 3 KB.

### Each note is an object under its own key, chosen by the visitor

A note is stored under `notes/<id>` in the bucket (`board` by default), the id 8 to 64 of `a-z
0-9 -` (a lower-case UUID or 32 hex digits, which the page makes). Sending the same note again
names the same key: the app asks a `HEAD` first, and a note already there with the same text is
answered `200` with what is stored; another text under that id is `409`. So a write whose answer
was lost (0023: the front moved) is safe to send again, and the layer 7 router may hand a `PUT`
answered `503` to another replica (0018). *Not chosen*: `POST /notes` with an id of the app's
(a resend makes a second note); a key of the time and site (a resend lands on another key; two
replicas' clocks could clash).

### A note's bytes

```text
 note = version (u8, 1) · at (u64 BE, ms since the Unix epoch) · site length (u8, 0 to 63) · site
        · text length (u16 BE, 1 to 500) · text (UTF-8)
```

Canonical: one encoding per note; another version, a short or long length, trailing bytes, a
site that is not a site label (0026), a text that is empty, over 500 bytes, not UTF-8, holds a
control character other than the line feed, or starts or ends with white space, are refused. The
app trims what a visitor sends and takes `\r\n` and `\r` as line feeds before the rules apply.
Content type `application/vnd.bramble.note`. Golden vectors and laws in `note.rs` (round trip;
any bytes decode to a note that encodes to exactly them, or to nothing; a changed or cut byte is
never the same note), natively and inside wasmtime.

**Where and when** are the box's: `site` is the label the replica's box states, told to the
replica by its app host as a new fact, `app.bramble.site` (absent if the box states none);
`at` is the replica's wall clock (in the simulator, wasmnet's virtual wall clock from
2026-01-01). *Not chosen*: the page's clock (a browser's clock is the visitor's to set wrong);
the id in the bytes (it is the key).

### The board is a listing of the bucket

`GET /notes` lists the bucket (`ListObjectsV2`, one page of 1,000 keys), then `GET`s every note,
eight at a time, and answers:

```json
{"board":1,"site":"cabin","notes":[{"id":"…","text":"Milk\nbread","site":"home","at":1767225610123,"copied":true}],
 "unavailable":0,"unread":0,"invalid":0,"more":false}
```

Notes in order of `at`, then id; at most 400 (`more` says when the bucket held more). The list
comes from the box's own index, so it is that box's view: on the small side of a split it is that
side's board, which is what the page wants to show. A note the index names but no box this one
reaches can give (`503`, `x-bramble-unavailable`) is **not shown** and is counted in
`unavailable`; one the store did not give in time in `unread`; an object that is not a note in
`invalid`. The listing needed nothing new from the store interface.

*Not chosen*: a cache of notes by hash (as Pages has): a cached note would be shown when the mesh
cannot give it; and caching only safe notes would hide the moment both copies are lost. Every
view reads every note (measured below). *Not chosen*: an index object listing the notes: it is
read, changed and written back, which two sides of a split cannot both do (PLAN, "the general
app").

### Copied is the store's word: a mark, written only after `safe`

A write asks the store to wait for `safe` (`x-bramble-wait: safe`, 3 s). Answered `safe`, the
app writes an empty object under `copied/<id>`, the note's **mark**, and tells the visitor
`201` with `x-bramble-ack: safe` and `"copied":true`. Answered `stored` (`202`), it tells the
visitor `201` with `x-bramble-ack: stored` and `"copied":false`, and **follows** the note: it
writes the same bytes to the same key again, waiting up to 30 s for `safe`, and again, until the
store says `safe`, then writes the mark. The board shows `copied` exactly when the mark is
listed. So `"copied":false` means "the store has not yet said `safe` for this note", which is the
playground's "saved here, not yet copied to a second box"; the app never decides it otherwise.

- *Why writing again.* Once a write's wait is over the store interface has no way to wait for
  `safe` on an object already written. Writing the same bytes again is a put like any other: a
  new version of the key's index entry, no object bytes moved (0014), and the putting box's
  store reports `Safe` when `copies` boxes confirm. It costs one index write per round (30 s)
  while a note cannot become safe (a site alone).
- *Why a mark and not a count asked at read time.* A count of copies asked of the store at read
  time would need a new message on the store channel, and a box on one side of a cut can count
  only the copies on its side: a note copied before the cut would be shown "not yet copied"
  during it. The mark is in the shared map, so it crosses the cut with the note. All marks are
  one object (the empty bytes) on disk.
- *A note whose writer is gone.* A view that finds a note without its mark written more than
  60 s ago follows it too (at most 16 notes at once per replica), so a note still gets its mark
  when the replica that took it stopped (the scenario below: the box lost power).

*Not chosen*: answering the visitor only once safe (the cabin alone never is); a `copies` query
in the store (above; it is the store's job if the platform wants it, decision 0011 "What
stronger guarantees would need"); the replica remembering `safe` in memory (another replica, or
the next one, would not know).

### No authentication

The store interface has none (0013), so neither has the board: anyone who reaches a box's layer
7 router can add a note, and anything that reaches a box's store interface can write the bucket,
marks included. The app is in no default composition: it is built and declared as an image only
by the scenarios and, later, the playground. Its crate docs say so.

### Bounds

As Pages', with a body: visitor connections 64; a head 8 KiB and 32 fields; a body 2 KiB
(`413` past it), framed by `Content-Length` only; a head 10 s, a body 10 s, an idle connection
15 s; a store exchange 5 s (500 ms to connect); a write's wait 3 s, under the layer 7 router's
10 s; eight store `GET`s at once per view; 400 notes; a store answer 1 MiB and a head. A replica
follows at most 16 notes, each holding its bytes (at most 575).

### Smaller changes in this rung

- **A node never dials itself** (the owner's decision 7, its own commit): the node reads the
  addresses its device config gives its interfaces and leaves a configured peer at one of them,
  at `listen`'s address or at its system address out (`peer-left-out`), and never adds a target
  there later. The page's own fix (0027, finding 3) stays.
- **The app host tells a replica its box's site label**, `app.bramble.site` (its own commit).
- **The client device reports a body**: `get … body=head` (4,096 bytes) or `body=<n>` (up to
  65,536), as the last field of its answer line (0027, finding 1). The scenarios read the board
  with it.
- **The `sites` harness** declares `board:1` on every box and can pull a box's plug
  (`Sites::power`: its node and its replicas stop, its router's LAN cable goes down; its disks
  keep what they hold) and put it back.

0027's second finding (a box reports only a count of its objects at boot) is not done here.

## Scenarios on wasmnet

`scenarios/tests/noticeboard.rs`: three boxes, boxes 0 and 1 at home and box 2 at the cabin, as
in the playground, on the `sites` harness (Internet cables of 10 ms); the app applied through
box 0 at 9 s, two replicas. A client at each site visits the board through its own site's box
(home through box 0, the cabin through box 2). RNG seeds 1 and 2, each run twice with identical
journals, captures and disks. Placement put the replicas on boxes 0 and 2 at both seeds.

| Scenario | What it shows (seeds 1 and 2 alike, except where shown) |
|---|---|
| *a board at two sites through a cut* (`noticeboard-cut`; the cabin cut off from 20 s to 100 s) | 1. At 12 s both sites read the same, empty board. 2. Note A added at home at 13 s: `201`, `safe`, 224 ms; at 14 s both sites show A, `copied`, the same notes (home's board says `"site":"home"`, the cabin's `"cabin"`). 3. At 40 s the cabin adds B through its own replica: `201`, `stored`, 3,028 ms (the 3 s wait); home adds C: `201` (here `safe` in 48 ms: C's home copy went to box 1, so both copies were at home). At 45 s home shows {A, C}, the cabin {A, B}; B is `"copied":false`, `"site":"cabin"`, and still so at 95 s. 4. After the heal every box's store lists exactly `notes/A`, `notes/B`, `notes/C`, each with one `ETag` on all three boxes; at 129 s both sites show the same three notes, all copied. B was safe 522 ms after the heal (seed 2: 504 ms) and marked 10 ms later, by the cabin's replica's follow |
| *the plug pulled before a note is safe* (`noticeboard-plug`; the cabin cut off from 20 s to 150 s; box 0 off from 45 s to 100 s) | At 40 s home adds six notes through box 1's router; all go to box 0's replica and store. Three are `safe` at once (their home copy went to box 1), three only `stored` (their home copy is box 0's own, and the cabin is away). Box 0 loses power at 45 s. At 80 s the board through box 1 (its stand-in replica) shows exactly the three safe notes and counts 3 `unavailable`; box 1's store answers the other three `503 ObjectUnavailable`. Box 0 is back at 100 s: at 125 s the board shows all six (three copied); at 175 s, the cabin back, both sites show all six, copied |

**What happens to a note whose box loses power before it is safe**, plainly: its bytes are on
that box's disk and nowhere else. The other boxes may already have its index entry (here they
did), so they know the note exists and cannot give it: the board leaves it out and says how many
notes it cannot read. When the box comes back with its disk, the note comes back; it is then
copied like any note (a view finds it unmarked and follows it). If the box's disk is lost, the
note is lost for good, and its index entry stays, counted `unavailable` on every board, until
someone deletes the key through a store interface (the app deletes nothing).

## Measures

`measure_noticeboard` (`cargo test -p bramble-scenarios --test noticeboard -- --ignored
--nocapture`): the three boxes, no cut, three notes added at 20 s; each window is the
difference of two runs of the same script ending at its two ends. Seeds 1 and 2 gave the same
times and the same counts on the replicas.

| What | Measured |
|---|---|
| a view of three notes through box 0's router, answered by the cabin's replica (across sites) / by box 0's | 116 / 34 ms on the visitor's clock |
| the replica's part of one view | 4.49 M fuel, 88 frames on its link (one listing, three note `GET`s) |
| a note added `safe`, answered by the cabin's replica | 220 ms, `201 safe`; the replica 3.87 M fuel, 72 frames |
| a note added where it cannot be safe (the cabin alone, above) | 3,028 ms: the 3 s wait, then `stored` |
| a replica at rest, 60 to 70 s (more than 15 s after its last request) | 0 polls, 0 fuel, 0 frames |
| a replica in the 10 to 20 s after its last requests (30 to 40 s) | 8 to 12 polls, 0.17 to 0.29 M fuel, 0 frames |
| what the app adds to the map | its Deployment and an endpoint per replica, as Pages (0017); then per note two index entries, the note's and its mark's: 812 bytes of key and value for four notes (a mark's entry 100 bytes) |
| `bramble-app-noticeboard.wasm` / composed with the netstack | 377,375 / 1,669,641 bytes |

- *A view reads every note.* Its cost grows with the board: one listing and a store `GET` per
  note (eight at once), each on its own TCP connection, each a fetch from another box when the
  replica's box holds no copy. For a household's board of tens of notes that is tens of
  milliseconds; a page of 400 notes would be 50 rounds of eight. Inferred from the counts above.
- *The polls after a request* come without frames, about 15 s after the last requests (inferred:
  the timers of the replica's waits, which wasmnet keeps until they expire; a connection's idle
  wait is 15 s). From then on a replica at rest costs nothing, as Pages does.
- *A follow at a site alone* writes the note's index entry again every 30 s and moves no bytes.

## What the page needs to show a board (O7, O8)

- **Apply**: a Deployment of `board:1` (the image `bramble-app-noticeboard
  app.bramble-app-noticeboard.listen=[::]:{port} app.bramble-app-noticeboard.instance={replica}`,
  `script::bramble_app_noticeboard_images`), two replicas, `containerPort` 8080; every box
  declares the image and has `bramble-app-noticeboard` → `node-bramble-app-noticeboard.wasm` in
  its catalog. `xtask web` does not stage the component yet (`WEB_COMPONENTS`); that is the
  page's change to make.
- **Read**: the visitor's client device asks `get <id> <box>:80 /notes host=board body=65536`;
  the answer line ends with `body=` and the JSON above (`\xNN` escapes for bytes outside
  printable ASCII). `instance=a<i>-…` names the box whose replica answered.
- **Add**: `put <id> <box>:80 /notes/<note id> body=<text> type=text/plain host=board`; the
  answer line has `status=201` and `ack=safe` or `ack=stored`; sending it again with the same
  note id is safe.
- **Each note**: `text`, `site` ("Home", "Cabin" are the page's words for `home`, `cabin`), `at`
  (ms since the Unix epoch, the boxes' virtual clock), `copied` (false: "saved here, not yet
  copied to a second box"). "Added while the places were apart" is the page's to say, from when
  it cut the places apart and `at`; the note does not know.
- **Replica events** (its journal): `noticeboard-listening`, one `noticeboard-request` per
  request (`method`, `path`, `status`, `ack`, `store=list:200,get:200,…`, `elapsed-us`), and
  `noticeboard-follow` / `noticeboard-followed id=… end=marked|found|gone|refused` for each note
  followed. A box's node prints `stored` and `safe` for each write, keyed `board/notes/<id>`.

## Findings

- **The store interface cannot wait for `safe` on an object already written.** The app writes
  the same bytes again to wait once more; an interface that waits on `HEAD` (or reports the
  copies a box can confirm) would save the index writes. Parked.
- **A view is one store exchange per note** (above). Fine at a household's scale; a listing that
  carried each object's bytes for small objects, or a conditional `GET` from the index (0018,
  item 4), would make it one.
- **Deleting a note is not offered.** The playground does not ask for it; a `DELETE` would also
  need the mark deleted, and a note deleted on one side of a split while the other side follows
  it comes back (a follow writes it again). Left for when a page asks.
- **Writes are open** (above). Per-app credentials (0018, "What the next apps need", item 2) are
  the next ladder's.

## Departures from the brief

- The site fact is told by the app host (`app.bramble.site`), a small change to the node beyond
  the peers guard.
- The `sites` harness gained `power` (pulling a box's plug), which the brief did not name.
- Every note is read on every view (no cache), so that the board never shows a note the mesh
  cannot give.
