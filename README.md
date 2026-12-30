<h1 align="center">Bramble</h1>

<p align="center"><b>The computers you own, working as one.</b></p>

<p align="center">
  <a href="https://backkem.github.io/bramble/#playground"><b>Pull a plug in your browser</b></a> &nbsp;·&nbsp;
  <a href="#on-your-phone">Get it on your phone</a> &nbsp;·&nbsp;
  <a href="#brambled-on-your-machine">Run a box</a> &nbsp;·&nbsp;
  <a href="docs/make-an-app.md">Make an app</a>
</p>

<a href="https://backkem.github.io/bramble/"><img src="docs/assets/pull-the-plug.webp" width="100%" alt="A laptop, a home server and a phone share one noticeboard. The server's plug is pulled and the laptop takes over. A note arrives from the phone. The server comes back and catches up."></a>

An old laptop, a home server, the phone in your pocket. Bramble joins them into one mesh that runs your apps and keeps your
data. There is no master. Each box works out for itself what to run and what to copy, so when one goes, the others carry on.

## Try it

**[Open the playground](https://backkem.github.io/bramble/#playground)** (Chrome, Edge or another Chromium browser). Three boxes start in your tab, running the
same components as a real one. Write a note, pull the plug on the box that serves it, and look again.

Then bring in something real. **Expand mesh** in the playground joins your phone, another tab or a box on your desk to the mesh in
that tab. Close the tab, and what you wrote is still on the others.

## One app, every screen

<a href="docs/make-an-app.md"><img src="docs/assets/fireflies.webp" width="100%" alt="An app that draws fireflies over a lake goes from a phone to the mesh, and opens in a laptop's browser and in a window on a desktop computer. The phone goes offline and both keep running."></a>

Make it on your phone. Open it on your laptop. The mesh carries the app, and each device draws it on its own GPU.

[**Chase the fireflies**](https://backkem.github.io/bramble/#fireflies) in your browser, [read how they are drawn](apps/fireflies), or write an app of your own on the
box it will run on:

```js
host.serve(async () => {
  const n = 1 + Number(await store.get("n"));
  await store.put("n", String(n));
  return new Response(`Visit ${n}`);
});
```

Type `deploy`, and it has an address on every device you own.

**[Make an app →](docs/make-an-app.md)**

Nothing is built for the laptop, and nothing is installed on it. **[How an app travels →](docs/how-an-app-travels.md)**

## Take it home

### On your phone

For Android 14 or newer. Install the `.apk` from the newest [release](https://github.com/backkem/bramble/releases), open the playground on a computer, choose
**Expand mesh**, **Add a device**, and scan the code. Both screens show the same short code; say yes, and your phone is in.

### `brambled` on your machine

A box as a small program for Linux, macOS and Windows. It installs into `~/.bramble` and asks for no administrator rights.

Linux and macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/backkem/bramble/main/install.sh | sh
```

Windows, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/backkem/bramble/main/install.ps1 | iex
```

Now join it to the mesh in your tab. Start a box:

```sh
brambled --dir box --box 1 --meet https://siggy.backkem.me --way-out 'any,loopback'
```

In the playground choose **Expand mesh**, **Add a device**, **Copy code**. In a second terminal, run this and paste the code:

```sh
brambled ctl box join
```

Both sides show the same short code; say yes in the tab. Write a note, close the tab: the box has it.

<details>
<summary>Or bring it in with the mesh's key</summary>

**Expand mesh**, **Download key** saves a file. Whoever holds it owns the mesh. On Linux and macOS:

```sh
chmod 600 bramble-owner-<mark>.key && brambled ctl box enter bramble-owner-<mark>.key
```

On Windows:

```powershell
brambled ctl box enter bramble-owner-<mark>.key
```

</details>

**[The first five minutes](docs/running-bramble.md#three-boxes-one-mesh)**: three boxes on one machine, a value put on one and read on another.
Keep a mesh on machines and networks you trust; [Security](docs/security.md) says who can read and write what.

### In a window

[`app/desktop`](app/desktop) is Bramble as a program for your computer: the mesh's apps, apps that draw on your graphics card, and a workbench to make them in.
(On Windows, built from this source: [three commands](app/desktop#build-and-start-it).)

## What is inside

Follow a note from your finger to its second copy in **[How it works](docs/how-it-works.md)**.

| | |
|---|---|
| **[Run a mesh](docs/running-bramble.md)** | Install, join, name, update, remove |
| **[Make an app](docs/make-an-app.md)** | In JavaScript at the workbench, or one that draws |
| **[How an app travels](docs/how-an-app-travels.md)** | One file on every device: what it is given, what it keeps |
| **[Security](docs/security.md)** | Keys, and who can do what |
| **[Decisions](docs/decisions/README.md)** | Why each part is as it is, with what was measured |

Bramble stands on two projects with playgrounds of their own: **[wasmnet](https://github.com/backkem/wasmnet)**, a network made of
WebAssembly ([wire one up](https://backkem.github.io/wasmnet/)), and **[wasmshim](https://github.com/backkem/wasmshim)**, Linux programs without a
Linux ([open its shell](https://backkem.github.io/wasmshim/)).

## Build it

```sh
cargo install --locked wasmtime-cli@50.0.1 wasm-tools@1.261.0 wac-cli@0.12.0
cargo run -p xtask -- build
cargo test --workspace
```

[`AGENTS.md`](AGENTS.md) has every check and the rules the code follows. Questions, ideas and holes in the design go to
[Discussions](https://github.com/backkem/bramble/discussions); pull requests are welcome.

Licensed under either of [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.
