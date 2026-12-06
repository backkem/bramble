# 0053. `brambled`: a host that maps names to files, a format the component owns

Status: accepted (2026-12-05), rung R2 ("`brambled` on one machine", `PLAN.md`). Builds on 0020
(disks), 0021 (links), 0011 and 0012 (the store's objects) and 0051 (the native host, its host
surface, its findings). The owner chose the files' shape (question 1) and asked one thing of it
(copy on write, below); questions 2, 3 and 4 are built as recommended and were confirmed by the
owner the same day, each cheap to change; question 5 landed in wasmnet. Its words are the
glossary's: **native host**, **edge**, **state file**, **set aside**.

## Context

0051 ran the node in a native process and listed what the host provides. R2 makes it a daemon,
`crates/brambled`, and settles what 0051 left: the node's files, its random bytes, its config, its
peers, its clock and `ctl`. What the owner asked of R2 (2026-12-05): files that are opaque and simple to move, and easy to
recover if something goes wrong; a host that barely interprets them, since their meaning is the
host components'; and a host that is as small and transparent a wrapper as possible, since it is
the part written again for each operating system, phone and browser.

On the files' shape the owner took C and asked whether names by hash mean copy on write. Yes:
objects were already whole, named by SHA-256, replaced and never edited (0011, 0012), and the
state's files are written once too. What that costs is section 1.4.

## The answer in brief

- **The host maps names to files; `bramble-disk` owns the format.** A disk is a directory, a name
  is a file name the component chose, a value is the file's bytes, written whole. The host reads
  no byte of them and never changes two files together.
- **Objects: a file each, named by its hash. State: every write a new file**, merged into runs
  and snapshots by the component, every file ending with its SHA-256; nothing is changed in
  place.
- **Recovery is one rule a person can follow**, and what does not hold is set aside, kept and
  said; when nothing holds the node refuses to start rather than become a new node.
- **The same component runs in every scenario**, over wasmnet's disks with their faults; the
  node's scenarios' journals and captures are byte-identical to before the format changed.
- **Copy on write costs about 1 to 2 KB of disk writes per one-entry state write** at 1,000 to
  100,000 entries (about 220 bytes of it the write's own log), whatever the state's size; the disk
  holds 1.6 to 3.5 times the state, in at most about 140 files.
- **Random bytes from the system** (`HostBuilder::system_random`, wasmnet `cdca59e`), for every
  box. Several boxes claim and join, a stranger is refused, a killed box is seen `down` in 14 s,
  boxes come back from their files and move by copying a stopped box's directory; `ctl` is a
  loopback port with a token file beside the box's directory.

## 1. Files

### 1.1 The seam

```text
node ──bramble:node/state, objects──▶ bramble-disk ──a disk used as files──▶ simulator: wasmnet's disks
                                       (component;                            brambled:  a directory
                                        the format)                           a page:    wasmnet-disk-page
```

`bramble-disk` asks a disk for files and nothing more, through the interfaces wasmnet's disks
already serve; `brambled` serves the same calls from a directory (`crates/brambled/src/files.rs`):

| `bramble-disk` asks | `brambled` does |
|---|---|
| `store.open("state" or "objects")` | the directory `<box dir>/<name>`, made if missing |
| `bucket.get(name)` | the file's bytes, or none |
| `ordered.write` of **one** `set` | the file written whole: to `~<name>` beside it, flushed, renamed over |
| `bucket.delete(name)` | the file removed (one that is not there is no error) |
| `ordered.scan("", after, limit)` | the names after `after`, in order, with their sizes |
| `ordered.get-range(name, offset, len)` | up to `len` bytes of the file from `offset` |

A name is a file name already, on every system, so that a box's directory moves between them: 1
to 128 bytes of `a`-`z`, `0`-`9`, `.` and `-`, not starting with `.` or `-`, not ending with `.`
(Windows drops it, making two names one file), and not one of Windows' device names (`con`,
`prn`, `aux`, `nul`, `com0` to `com9`, `lpt0` to `lpt9`), alone or before a `.`. The host refuses
any other and refuses a write of more than one change. Nothing else.

**Durable on return.** A write returns after the temporary file's bytes are flushed and the
rename is done. On Unix the directory is flushed too, after the rename and after a disk's
directory is first made: without it the new name may not survive a power loss, and the node has
by then answered the write. On Windows a directory cannot be flushed so: `std::fs::rename` is, by
its documentation, `SetFileInformationByHandle` (a rename that replaces; `MoveFileExW` with
`MOVEFILE_REPLACE_EXISTING` where that is not available), and neither asks to write through, so
the rename is all or nothing in NTFS's journal but not known to be on the disk when it returns. A
removal is not flushed: a file that comes back after a power loss is one the store had finished
with (a log merged into a run, an older generation, a file set aside, an object no longer named),
which the rule passes over or sets aside again, and the store's grace removes. **A power loss on
a real disk was not tried**, on either system.

### 1.2 The files

`components/bramble-disk/src/format.rs` and `store.rs`.

- **Objects** (`objects/`): one file each, named by the 64 hexadecimal digits of the object's
  SHA-256. A file is good when the SHA-256 of its bytes is its name; a box whose copies rotted
  already reads every object correctly from the boxes that hold one (0012).
- **State** (`state/`): the records in memory, answering `get` and `scan`, and on the disk as
  files each written once under a new name:

| File | Holds | Written |
|---|---|---|
| `log-<seq>` | one committed `state.write`: its changes, in order | at each write; the write is durable when it is |
| `run-<first>-<last>` | for each key, its last change in writes `first` to `last` | when the logs since the last run reach 64 files or 1 MiB; and two runs merged into one while the newer is at least half the older |
| `snap-<seq>.<part>` | every entry as of write `seq`, in parts of at most 4 MiB, keys in order | when the runs and logs since the last snapshot hold as many bytes as that snapshot |
| `snap-<seq>` | the snapshot's manifest: its parts' sizes and SHA-256s | after its parts: the snapshot's commit |

  `<seq>`, `<first>` and `<last>` are 16 hexadecimal digits, `<part>` four. Every file is
  `magic | version 1 | body | SHA-256 of what comes before`, integers little-endian at fixed width,
  one canonical encoding (decoding refuses keys out of order, lengths past the store's limits,
  trailing bytes). After a snapshot the one before it stays, with the runs and logs after it (two
  generations); everything older is removed.

A box's directory after a claim, two objects kept and 70 writes, one run and one snapshot among
them (`cargo test -p brambled --test damage -- --nocapture`, names and sizes in bytes):

```text
state/log-0000000000000041  136
state/log-0000000000000042  136
state/log-0000000000000043  136
state/log-0000000000000044  136
state/log-0000000000000045  136
state/log-0000000000000046  136
state/log-0000000000000047  136
state/log-0000000000000048  136
state/log-0000000000000049  136
state/log-000000000000004a  136
state/log-000000000000004b  136
state/run-0000000000000001-0000000000000040  5833
state/snap-0000000000000040  89
state/snap-0000000000000040.0000  5766
objects/3eabca4f16a73df661aed0711b68ac4fb9e7c5ec9dc18b0bdfb7957740e0fe25  2000
objects/f8ca381bd1f0e213497d1aeb8ad5ec0365d3ea8163dec18919af8bec44d74e6b  70000
```

Since "Found after publishing" (below), the logs of writes 1 to 0x40, which the run merged, stay
as well until write 0x440 (in `damage`'s run of 2026-12-06: 74 logs beside the run and the
snapshot, after 74 entries).

### 1.3 The rule

**The newest snapshot whose manifest and parts are all there and whose hashes hold; then, from
the write after it, the longest run or the log that starts at the next write, as long as one is
whole; up to the first write for which none is.**

- Every file that is damaged, or that holds writes past that point, is **set aside**: copied to
  `lost-<name>` and then removed, kept for a person and never read again. A snapshot that does not
  hold goes aside whole (its manifest and every part). The node's first line says what was found:
  `disk-recovered disk=state snapshot=<seq or none> applied=<seq> files=<n> damaged=<name:why,...>
  lost=<names>` (the numbers as in the names; `why` is `hash`, `short` or `form`). Nothing is
  said when nothing was wrong.
- **When nothing holds**, that is when the state directory has state files but no snapshot holds
  and no write from the first is whole, the store refuses: every state call fails with what it
  found, the line `disk-refused disk=state reason=...` comes first, and the node does not boot
  (`error reason=...`). An empty state would be a new node with a new key; to start one, a person
  moves the files away (question 2).
- Damage in a file the rule does not need (a run the newest snapshot already holds) is not
  looked at and goes at the next snapshot; nothing is said and nothing is lost.

### 1.4 The cost of copy on write

Every state file is written once, so the bytes the disk is given for a write are its log, its
share of the runs and merges, and its share of the snapshots. The rule that bounds them: a
snapshot is written only when the runs and logs since the last one hold as many bytes as it does,
so each snapshot byte is paid for by at least one byte of runs and logs; runs merge only while the
newer is at least half the older, so a byte is rewritten about log2 of the runs' bytes over the
smallest run's times. A write's cost is a few times its own size, not a share of the state's.

Measured with `cargo test --release -p bramble-disk --lib -- --ignored --nocapture measure` (in
memory, on the machine of 0051): a state of `n` index entries of 160 bytes (a 40-byte key, a
120-byte value), then one-entry writes at random keys. The log of one such write is 218 bytes.

| Entries in the state | 1,000 | 100,000 | 1,000,000 |
|---|---|---|---|
| Bytes of state (keys and values) | 160 KB | 16 MB | 160 MB |
| Bytes written per one-entry write | 965 (measured: 20,000 writes, 16 snapshots) | 2,170 (measured: 100,000 writes, 1 snapshot) | 1,332 without a snapshot in 2,000 writes (measured); about 2,200 with its snapshots (reckoned: a snapshot after about a million such writes) |
| Files in `state/` | 57 at the end, at most 136 | 114, at most 130 | 60, at most 107 |
| Bytes on disk against bytes of state | 3.47 | 2.94 | 1.61 (measured, before the first snapshot after the fill) |
| Time to open (read, check, decode) | under 1 ms | 93 ms | 736 ms |

The times to open are native and in memory; inside the component, on files, reckoned two to four
times as long (wasm's speed, the reads): about 0.2 to 0.4 s at 100,000 entries and 2 to 3 s at a
million. The state is held in the component's memory as well as in the node's own replica: at a
million entries about 160 MB of keys and values twice over, with overhead. With the owner's
caps today (a state disk of 256 MiB in the scenarios) a million entries is near the top.

### 1.5 Written once, and what is written twice

Nothing is changed in place: every file is written whole under its name and only ever replaced
whole or removed. A name is written a second time in two cases only:

- **An object kept again**: `objects.keep` of a hash the disk holds writes the same name again,
  with the same bytes, or with the right bytes over rotted ones. Whole, by the host's rename.
- **A state file whose name was set aside**: after recovery the store goes on from the write it
  applied, so the next `log-<seq>` can take the name of a log now kept as `lost-log-<seq>`; the
  same for a run or a snapshot past the point recovered to. If `lost-<name>` is taken, the copy is
  `lost-<name>.1`, `.2`, ...

**Setting aside without a rename.** The seam has no rename: a file is set aside by writing its
bytes under `lost-<name>`, then removing it. A stop between the two leaves both; the next open
finds the file again past the point it recovers to, finds `lost-<name>` holding the same bytes,
and only removes the file. Nothing is lost and nothing is duplicated.

**Could the host's part shrink?** Every file is checked by its hash, so a file cut off by a stop
inside the host's write would be caught by the rule. The host still writes through a temporary
file and a rename (8 lines), so that its own stops never show as damage and the rule only meets
what comes from outside (a disk's fault, a copy). What does shrink is everything else: no name
encoding, no write of several changes, no listing with values.

### 1.6 Moving a box

**A stopped box's directory, copied, is the box** (`moved`): no path, host name or device name
inside its files; the two directories `state` and `objects` are all of it. Only a stopped box's
copy is promised whole.

**A copy taken while the box runs** (`running_copy`): the directory copied file by file while 200
writes go on, then started elsewhere with the original stopped, is the same node, a member, with a
state the box had: by the rule, the writes up to the first one the copy lacks. As published this
did not hold for every order a copy tool lists the files in: a copy could be refused. Since
"Found after publishing" (below) it holds while the box commits fewer than 1,024 writes during the
copy, and the state is no older than the box's newest snapshot when the copy listed the
directory. That point can lie
**before the copy began**: logs merged into a run after the copy listed the directory are in
neither (three runs: the box had 311 entries, the copy started with 89 to 91, of the 100 there
before the copy began), and nothing says what is missing, because the rule cannot know of writes
whose files it never saw. Objects copied may lack ones kept during the copy; the store fetches
what the index names from the boxes that hold it (inferred from 0012, not checked here). Stop
the box, then copy.

### 1.7 Space

Beyond the live bytes the disk keeps: the snapshot before the newest, with the runs and logs
after it (so a damaged newest snapshot falls back; up to about twice the state); the logs and runs
since the newest snapshot (up to as many bytes as the snapshot); objects no index entry names any
more, for their grace period (30 s, 0011); and `lost-*` files, which nothing removes: the owner
removes them by hand once read. The measured totals are in 1.4 (1.6 to 3.5 times the state).
Since "Found after publishing", older snapshots (and the first write's logs and runs) stay 1,024
writes after they stop being what the state opens from, for a copy of a running box; that costs
nothing where snapshots are further apart, and is measured there where they are not.
A temporary file (`~<name>`) that a stop left between its write and its rename is no file of the
disk (not a valid name, never listed) and is removed by the host when the disk's directory is
next opened (`opening_a_disk_removes_what_a_stop_left`).

### 1.8 What the simulator runs

Every scenario runs the same `bramble-disk` over wasmnet's disks: a crash inside a write, a power
loss, flipped bytes and a lost disk now meet the format. `scenarios/src/disk.rs` makes a box's
first image (`store::initial`: one log) and reads a disk back (`store::recover`: the rule) through
the component's own library. Every scenario passes. Against the same scenarios with the format
before (commit `481be12`, the same wasmnet pin), all 2,278 files they write compared by SHA-256:
every capture is byte-identical, and 79 journals in 40 scenarios differ. In the two compared line
by line (`pull-the-plug`, `apps-scale`) only wasmnet's own disk records differ: `disk-created`
(a box's first image is now one log file: other bytes, another digest) and `disk-lost` (the
records and bytes the disk held when it was lost; an object's name is now 64 characters). The
other 77 are inferred to differ the same way, not compared line by line (the old set is gone);
every frame is the same. `--test node`'s journals and captures are byte-identical.

The page, which runs the same composed node over `wasmnet-disk-page`, builds and passes its
headless checks on this format (the orchestrator's run, Node.js 24.22.3 and Chrome:
`cargo run -p xtask -- web`, `npm ci`, `npm run build`, `npm test`, 134 passes).

### Not chosen

**A** (two logs: fewest files, but append is not in the seam the simulator serves, and objects in
a log make deletion a compaction). **B** (a file per key: every state write rewrites the state).
**D** (one file of pages: a database engine in a component and a block device wasmnet lacks).
**Persisting wasmnet's own disk engine** from the host (its format read by every host). **Logs
kept until the next snapshot** (a running copy would hold more, but the files would grow with the
state between snapshots). **Levelled merging** (more files and more code than halving runs for the
same bound at these sizes).

## 2. Random bytes

The node's key and karyon's nonces come from `wasi:random`, which wasmnet served from a seeded
stream (0051, finding 1). Asked of wasmnet (ask 54) and landed at `cdca59e` (2026-12-05):
`HostBuilder::system_random(true)` leaves a store's `wasi:random` (`random`, `insecure` and
`insecure-seed`, p2 and p3) to wasmtime-wasi's own context, seeded from the operating system; off
by default, so a replayed run is unchanged. `brambled` turns it on for every box. Moving the tree's
pin from `5f75b11` to `cdca59e` left `--test node`'s journals and captures byte-identical; three
components' bytes changed (`bramble-fabric`, `bramble-front`, `bramble-terminal` and the nodes
composed of them), because their wasmnet dependencies' identity, which names the revision,
enters their symbols and panic locations. No hash of them is pinned in the tree.

## 3. The box's config and address plan

What only the host can know stays the host's: the box's directory, the components' directory,
the tunnel's address and its peers, `ctl`'s address. What is the node's (its config keys) and the
virtual LAN's plan (each box's MAC and IPv4 address on the tunnel, `10.0.0.<N>` for `--box N`)
are set by `brambled` in R2, about 15 lines, as the scenarios set them.

The clean answer is a controller component that makes the node and wires it through
`wasmnet:infra`, as `bramble-fabric` already makes a box's router and replicas: the host would
make that controller and its edge ports only. It touches `bramble-fabric`, the composition and
the way the scenarios build a box: **a rung of its own**, after R3 (which needs addresses for
boxes that find each other). Until then two boxes on one tunnel must not share a number; the
owner gives it (`--box N`, question 4).

## 4. Peers

Static `--peer` for R2; R3 finds hosts on the LAN. The tunnel binds the loopback address only
(`brambled` refuses another). Before it may bind a LAN address:

- **It is not authenticated.** Anyone who reaches the port can put frames on the box's switch:
  reach the store interface (which has no authentication before R6), take a MAC, flood. The links
  between nodes prove ids (0021) but are not encrypted until R5. The tunnel needs its own key: a
  frame sealed with a key the mesh's members share (R5's work, or a pair key from the node ids).
- **Its MTU**: a full frame in a datagram is 1,542 bytes of IPv4 packet; the box's links take an
  MTU of 1,458 on a LAN of 1,500 (0051).

## 5. The clock

`brambled` gives the node virtual time paced to the host's monotonic clock, and as wall time the
host's system clock read once at start plus the time since (`SimConfig::wall_epoch`). A change of
the system clock after start is not seen until the next start. For R6's window (a signed request
taken only when dated within 15 minutes of the box's clock) that is right whenever the system's
clock was right at start.

A box without a battery clock or network time starts at whatever its system says (often a fixed
date): its own requests would be refused by the others and theirs by it. What could carry it, none
built here: the node keeping the last time it saw in its state and never starting earlier; the
node taking the median of its members' clocks while its own is not trusted (protocol work, R6 or
later); and on a real box the system's network time, which is the operating system's business.

## 6. `ctl`

The owner's console is the process's stdin and stdout, and any `ctl` client: a line in is a line
for the node; the node's lines come out as they are; `host stats` and `host quit` speak to the
host. The words stay the node's: the host routes lines, it never parses them (D14).

Built as recommended (question 3), in `crates/brambled/src/ctl.rs` (180 lines):

- At start the host listens on a loopback port (`--ctl`, any port by default; any other address
  is refused) and writes `<dir>.ctl` **beside** the box's directory, not in it: `brambled-ctl 1`,
  the address, and a token of 128 bits. The file is the run's, not the node's: written afresh at
  every start, removed at a clean stop, never copied with the box. On Unix it is created with
  mode `0600`; on Windows it takes the directory's access rules (the user's own, by default).
- A client sends the token as its first line within 5 s, or is told `host ctl refused` and
  closed. Then each of its lines goes to the node; it gets every console line from then on, and
  is dropped if it falls 4,096 lines behind. A client whose input ends gets the console's lines
  for one more second (the answers to its last lines).
- `brambled ctl <dir>` is the client: it reads the file, connects, sends the token, and pipes
  stdin and stdout. `brambled --daemon` reads no stdin: `ctl` is its only console.
- The token comes from the standard library's hash keys, which it draws from the operating
  system's generator; a dependency for this was not worth its weight.

Not chosen: a Unix socket or a named pipe (two mechanisms, and a named pipe's default access lets
other users read on Windows); stdin only (no second console, nothing for a service manager); the
token inside the box's directory (it would travel with a copy of the node).

## 7. The host surface, against 0051's nine items

In lines of Rust without comments, blank lines and tests (`crates/brambled/src`, 947 in all).

| # | Item | What `brambled` does | Lines |
|---|---|---|---|
| 1 | A clock | runs the network to now; a sleeping thread per timer; the wall epoch | about 70 |
| 2 | Random bytes | `system_random`; a 64-bit seed for the network's own streams | 4 |
| 3 | The real network | the tunnel's socket and thread, the edge ports and the transmit hook | about 95 |
| 4 | Bytes kept in files | name to file (`files.rs`): the six file operations 64; wasmnet's disk interfaces in its value shapes, and the wiring, about 220 | 287 |
| 5 | The components | loads the switch and the node; the disk adapter | 20 |
| 6 | The box | the switch, the node's config and address, its links | about 45 |
| 7 | Records bounded | the five records | 11 |
| 8 | The owner's console and the process | the command line, stdin, `--daemon`, `ctl` (port, token file, clients, the client side), quit | about 290, of which `ctl` 180 |
| 9 | Measures | `host stats` | about 25 |

Nothing in the host reads a byte of a frame or of a file, or a word of a line it routes. Item 4's
real work is 64 lines; the rest is serving wasmnet's interfaces value by value, which every host
would write again: an ask of wasmnet (a disk backend that a host gives the six file operations,
the value shapes served by wasmnet's own adapter), added to ask 61 in `docs/wasmnet-needs.md`.

## 8. The checks

`cargo test -p brambled` (needs `target/components/`, like the scenarios) reads only the boxes'
lines, except `damage`, which damages files on purpose; and `cargo test -p bramble-disk` holds the
format's laws.

| Check | What it shows | Time |
|---|---|---|
| `restart` | one box founds a mesh, is stopped, and starts again from its directory as the same node (`booted ... stored=yes`), still a member | 2 s |
| `mesh` | four boxes, each tunnelled to the other three; three claim and join; the fourth, with a token already used, is refused (`join-refused reason=token-used`) and is no member; one killed is seen `down` by the others 14.0 s after (gossip's 15 s; the check allows 20 s); the others serve meanwhile; it comes back from its files and reads what was written while it was down | 20 s |
| `moved` | a stopped box's directory copied elsewhere and started at the box's address is the same node and a member; the original started too (below) | 25 s |
| `running_copy` | the directory copied file by file while 200 writes go on; the copy is the same node, a member, with a state the box had (1.6); since "Found after publishing", in the worst listing order known (manifests last) and while more writes go on | 4 s |
| `damage` | on copies of a stopped box's directory: the newest log cut in half (set aside, said, the writes before it stand); the snapshot's part cut to nothing and a byte flipped in it (set aside, the run and logs carry the state, nothing lost); a byte flipped in a run the snapshot holds (nothing said, nothing lost); a half copy and nothing that holds (refused: `disk-refused`, the node's `error`, no new node) | 7 s |
| `ctl` | a `--daemon` box spoken to through `brambled ctl`, a wrong token refused, `host quit` through `ctl` | 1 s |
| `bramble-disk` laws | the files hold what was written; any prefix of the calls to the disk recovers the last committed write; one file removed, cut short, flipped or emptied recovers the state of the write the store says it applied, or refuses; the files stay few; since "Found after publishing", a copy taken while the store writes opens | under 1 s |

### The same node twice

When the original of a moved box is started too (in `moved`, as a fourth box with box 2's
directory, at another address), observed over 20 s in two runs: the mesh keeps the session it
already has with that node (the copy's); every new session from the second instance is closed at
once, which karyon's rule for two sessions of one peer does, without a line on the boxes that
close it. The second instance links and is closed about 20 times a second (402 `link-up` and 402
`link-down` in 20 s), never sees a member `up`, and the copy and the other boxes are not
disturbed. Which instance the mesh keeps depends on which one it reached first.

Inferred: nothing in the node notices that its key runs twice, and nothing tells the owner. A
moved box's original must not be started again; a line from the node (a session refused because
its peer already has one, many times) would say so. Not built: a finding for the node.

## The owner's questions

1. **Files**: shape C. *Answered* (2026-12-05), with the remark on copy on write (1.4, 1.5).
2. **A state that cannot be recovered**: refuse, saying what was found. *Confirmed* by the owner
   (2026-12-05); built (1.3).
3. **`ctl`**: a loopback port with a token file beside the box's directory. *Confirmed* by the
   owner (2026-12-05); built.
4. **The address plan** given by the owner (`--box N`) until a controller component owns it, in
   a rung of its own after R3. *Confirmed* by the owner (2026-12-05); built.
5. **wasmnet's `HostBuilder::system_random`**: *landed* at `cdca59e`.

## Found after publishing (2026-12-06)

**A copy of a running box could be refused.** On the day the tree was published, the public
repository's CI (GitHub's `ubuntu-24.04` runner, 4 cores) failed `running_copy`: the copy would
not start, `disk-refused disk=state reason=the state cannot be recovered: no snapshot holds and no
write from the first is whole (6 state files, 0 damaged, among them log-…43 log-…4a log-…4d
log-…56 log-…5e snap-…40.0000)`. 1.6's promise, a state the box had, was false for that copy.

**The cause: the order of the listing, not the machine's speed.** A copy tool lists the names and
then reads the files one by one in the order the directory gave. On ext4 that order is a hash of
each name with a seed of that file system's, so each machine lists the same names in its own
order. The runner's listed snapshot 0x40's part early and its manifest late. In between, the box
wrote two more snapshots, and the store, keeping two generations, removed snapshot 0x40 (manifest
and part), the run of writes 1 to 0x40 and the logs the next run merged. The copy held a part
without its manifest, no older snapshot, and logs that do not start at the first write: nothing
holds, and the rule refuses, as it should. Two generations guard against damage, not against a copy
that outlasts two snapshots, which in a young box is about 130 writes. In the sandbox guest the
published check passed 31 of 31 runs (20 on 4 cores, 10 on 2, 1 on 24), every one identical (43
files copied while 215 writes went on, the copy starting with 102 entries): that guest's ext4
lists the manifest 30th and the part 48th of such a directory's 66 names, a harmless order.

**Reproduced without a clock** in `bramble-disk`'s tests, which model a copy as the names listed
after some call of the store's and each file read after a later one, in any order:

- the law `a_copy_taken_while_the_store_writes_opens`: on the published store it fails at once
  (minimal case: listed after write 3, `log-1` to `log-3`; only `log-2` still there when read,
  the others merged into the first run; refused);
- the regression `a_copy_that_spans_two_snapshots_opens`: the runner's case, writes 1 to 0x5e
  then reads of the part and the five logs, the store writing on to two more snapshots, then the
  rest; on the published store it is refused with the runner's line, file for file.

**The fix: what the state opens from lingers** (`Policy::linger`, 1,024 writes). What the state
would open from at a write (its newest snapshot then; before the first snapshot, every log and run
from the first write) is removed only 1,024 writes after it stopped being that, instead of at once:
an older snapshot 1,024 writes after the snapshot that followed it was written (and not before the
two-generation rule would remove it), and the logs and runs merged before the first snapshot
1,024 writes after their merge. Nothing else changes: runs and logs merged once a snapshot exists
go at once, as before. The removals wait in a list in memory; a store opened again starts with
none, and the next snapshot finds what is left by name, as before. The law, now true: **a copy
during which the store commits fewer than 1,024 writes opens, never refused, to the state of a
write no older than the newest snapshot when it listed the names (the last write then, if there
was none) and no newer than the listing.** The files' bytes and names do not change: a directory
written by either store opens in the other.

**The cost**, from the measure (`cargo test --release -p bramble-disk --lib -- --ignored
--nocapture measure`, now each case without a linger and with it, about 20 s; peak bytes on the
disk are new to it):

| State | Without the linger | With it |
|---|---|---|
| 1,000 entries, 20,000 one-entry writes (16 snapshots) | at most 136 files, 4.20 x the state | the same |
| 100,000 entries, 100,000 writes (1 snapshot) | at most 130 files, 2.94 x | the same |
| 1,000,000 entries filled by 245 writes of 4,096, then 2,000 writes | at most 107 files, 1.61 x (257 MB) | at most 127 files, 1.89 x (302 MB) |
| young: from nothing, one new entry per write, 5,000 writes (7 snapshots) | at most 119 files, 2.11 x (after its first 1,000 writes) | at most 186 files, 2.66 x |

Where snapshots are more than 1,024 writes apart (a state of small writes past about a thousand
entries) it costs nothing. Where they come closer, the disk holds besides the older snapshots of the
last 1,024 writes, and until 1,024 writes after the first snapshot the logs before it (64 files
of a young box). Bytes written per write and times to open are unchanged. A copy has more files to
read in a box's first thousand writes: `running_copy`'s copy went from 43 to 67 files.

**The check.** `running_copy` copies in the worst order known on every machine (every snapshot's
manifest after everything else) and waits until each five writes are in the map before the next
file, so that a slow machine and a fast one copy under the same writes. With the published
component it fails every time (in the sandbox guest, 10 of 10 on 4 cores, each `disk-refused`
with 5 state files, `log-…41` to `log-…45`); with the fixed one it passed 30 of 30 on 4 cores
(`taskset -c 0-3`) and 10 of 10 on 2, every run identical: 67 files copied while 535 writes went
on, the box ending with 637 entries. It starts
with the snapshot's 62 entries where the published store in the guest's order started with 102:
the order now puts the logs after that snapshot last of the files that remain, past the run that
merged them. `damage`'s "nothing holds" now also removes the first write's log, which the linger
keeps.

**Not chosen.**

- **A third generation** (keep the snapshot before the previous one): bounds a copy by snapshot
  intervals, which in a young box are 64 writes (the runner's copy spanned about 200), and before
  the first snapshot there is none to keep.
- **Every removal lagged**, merged logs and runs too: the copy would also hold the state at its
  listing, but up to 1,024 logs stay as files, and a copy of more files takes more writes.
- **Narrowing the promise** (a running box's copy may not start; stop it first): the law holds at
  a bounded cost, so the promise stays, with its bound said.
- **A lag in seconds**: a copy's length is time, but the store has no clock (its laws are
  sans-IO, and in the simulator time is wasmnet's); counted in writes, the bound is what the
  store can keep, and a box at rest writes little (inferred, not measured).
- **The first snapshot at the first write**, which would make the first logs linger as one small
  snapshot instead of 64 logs: a change to when snapshots are taken, not only to when files go.
