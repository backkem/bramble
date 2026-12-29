# 0119. A workbench is one file, compiled in pieces

Status: accepted, 2026-12-27. Built: the form (`crates/bramble-devenv`), its writer (`xtask workbench
--per-module`, `xtask devenv`), its reader (`crates/bramble-native-host`, `brambled --workbench <file.wasm>`). Extends 0096 (the workbench) and 0117
(a development environment is one file). It wants a wasmshim whose engine takes translated code from modules, and a wasmnet whose host hands them
to a component; the revisions pinned since are both.

## Context

A workbench is a directory: a component, and beside it an image, a page's files and the settings. The owner wants it on a phone, as a file to open. Two
things stand in the way. A phone's app opens a file, not a directory. And an engine compiles a component whole and holds some eleven times its size
while it does: 1.1 GB for one whose programs' code is translated ahead of time, where a phone has 1.8 GB to give at best.

## Decision

### 1. The file

As in 0117: **an ordinary component, and behind it custom sections**. One of them says what the file is, and there it differs:

| Section | What |
|---|---|
| `bramble-workbench` | what it says of itself, in the place of `bramble-devenv` |
| `bramble-devenv-file` | a file, as in 0117: the image, packed by `bramble-packed`; the settings; the page's |
| `code-<sha256>` | a piece of its code: a core module that the component imports by this name |

What it says is 0117's text cut to what a workbench has: `bramble-workbench 1`, `name`, `about`, `version`. How it runs is in its settings, as before.

**The component is what lies before the first of these sections.** The description stands before the files; pieces may stand anywhere among them. An environment's file may have pieces too, and so may
a component alone, as `workbench.wasm` or `device.wasm` in a directory.

### 2. The pieces

The translated code, in modules of so many pages each (a page: 4 KB of a program's code), the pages that ran the most in the first. The component imports each and puts it
on its own memory and function table while it is instantiated. A piece is given the engine's memory, its table and four of its functions, and exports nothing.

**A piece's name is the SHA-256 of its bytes.** So the component itself says which pieces it wants, and nothing else needs to: no list, no number, no second hash. Its host
checks the bytes against the name before it compiles them, and refuses one that is missing, that is another, or that asks for anything the import does not give.
Its size is the section's.

**No component starts another by this** (decision 0067). What is linked is fixed by the file, and is there before the component runs.

### 3. The host

**It never holds the whole file.** It reads the component, compiles it, and gives those bytes back; then each piece from its place in the file, one after another: compiled, written to the
compile cache, dropped, and mapped from there. The image is read a packed block at a time by the component that serves it, as in 0117. The file is held open from the box's start: another
may take its name meanwhile.

**One piece at a time, on every machine.** wasmtime spreads each over the processors already. Four at a time took 8.5 s in place of 9.0 and half as much memory again.

**How many threads compile is the engine's to be told**, with what it has: one with `Config::parallel_compilation(false)`, which an embedder of the host may set
(`EngineSettings`), or as many as `RAYON_NUM_THREADS` says. A thread more costs little: 26 MB for four in place of one.

**Without a compile cache** each piece is compiled into memory at every start, and stays there.

### 4. The directory stays

`--workbench <directory>` is as it was: what somebody makes and changes is easier as files. The home is the box's in either form, so one goes on where the
other stopped.

### 5. The box does not wait for it

A box serves a mesh, and does so on one thread. So the code of what its owner brought, the workbench and the devices beside it, is made machine
code on a thread of its own, one device after another and a piece at a time (`crates/bramble-native-host/src/making.rs`), in either form of
a workbench.

- **The box is up from the start.** The node starts none of these devices at its boot, but each when its host types `making <name> ready` (the
  setting `making=host`), by the fabric's hook that starts every device of the box (0067): nothing is stopped and started for it.
- **It says how far it is**, in pieces done of pieces in all, what is no piece counted as one. The thread says it once, and the loop hands that on: to the console
  (`host making component=workbench done=3 of=17`), to the program around it (`Console::making`), and to the node, whose page at `workbench.localhost` says
  it and opens the workbench by itself.
- **It can be given up**, by a stop or by another workbench in its place, at the end of the piece that is being made. Each piece is in the compile cache by then,
  so the next start goes on from there. Nobody waits for that end.
- **What cannot be made leaves the box running**, without that device: the console and the page say why. Until now such a workbench stopped the box.
- **One that is to come after a stop is made while the one before it works**: `Handle::makes`, or `host make <file>` typed at the console (`host make
  nothing` gives it up). Its machine code is found in the compile cache when the box starts with it; without a cache there is nothing to be
  gained, and it is said to be ready at once. That start is the one short stop, since what a box is made of is fixed when it is built.
- **One piece at a time on a PC too**, for the reason in section 3. On a phone it is what the memory asks for.

## Measured

2026-12-27, a box on the owner's PC in its container, `brambled` built as a release is (musl), a stand-in for the server that the program at this workbench talks to. The program is a large one in
JavaScript with an engine of its own. The one file: 257 MB,
of them the image 199 (427 unpacked), the component 7.2 and its 16 pieces of 50 pages 51. Beside it the same 800 pages linked into the component, and
the directory as it was made until now, with all 3,235 pages.

**Memory, from the opening of the file to the end of the compiling, the compile cache empty.** The most of the whole box:

| | One file, in pieces | The same pages linked in | The directory until now |
|---|---|---|---|
| One thread | **243 MB** | 757 MB | 1,119 MB |
| Four threads | 259 MB | not measured | not measured |

The bound was 300. 236 of the 243 are reached before the workbench, by the box's own node. A build with glibc comes to 332, since that allocator keeps what
was freed; told to give it back it comes to 266.

**How long the box is silent** (section 5): its noticeboard asked every 100 ms by its name, the same file, the compile cache empty of it, `brambled` built with glibc
before this decision's section 5 and with it; one run of each. Without a workbench an answer takes 2 to 3 ms:

| | Before | Now |
|---|---|---|
| First answer after the start, all threads; one thread | 6.1 s; 44.6 s | **0.4 s; 0.3 s** |
| The workbench started, all threads; one thread | 5.2 s; 43.7 s | 4.7 s; 42.2 s |
| An answer meanwhile, middle, 99 of 100 within (all threads; one) | none | 18, 55 ms; 12, 36 ms |
| The longest without an answer meanwhile | all of it | 0.15 s; 0.16 s |
| Another one made ready while the first works, all threads; one | not possible | 5.6 s; 42.5 s |
| The longest without an answer then | | 0.18 s; 0.48 s |
| The stop before it takes the place | | 0.8 s; 0.7 s |
| Given up at 5 of 17: until the box had stopped | | 0.7 s; 0.7 s |
| ... and what the next start still had to make | | 2.4 s of 4.6; 21.7 s of 42.0 |

Why the answers come later than at rest was not looked into: the workbench's page was asked as often beside them, and the compiling computes meanwhile. The place of one workbench
is taken by another in the time of a stop and a start, each under a second for the box; the workbench's own programs take as long to start as ever.

**In use:**

| | One file, in pieces | The same pages linked in | The directory until now |
|---|---|---|---|
| First start, the cache empty, one thread; all threads (glibc) | 62 s; 6.2 s | 55 s; 6.4 s | 87 s; 8.2 s |
| First screen at a later start, each run | 47.0, 15.6, 20.8 s | 16.2, 14.0 s | 13.5, 13.9, 12.9 s |
| A key, once it rests: medians of twenty | 83, 106, 124 ms | 101, 91 ms | 83, 74, 77 ms |
| A turn with a command, middle (least, most) | 31 s (15, 48), ten | 19 s (13, 81), ten | 30 s (21, 50), four |
| Most memory in use | 461 to 503 MB | 452 to 490 MB | 500 to 535 MB |
| Stopped and started again, the conversation there | 33.5 s | 20.1 s | 29.3 s |

The turns of that table say nothing about the pieces: between two of the same kind lie up to 68 s, for the program waits for a time of its own, and other work ran beside them.
**So a turn was measured by itself**: the program without its screen, started, asked, one command run, ended; a box of each kind at the same moment, twelve runs each, other work on the machine:

| | In pieces | Linked in |
|---|---|---|
| Middle (least, most) | 39.3 s (26.5, 112.7) | 39.2 s (27.6, 66.3) |
| Mean | 47.9 s | 40.8 s |
| Processor time, what grows with the waiting taken out by a fit | 16.0 s | 16.2 s |

The difference in the last line has a standard error of 0.7 s: **a turn in pieces costs the same within some 5 to 10 %**, which is as fine as this can tell. The means differ by one run of 112 s.
Before that, the same in four series one after another: 58 s in pieces and 39 s linked in the mean of ten. But the first and the last of the four, both in pieces, were 81 and 35 s: the machine's, not the pieces'.

Without a box, a program of 519 million instructions, ten runs: 3.00 s linked, 3.02 s in pieces, the same instructions and output in each. In both forms a jump from one page to another goes through the function
table, so a piece's border costs nothing of its own.

**The 47 s of a first screen, looked at again.** The same sixteen pieces with the image packed, as in the one file, and beside it as a plain archive; twenty later starts in the order
packed, plain, packed, plain, one machine, the second and fourth of each five with every file put out of the system's page cache first:

| First screen | Packed, in the one file | Plain archive |
|---|---|---|
| Middle (least, most), ten each | 16.1 s (15.7, 22.3) | 15.3 s (14.6, 36.2) |
| Out of the page cache, four each | 15.7 to 17.2 s | 14.6 to 15.8 s |
| Read from the disk then | 292 to 309 MB | 369 to 379 MB |
| Fuel, the middle | 147 G | 129 G |

The 47 s did not come again. It is neither the packed image nor the first mapping of the pieces: starts out of the page cache are as quick as the others here, and the slowest of the twenty, 36.2 s, was of
the plain archive with 6 MB read. That one used 289 G of fuel, and 7 s of processor time more than its neighbours for 21 s more on the clock: the most likely cause is the waiting the program does by itself (above),
which was not followed further. A slower disk than this one, a phone's, was not measured.

Unpacking costs some 0.8 s of each start. The program is 396 MB, 181 packed: left plain whole, the file would grow by some 215 MB, from 257 to 470, and a hot half of it
by about 110, to win at most those 0.8 s. It stays packed.

## Not chosen

- **In one piece, fewer pages**: 0.7 GB for 800, and what works as a fallback.
- **A list of the pieces in what the file says of itself**, each with its size and hash: it would say again what the component says by its imports, and could say it wrong.
- **Pieces as files of the workbench** (`bramble-devenv-file`): they would be on the disk the device reads, and are its host's.
- **Machine code in the file**: it is for one processor and one version of the engine, and it is run without a check.
- **A box stopped and started once its workbench is ready**, in the place of a device added to a box that runs: more to build, for the hook was there.
- **The workbench replaced in a running box**: its files, its disk and what the node knows of it are given when the box is built. A stop takes a second or two.
- **The program fetched at the first start**, so that the file holds nothing of anybody else's: the only form that could be passed on where a program may not be, and more to build.

## Open

- Why a first screen now and then takes twice as long, in either form: most likely a wait of the program's own, not shown.
- The phone's app takes such a file (0120, "On a phone"), and was not tried on a phone yet with one of hundreds of megabytes.

## Addendum, 2026-12-29: the plain shell's curl

`xtask shell` took the image of the page's terminal, and with it a curl made in 2024 of an OpenSSL without fixes since 2023, and no certificate
authorities. In the page that curl meets a LAN that is made up; at a workbench it is on the Internet. So the shell has a recipe of its own,
`components/bramble-workbench/image/shell.toml`: toybox, and Alpine 3.24's curl 8.23.0 with OpenSSL 3.5.10, the authorities, and what they are linked with.
The terminal's image is as it was.

Tried on a box of its own, before and after: `https://example.com` was refused (curl's 77, no authorities) and is answered; a server's certificate for another name is
refused; an app in JavaScript is tested, deployed and opened with either. `shell.wasm` went from 10.1 to 14.2 MB, and `curl --version` from 0.07 to 0.18 s.

- **Its addresses do not last.** Alpine's mirrors keep a package's newest file alone. No address of theirs keeps the old ones: what a release holds for good are its
  installation images, of hundreds of megabytes, which the packer cannot read. So a day comes when `xtask shell` finds one gone, and it says then what to put
  into the recipe. The public CI makes no shell any more: nothing of it is published, and it would fail on a day of Alpine's choosing.
- **Two of its libraries are under the LGPL or the GPL**, libidn2 and libunistring, as files of their own. We publish no `shell.wasm`; whoever gives one to others gives
  their source too, or says where it is, which the recipe does.

Not chosen: `stunnel/static-curl`, one file, newer yet, with those two linked in, which asks more of whoever passes it on, and one person's work;
Debian's packages from snapshot.debian.org, which keeps every file for good and which the packer can read: a second C library, and a curl with more libraries still; a
static curl that we build ourselves and would have to keep somewhere.
