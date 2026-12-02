<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/bramble-banner-dark.svg">
    <img src="docs/assets/bramble-banner-light.svg" alt="Bramble: arching bramble canes whose blackberries are the nodes of a compute mesh" width="100%">
  </picture>
</p>

# Bramble

**The computers you own, working as one: a personal compute mesh with no master.**

Bramble joins mismatched machines into one mesh: home servers, an old laptop, later a phone or a
browser tab, in one room or at two places joined over the internet. Your apps and data belong
to the mesh, not to any one machine. Pull a plug, or cut the places apart, and what is left
keeps working, then catches up when it is back.

> [!NOTE]
> **Bramble runs in a browser tab, and nowhere else yet.** The node is built and tested, but
> only on a simulated network; nothing has run on real hardware, and there is nothing to
> install. What it does not do yet is listed [below](#what-is-not-there-yet), once.

## Try it

**[Open the playground](https://backkem.github.io/bramble/)** in a Chromium-based browser
(Chrome, Edge, Brave and the like: the page needs WebAssembly's JSPI, which other browsers do
not have yet).

## The ethos

Modern infrastructure relies on centralizing power, both physically and computationally. The
"smart home" is a brittle leash tethered to a megacorp's servers. The traditional "homelab" is a
fragile stack of static IPs, subnets, and strict-consensus clusters that panic the moment a
router reboots.

Bramble is designed for digital permaculture. It assumes networks will partition, power will
fluctuate, and hardware will be whatever you could scavenge or buy cheap. No cloud, no central
master, no quorum to lose: each box decides for itself from what the mesh shares, and the mesh
heals around what is missing.

**Bramble is meant to be:** a self-hosted place for your own automation, data and apps, on
hardware you own, of any kind; with no central servers and no phoning home.

**Bramble is not:** an incentivized global network or a community grid on someone else's
hardware; a global CDN or a replacement for AWS; a system for strict, microsecond consensus. And
it is not going to text you asking to update your subscription.

The design notes in [`docs/`](docs/README.md) say where it is going, and mark what is still
intent.

## What is built

All of it is WebAssembly components on WASI 0.3 and Rust crates beneath them, built and tested
on [wasmnet](https://github.com/backkem/wasmnet)'s simulated network; the playground runs the
same components in a tab and shows most of it:

- **Membership.** Each node has its own key. The first box is claimed and founds the mesh; others
  join with an invite from any member. Who is in is a set of signed grants that every member
  resolves the same way. No node is in charge.
- **Gossip.** Grants spread, and every member knows who is up, suspect or down, also through
  others.
- **A shared map.** A small replicated map the members share, last writer wins, repaired after a
  split. Desired state lives here.
- **A store.** Whole objects by content, kept on at least two boxes and readable from any, copied
  again when a box is lost; served to apps over HTTP in the shape of S3, with a second answer,
  `safe`, once two boxes hold the object.
- **Apps.** An owner applies an app as a Kubernetes-shaped Deployment on any box; every box's
  reconciler works out the same placement on its own, and its app host runs each replica as a
  device of its own, on an app network with a subnet per box and a layer 7 router in every node.
  Two apps: Pages (static pages from the store) and the noticeboard (the first that writes).
- **Places.** Boxes at two places behind home routers reach each other over tunnels, directly
  or through a member both can reach; an app's replicas and an object's copies are spread over
  the places, so each side keeps working when they are cut apart.
- **A way in.** A visitor on a place's LAN reaches an app by its name, `noticeboard.local`, at an
  address that moves to a live box when the one holding it goes.
- **Devices that come and go.** A box may say it is low power or may disappear (a phone, a tab);
  it is then used only when its place has nothing else.

| Crate | What it is |
|---|---|
| [`bramble-membership`](crates/bramble-membership) | Who is in: node keys, signed grants, and the member set they resolve to. |
| [`bramble-gossip`](crates/bramble-gossip) | How grants spread and who is alive: one sans-IO state machine per node. |
| [`bramble-state`](crates/bramble-state) | The replicated map the members share: last writer wins, owned keys, repair by digest tree. |
| [`bramble-store`](crates/bramble-store) | Whole objects by content on at least two boxes: placement by rendezvous hashing, copies pulled, the index in the map. |
| [`bramble-apps`](crates/bramble-apps) | Which app replicas each box runs, from Deployment-shaped desired state: one reconciler per node, no master. |
| [`components/bramble-node`](components/bramble-node) | The node: the machines above on links between nodes (`karyon_p2p`), the store's HTTP interface, the app network and its layer 7 router, the app host, a place's way in; commands on stdin, events on stdout. |
| [`components/bramble-disk`](components/bramble-disk) | A box's two disks as the node asks for them, over wasmnet's disks. |
| [`components/bramble-fabric`](components/bramble-fabric) | The box's router and devices as the node asks for them, over wasmnet's interface for controllers. |
| [`components/bramble-front`](components/bramble-front) | A place's way in: answers apps' LAN names by Multicast DNS and relays each visitor to its box. |
| [`components/bramble-facts`](components/bramble-facts), [`bramble-appnet`](components/bramble-appnet) | What a box says about itself, and the app network's records, in the shared map, with their bytes. |
| [`components/bramble-client`](components/bramble-client) | A client device for the store's interface; the visitor's browser on the page. |
| [`components/karyon-wasi`](components/karyon-wasi) | [karyon](https://github.com/karyontech/karyon)'s runtime and TCP transport inside a WASI 0.3 component, and a transport by which peers prove their node ids. |
| [`apps/pages`](apps/pages), [`apps/noticeboard`](apps/noticeboard) | The two apps, `bramble-app-pages` and `bramble-app-noticeboard`. |
| [`web/`](web) | The playground: the components above, in a tab. |

The protocol crates are sans-IO and `no_std`: the caller supplies time, randomness and storage,
so the same code runs in a component and in a test, and its bytes are fixed by hand-written,
versioned encodings with golden vectors. [`docs/protocol.md`](docs/protocol.md) has the wire
formats, [`docs/glossary.md`](docs/glossary.md) the words, and
[`docs/decisions/`](docs/decisions) why each part is as it is, with what was measured.

## What is not there yet

Said once, here:

- **Nothing has run on real hardware.** There is no host program for a real machine yet; the
  node runs only on wasmnet's simulated network, in tests and in a tab. One command that starts
  a node of your own is the next step, not a promise.
- **Links are not encrypted.** Each end proves its node id when a link opens; after that the
  traffic has no encryption and no integrity.
- **The store's HTTP interface has no authentication.** Anything that can reach it can read and
  write. The noticeboard has none either.
- **A member cannot be removed.** Membership only grows for now.
- **Boxes do not find each other on their own.** A new box is told a member's address when it is
  set up; discovery on the LAN (mDNS between nodes) is not built.
- **A request in flight when a place is cut off is lost**; the visitor's next one is answered.
- **The tab is for looking, not for keeping.** The simulated network keeps only the newest of
  what it records (each cable's packets, the boxes' lines, a laptop's screen), and the run starts
  afresh when the tab is closed. Left alone for half an hour at the default pace with four boxes
  and the machine room open, it kept answering and its memory stayed flat after the first few
  minutes; longer than that has not been measured. It runs in Chromium-based browsers only.
- **The seeded simulator and the scenario tests are not published yet.** They are the strongest
  evidence that the protocols hold, and still changing; the decision records cite what they
  measured.

## How it fits with wasmnet and wasmshim

Bramble is built on two projects you can try on their own:

- **[wasmnet](https://github.com/backkem/wasmnet)** is the network fabric: links, switches,
  routers and a TCP/IP stack, all WebAssembly components, on virtual or paced time. A Bramble
  node always sits on wasmnet's network; in the tab and in the tests the whole network is
  simulated, and a real host would wire that network to a real one. It is also how Bramble is
  tested, with every run reproducible. ([demo](https://backkem.github.io/wasmnet/))
- **[wasmshim](https://github.com/backkem/wasmshim)** brings unmodified ARM64 Linux programs onto
  the fabric as components, with no kernel. Bramble's own node needs none of it; it is for the
  software you already have. ([demo](https://backkem.github.io/wasmshim/))

The page loads the components with the web kit of
[codelib](https://github.com/backkem/codelib), which transpiles them for the browser.

## Build and check

You need Rust (the version in `rust-toolchain.toml`, which `rustup` installs) and three tools at
the versions the pinned wasmnet uses:

```sh
cargo install --locked wasmtime-cli@50.0.1 wasm-tools@1.261.0 wac-cli@0.12.0
cargo run -p xtask -- build     # wasmnet's network components and ours, composed and validated
cargo test --workspace
```

[`AGENTS.md`](AGENTS.md) lists every check (lints, the tests run as wasm inside wasmtime, the
docs) and the rules the code follows. The page needs Node 24 and a Chromium as well:

```sh
cargo run -p xtask -- web       # the components and wasmnet's page simulator, staged in web/
cd web && npm ci && npm run build && npm test
npm run serve                   # http://127.0.0.1:8080/bramble/
```

The first build fetches wasmnet at its pinned revision and builds its components, which takes a
few minutes.

## Contribute

Ideas, questions and holes in the design are welcome in
[Discussions](https://github.com/backkem/bramble/discussions), and pull requests in the usual
way; [`AGENTS.md`](AGENTS.md) has the rules for both. We value simplicity, offline-first
reliability, and code that doesn't wake us up at 3 AM.

Licensed under either of [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.

*Plant the seed. Let the bramble grow.*
