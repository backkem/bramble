# brambled

The native host of a [Bramble](https://github.com/backkem/bramble) box: one process per box, the
composed node in it. This is a preview: boxes talk over the loopback address only, so every box
is on this machine, and the links between them are not encrypted.

- `brambled` (`brambled.exe`): the program. `brambled --version` prints its release, its commit
  and the SHA-256 of `components/SHA256SUMS`.
- `components/`: the WebAssembly components a box runs, and `SHA256SUMS`, their SHA-256. The
  program reads them from beside itself and refuses to start if they are not the ones it was
  released with. Check them yourself with `sha256sum -c SHA256SUMS` (on macOS
  `shasum -a 256 -c SHA256SUMS`), in that directory.

The first five minutes, the key file and what is not there yet are in the repository's README;
the program's commands are in `crates/brambled/README.md` there. To remove it, delete this
directory.

Licensed under either of Apache-2.0 (`LICENSE-APACHE`) or MIT (`LICENSE-MIT`), at your option.
