# brambled

The native host of a [Bramble](https://github.com/backkem/bramble) box: one process per box, the
composed node in it. This is a preview: by itself a box talks over the loopback address only, to
the other boxes on this machine, and those links are not encrypted. With `--meet` it also links,
through a relay, to the tabs and boxes of its key elsewhere.

- `brambled` (`brambled.exe`): the program. `brambled --version` prints its release, its commit
  and the SHA-256 of `components/SHA256SUMS`.
- `components/`: the WebAssembly components a box runs, and `SHA256SUMS`, their SHA-256. The
  program reads them from beside itself and refuses to start if they are not the ones it was
  released with. Check them yourself with `sha256sum -c SHA256SUMS` (on macOS
  `shasum -a 256 -c SHA256SUMS`), in that directory.

**Upgrading**: from v0.1.0-preview.4 one box at a time, with nothing to type. From an earlier release `UPGRADING.md`,
beside this file, says how (one command at one box for a mesh entered with an owner key).

The first five minutes, the key file and what is not there yet are in the repository's README;
the program's commands are in `crates/brambled/README.md` there. What a box compiles from its
components is kept in your own cache directory (`%LOCALAPPDATA%\bramble\compile-cache`,
`~/Library/Caches/bramble/compile-cache` or `~/.cache/bramble/compile-cache`) so that it starts
faster the next time; `--compile-cache off` keeps nothing. To remove it, delete this directory and
that one.

**A model provider's key** (`brambled ctl <dir> secret`, `--allow`; in `crates/brambled/README.md`).
Before a key reaches a box, in the provider's console: make a workspace for the agent alone, give
it a monthly spend limit and rate limits, small at first, and make a key of that workspace, never
one of the organisation's. Deleting that key in the console is how it is taken back, from every
copy at once. The box keeps the key in `<dir>/secrets/`, so a copy of the box's directory carries
it. On Unix the file is for the box's user alone, and a box refuses to start otherwise; **on
Windows its permissions are not checked**: keep the box's directory in your own profile.

A box's sign-in device (decision 0091) is no part of a release: it is a component its owner
brings, put into a box's store with `brambled ctl <dir> image` and started with `--sign-in
sha256:<its SHA-256> --sign-in-host <host>:<port>`; `crates/brambled/README.md` says how.

Licensed under either of Apache-2.0 (`LICENSE-APACHE`) or MIT (`LICENSE-MIT`), at your option. What others wrote and this
holds is under its own licences: `THIRD-PARTY-LICENCES`.
