# 0117. A development environment is one file

Status: accepted, 2026-12-27. Built: `crates/bramble-devenv` (the file), `crates/bramble-packed` (an image in it), `xtask devenv` (makes one),
`brambled ctl <box dir> devenv` (installs one), `dev` at the workbench (`crates/bramble-workbench-commands`), and the first environment,
JavaScript's (`devenvs/javascript`, `xtask javascript`; until 2026-12-28 a spike beside 0042's). Extends 0096, section 5 (a device beside the workbench). Builds on 0042 and
0046 (the JavaScript engine) and 0104 (`deploy`).

## Context

An app is written at a box's workbench and built by a device beside it. There was one such device, a compiler on an emulated Linux: a directory of four files, a
flag at every start, and a command that knew that device alone. The owner asked for it as a `.wasm` of its own, "so we have a way to ship different
devenvs".

## Decision

### 1. The file

**An ordinary component, and behind it custom sections**: `bramble-devenv`, what it says of itself, and a `bramble-devenv-file`
for each file it runs from. An engine never compiles a custom section, and each of these is read by ranges of the file, so an image of a gigabyte is
in no memory. The component is what 0096 lets stand beside a workbench, unchanged: nothing in it knows that it came as one file.

What it says of itself is text, a line for each thing: its name, a line about it, its version, the port and path it answers at, the file that marks
a project as its own, its verbs, the topics of its guide. `crates/bramble-devenv` has the form and refuses any other.

**A large image is packed** (`crates/bramble-packed`): cut in pieces of 64 KB, a file of the tar always beginning one, equal pieces kept
once, each deflated. The component that serves the image to the emulated Linux unpacks what is read, so a box needs no room for the unpacked one.

### 2. The contract

Plain HTTP at the port and path the file says, version 1, named by the description's first line:

| Request | Answer |
|---|---|
| `POST <verb>/<name>.<id>?<arguments>` | The tool's own words as they come, and a last line `exit N`. The body is the project's folder, a tar in base64. The verbs are those the file says, one at least; `check`, `test` and `build` mean the same wherever they are, and `build` knows `--no-source` (section 6) |
| `GET app/<name>.<id>` | Where there is a `build`: what the last `build` made: a component a box runs, which is what `deploy` takes. `ETag: "sha256:<hex>"`, if the environment says it, spares the bench from working it out |
| `GET guide/-?<topic>` | How a project is written, for a person or an agent |
| `GET reader/-` | What lists the text in an app (section 6), if the environment has it, or `404`. Its first bytes say what it is: a small program for AArch64 Linux, or a component run as a command (`wasi:cli/run`) with the same arguments |

**Tests may run as an app** (added 2026-12-28, for an environment that compiles). A bench that can put an app on its box says so with the field `bramble-tests: app` on `POST test`. An environment that can make an app of a project's tests may then end its words with `tests N` in the place
of `exit N`: so many are in the app, and how they went is not known yet. An environment that knows nothing of it goes on as before, and so does a bench.

| Request | Answer |
|---|---|
| `GET tests/<name>.<id>` | That app. It runs its tests once, by itself, and keeps what it knows of them under `said/<run>` in its own bucket after every step; `<run>` is the number in the place it is given (`apps/<app>-<12 hex>/`, a setting that a made app may have, 0077). The third of its 32-bit words is past the second once every test had its turn; the rest is the environment's |
| `POST tests/<name>.<id>` | What was kept there, in base64, to be put into words, with a last line `exit N`. It knows this until it is asked, or ten minutes |

The bench puts it on the box as one replica of `tests-<project>`, wherever the mesh has room; reads what it keeps, as whoever made an app may (0104); and takes it away again however this ends, by a second process that waits for the first one's end. What an earlier run left is replaced by
the next. If the box does not take it, the tests run where the project is built, as before, and it says why.

**An environment that makes no app is one too**: the workbench says so to a `dev build` or a `deploy`, and does the rest. The emulated Linux of a workbench takes a reader
that is a program, from whichever environment has one; one that is a component is for a host that runs those.

`<id>` is the workbench's, for two folders of one name. A last line that is missing means that the machine stopped on the way.

**Nothing in it says how an environment works.** It may be a Linux with a compiler in it. JavaScript's has no Linux: a component on the netstack.

**It decides nothing about who may ask**, as before: only the workbench reaches it, through the node, by the access core's yes (0096, section 5).

### 3. At the workbench

**One command, `dev`**, finds the environment by the project's mark, in the folder or the nearest above it: `dev check`, `dev test`, `dev build`,
`dev guide`. Alone it lists what is installed and says whose folder this is. An environment may bring a command of its own name too, the same for its projects alone. `deploy` asks `dev`
and is otherwise as it was. The box writes each description to `/etc/devenv/<name>` when the workbench starts; what an agent
there reads at its start ends with the list `dev` gives, so it learns of a new environment by itself.

### 4. Installing

`brambled ctl <box dir> devenv add <file.wasm>` checks the file and copies it to `<box dir>/devenvs/`; `devenv` lists, `devenv remove <name>` removes.
They write files alone, so they work on a box that is stopped, and **count from its next start**, which each says in its answer. What an
environment kept on its disk stays when it is removed, for its return or another version. One that cannot be used is said at the start and left out: the
box runs. `--beside <name>=<directory or file>` stays, for whoever makes one, and goes before an installed one of its name.

**One that may be too large for the machine is said, and installed all the same** (2026-12-28): making its machine code takes about 50 MB and 25 times the larger of the component and its largest piece (0119), and
the disk its file and four times all that is compiled. `devenv add` names both numbers and what is free where one falls short. Whoever installs decides: the measures are rough, and memory comes and goes. The rule is one function of the native host
(`Installed::tight`), which is told what is free: `brambled` asks the system, a phone's app has asked already.

**A device beside the workbench that ends is started again**, after a second, then two, and so on to two minutes; a minute without an end sets that
back; before this it was gone until the box's next start. The node asks a quiet connection to such a device every five seconds if it is still there, so
whoever waits is told within half a minute. **A test that never ends** stops JavaScript's environment, since the box bounds what a device computes in one
go. One on the emulated Linux computes in slices (0096, section 4) and is not stopped so: it has to end its tests by itself, in less time than a request waits, and say so.

**A stop of the box waits for the devices that keep something** and said so at their start (`home-restored`); JavaScript's keeps nothing.

### 5. JavaScript

A folder with `app.json` and `public/`, a `server.js` if there is something to answer or to keep, `*.test.js` for tests. The engine is codelib's, as
in 0042; the store is the app's own bucket, by the same trick as there: a run that lacks a key ends and begins anew with it. The engine keeps the memory of a run on
the machine that built it, so codelib builds it in no environment (`b48c34f`), and what makes the file here refuses one with a path of the machine it runs on.

**An app holds its folder** (`devenvs/javascript/app`), where 0046's read it from the mesh's store at a place an operator sets. So it is one file like
every other app: put, moved to another mesh and opened as one. **A test runs on the engine the app will run on**, `server.js` begun anew and the store
empty for each. A build copies the app's component and puts the folder in (`crates/bramble-folder`): no compiler, 2 s.

An app's engine keeps some 14 KB for each request it answered (0042) and nobody can make it forget. So the app ends itself after 4,000, when nobody
has asked for five seconds, and its box starts it anew.

### 6. An app carries its project

**The text an app was made of is in the app**, in a custom section, which no host reads to run it (`bramble-source`): a line that says who made it, and the files. So whoever
is given an app can read it and go on from it: `dev source <file or app>` lists it, or lays it out in a new folder. The same text is the same bytes. `dev build --no-source` leaves it out. It
is what the file's maker wrote there, and proves nothing: whoever reads it takes plain paths below the folder alone, and no more than 1,000 files and 16 MB.

## What it weighs

JavaScript's, 2026-12-27; the file has kept its form since, but for the names in it:

| | |
|---|---|
| The file | 30.8 MB |
| Its component | 15.2 MB |
| Its files | the app's component 15.1 MB, the reader 0.5 MB |

One run on a fresh box, on the owner's PC in its container, beside other work (so the seconds are for proportion):

| | |
|---|---|
| Installed | 0.07 s |
| check | 0.2 s |
| test, the first time; again | 0.2 s; 0.2 s |
| build | 1.8 s |
| deploy, the build in it | 4.9 s |

With two environments installed and nobody working the whole box holds 197 MB, 117 of it its own (the rest is mapped from files); no step took more than 430 MB once the engine was
compiled, and 1.1 GB a run that began by compiling it. Where an engine's code is compiled and not yet in the compile cache, the host keeps what that took: 845 MB of its own at rest after its first start with
`javascript.wasm`, and 99 at the next. Each of five runs that had to compile showed it, and none that had not; why it is not given back was not looked at.

**An environment with a whole Linux in it** goes by the same form and the same contract: one with a compiler was a file of 451 MB, its image 1,149 MB unpacked, and took 0.95 GB to check and up to 1.8 GB to
build. A phone has no room for that.

**On a phone.** Bramble's app compiles an opened file itself, and refuses one that would want more than is free. 0.8.0 asked for 140 times the file's size, some 13 MB
at 1.8 GB, and so refused `javascript.wasm` (30.8 MB) and every app it makes (15.1 MB). The rule since then, in no app given out yet: 50 MB, and 25 times what is
compiled, custom sections at their own size. By it they want some 430 and 410 MB, and are let in:

| | Code | Data that is compiled into it | Custom sections, never compiled |
|---|---|---|---|
| An app in JavaScript, 15.1 MB | 10.6 MB, 9.2 of it the engine | 3.8 MB, almost all the engine's | 0.4 MB, names |
| `javascript.wasm`, 30.8 MB | 10.7 MB | 3.8 MB | 16.1 MB: the app's component that `build` fills, and the reader |

For how far the engine is from the bound: 0042 measured 1.4 s and 40.7 MB of machine
code for the same engine on a PC. Not measured here: the memory a phone takes for it.

**What could be left out of the engine**, not tried: our parts' names (0.4 MB, not compiled); the languages and calendars of `Intl`, if codelib builds its
engine without them; codelib's own parts that no app here uses. It is a binary codelib publishes, so each is a change there.

**An app could be its script alone**, a few KB, run by an engine that is installed and compiled once. 0046 and 0073 did it, with the script at a place in the
store. Nothing here is in its way: what `devenvs/javascript/app` gives is for `deploy` to put on the box, and an app that names by its hash the component that runs it would be a second kind of answer, said by its
content type. It wants two things that are not there: a word in the app's file for "run by", which the box and the phone understand, and an
engine that stays when an app goes. A phone makes that worth it; a PC, which compiles 15 MB in 1.4 s once, does not.

## Licences

Whoever passes an environment on passes on all that is in it, and in every app it makes. `javascript.wasm` holds codelib's engine: codelib (MIT), StarlingMonkey (Apache 2.0 with LLVM's
exception) and SpiderMonkey (MPL 2.0); `devenvs/javascript/README.md` lists the rest. One with an image of a Linux passes on each of its packages, among them some whose licence asks for the source to be offered.

## Not chosen

- **The image in data segments**: all of it in the device's memory, and compiled into its machine code.
- **An archive with the component in it** (a zip): a second format to open, and no longer a file that every tool for components reads.
- **The image as an object of the mesh's store**, named by its hash: a box alone, or a phone, has the whole at once or nothing, and a file is what the owner passes around.
- **MCP between the bench and an environment**: what a tool says is words as they come and an exit code, which is what `curl` and a shell have already. Tools for an agent elsewhere can be laid over the same contract.
- **Installing into a box that runs**: the workbench's `/etc/hosts`, the access core's grants and the box's devices are all set at a start. A stop is a second or two for the box, though what runs
  at the bench begins anew. Later, if it hurts.
- **JavaScript on Node in the emulated Linux**: packages from npm would work, and it would take a gigabyte and half a minute where this takes neither.

## Open

- **Installing counts from the next start** (section 4).
- **Memory after a compile** stays with the host until its next start (above). On a phone that matters more than here.
- **A phone**: an app given out with the new rule on size, and an engine that is installed once (above). Nothing of this was run on one.
- **A small tool at a bench whose image was translated by profiles (0119) reads some 1 MB a second**, since only the programs of the image's profiles are translated: `wc -c` on 15 MB took 19 s and `grep` 26 s. `dev` and
  `deploy` go around it (the hash from the environment, an app's kind from its first 128 KB); an agent's own commands do not.
- **`deploy` sends an app through the bench**: from the environment to a file there and from there to the box, 15 MB twice. The box could fetch it by itself.
