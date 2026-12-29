# 0066. `brambled` releases, and a one-line install

Status: accepted and built for rung R13 ("`brambled` releases and a one-line install", the
real-boxes ladder in `PLAN.md`), 2026-12-06. Accepted at the checkpoint as proposed, with three
additions built in: an installer that says so when GitHub's API refuses and asks for
`BRAMBLE_VERSION` (section 5), what keeps an older release installable by a newer script
(section 5), and the Windows lines of the first five minutes for Windows PowerShell 5.1 as well
as 7, with what SmartScreen does. The owner agreed the approach and a pre-release first tag; the
tag's name is put to the owner when it is pushed. The release workflow has not run yet (section
8). Builds on 0036 (the public tree and how it is cut),
0053 (`brambled`), 0054 (found on the LAN), 0057 (a box with its app space: what a box reads from
its components directory) and 0064 (the owner secret's text; `ctl enter`). New words, in the
glossary: **release archive**, **components manifest**.

## Context

On 2026-12-06 the owner asked for `brambled` to be shipped on the public repository's GitHub
Releases, and for the README's "Try it" to gain a one-liner per operating system that installs it
from the release. The model named is the release workflow of another of the owner's repositories:
on a tag `v*` (and on a manual run, which builds without releasing) a matrix builds five targets,
packs `<name>-<tag>-<target>.tar.gz` (`.zip` on Windows) with a `.sha256` beside each, and a
second job attaches them to the release with generated notes. This record follows that shape and
says where it departs.

What a downloaded `brambled` lacks today: it runs whatever is in `--components` (by default
`target/components`, relative to the working directory: a build tree's), unverified (0057,
section 3: "the directory is the owner's"); it has no `--version`; and nothing outside the page
makes an owner key, so a person with only the binary cannot try the key file of 0064.

## The answer in brief

- **A release archive** holds `brambled` and, beside it, `components/`: the five components a box
  reads (the node, the switch, the router, Pages and the noticeboard) and `SHA256SUMS`, their
  **components manifest**. The manifest's SHA-256 is compiled into the release's binary, which
  checks the manifest and every component it reads against it, and refuses to start on a
  difference. `--components` still overrides the directory (section 1).
- **The components are built once**, on Linux, and the same bytes go into every archive; each
  build job checks the manifest's hash against the one the components job published, and the
  release job checks it in every archive (section 1.3).
- **Five targets**: Linux as static musl binaries (`x86_64-unknown-linux-musl`,
  `aarch64-unknown-linux-musl`), not glibc ones; macOS Intel and Apple silicon; Windows x86_64,
  with its C runtime linked in. Each is built and run on a runner of its own platform, where the
  archive as packed is unpacked and the first five minutes run against it before anything is
  released (section 2).
- **Tags** `v<major>.<minor>.<patch>[-<pre>]`; the first proposed is `v0.1.0-preview.1`, marked
  pre-release. `brambled --version` prints the tag, the commit and the manifest's hash (section 3).
- **Integrity**: a `.sha256` beside each archive proves the download is whole; a build provenance
  attestation (`actions/attest`, checked with `gh attestation verify`) says which workflow run, at
  which commit of the public repository, made it. Neither says the code is safe (section 4).
- **Two installers** at the public repository's root, `install.sh` (POSIX `sh`) and `install.ps1`
  (Windows PowerShell 5.1 and later), fetched from `main`: platform, latest release (pre-releases
  included) or `BRAMBLE_VERSION`, download, checksum (refused on a mismatch), unpack into
  `~/.bramble/bin` (or `$BRAMBLE_HOME/bin`), print the line that puts it on `PATH`. No elevation,
  no profile edited. The README leads with the pipe to a shell and gives the cautious form beside
  it (section 5).
- **One new command, `brambled key new <file>`**: 32 bytes from the operating system's generator,
  written as the owner secret text to a new file only its owner may read; the key never printed
  (section 6). With it, the first five minutes: a key, three boxes, one mesh, a value put on one
  and read on another.

## 1. What a release holds

### 1.1 The archive

```text
brambled-v0.1.0-preview.1-x86_64-unknown-linux-musl/
  brambled                      (brambled.exe on Windows)
  components/
    SHA256SUMS                  the components manifest
    node-bramble-node.wasm      the composed node
    switch.wasm, router.wasm    wasmnet's
    node-bramble-app-pages.wasm, node-bramble-app-noticeboard.wasm   the tree's two apps
  README.md                     what this is, the first five minutes, where the sources are
  LICENSE-APACHE, LICENSE-MIT
```

`.tar.gz` everywhere but Windows, `.zip` there; `<archive>.sha256` beside each, in `sha256sum`'s
form (`<64 hex>  <file name>`). The components are what `bramble_box` asks of a `brambled` box
(0057, section 3: the switch, the node, the router, and the component of each of the tree's
images); `crates/brambled/release/components.txt` lists them and a unit test checks that list
against `bramble_box::catalog` for the box `brambled` builds, so a new image cannot be left out of
a release unnoticed. No front: a `brambled` box holds none yet (R8).

### 1.2 The manifest, checked

`components/SHA256SUMS` is `sha256sum`'s output for the components, sorted by name, one line each,
so a person checks it with `sha256sum -c SHA256SUMS` (`shasum -a 256 -c` on macOS) and reads each
component with `wasm-tools component wit`. The release's binary is built with the manifest's
SHA-256 in it (`BRAMBLE_COMPONENTS_SHA256`, read by `option_env!`), and then:

- **With no `--components`**, a release's binary reads `components/` beside its own executable.
  It reads the manifest, refuses to start unless its hash is the one compiled in, and reads each
  component it loads (the node and the switch at start; the router and the images, 0057) once,
  into memory, refusing to start if its bytes do not hash to its line. A file not in the manifest
  is not used (to a box it is not there). Bytes are checked as they are compiled, never read
  twice, so a file changed after the check is not run.
- **With `--components <dir>`**, the directory is the person's: if it has a `SHA256SUMS`, the
  files are checked against it (it proves the directory is as its manifest says, not where it came
  from); if it has none, they run unchecked, as today. `host ready` says which
  (`manifest=<64 hex>`, or `manifest=none`).
- **A build tree's binary** (no hash compiled in) behaves as today: `target/components` by default,
  checked only if a manifest is there.

### 1.3 Built once, the same everywhere

The components are WebAssembly: the same bytes for every platform. One job builds them on Linux
(`cargo run -p xtask -- build --without-image`, with `wasm-tools` and `wac` at the pinned
versions), copies the five into `components/`, writes the manifest, uploads them as one artifact and
publishes the manifest's SHA-256 as the job's output. Each platform's build job downloads that
artifact, recomputes the manifest's hash and stops unless it is the published one, then compiles
it into the binary. The release job opens every archive and checks that its manifest has that
hash. So every archive holds byte-identical components, and its binary refuses any others.

**Nothing fetched but crates.** A full `xtask build` also packs the terminal's root filesystem
image, whose programs are downloaded from their own hosts (toybox from landley.net, curl from
GitHub); a `ci` run failed once when the first timed out. A release holds no terminal, so its
components job builds with `--without-image`: the image is not packed, wasmshim's provider is not
built, and the composition that instantiates it (`bramble-terminal.wac`) is not made; everything
else is built as in a full build, and the five files a release holds are the same bytes (section
8: the manifest of both ways, compared). `ci.yml` keeps the full build. Not chosen: `pack.sh`
building the five components itself, which would copy `xtask`'s order of builds and compositions
and could drift from it.

One script, `crates/brambled/release/pack.sh`, does the selecting, the manifest, the build with the
release's variables and the packing, for the workflow and for the check run here alike. Beside it,
`first-five.sh` (section 6), `check-install.sh` and `check-install.ps1` (the installers against
releases served locally, section 8).

### Not chosen

- **The components embedded in the binary** (`include_bytes!`). One file to copy, nothing to lose
  beside it, and no manifest to check. But the binary would grow by the components' size on every
  platform, the build would need them at compile time anyway (so no simpler workflow), and what
  is in it could no longer be listed, hashed or read with `wasm-tools` by a person. The directory
  with a checked manifest keeps each piece inspectable, and the compiled-in hash binds them as
  tightly.
- **A manifest unchecked by the binary.** It would prove only what the archive's own checksum
  proves already; the compiled-in hash is what makes a component changed after unpacking refuse.

## 2. Targets

| Target | Runner | Notes |
|---|---|---|
| `x86_64-unknown-linux-musl` | `ubuntu-24.04` | static |
| `aarch64-unknown-linux-musl` | `ubuntu-24.04-arm` | static; a Raspberry Pi 4 or 5 on a 64-bit system |
| `x86_64-apple-darwin` | `macos-15-intel` | built and run on Intel |
| `aarch64-apple-darwin` | `macos-15` | Apple silicon |
| `x86_64-pc-windows-msvc` | `windows-2025` | C runtime linked statically (`+crt-static`) |

**Linux: musl, not glibc.** A glibc binary built on `ubuntu-24.04` needs glibc 2.39 or later and
fails to start on Debian 12 (2.36), Ubuntu 22.04 (2.35) and Raspberry Pi OS of the same age, the
machines a home box is most likely to run. A static musl binary starts on any Linux of the
architecture, glibc or musl (Alpine), as the design notes ask ("one static binary on any existing
Linux"). wasmtime needs nothing from the system beyond the kernel's memory mapping and signals;
its compiler, Cranelift, emits x86_64 and aarch64 code on both libc's. Its build compiles a little
C (wasmtime's build script, through `cc`), which for musl needs musl's compiler: the Linux build
jobs install `musl-tools`, and `pack.sh` names `musl-gcc` for the target.

What musl costs, measured in the guest (an x86_64 Linux virtual machine on the development
machine, Debian 13, 6 build jobs), one box started with `--hello off` and stopped, twice each:
the host's `load-ms` (reading the components and compiling the node and the switch) is 753 and
753 ms for the glibc binary, 3,405 and 3,439 ms for the static musl one, about 4.5 times as long,
once per box start; most likely musl's allocator, whose one lock Cranelift's parallel compile
contends on. The first five minutes, three boxes to `value=world` and stopped, take 9 s with
the musl binary. Taken: a box that starts 2.7 s later on every Linux, rather than one that does
not start on most of the machines a home box runs. Not chosen for now: another allocator in
`brambled` (mimalloc, a C dependency) to win the start back; worth a measure if box starts
become frequent.

The static binary, as packed (`ldd`: "statically linked"), is 11 MB compressed with its
components.

**macOS** binaries are built natively on each architecture's runner, so each runs its own first
five minutes. `macos-15-intel` is GitHub's last Intel image; when it goes, the Intel build is
cross-compiled on Apple silicon and only its compile is checked, or dropped (to be decided then).
Neither binary is signed by a developer identity or notarized: a file fetched by `curl` carries no
quarantine mark, so the installer's copy runs; an archive fetched by a browser is stopped by
Gatekeeper until its mark is removed (`xattr -d com.apple.quarantine`), which the README says.

**Windows** links its C runtime in, so it needs no Visual C++ redistributable on a fresh system.
It is not signed (Authenticode): SmartScreen may warn on a browser download; a file fetched by
PowerShell is not marked and is not stopped.

Not built: Windows on ARM (x86_64 emulation would probably run it, untried), 32-bit ARM Linux,
FreeBSD. The installers refuse them in words.

**Nothing untried ships.** Each build job unpacks its archive as the installer does and runs the
first five minutes (section 6) against it on its own runner; the release job waits for all five.
The workflow's manual run is that test for macOS, Windows and aarch64 Linux before any tag: they
cannot be tried here.

## 3. Versions and tags

The workspace's crates stay at `0.0.0` (`publish = false`: no crate is on a registry). A release is
named by its tag, `v<major>.<minor>.<patch>` with an optional `-<pre-release>`; the workflow
refuses any other tag. The first proposed: **`v0.1.0-preview.1`**, and every release marked
**pre-release** on GitHub while the README says "preview". The tag is pushed by the owner.

```text
$ brambled --version
brambled v0.1.0-preview.1 commit=<40 hex> components=<64 hex>
```

`components=` is the manifest's SHA-256, the same in every archive of a release, so two people
compare one line. A build tree's binary prints `brambled 0.0.0-dev commit=unknown
components=unchecked`. A manual run's archives are named `dev-<7 hex>` instead of a tag.

## 4. Integrity

- **`<archive>.sha256`**, fetched from the same release, proves the archive arrived whole. Anyone
  who can replace the archive there can replace its checksum too: it proves nothing about who made
  it.
- **A build provenance attestation** for every archive (`actions/attest`, pinned by hash, in a job
  of its own with `id-token: write` and `attestations: write`, run on tags only): a statement,
  signed through Sigstore with a certificate GitHub's OIDC token obtains, that this file, by its
  SHA-256, was made by the `release` workflow of this repository at this commit. Checked with
  `gh attestation verify <archive> --repo backkem/bramble`. It says where and from what source the
  archive was built, not that the source is safe. The installers do not check it (that needs `gh`
  and a login); the README says how to.
- Not chosen: signing the checksums with a key of the owner's (minisign or GPG): a key to keep and
  rotate, for less than the attestation says. Code signing for macOS and Windows: an identity the
  project does not have yet.

## 5. The installers

`install.sh` and `install.ps1` live under `public/`, so at the public repository's root, and the
one-liners fetch them from `main`:

```sh
curl -fsSL https://raw.githubusercontent.com/backkem/bramble/main/install.sh | sh
```
```powershell
irm https://raw.githubusercontent.com/backkem/bramble/main/install.ps1 | iex
```

Each, in under a hundred lines:

1. Works out the target: `uname -s` and `uname -m` (an Intel shell on Apple silicon, under
   Rosetta, is given the Apple silicon build); `PROCESSOR_ARCHITECTURE` on Windows. Anything else
   is refused, naming what was found and pointing at building from source.
2. Takes `BRAMBLE_VERSION`, or asks GitHub's API for the newest release, pre-releases included
   (`/releases/latest` skips pre-releases, and every release is one for now). The API limits
   requests without a login per address, and a shared network can use them up: when it refuses,
   or answers something without a tag, the script says so and asks for `BRAMBLE_VERSION`; it
   never guesses.
3. Downloads `brambled-<tag>-<target>.tar.gz` (`.zip`) and its `.sha256` to a new temporary
   directory, with `curl` or `wget` (`Invoke-WebRequest`).
4. Computes the archive's SHA-256 (`sha256sum`, or `shasum -a 256`; `Get-FileHash`) and refuses
   unless it is the one in the `.sha256`, saying both, and that nothing was installed.
5. Unpacks it, runs the new `brambled --version` (proving it starts on this system), and only then
   replaces `<home>/bin` with it, where `<home>` is `BRAMBLE_HOME`, by default `~/.bramble`.
6. Prints what it did (the version line, where) and the one line that puts `<home>/bin` on `PATH`
   for the current shell, and says how to remove everything.

It asks for no elevation, edits no profile, `PATH` or system setting, and sends nothing but the
requests for the release's files. **Run again** it is an update: it fetches the newest (or the
named) release and replaces `bin/` whole; anything else in `<home>` (boxes, keys) is left. **To
remove everything**, delete `~/.bramble` (and the `PATH` line, if you added it to a profile).
Two variables exist for tests and mirrors, `BRAMBLE_RELEASES` (where the files are) and
`BRAMBLE_API` (where the newest is asked); the checks here use them, nobody else needs them.

**A newer script, an older release.** The one-liners fetch the script from `main`, which may be
newer than the release it installs (an older one named by `BRAMBLE_VERSION`, or a fix to the
script after a release). What the script relies on is the contract between them, and it stays:
the file names `brambled-<tag>-<target>.tar.gz` (`.zip`) and `<file>.sha256` in `sha256sum`'s
form, under the release's tag; one directory in the archive named as the archive, holding
`brambled` (`brambled.exe`) and `components/SHA256SUMS`; and `brambled --version` beginning
`brambled <tag> `. An archive without that shape, or a binary that says another tag, is refused
in words, with nothing installed. A change to the contract is a new record, and the script then
keeps taking the old shape for the releases that have it.

**The pipe to a shell is the headline**, as most Rust tools' installers are: the script does
nothing a person could not do by hand, the binary it installs is run right after anyway, and the
whole script is one function called on its last line, so a download cut short runs nothing. The
README gives the cautious form beside it (download, read, run), and the archives for those who
install by hand. **Not chosen**: editing the shell profile or the user's `PATH` (it would be
convenient, and it is a change to the person's system they did not ask for); a package manager
(Homebrew, Scoop, winget), later perhaps; `~/.local/bin` for the binary (the components must sit
beside it, and one directory is easier to remove whole).

## 6. The first five minutes

What exists, on one machine: boxes that talk over the loopback address, find each other with no
address typed (0054), and enter a mesh from a key file (0064). The smallest honest addition is a
key: **`brambled key new <file>`** draws 32 bytes from the operating system's generator
(`getrandom`), writes the owner secret text (0064) to `<file>`, which must not exist (never
overwritten), with mode `0600` on Unix (on Windows the file takes its folder's access, as 0064
says), and prints `key written file=<file> mesh=<mesh mark>`. The key is never printed. It is the
same text the page's Download key gives, so a tab given that file is in the same mesh.

Then (Linux and macOS; Windows has the same lines in PowerShell, in the README):

```sh
mkdir -p ~/.bramble/try && cd ~/.bramble/try
brambled key new owner.key
for n in 1 2 3; do brambled --dir box$n --box $n --daemon > box$n.log 2>&1 & done
for n in 1 2 3; do until grep -q '^host ready' box$n.log; do sleep 1; done; done
for n in 1 2 3; do brambled ctl box$n enter owner.key; done      # reply command=enter mesh=...
echo "put hello world" | brambled ctl box1
echo "get hello" | brambled ctl box3                              # ... value=world
for n in 1 2 3; do echo "host quit" | brambled ctl box$n; done
```

`crates/brambled/release/first-five.sh <bin dir>` runs exactly these, with waits and checks
(three `reply command=enter` with one mesh id; `value=world` on box 3 within 30 s; each box exits
0), and is what each release job runs against its archive.

Not added: any new user interface. `map` and `get` are the node's own lines.

## 7. What the README says

"Try it" gains a second part: install `brambled`, the one-liners, the cautious form, the first
five minutes, and in the same breath: one machine only for now (boxes talk over loopback), links
not encrypted, what the key file is (whoever holds it owns the mesh; the same key the page uses),
that this is a preview, and how to check a download (checksum; attestation). "There is nothing to
install yet" goes. "What is not there yet" keeps every line; only its first item gains that
`brambled` is released for five platforms, and that macOS and Windows have been run only on the
release workflow's runners.

## 8. What was checked here, and what only the workflow can show

Checked in the guest (x86_64 Linux): the components packed and their manifest; two archives for
`x86_64-unknown-linux-musl` made by `pack.sh` with two tags; the first five minutes against an
archive as unpacked (`first-five.sh`: three boxes, one mesh, `value=world` on the third, each
stopped, 9 s); a component changed by one byte refused at start, naming the file and both hashes;
`check-install.sh`: a named release installed through a pipe, an update to the newest, a wrong
checksum, an archive of another shape, an unknown platform and an unreadable or unreachable API
refused in words with nothing changed, half the script doing nothing; `shellcheck`, `sh -n` and
`dash -n`; `brambled`'s tests. Both ways of building the components: `pack.sh components` with
`--without-image` in a fresh target directory (76 s; no `wasmshim-images` directory made, nothing
of toybox or landley.net in its output; `bramble-terminal.wac` the one composition left out), and
from a full build's `target/components`: the same `SHA256SUMS`, byte for byte, of SHA-256
`474b1876...c5f11f`, the hash every archive here carried. On the Windows development machine: `brambled`'s tests, and
`install.ps1` against local files into a scratch directory (`check-install.ps1`) with the
first five minutes' PowerShell lines after it.

On Windows (the development machine, Windows PowerShell 5.1), with archives made by hand from a
debug build (no `+crt-static`; zipped by `Compress-Archive`): `check-install.ps1`, nine cases (a
named release, an update, a wrong checksum, another shape, an unreadable API, another
architecture, half the script through `iex` doing nothing, nothing in the home but `bin` and the
person's files, the user `Path` unchanged); the README's PowerShell lines, as written, three
boxes to `value=world` in 7 s and each stopped; `first-five.sh` under Git Bash, as the workflow
runs it there; `brambled`'s tests.

**Found there, and fixed:** Windows PowerShell put a UTF-8 byte order mark before a string it
piped to a program, so `"host quit" | brambled ctl box1` reached the node as an unknown command
and the box kept running; and a box stopped through `ctl` may reset the connection on Windows,
which the client took for an error. A console line is now read past a mark at its start, and the
client ends without an error on a reset (`tests/release.rs` checks both, on Windows and Linux).

Only the workflow's first manual run shows: the components job on GitHub's runner; the musl build
on `ubuntu-24.04-arm`; both macOS builds and their first five minutes (nothing of `brambled` has
run on macOS); the Windows build with `+crt-static` and its first five minutes under Git Bash; the
archives as uploaded artifacts. Only the first tag shows the attestation, `gh attestation
verify` against it, and the release itself; and only then can the one-liners be run against
GitHub as written.

## The owner's questions

1. **The first tag.** Recommended: `v0.1.0-preview.1`.
2. **Pre-release or not.** Recommended: pre-release, every release, while the README says
   preview; the installers take pre-releases.
3. **The pipe to a shell as the headline.** Recommended: yes, with the cautious form beside it.
4. **`~/.bramble` as the place.** Recommended: yes, `bin/` under it replaced on update, the rest
   the person's; `BRAMBLE_HOME` moves it.
5. **The Intel Mac build** while GitHub has Intel runners. Recommended: ship it, tested there.

## As built: the page's section (2026-12-07)

On the day the first release was cut (`v0.1.0-preview.1`, a pre-release), the owner asked for the
install to be on the page too. It is the mock-up's "Take it home" (`docs/target/playground.html`),
brought up to what holds now, the first block under the playground (`web/page/index.html`,
`#home`): the caption "Run it yourself", the heading, one paragraph (one command installs
`brambled`, the same boxes as a program on your machine; a preview, its boxes on the loopback
address only, so all on that one machine, their links not encrypted), three links (the README's
"`brambled` on your machine", the releases, the first five minutes) and one line on how a box
meets the page: it takes the key file "Expand mesh" downloads and is of the same mesh by its key,
but a box and a tab cannot reach each other yet. Beside them, the mock-up's terminal card: the
README's install line for the visitor's system, chosen from the browser's user agent
(`web/src/home.ts`: Windows the PowerShell line; macOS and Linux the `curl` line; a phone,
ChromeOS or anything unnamed both, with a word that it runs on a computer), the other behind a
switch in the card's bar, a Copy beside each that says it copied (or selects the line where the
clipboard is refused), and under it, when one line shows, the installer's own last lines (the
version line and the `PATH` line), cut where it shows "…". The header's link row names it first at a computer's width
and leaves it out on a phone, where the link below the stage, now "take it home · the bigger idea
· on this page ↓", names it.

From the mock-up, kept: the place, the caption, the heading, the card and its look (the page's
stylesheet already carried the mock-up's rules for it). Changed: its paragraph, which predated the
key; `brambled` alone as the command (an install comes first now); one Copy in the bar became one
beside each line, since a phone shows both; the switch added to the bar; the link line below the
stage drops "real packets" to name the section and stay short.

The page fetches nothing for it: no call to GitHub's API, no version number that could go stale,
nothing its content security policy would have to allow. **The lines cannot drift from the
README's**: `xtask web` stages the public README and its two installers in `web/inputs/public/`
(from `public/` here, from the root of the public tree), and `web/test/home.mjs`, part of
`pnpm test`, reads the two install lines out of that README and compares each Copy with them byte
for byte. It also checks that the links' places are the README's headings and words, that what
the card shows after each line is what that installer prints, where the section sits (below the
playground, not above the title, not in the header), the line chosen for a Windows, a macOS, a
Linux and a phone user agent, the switch, that the header's row and the card's bar stay one line
at 390 wide with nothing scrolling sideways, and that every page asked for its own files alone,
and the section, used, for nothing.

Not chosen: the newest release's version on the page (a request to GitHub from every visitor, and
a number that goes stale; for the phone’s app the build asks instead, below); a link between a tab and a box on the visitor's machine (not built:
the line says so rather than promising it).

## The phone's app (2026-12-29)

The owner asked for the Android app to be published by GitHub, and for the page to lead to it. The file is
`bramble-<tag>-android.apk` with its `.sha256`, on the release that has `brambled`'s archives, put there after them, so that a release
may be without one. "Take it home" has a third system for it, Android: chosen by itself on an Android phone, a tap away
elsewhere; the file with its version and size, that Android asks before it installs, and how to join. All else is in the README's
"On your phone".

- **The page still asks nobody.** `pages.yml` asks GitHub, as it builds, for the newest release that has such a file
  (`releases/latest` finds no pre-release), and gives the build its address and size (`BRAMBLE_APK`, `BRAMBLE_APK_BYTES`;
  `web/scripts/apk.mjs` takes a release's own file of one version and nothing else). None, or no answer: the page is built without a
  word of Android, and an Android phone is shown the two lines for a computer, as before.
- **The page is built again when a release is done**: `pages.yml` runs at the end of the workflow `release` too, since a release made with a
  workflow's own token starts none. Only after one that a tag started and that succeeded. The end of any other builds nothing, and
  stands outside the one-at-a-time group, where it would take the place of a push that waits. It needs no permission that the workflow
  did not have: reading the repository's releases is `contents: read`.

Not chosen: an address without a version (`releases/latest/download/…` leaves out pre-releases, and all of ours are); the
file served by the page itself (tens of megabytes in each build, and a second place to trust).

## The licences of others (2026-12-29)

Every archive released until now holds programs made of some 300 crates, and Bramble's two licences alone. MIT, BSD, ISC and the others ask one thing of
who passes a binary on: that their text, and the names in it, go along. From the next release on each archive, the app kit and the APK (0126) has them in one
file, `THIRD-PARTY-LICENCES`.

`cargo run -p xtask -- licences` makes it, and `pack.sh` and `xtask android` call that; nobody keeps it by hand. It takes the crates that `cargo tree` has for the
binary and for each component beside it (their build and their tests left out), each crate's own files from cargo's sources, and the crates in Rust's own library from
the file that comes with the compiler. The same words are there once, under all the names. The same input gives the same bytes on any system.

**It fails**, and so does the release, at a crate that says no licence, one on no list of ours (`ALLOWED`), or one without a text. What carries none
is said in `xtask/licences/by-hand.txt`, with where its text comes from. So a crate that asks for more does not come in unseen.

What it found: 25 crates that carry no text of the licence they say; four crates in Rust's library that the compiler's own file leaves out (`addr2line`, `adler2`,
`miniz_oxide`, `object`); and what no lock file knows, since it is C: wasi-libc in every component, musl in the Linux archives, LLVM's libunwind and compiler-rt.

Not chosen: `cargo-about` or `cargo-deny` (a tool more to install and pin, which knows neither the components nor Rust's library); a list of names with links (the
licences ask for the text).

Open: the archives of the releases before are as they were.

**The page** serves binaries too, and has the same file beside it, `licences.txt`, which one word in its footer leads to; nothing asks for it before
that. It is made in two steps. `cargo run -p xtask -- licences <file> page`, which `xtask web` runs, has the components, wasmnet's page simulator and what is in the
terminal's image; the page's build (`web/scripts/licences.mjs`) adds each npm package of which it took a file, by the package's own texts and the same
list of licences.

- **A program that others built** (toybox and curl, in that image) says nothing of itself to a tool. `PROGRAMS` in `xtask/src/licences.rs` has what each is made
  of, by the SHA-256 that the recipe pins, as read in the file: this curl 8.11.0 holds OpenSSL 1.1.1t, libssh2 1.9.0, nghttp2 1.43.0, zlib 1.2.12 and musl. A recipe that takes
  another file stops the build until somebody has read that one.
- **OpenSSL's licence before version 3** wants more than its text along: a sentence of its own, and one naming Eric Young, wherever the program goes and in any
  advertisement of what it does. They are the file's first lines. That licence and curl's own are taken for that one program by name (`FOR_ONE`), and are on no list. Nothing in either program
  wants its source offered: GCC's parts in them come with an exception that asks nothing.
- **WebAssembly in an npm package** is made of crates that npm does not know: the translator's, of 60 and more (oxc, wasm-tools, ICU's tables). The package has jco's licence and
  not one of theirs, so what it was made of is a text of its own, `web/licences/<package>-<version>.txt`. A package with WebAssembly in it and no such text for its version stops the
  build. `licences <file> of <workspace> <target> <package>...` makes one from the package's source; `web/README.md` says how. For the translator it lists 151
  crates, among them each of the 62 that the modules' own strings name. Oxc's crates carry no text, and say in their source what they took from others: those texts are in
  `xtask/licences`, from the commits named there. Rust's library in those modules is of another compiler than ours; its texts are those of ours, beside them in the file.
