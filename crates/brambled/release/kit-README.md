# The app kit of a Bramble release

What building an app for the boxes of one release needs, and nothing of the system's source
(decision 0068). `RELEASE` names the release it goes with: its tag, its commit and the SHA-256 of
its `components/SHA256SUMS`, which `brambled --version` prints as `components=`. Check the kit
with `sha256sum -c SHA256SUMS` in this directory.

- `wit/`: the interfaces an app's component may import (`bramble:node`, as `node.wit` says, and
  the WASI and wasmnet packages under `deps/`). An app's bindings name a world of `node.wit`
  (Pages: `bramble:node/app-pages@0.1.0`).
- `netstack.wasm`: wasmnet's netstack, which every app's image holds beside the app.
- `compositions/`: the recipes of the release's apps' images. An app of another name takes one
  as it is and changes the names in it.

An app is a WASI 0.3 component exporting `wasi:cli/run`, built by cargo for `wasm32-wasip2`
(`rustup target add wasm32-wasip2`), then composed with the netstack by `wac` (`cargo install
--locked wac-cli@0.12.0`):

```sh
cargo build --release --target wasm32-wasip2
wac compose compositions/bramble-app-pages.wac \
  --dep wasmnet:netstack=netstack.wasm \
  --dep bramble:app-pages=<your target>/wasm32-wasip2/release/bramble_app_pages.wasm \
  -o node-bramble-app-mine.wasm
```

The boxes of the release run it from their store, by its SHA-256 (decision 0070): the owner puts
it there and applies a Deployment naming it, through any running box, with the key file the
boxes were entered with:

```sh
brambled ctl boxes/one image owner.key node-bramble-app-mine.wasm --apply mine.json
```

`mine.json` is a Deployment whose image is `{image}`, which the tool replaces by the component's
`sha256:<hex>` (the README of `brambled` in the repository has one). The tool prints what the box
said (`response ... status=200 ack=safe ...`, then `reply command=app-apply ...`). Each box asked
to run a replica reads the image from the store, checks it against its name and runs it; no box
restarts. After a change, build and compose again and run the same command: a new image, a new
hash, and the boxes move to it.

To look at it, on a box's console:

```text
host visit get g1 203.0.113.1:80 / host=<the Deployment's name> body=head
```

and the answer comes back as `host v<n> response id=g1 ... status=200 ... body=...`.

Licensed under either of Apache-2.0 (`LICENSE-APACHE`) or MIT (`LICENSE-MIT`), at your option. What others wrote of
`netstack.wasm` is under its own licences: `THIRD-PARTY-LICENCES`.
