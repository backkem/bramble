# brambled

The native host of a Bramble box: one process per box, with wasmnet's fabric and the composed
node in it, paced by the wall clock, the node's disks kept as files, its edge a tunnel of frames
to other `brambled` processes over UDP (decisions 0051 and 0053). It holds no protocol logic: it
reads no byte of a frame or of a file, and no word of a line it routes.

## Run a box

Build the components first (`cargo run -p xtask -- build`, see `AGENTS.md`), then:

```sh
cargo run --release -p brambled -- --components target/components --dir boxes/one --box 1
```

and type to the node on stdin: `claim`, `invite`, `join <invite>`, `map`, `put <key> <value>`.

The host runs whatever is in the `--components` directory: it does not check which bytes they
are, so that directory is as trusted as the program itself.
The node's lines come back as they are; `host stats` and `host quit` speak to the host.

Several boxes on one machine find each other with nothing typed but their numbers (decision
0054): each host says hello on a multicast group on the loopback interface (`--hello`, port 7099
by default) and takes every other host that does as a peer of its tunnel, and each node says its
node id and its mesh, or that it is unclaimed, by mDNS over the tunnels:

```sh
brambled --components target/components --dir boxes/one --box 1   # type: claim, invite
brambled --components target/components --dir boxes/two --box 2   # prints lan-found ...;
                                                                   # type: join <invite>
```

A box shows every box it hears (`lan-found node=... mesh=... address=...`, `lan-gone`) and dials
only the boxes of the mesh it is joining, or members of its own mesh it has no link to; an
unclaimed box is never dialed. The hello and the tunnel stay on the loopback address (`--lan`
takes nothing else): neither is authenticated yet, and any process that can send to the group
becomes a peer and can put frames on the box's switch. Peers can still be given (`--peer
127.0.0.1:47002`, `--dial 10.0.0.2:7000`); `--hello off` turns the hello off, and `--discovery
off` the node's mDNS.

`--box N` gives the box its address on the boxes' shared virtual LAN, `10.0.0.<N>`: two boxes on
one tunnel take two numbers.

## `ctl`

A running box listens on a loopback port and writes `<dir>.ctl` beside its directory (the address
and a token; removed when it stops). `brambled ctl <dir>` speaks to it as stdin does. With
`--daemon` the box reads no stdin, and `ctl` is its console.

## Its files

A box is its directory: `state/` and `objects/`, nothing else, no path or host name inside. The
node's secret key is in `state/`, not encrypted: whoever can read the directory can be the box,
so keep it as you would a private key. Every
name in them is a file name on every system (lower-case letters, digits, `.` and `-`; never a
Windows device name such as `nul` or `com1`, never ending in `.`), so a box's directory moves
between Linux, macOS and Windows. The host refuses any other name.

A write is flushed before it returns: the file's bytes, and on Unix the directory too. On Windows
the directory cannot be flushed; the rename is atomic in NTFS's journal but not known to be on the
disk when the write returns. A power loss on a real disk has not been tried. Temporary files
(`~<name>`) a stop left behind are removed when the box starts.

- `objects/<sha-256>`: one file per object, named by its hash.
- `state/`: each write a new file, `log-<seq>`; logs merged into `run-<first>-<last>`; snapshots,
  `snap-<seq>.<part>` and their manifest `snap-<seq>`. Every file ends with its SHA-256 and is
  never changed after it is written.

**Moving a box**: stop it, copy its directory, start the copy (with the same `--box`). A copy
taken while the box runs starts with a state the box had, no older than the box's newest snapshot
when the copy listed the directory, as long as the box commits fewer than 1,024 writes to its
state while it is copied (the store keeps what a copy needs that long; decision 0053, "Found after
publishing"). That state may be older than the copy, and nothing says what it lacks; a copy that
takes longer may not start at all (`disk-refused`). Stop the box first. Do not start the original
again after a move: the mesh keeps one of the two and nothing tells you which.

**When something has gone wrong** (a write cut off, a file damaged or half copied), the box starts
from the newest snapshot that holds, then each run or log after it in order, up to the first one
missing or damaged; what lies past that point, or is damaged, is moved to `lost-<name>` and the
node's first line says so (`disk-recovered ...`). If no snapshot holds and the writes do not start
at the first, the node refuses to start (`disk-refused ...`) rather than become a new node: move
the files away to start one. `lost-*` files are kept until you remove them.

## Checks

`cargo test -p brambled` starts native processes with the components in `target/components/`
(or `$BRAMBLE_COMPONENTS`): `restart`, `mesh`, `moved`, `running_copy`, `damage`, `ctl`, `lan`
(boxes given no address that find each other) and `apps` (three boxes with their app spaces).
