# 0069. Where the time goes, and what is compiled once

Status: accepted, 2026-12-11. Measured and built for the first cut of step 1 of the route to a
first agent (`PLAN.md`: rungs K1 and K5 of the prebuilt ladder). The owner corrected that cut the
same day: the prebuilt platform is a release used as it is, with only an app compiled (decision
0068), not a faster build of the tree; so this record is no longer the route's first step, and
its last line on the route (section 4) is superseded. The compile cache was landed all the same,
on the owner's word. Builds on 0053 (`brambled`), 0057 (what a box reads from its
components directory), 0066 (the components manifest) and 0055 (the same question asked of our
own work). New word, in the glossary: **compile cache**.

## Context

The owner, 2026-12-11: before the route to a first agent, a prebuilt platform in layers, "instead
of building the entire stack in its entirety every single time". The prebuilt ladder (K1 to K9)
proposes layers, a component's bytes of its own, a build that takes what did not change, the
compile cache switched on, an app laid over a release, a testkit, the page on prebuilt layers and
the loop timed. K1 asks first where the time goes, so that only what pays is built. K5, the
cheapest, was to be built beside it unless K1 showed that compiling is small.

## The answer in brief

- **On a tree that has been built once, every loop is about ten seconds.** A full
  `xtask build` with nothing changed takes 3.7 to 4.5 s; an app changed, built and run to its
  scenario's end 11 to 15 s; a system component changed, the same, 11 to 12 s. The first build of
  a new tree is what is slow: 169 s for the components, then 135 s of cargo for the scenarios'
  test binary and 89 s for `brambled`'s, and 111 s for a release `brambled`.
- **Of a warm loop, wasmtime's compiling was the largest single part a change did not need**:
  2.1 s of a 6 s scenario process, every component compiled again though one changed; and 1.0 s
  of `brambled`'s 1.1 s start (0.75 s of 0.8 s for a release binary).
- **K5 is built.** The scenarios' harness and `brambled` keep what wasmtime compiles in a compile
  cache, wasmnet's, named by the component's SHA-256 and the engine's settings. A second
  `brambled` start compiles nothing and is ready in 66 to 84 ms instead of 0.8 to 1.4 s; a
  scenario process compiles only what changed; the journals of 460 files are identical with the
  cache and without.
- **What else pays, by these numbers**: on a warm tree little; the rest of a warm `xtask build`
  that a change does not need (every composition made and every component validated again, cargo's
  checks of what did not change) is under 3 s. K4's gain is the new tree's first build. K9, the
  loop that needs no build at all, is what the route needs next.

## 1. The machine

The development machine: Windows 11 Pro 10.0.26300, an AMD Ryzen 9 5900X (12 cores, 24 threads),
32 GB of memory, a Samsung 980 PRO NVMe disk. Rust 1.98.1 (`rust-toolchain.toml`), wasmtime
50.0.1, wasm-tools 1.261.0, wac 0.12.0, wasmnet at `ac5ac23`. The tree at `ff1cf62` and the two
commits of this record's code. Each figure is wall time from the shell (Git Bash) unless named
otherwise; each was taken by the pair's tester, and the logs are not kept.

Not measured here: the Linux guest (it has no Node.js or pnpm installed, so the page's build could
not run; see section 2, loop 5) and the static musl binary (0066's 3.4 s start: section 3 says
what the cache does to it, by inference).

## 2. The loops

Each loop is a command anyone can run again; "warm" is a tree built once before, "cold" a new
worktree with no `target/`. "With K5" is the same loop with this record's compile cache.

| # | Loop (command) | Cold | Warm, today | Warm, with K5 | Done again that the change did not need |
|---|---|---|---|---|---|
| 1 | A full build: `cargo run -p xtask -- build` | 169.3 s | 3.7 to 4.5 s (nothing changed) | the same | cold: wasmnet's components 23 s, ours 90 s, the terminal's image 15 s (two downloads), 21 compositions 1 s, 44 validations 0.7 s. Warm: cargo's checks of both workspaces and the WIT check 1.3 s, the image provider 0.1 to 0.3 s, all 21 compositions 0.9 s, all 44 validations 0.7 s |
| 2 | Pages changed (one line of `apps/pages/src/component.rs`), built, and `cargo test -p bramble-scenarios --test pages -- pages_on_two_boxes` | (1's 169 s, then 135 s of cargo for the test binary) | 11.3 s (14.8 s when the harness itself also changed) | 8.8 s | the build: 4.3 s, of which cargo compiled Pages alone (1.6 s) and the rest is loop 1's warm work. The test: 6 s, of which 2.1 s is wasmtime compiling all eight components it loads, Pages (0.24 s) the only one changed; the node alone 0.9 to 1.0 s |
| 3 | A system component changed (one line of `components/bramble-mdns`, in the composed node), the same | as 2 | 10.7 to 11.5 s | 9.2 s | as 2, cargo compiling `bramble-mdns` alone; the composed node changes, so with K5 the node is still compiled (0.9 s) and the seven others are loaded (0 to 8 ms each) |
| 4 | `brambled`'s start to `host ready` (`--box 1 --hello off --discovery off`, the components of loop 1) | | debug binary 1.07 to 1.43 s (`load-ms` 1.0 s); release binary 0.81 to 1.06 s (`load-ms` 0.75 s) | 66 to 84 ms (`load-ms` 10 to 11), both | the node and the switch compiled at every start; then each image's component at its first replica (Pages 0.2 s, the script runtime 1.44 s by 0042) |
| 5 | The page's staging after one component changed: `cargo run -p xtask -- web` | | 15.2 s, of which 10.7 s cargo building wasmnet's page simulator for `wasm32-unknown-unknown` the first time in this tree | the same | the whole of loop 1; the staging itself is under a second. **The page's own build (`pnpm run build`, which translates every component) was not measured**: the guest has neither Node.js nor pnpm |

And the checks, as a whole (the merge tier's largest parts):

| Check | Today | With K5 |
|---|---|---|
| `cargo test -p bramble-scenarios --test pages --test noticeboard` (warm) | 44.9 s | 37.4 s |
| `cargo test -p bramble-scenarios` (warm) | 427.0 s (438.1 s with the harness rebuilt) | 400.2 s with the cache filling (the warm run was stopped when the brief changed) |
| `cargo test -p brambled` (warm) | not timed (42 passed) | 159.3 and 168.4 s |

What none of the loops touched: nothing was downloaded on a warm run, and wasmnet's own cargo build
did no work after the first.

## 3. What K5 is

**The setting, not a cache of the host's own.** wasmnet's host has had a compile cache since
before this tree used it (`wasmnet_host::CompileCache`: artifacts named by the first 32 hex digits
of a file's SHA-256, or all 64 for bytes from no file, and by a hash of the engine's
precompile-compatibility settings; written to a temporary name and renamed; a lock per artifact
across processes; least recently used artifacts pruned past a budget; the one `unsafe` call that
loads native code is wasmnet's). Nothing in this tree named a directory. Now:

- **The scenarios' harness** hands the host `<target>/compile-cache/`
  (`Host::with_cache_dir`). `BRAMBLE_COMPILE_CACHE` names another directory, or `off`. Each load
  says on stderr whether it compiled or was loaded, and in how long (seen with `--nocapture`).
- **`brambled`** compiles everything it runs itself, from the bytes it read once and checked
  against the manifest (0066): the switch, the node, the probe, and each component the resolver
  finds for an image. Those now go through `CompileCache::load_bytes`, which names the artifact by
  the full SHA-256 of exactly those bytes; the host is handed the same directory for anything it
  compiles itself. `--compile-cache <dir>` or `off`. `host ready` and `host stats` end with
  `compile-cache=<dir> compiled=<n> cached=<n>`; an image's first replica says `host compiled
  component=<name> ... cached=yes|no`.
- **wasmnet's public surface was enough**: no ask. One thing it could do better is noted in
  section 6.

**Where the directory is.**

| Who | Where | Why |
|---|---|---|
| The scenarios and `brambled`'s checks (a build tree) | `<target>/compile-cache/` | beside what it is compiled from; `cargo clean` removes it; worktrees do not share one, as they do not share `target/components` |
| A `brambled` box, release or build tree, unless told | the user's own cache directory: `%LOCALAPPDATA%\bramble\compile-cache`, `~/Library/Caches/bramble/compile-cache`, `$XDG_CACHE_HOME/bramble/compile-cache` or `~/.cache/bramble/compile-cache` (wasmnet's `default_cache_dir` with `bramble` for `wasmnet`) | the place each platform keeps what may be deleted at any time; one per user, shared by every box of that user on the machine (each box loads what another compiled) |
| A box whose directory is copied to another machine | nothing of it is in the box's directory | the copy compiles once on the machine it lands on; a box's files stay what 0053 says they are |

**Who may write there.** What the directory holds is native code that is run as it is: whoever
can write it chooses what a box runs, whatever its components manifest says. wasmtime checks an
artifact's header (its version and settings) and nothing else. So the manifest's guarantee
(0066) is now "these bytes, or native code that someone who could write the cache directory put
under their name". A box uses a directory only if it can make and write it, and on Unix only if
the directory belongs to the user the box runs as and neither group nor others may write it;
otherwise it says `host compile-cache-unusable dir=<dir> reason=<why>` and compiles as before.
On Windows the access list is not read: the default is in the user's profile, which is the
user's. A person who runs a box as another user, or keeps the cache on a shared disk, gives that
directory's writers the box: `brambled`'s README says so.

**Its size.** 2 GiB for a box (`compile::BUDGET`), wasmnet's 8 GiB default for the scenarios;
wasmnet prunes the least recently used past it after each write, and keeps room for twice the
largest artifact. Measured: a composed node compiles to 23.6 MB, Pages' node to about 5 MB; the
scenarios' cache held 76 MB after the loops above; one box with the node and the switch, 24 MB.
So 2 GiB is about eighty builds' nodes before anything is pruned.

**Determinism.** The journals and captures of `--test pages` and `--test noticeboard` (460 files)
are byte-identical with `BRAMBLE_COMPILE_CACHE=off` and with a warm cache: the code loaded is the
code compiled, and fuel is counted the same.

**Checked by** `crates/brambled/tests/compile_cache.rs`: a box started twice with one cache
says `compiled=2 cached=0`, then `compiled=0 cached=2` (and `host stats` `compiled=0`), with
`load-ms` 2,404 then 10 in its run, and no `.cwasm` in the box's directory; a cache under a file,
which cannot be made, is said and not used, the box running; `off` keeps nothing. Unit tests of
`brambled`'s `compile` module: the default's place, `off`, and on Unix a directory others may
write refused. `brambled`'s checks' boxes use `<target>/compile-cache/` (their helper adds
`--compile-cache`), so no check writes into the user's own.

## 4. What the numbers say of the other rungs

| Rung | Supported? | By what |
|---|---|---|
| K2, the layers stated | neither: a record | the numbers say what a layer must save to be worth its rules: little on a warm tree, the first build on a new one |
| K3, a component's bytes its own | not for time on one tree | nothing measured is lost to it on a warm tree; it is what lets a layer or a compile cache be shared between trees (artifacts here are named by bytes that depend on the directory built in, so two worktrees share nothing). Needed by K4's layer, not by the loop |
| K4, build what changed, take the rest | **saves little warm**: at most the 1.6 s of compositions and validations and the 1.3 s of cargo's checks, under 3 s of an 11 s loop | its gain is a new tree's first build, 169 s, and that only if a kept layer exists (K3). The 135 s and 89 s of cargo building the host's own test binaries in a new tree are not any rung's: a shared target directory or a compiler cache would be (parking lot) |
| K5, compiled once | **yes, built** | 2.1 s of each scenario process, 1 s (93 %) of every box start, the whole `brambled` suite: section 2 |
| K6, an app laid over a release | not a question of time here | it is for a person with no checkout; nothing measured bears on it |
| K7, a testkit outside this tree | not a question of time here | likewise; a test process outside the tree gets K5 by the same setting |
| K8, the page on prebuilt layers | **not measured** | the translation is the page's build, which needs Node.js in the guest; `xtask web` itself is loop 1 plus a second |
| K9, the loop timed | **yes: it is what is left** | a script app needs no build; every loop above that a change to a script app would need is gone by construction. It needs none of K4 |

So for step 2 of the route, as it was first cut: K9 for script apps on the tree's own build,
without K4. Superseded by the owner's correction: K9 runs on boxes started from a release
(decision 0068).

## 5. What was not chosen

- **Dropping K5.** Compiling was not small: the largest part of a warm loop that a change did not
  need, and nearly all of a box's start.
- **A cache of `brambled`'s own** (its own directory format, or keeping `Component::serialize`'s
  output itself): the host would grow by what wasmnet has, and by an `unsafe` call to load it.
- **`Host::load` on the file's path** in `brambled`, which reads the file again (or, with a key
  remembered by its length and time, not at all): the bytes compiled would no longer be the bytes
  checked against the manifest. `load_bytes` names the artifact by the bytes checked.
- **The cache in the box's directory**: it would move with a copy to a machine of another CPU,
  where the engine's key differs and it is dead weight, and it would be native code among files a
  person is told to keep as a private key.
- **wasmnet's own default directory** (`.../wasmnet/compile-cache`) for boxes: its budget and
  pruning are another program's, and a person looking for what Bramble keeps would not find it.
- **The cache on by default in a build tree's `target/` for `brambled`** (as the components are):
  a box started by hand from elsewhere would make `target/` where it was started.

## 6. Open

- **The scenarios and `brambled`'s checks keep one compiled node twice** in
  `<target>/compile-cache/`: the harness loads by file (32 hex digits) and `brambled` by bytes (64),
  so the same 23.6 MB is stored under two names. Harmless within the budget. If wasmnet named both
  the same way, they would share it: a small ask, not made.
- **The musl binary's start** (0066: 3.4 s, most likely Cranelift contending on musl's allocator)
  is only compiled on a box's first start now; the next is a load. Not measured in the guest.
- **The page's build** (loop 5) is not measured until the guest has Node.js and pnpm.

## 7. An app's older code goes (2026-12-28)

**Why.** Whoever makes an app at a workbench makes images all day: each `deploy` is one, and each run of changed tests (0122).
Each becomes 5 to 8 MB of machine code, 40 for an app in JavaScript, and nothing asks for it again. A day of a hundred test
runs and forty edits is some 860 MB. The 2 GiB bound it, but by the wrong end: what was loaded longest ago goes first, and that
is what a box that runs for days loaded at its start, its workbench above all, whose code takes a minute to make again.

**The rule**, in the host alone (`crates/bramble-native-host/src/outdated.rs`): the machine code of an app's image goes once a
later version of that app was started on this box and the last replica of the older one has been gone for five minutes. `deploy`
goes back to an older version within three. The host reads it from what it hears anyway: the node's `replica-start`, and wasmnet's
`component-dropped`, which comes when no replica here needs an image any more. It says `host compiled-dropped image=sha256:<hash>
bytes=<n>`.

- **What an app ran last here stays**, whether the app is gone or runs on another box now: one per app. A box that stands in for
  another starts it without making it again. Tests are one app for each project, so each run takes the place of the one before.
- **Nothing is lost but time.** An image that is asked for again is made machine code again. That can happen to another box of
  the same user that shares the cache and runs the older version still.
- **Nothing is written down.** A box that is restarted has forgotten what it started, so what was not yet due stays until the
  cache is full. Windows keeps a file that a process has mapped: it is tried again five minutes later.

**Not chosen:**

- **A smaller bound for a machine with less room.** While the longest unused goes first, a bound near what is in use takes the
  workbench's code before the outdated apps'. With the rule there is little left for a bound to take.
- **No machine code kept of tests at all.** The host would have to know what tests are, and the same tests are often run
  again, which would then make it each time.
- **By what desired state names.** The host does not hold desired state, and would drop what a box is to run again when another goes
  away. The node could say it; one more thing between them, for one file per app.
