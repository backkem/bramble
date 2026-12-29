<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/bramble-banner-dark.svg">
    <img src="docs/assets/bramble-banner-light.svg" alt="Bramble: arching bramble canes whose blackberries are the nodes of a compute mesh" width="100%">
  </picture>
</p>

# Bramble

**The computers you own, working as one: a personal compute mesh with no master.**

Bramble joins mismatched machines into one mesh: home servers, an old laptop, a phone or a
browser tab, in one room or at two places joined over the internet. Your apps and data belong
to the mesh, not to any one machine. Pull a plug, or cut the places apart, and what is left
keeps working, then catches up when it is back.

> [!NOTE]
> **Bramble is a preview: it runs in a browser tab, and as a program on one machine.** The node is
> built and tested on a simulated network. A first host program, `brambled`, runs the same node as
> a native process, and can be [installed](#brambled-on-your-machine) to run several boxes on one
> machine, and to join a box to your tabs. Boxes on one machine talk over its loopback address,
> their links not encrypted; a box started with `--meet` also links, through a relay, to the tabs
> and boxes of its key elsewhere. Its store takes writes through its HTTP interface from the owner's key alone but reads from anyone
> who can reach it. What it does not do yet is listed [below](#what-is-not-there-yet), once.

## Try it

**[Open the playground](https://backkem.github.io/bramble/)** in a Chromium-based browser
(Chrome, Edge, Brave and the like: the page needs WebAssembly's JSPI, which other browsers do
not have yet).

Beside the noticeboard, a second tab holds **Thicket**, a small game and the first app of Bramble's that
draws: a WebAssembly component that is given a screen, input and the GPU, by the proposed WASI
interface `wasi:webgpu`, but no network and no disk ([how](docs/decisions/0098-a-view-and-its-screen.md)). It runs in the page
and not yet on the mesh, and it is loaded when you open its tab.

Every tab's mesh belongs to a key, made when the tab opens. To make two tabs one mesh, give the
second the first one's key: **Expand mesh** (top right) in the first, **Copy key** or **Download
key**; then Expand mesh in another tab or on another device, and paste it, or open the file,
under **Bring in a key**. Or log in with the same passkey in both; the passkey belongs to the
name the page is served under, `backkem.github.io`, which every project page of that account
shares: any of them can ask the passkey for the same secret, or open this page in a frame and act
in it as the page itself, the key it holds included. Tabs that hold one key find
each other through a relay and then talk directly; the mesh lives on when the tab that started it
closes. The tab that shares its key starts its boxes again as the mesh's first place and keeps
its notes; a tab that takes another key starts again in that mesh, and what it held stays
behind. The key is never shown on the page, and the page stores no secret: the key is in the
tab's memory while the tab is open, and a reload makes a new key (a new mesh), forgets an
imported one (import it again), or asks the passkey again (one tap). Whoever holds the key owns the mesh: keep it as you would a password. A `brambled` box
takes the same key file (`brambled ctl <dir> enter <file>`, `crates/brambled`).

### `brambled` on your machine

`brambled` runs a box as a process: the same node as the page's, its state kept in files. It is a
preview, released for Linux (x86_64 and arm64, one static binary for any distribution), macOS
(Intel and Apple silicon) and Windows (x86_64). **By itself a box talks over the loopback
address only, to the other boxes on this machine, and those links are not encrypted.** With
`--meet` it also meets your tabs and boxes elsewhere ([below](#a-box-and-your-tab-one-mesh)). It installs into one directory, `~/.bramble`, and asks for no administrator rights.

On Linux or macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/backkem/bramble/main/install.sh | sh
```

On Windows, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/backkem/bramble/main/install.ps1 | iex
```

The installer works out your platform, downloads the newest release from this repository's
[Releases](https://github.com/backkem/bramble/releases) with its SHA-256, refuses it if the two do
not agree, checks that it starts, and puts it in `~/.bramble/bin`. It changes no profile and no
setting: it prints the line that puts `brambled` on your `PATH` for the shell you are in. Run it
again to update. `BRAMBLE_VERSION` names a release instead of the newest, `BRAMBLE_HOME` another
directory. To remove everything, delete `~/.bramble`.

The cautious way is to read the script before it runs:

```sh
curl -fsSLO https://raw.githubusercontent.com/backkem/bramble/main/install.sh
less install.sh
sh install.sh
```
```powershell
irm https://raw.githubusercontent.com/backkem/bramble/main/install.ps1 -OutFile install.ps1
notepad install.ps1
powershell -ExecutionPolicy Bypass -File install.ps1    # this run only; no setting changes
```

Or by hand: download `brambled-<version>-<platform>.tar.gz` (`.zip` on Windows) and its
`.sha256` from the release, compare the archive's SHA-256 with the file's, and unpack it anywhere;
`brambled` reads the components beside it. **What the checks prove:** the `.sha256` comes from the
same place as the archive, so it proves the download is whole, not who made it. Each archive also
has a build provenance attestation, signed through Sigstore, which says that this repository's
`release` workflow built it from the commit it names; check it with the GitHub CLI:
`gh attestation verify <archive> --repo backkem/bramble`. Neither says the code is safe: that is
for you to read. The binaries are not signed by a developer identity: macOS stops one fetched by
a browser ("cannot be opened because the developer cannot be verified"; the installer's copy,
fetched by `curl`, is not stopped), and `xattr -dr com.apple.quarantine <unpacked directory>` lets it run;
Windows SmartScreen may say "Windows protected your PC" for a file a browser fetched (More info,
Run anyway), and an antivirus may hold a new unsigned program until it has seen it. The installer's
copies carry no such mark.

**The first five minutes**: a key, three boxes on this machine, one mesh. `brambled key new`
makes an owner key and writes it to a new file; it never prints it. **Whoever holds that file
owns the mesh**: it is the same kind of key the page's **Download key** gives, so a tab given it
joins the same mesh. On Linux and macOS the file is readable by you alone (`ctl enter` refuses
it otherwise); on Windows it has the folder's access, and nothing checks it.

On Linux or macOS, after the `export PATH=...` line the installer printed:

```sh
mkdir -p ~/.bramble/try && cd ~/.bramble/try
brambled key new owner.key                         # key written file=owner.key mesh=<8 hex>
for n in 1 2 3; do brambled --dir box$n --box $n --daemon > box$n.log 2>&1 & done
for n in 1 2 3; do until grep -q '^host ready' box$n.log; do sleep 1; done; done  # a few seconds
for n in 1 2 3; do brambled ctl box$n enter owner.key; done   # reply command=enter mesh=...
echo "put hello world" | brambled ctl box1
echo "get hello" | brambled ctl box3               # reply command=get key=hello ... value=world
for n in 1 2 3; do echo "host quit" | brambled ctl box$n; done
```

On Windows, in Windows PowerShell or PowerShell 7, after the `$env:Path = ...` line the
installer printed:

```powershell
New-Item -ItemType Directory -Force "$HOME\.bramble\try" | Out-Null; Set-Location "$HOME\.bramble\try"
brambled key new owner.key
foreach ($n in 1..3) { Start-Process brambled "--dir box$n --box $n --daemon" -NoNewWindow -RedirectStandardOutput "box$n.log" }
foreach ($n in 1..3) { while (-not (Select-String -Quiet '^host ready' "box$n.log" -ErrorAction SilentlyContinue)) { Start-Sleep 1 } }
foreach ($n in 1..3) { brambled ctl "box$n" enter owner.key }
"put hello world" | brambled ctl box1
"get hello" | brambled ctl box3
foreach ($n in 1..3) { "host quit" | brambled ctl "box$n" }
```

The boxes found each other with no address typed, and the value put on the first is read on the
third. `brambled ctl <dir>` alone is a box's console: `map`, `put`, `get`, `id`, and the app
commands of [`crates/brambled`](crates/brambled), which says more of what a box is. A box is its
directory: started again with the same `--dir` and `--box`, it is the same box, still in the
mesh. The key is needed once per box: afterwards, keep it as you would a password, and delete
`owner.key` if it is only a try.

#### A box and your tab, one mesh

Start a box that meets at the playground's relay, then, in
another terminal where the playground's **Expand mesh**, **Download key** saved the tab's key,
give the box that key:

```sh
brambled --dir box --box 1 --meet https://siggy.backkem.me --way-out 'any,loopback'
chmod 600 bramble-owner-<mark>.key && brambled ctl box enter bramble-owner-<mark>.key
```
```powershell
brambled --dir box --box 1 --meet https://siggy.backkem.me --way-out 'any,loopback'
brambled ctl box enter bramble-owner-<mark>.key
```

`<mark>` is the key's mark, in the file's name; `chmod 600` because a key file is for its owner
alone, and `brambled` refuses one others can read.

The tab and the box link and are one mesh: a note written in the tab is copied to the box, and
stays there when the tab closes. `--way-out 'any,loopback'` lets the box reach the relay and a
browser on the same machine; [`crates/brambled`](crates/brambled) ("Meeting your tabs") says what
it grants, and what a browser on another machine needs.

The key need not leave the tab: in **Expand mesh**, **Add a phone** shows a code for one use, and
**Copy code** copies its text. `brambled ctl box join` takes it, for a box started as above
that is in no mesh yet. Both sides show the same short code; the box is in once you say yes in the tab.

**Your apps in this machine's browser.** With `--localhost 47080` a box opens every app of its mesh
at `http://<name>.localhost:47080/`, on this machine alone, whichever box runs it: a noticeboard
that runs in your tab is at `http://noticeboard.localhost:47080/`.

**Make an app where it runs.** A box can have a **workbench**, a small Linux whose terminal is a page in this machine's browser, and
beside it a **development environment**, one file. JavaScript's is in this tree: at the workbench `dev guide app` shows a small one,
`dev test` runs its tests, and `deploy` puts it on your mesh, at an address of its own. Both files are built from this tree, not
downloaded; [`crates/brambled`](crates/brambled/README.md#a-workbench-and-apps-made-there) has the lines.

**An app as a file.** An app can also be one `.wasm` file: in the playground, **Add an app** under **Apps** takes it
([how](docs/decisions/0108-an-app-from-a-file-in-the-page.md)); a box of your own takes it by `brambled ctl <dir> image`.

**A box's name.** `--name "the attic"` gives a box a name for people to read, shown beside its id.

**Updating?** From v0.1.0-preview.4 or later, one box at a time, with nothing to type. Boxes of v0.1.0-preview.3 or earlier do not
link to later ones: update them together, then type one command. [`UPGRADING.md`](crates/brambled/release/UPGRADING.md)
has it.

### On your phone

A box as an app for Android 14 or newer, on an arm64 phone: `bramble-<version>-android.apk`, beside a release's archives in
[Releases](https://github.com/backkem/bramble/releases) where it has one. The [playground](https://backkem.github.io/bramble/)
leads to the newest under **Take it home**. It is a preview, in no app store, and it does not update itself: install a newer
file over it, and its box stays.

- **Install.** Open the file on the phone. Android asks once whether that browser may install apps, and Play Protect may warn of
  a developer it does not know.
- **Join.** Open the playground in a browser on a computer: **Expand mesh**, **Add a phone**; in the app, **Scan a code**. Both show the same
  short code, and the box is in once you say yes on the page. **Enter from clipboard** takes the text of **Copy code** instead.
- **What it asks.** Nothing at its start; then each thing when it is first needed: the camera to scan, nearby devices to meet your
  mesh (Android 17), notifications to keep running, the microphone when an app wants to hear.
- **Remove.** Uninstall it like any app. Its box and what that kept go with it; copies on your other boxes stay.

The cautious way: compare the file's SHA-256 with the `.sha256` beside it, which proves that the download is whole, and not who
made it. Who signed it is told by its certificate, whose SHA-256 is

```text
84347eb6d7914f24650d1f2addd81059dc5b988dba7a979263332fe3957ff763
```

as `apksigner verify --print-certs <file>`, of Android's build tools, prints it. Android itself takes an update only if the same
certificate signed it.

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

- **Membership.** Each node has its own key. A mesh is rooted in an owner key, which admits boxes
  by signed admissions; any member can also invite another box in. Who is in is a set of signed
  records that every member resolves the same way; the owner removes a box; a member, one it
  admitted or invited and what the boxes it admitted bring in; and a box, itself, for good. No
  node is in charge.
- **Gossip.** Records spread, and every member knows who is up, suspect or down, also through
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
  An app of your own reaches the boxes as an object: its component put into the store by the
  owner (`brambled ctl <dir> image`), named in a Deployment by its SHA-256, read back, checked
  and run by each box asked to; no box restarts for a new version.
- **Places.** Boxes at two places behind home routers reach each other over tunnels, directly
  or through a member both can reach; an app's replicas and an object's copies are spread over
  the places, so each side keeps working when they are cut apart.
- **A way in.** A visitor on a place's LAN reaches an app by its name, `noticeboard.local`, at an
  address that moves to a live box when the one holding it goes.
- **Devices that come and go.** A box may say it is low power or may disappear (a phone, a tab);
  it is then used only when its place has nothing else.
- **A box as a process.** `brambled` runs the composed node as one native process per box: the
  node's network leaves the process as frames over UDP, and its state is kept in files that
  survive a kill, a restart and a copy of the directory. Boxes on one LAN find each other, and a
  box in no mesh yet, by Multicast DNS, with no address typed in (on the simulated network,
  and between processes on one machine). Each box carries its app space, so the first app runs
  across three processes and moves when one is killed.
- **Tabs of one key, one mesh.** A mesh is rooted in an owner key, not in a box: every tab and
  box given the key is in it by construction. Tabs that hold one key (copied, imported, or from
  one passkey) meet through a relay of [siggy](https://github.com/backkem/siggy), which sees their
  meeting sealed end to end, and carry the same frames over a WebRTC data channel.

| Crate | What it is |
|---|---|
| [`bramble-keys`](crates/bramble-keys) | A node's key and the owner key, and the signatures each makes under its own domain. |
| [`bramble-owner`](crates/bramble-owner) | The owner's secret as a person carries it: its one-line text, and the mesh, admissions and signaller rooms a place derives from it. |
| [`bramble-access`](crates/bramble-access) | The access core: every record's bytes (membership's among them), the record set and its resolution, and, through a box's store interface, requests signed in the shape of S3's Signature Version 4 by the owner key or an app's key, and the rule. |
| [`bramble-sigv4`](crates/bramble-sigv4) | Requests signed in the shape of S3's Signature Version 4, by the owner key or an app's key: what a client signs with, and the canonical request the access core checks. |
| [`bramble-gossip`](crates/bramble-gossip) | How records spread and who is alive: one sans-IO state machine per node; and the crossing's reader of the old release's stored blob, until the release after. |
| [`bramble-state`](crates/bramble-state) | The replicated map the members share: last writer wins, owned keys, repair by digest tree. |
| [`bramble-store`](crates/bramble-store) | Whole objects by content on at least two boxes: placement by rendezvous hashing, copies pulled, the index in the map. |
| [`bramble-apps`](crates/bramble-apps) | Which app replicas each box runs, from Deployment-shaped desired state: one reconciler per node, no master. |
| [`bramble-box`](crates/bramble-box) | What a box is made of: the node's config, its segments and cables, from the box's index and host number; read by every host. |
| [`brambled`](crates/brambled) | A box as a native process: the composed node in wasmtime, its edge on UDP, its disks in files, `ctl` to talk to it. |
| [`components/bramble-node`](components/bramble-node) | The node: the machines above on links between nodes (`karyon_p2p`), the store's HTTP interface, the app network and its layer 7 router, the app host, a place's way in; commands on stdin, events on stdout. |
| [`components/bramble-disk`](components/bramble-disk) | A box's two disks as the node asks for them: the format of its state files (written once, checked by SHA-256, recovered after a kill) and its objects, over names a host maps to files. |
| [`components/bramble-fabric`](components/bramble-fabric) | The box's router and devices as the node asks for them, over wasmnet's interface for controllers. |
| [`components/bramble-front`](components/bramble-front) | A place's way in: answers apps' LAN names by Multicast DNS and relays each visitor to its box. |
| [`components/bramble-localhost`](components/bramble-localhost) | A device's own names: sends each request on its loopback port to the page or app called `<name>.localhost`. |
| [`components/bramble-workbench`](components/bramble-workbench), [`bramble-workbench-commands`](crates/bramble-workbench-commands) | A box's workbench: a Linux system in a device of the box, its terminal one page; and what is typed there to make an app and put it on the box. |
| [`bramble-devenv`](crates/bramble-devenv), [`devenvs/javascript`](devenvs/javascript) | A development environment as one file, and JavaScript's. |
| [`bramble-folder`](crates/bramble-folder), [`bramble-http-serve`](crates/bramble-http-serve), [`bramble-replica`](crates/bramble-replica) | What such an app is made with: a folder as data in a component, HTTP served by one, and an app's side of its box. |
| [`components/bramble-mdns`](components/bramble-mdns) | How boxes on one LAN find each other and a box in no mesh: Multicast DNS between nodes. |
| [`bramble-name`](crates/bramble-name) | The one rule for the name a box gives itself for people: plain text of 1 to 32 characters. |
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

- **Little has run across real machines.** A phone and a tab on a computer, in one home network, have been one mesh and
  shared the noticeboard's notes; not more than that. `brambled` starts a node of your own as a process,
  and its checks run several of them on one machine. Its releases are built and their first five
  minutes run on GitHub's runners for each platform; on macOS, and on arm64 Linux, those runners
  are the only place it has run so far. Boxes find each other by themselves over the loopback
  address only, because neither their tunnel nor their hello is authenticated: any process that
  can send to them becomes a peer. Between machines a box links with `--meet` alone, which the
  checks show on one machine. Two machines on a real LAN, and anything lived on, are still
  ahead.
- **On a machine that others use, the mesh's apps are theirs too.** Whoever has an account on it, and on a phone any app that may use the Internet, can open them at the
  port that `--localhost` or Bramble's app opens there. Do not run a box with it on such a machine. A workbench answers its owner alone.
- **Links are not encrypted.** Each end proves its node id when a link opens; after that the
  traffic has no encryption and no integrity.
- **The owner's key guards the store's HTTP interface, and nothing else.** A write through a
  box's HTTP interface, or a change to what runs sent there, must be signed with the owner's key,
  whose public half is in the mesh's seed; an app writes with a key its box gives it, to its own
  bucket and, in the bucket `apps`, to the keys that start with its name and `.` or `-` (so the
  key of an app `a` also reaches those of an app named `a-b`). Reads need no key: anything that
  can reach the interface can read every bucket, and nothing is encrypted on the way. Without
  the key, these can still write: any member box (it writes the shared map and the store
  directly, so a stolen box can too); anyone at a box's console or holding its `ctl` token (the
  page acts as the owner by typing on its boxes' consoles); and anyone on the path of a link
  between boxes, since links have no integrity yet. Keys
  are handled by hand: the owner keeps the key (a line of text, or a file the page downloads) and
  copies it to a tool or box that needs it, and there are no narrower keys for devices and no way
  to take one back but starting a new mesh. A lost key, or a lost passkey, means a new mesh. The
  noticeboard's visitors need no key: the board is open to anyone who can reach it.
- **A removed box is told by the records alone.** A box taken out stops being a member wherever
  the taking back has spread; a box cut off from every member that holds it goes on until it
  hears it.
- **Health can still be bent, not broken.** Heartbeats are not signed, but a box's incarnations
  are, and a box is `down` only by each member's own observation (or its own word that it
  leaves). So any member, or anyone on a link's path (until links have integrity), can make a box
  look `suspect` (no copy moves), make it move to its next incarnation, and keep a box that has
  stopped looking alive, so that no one covers for its copies. No forged beat makes a box that
  beats, and is heard, look `down`.
- **A box's key lies in its files in the clear**, and moves with a copy of them. On the LAN a
  box says its node id and its mesh's id to anyone listening, before anyone has a key.
- **Boxes find each other on one LAN only.** A box at another place is still told an address.
- **Linked tabs need a relay to meet.** The published page names one; a tab whose clock is more
  than half a minute slow or ten seconds fast is refused by it and says so. Through that relay,
  tabs have been linked by headless pages on one machine only; two people on two networks have
  not tried it yet.
- **A tab that closes with data no other tab has loses it.** An object is kept in two tabs; the
  mark beside Expand mesh says "replicated" when closing the tab loses nothing, and "starved"
  when some objects are only in it. While it is starved the browser asks before the tab closes
  (in its own words, and not on most phones). A tab that closes tells the others its boxes are
  going, so they take over its copies at once, but only if the browser lets the page send that in
  time; otherwise they notice some 15 seconds later. A closed tab's boxes stay members, marked
  down: the page has no control that removes them yet.
- **A tab that shares its key or takes another starts its boxes again.** The tab that shares its
  key keeps its notes, put again (with the time they were put again); a tab that takes another
  key leaves what it held behind.
- **A request in flight when a place is cut off, or when the box answering it loses its cable or
  power, is lost**; the visitor's next one is answered.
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
docs) and the rules the code follows. The page needs Node 24, pnpm (the version
`web/package.json` names; `corepack enable` provides it) and a Chromium as well:

```sh
cargo run -p xtask -- web       # the components and wasmnet's page simulator, staged in web/
cd web && pnpm install --frozen-lockfile && pnpm run build && pnpm test
pnpm run serve                  # http://127.0.0.1:8080/bramble/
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
