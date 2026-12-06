# brambled

The native host of a Bramble box: one process per box, with wasmnet's fabric and the composed
node in it, paced by the wall clock, the node's disks kept as files, its edge a tunnel of frames
to other `brambled` processes over UDP (decisions 0051 and 0053). It holds no protocol logic: it
reads no byte of a frame or of a file, and no word of a line it routes.

## Install it

A release (decision 0066) is an archive per platform on the repository's GitHub Releases:
`brambled` and, beside it, `components/`, the components a box reads, with `SHA256SUMS`, their
manifest. The installers at the repository's root put it in `~/.bramble/bin` (the README's "Try
it" has the one-liners and the first five minutes). `brambled --version` prints the release, its
commit and the manifest's SHA-256:

```text
brambled v0.1.0-preview.1 commit=<40 hex> components=<64 hex>
```

A release's binary reads `components/` beside itself unless `--components` names another
directory, and refuses to start unless that `SHA256SUMS` is the one it was released with and each
component it reads hashes to its line there; each file is read once, and the bytes checked are the
bytes compiled. A directory named by `--components` is checked against its own `SHA256SUMS` if it
has one, and read unchecked if it has none; `host ready` ends with `manifest=<64 hex>` or
`manifest=none` to say which. A build tree's binary (`brambled 0.0.0-dev ...`) reads
`target/components` by default. A directory read unchecked is as trusted as the program itself.

`crates/brambled/release/` holds what makes a release: `pack.sh` (the components and their
manifest; the build, with the tag, the commit and the manifest's hash compiled in; the archive and
its `.sha256`), `components.txt` (which components, checked against `bramble-box` by a unit test),
`first-five.sh` (the first five minutes, with checks, run against every archive on its own
platform) and the archive's `README.md`. The workflow is `.github/workflows/release.yml` in the
public repository.

## Run a box

From a build tree, build the components first (`cargo run -p xtask -- build`, see `AGENTS.md`),
then:

```sh
cargo run --release -p brambled -- --components target/components --dir boxes/one --box 1
```

and type to the node on stdin: `claim`, `invite`, `join <invite>`, `enter <admission>`, `contact
<node id>@[<address>]:<port> via <address>` (a box at another place), `leave`, `map`, `put <key>
<value>`, `id`. A stop asked of the host (`host quit`, Ctrl-C, or on Unix SIGINT, SIGTERM or
SIGHUP; a signal the process was started with ignored stays ignored, as `nohup` does SIGHUP) has
the node say `leave` first, so the other boxes see it `down` at once (decision 0063). On Windows a
closed console, a log-off or a shutdown is not held for that: the box vanishes, and the others
see it `down` 15 s after its last beat.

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

## A key file: the owner's mesh

A mesh rooted in an owner key (decisions 0059 and 0064) takes a box with no member inviting it.
The owner's key is one line, `BRAMBLE-OWNER-SECRET:…`, the file the page's "Expand mesh" dialog
downloads (or the line it copies, written into a file), or the file `brambled key new` writes:

```sh
brambled key new owner.key                            # key written file=owner.key mesh=<8 hex>
```

`key new` takes 32 bytes from the operating system's generator, writes the key's text to a file
that must not exist yet (a key is never overwritten), readable by its owner only on Unix (on
Windows the file has its folder's access, and nothing checks it), and prints the mesh's mark,
never the key. A key from elsewhere:

```sh
chmod 600 owner.key                                   # on Unix: refused otherwise, as ssh does
brambled ctl boxes/one enter owner.key                # prints reply command=enter mesh=...
```

`ctl enter` reads the file, asks the box its node id, makes the box's admission and types it:
the box is a member of the key's mesh, the same mesh whichever tab, device or box holds the key,
and boxes of one key on one LAN find each other. **The key is never given to the box's process
or written to its directory**: only the admission, which is no secret, is typed to it. But `ctl`
reaches a box only at the loopback address in `<dir>.ctl`, so `ctl enter` runs, and reads the key
file, on the machine the box runs on. No command yet makes an admission on another machine for a
box's node id (the node's `enter` would take one typed on its console): a person who does not
want the key on the box's machine at all has no way to admit the box there yet. Never pass the
key as an argument.

On Unix a key file that its group or others may read is refused. **On Windows its permissions
are not checked**: there are no such bits, and the file is as private as its folder. A secret
typed to a box's console by mistake (`BRAMBLE-OWNER-SECRET…` anywhere in a line) is refused and
not repeated, but the line may sit in the host's in-memory journal of what was typed, which is
bounded, until newer lines push it out.

Whoever holds that file owns the mesh: they can bring in any box and act as its owner, from
anywhere, with no end in time. It is kept in the clear (keys by hand, decision 0052's addendum).
The box needs it once, and is a member from its own files after that: put the file back in a
password manager and delete it. A key file left beside a box goes with the box if it is stolen.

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
(or `$BRAMBLE_COMPONENTS`): `restart`, `mesh`, `moved`, `running_copy`, `damage`, `ctl` (with two
boxes entering one mesh from one key file, the key in nothing they wrote), `leave` (a box
stopped with `host quit` seen `down` at once and its copy taken; on Unix one sent SIGTERM, and
SIGHUP stopping a box but not one started under `nohup`), `lan` (boxes given no address that find
each other) and `apps` (three boxes with their app spaces).
