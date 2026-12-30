# Make an app

[Bramble](../README.md) · [Run a mesh](running-bramble.md) · [How it works](how-it-works.md)

An app is one `.wasm` file. It runs on whichever box of your mesh has room, and it opens on every device you own. You can write one on the box it will run on, a phone
included.

## In JavaScript, in five minutes

Two files. `app.json` names it:

```json
{ "name": "visits" }
```

`server.js` answers:

```js
host.serve(async () => {
  const n = 1 + Number(await store.get("n"));
  await store.put("n", String(n));
  return new Response(`Visit ${n}`);
});
```

At your box's workbench:

```sh
dev test        # runs your *.test.js on the engine the app will run on
deploy          # builds it, puts it on the mesh and prints its address
```

Open the address. Then pull that box's plug and open it again: the count goes on, because `store` lives in the mesh and not on the box.

Put a page in `public/index.html`, and it is served as it is. `dev guide app` shows a whole small app with a page, a server and its tests; it is
[`devenvs/javascript/notes`](../devenvs/javascript/notes) here. There is no npm and nothing to install.

### Get a workbench

A **workbench** is a terminal on your box, and a **development environment** goes beside it. Each is one file, built from this repository:

```sh
rustup target add aarch64-unknown-linux-musl          # once
cargo run -p xtask -- build
cargo run --release -p xtask -- shell shell.wasm
cargo run --release -p xtask -- javascript javascript.wasm
```

| Your box | Give it both files |
|---|---|
| **Phone, or the program in a window** | Open each file with Bramble, or use its add button |
| **`brambled`** | `brambled --dir box --box 1 --localhost 47080 --way-out any --workbench shell.wasm`, then `brambled ctl box devenv add javascript.wasm` and start it once more. `brambled ctl box workbench address` prints where it opens |

## One that draws

<a href="https://backkem.github.io/bramble/#fireflies"><img src="assets/fireflies.jpg" width="100%" alt="The same fireflies over a lake at night on a laptop, a phone and a desktop computer"></a>

A **view** is an app that draws with your GPU and answers to fingers, mouse and keys. The same file runs in a browser tab, on a phone and in a window: what
each one lends it is said in one short interface, on top of WASI's own [`wasi:webgpu`](https://github.com/WebAssembly/wasi-webgpu):

```wit
world graphical {
  include wasi:webgpu/imports@0.3.0-rc.2;
  import host;
  export view;
}
```

Start from one of ours, in Rust:

```sh
cargo run -p xtask -- view bramble-app-fireflies      # a file you can give to anybody
```

- **In the playground**: the **+** beside the noticeboard.
- **On a phone or in a window**: open the file with Bramble.

[Fireflies](../apps/fireflies) and [Thicket](../apps/thicket), a game, are both small enough to read in one sitting.
[`screen.wit`](../wit/screen/screen.wit) is the whole interface.

## What goes where

- **The app travels.** Deploy a new version, and every device opens that one next.
- **What `store` keeps is the mesh's**, on at least two boxes when you have two.
- **What a view keeps for itself stays on the device**: a high score on your phone is your phone's.

One file, a phone, a laptop and a browser tab: how does it know what to do in each? It never asks. **[How an app travels →](how-an-app-travels.md)**
