# 0086. The native host as a library

Status: accepted for rung E1 (a rung of the Android app's plan), 2026-12-22. Builds on 0051
(a native host), 0053 (`brambled`), 0063 (an orderly stop), 0066 (a release's components) and 0069
(the compile cache).

## Question

The phone's app runs a box as `brambled` does. How does it do so without a second host: without
its own copy of the fabric, the files, the pacing, the edge, the way out and the meeting?

## Answer

**`brambled`'s host is a library, `bramble-native-host`, and `brambled` its program.** The app is
another program on it. One call, `run`, builds a box and runs it until an orderly stop ends.

| given | given back |
|---|---|
| `Settings`: the box's directory, its number, its peers to dial, discovery, images, way out, out rules, app grant (its text and the program's line), roots, meeting, sign-in device | every console line, through `Console::say`, as `brambled` prints it |
| `Embedder`: its `Components` (a directory, and the manifest hash it must have, if any), a `Machine`, the engine's settings, its `Edge` if any, its `Console` | `Ready` once the box is built, through `Console::ready`, which may refuse it (`brambled` opens its ctl server there) |
| `Inputs`, fed by `Handle`s from any thread: a line, a visitor's bytes, a stop | stats as lines (`host stats`), and from `run`, after `leave`, its reply and the grace, whether the box stopped in order |

`run` refuses what no box may start with (`Settings::check`), makes the directory and refuses a
secret others can read, itself: an embedder cannot start a box the program would refuse. What is
the program's stays there: arguments, the environment, standard input, signals, the exit, where
the executable is, the per-user cache directory, the ctl server and the owner's tools, and the
words that name the program's commands (the crossing's lines, the new box's line, the app grant's
line, which reads the grant through the access core: the library depends on no part of it).

**Machine code through a `Machine`.** The host asks it for each component it reads. Its own,
`Compiler`, compiles or goes through wasmnet's compile cache (0069). An embedder that ships code
compiled beforehand by the same Wasmtime with the same engine settings writes its own `Machine`:
loading it is `unsafe` in wasmtime, so that call is in the embedder's crate with its reason (the
app reads it from its own signed package, or checks it against a hash built into itself before
loading). Neither `brambled` nor the library holds unsafe code; `brambled`'s `signals` stays the
tree's one hand-written unsafe module.

**Known limits.**

- What the node supplies (0070) wasmnet compiles itself, through the cache directory the `Machine`
  names: a second way to machine code, asked of wasmnet (`docs/wasmnet-needs.md`, 74). On an
  engine that cannot compile, a supplied image fails, and that device alone.
- The clock: virtual time follows `Instant` (`CLOCK_MONOTONIC` on Linux and Android, which does
  not count suspend), and the devices' wall clock is the time read at the start plus virtual time.
  A machine that sleeps brings the box back with its clock behind by the time slept, and a step of
  the system's clock is never seen. Mended on 2026-12-22 (`docs/wasmnet-needs.md`, 76): at each step
  the host compares the machine's wall clock with the box's and moves the box's forward by
  wasmnet's wall step when it is more than 2 s behind, never back (the module `wall`). On Windows
  `Instant` counts a sleep, so there virtual time jumps instead, as before.
- Errors are the console's words, as `String`s.

## Entering a box `ctl` cannot reach

A phone's box has no `ctl` the owner's machine reaches, and the owner key never goes to the phone.
`brambled admit <key file> <node id>` makes the admission `ctl enter` makes (one function, the key
file read with the same care) for the node id the phone shows, and prints `enter <admission>`
alone on standard output; the node's short id (16 hex digits) and the mesh's mark go to standard
error, for the owner to compare by eye, since the id came back by a chat or a note. The owner
carries the line to the phone, whose app types it into its node. The line is no secret: it holds
the mesh's seed (the owner's public key and the mesh's id) and the owner's membership grant of that
node. Another node that types it is no member by it: the core says `not-a-member`
(`Core::entered`, checked by `tests/ctl.rs`).

## What was not chosen

- **A second, smaller host for the app.** Two hosts drift, and every rule the host carries out
  (the way out's grant, the files each device is served, the orderly stop) would be written twice.
- **The library deciding the trust of precompiled code** (an `unsafe` load inside it, behind a
  flag). It would widen the rule that keeps hand-written unsafe in one module of `brambled`, for a
  decision that is the embedder's: only it knows where its bytes came from.
- **The library reading the app grant.** It would make the host a dependent of the access core,
  which spec/enforcement.md (section 7) allows only to the owner's tools.

## Moves, in order

`4443c8c` (the interface, in place), `60749f4` (the moves), `651a68e` (the `Machine`). Two
refusals of one start may come in another order than before: `--box` out of range after the
program's own flag checks, a missing `--dir` before the components are opened, and `--listen` and
`--peer` (now the edge's) after the components are opened. `--lan` is refused where it was, with
the hello on or off; the edge refuses it too, with the hello on. No line, word or order of a
running box's output changed.
