# The playground

Boxes at two places and the noticeboard in a browser tab, from the same component bytes the
scenario tests run, on wasmnet's browser simulator, with the shelf, the visitor's browser, the
story and the packet tail drawn from what the run reports. The design is decisions 0027, 0029
and 0032, the spike it grew from decision 0024, and why this page at all decision 0022. The
scenario tests, the plan's rungs (O7, O8, O8b) and the page's mock-up (`docs/target/`) are in
the development tree (`docs/decisions/README.md`).

**Chromium only**: the component runtime needs WebAssembly JSPI.

## What runs

`src/run.ts`, in a Worker, builds the network of `src/world.ts` (a copy of what the scenario
harness builds for the front scenarios, `scenarios/src/sites.rs` in the development tree) and runs it, paced to the
wall clock, four seconds of the boxes' time per wall second unless the person changes it:

```text
  home: lan0, gw0 203.0.113.1                      the cabin: lan1, gw1 203.0.113.2
  n0 shed  n1 barn  v0 visitor                     n2 attic  (n3 porch, when added)  v1 visitor
                gw0 ── wan, the Internet, 10 ms a cable ── gw1
  each box: a composed node with two disks, its system segment s<i> and app segment a<i>; its
  router r<i>, the noticeboard's replicas and, while it holds its place's way in, its front f<i>
  (10.0.0.250, noticeboard.local) are made by the box itself through wasmnet:infra
```

The owner types what an owner would, once what it waits for has been printed: `enter
<admission>` on shed, the admission the page makes with the tab's owner key (below), so the
mesh is rooted in that key (the laptop holds no key, so decision 0052 lets it only read);
then the other boxes are made, with shed as their contact, and each is given `join <invite>`
from shed's `invite`;
then the noticeboard's Deployment (with its LAN name) and each place's service address
(`front-set`). The visitor at the place the person stands at has nothing configured but an
address: it asks `noticeboard.local` for the board every 2 s, and sends the notes the person
adds. What the person does (add a note, pull a plug or a network cable, cut a place off from the
internet, stand at the other place, add a box and invite it) the run carries out as a visitor's
request or as operator events. Nothing in the page decides what a box does. A box plugged back
in is typed nothing until it says `booted`: a workaround for wasmnet's page binding, where a line
typed in the instant a device starts again can reach its stopped instance (decision 0032, "The
restart fault found").

What the boxes do with the way in is theirs, and the page tells it from their lines (decision
0032, and its section on 0034 and 0035): a place's first way in comes about 2 s after its boxes
start (they wait for claims); the box holding it answers the name as soon as its front is made;
when that box loses power another takes it over about 4 s later, and when the box comes back the
way in stays where it is ("Barn keeps the way in."). A visitor is answered by a replica at their
own place while one runs there.

What the simulator keeps of the run is bounded (decisions 0037 and 0041): before it makes any
device the run sets all five kinds of record wasmnet keeps. Every link (the boxes' fabric's too)
keeps the first 160 bytes of its newest 4,096 packets; the frame log keeps nothing; the journal
its newest 4,096 entries, which the run reads after every step; the operator events the states
of the newest 64; the boxes, fronts, visitors and routers no output (their lines are in the
journal); and a laptop its newest 256 KiB. The host kit, `codelib-web` 0.1.3, frees what the
devices' streams leave in the run's Worker. At rest at four to one with four boxes the simulator,
the devices, the Worker and the page stay flat after a few minutes (the page test's rest,
`REST_S`); there is no pause.

The machine room (decision 0038), a drawer opened beside the controls, shows the run's own
machinery: the wiring with the addresses the run uses and what each box said of its links,
tunnels, replicas and way in; each box's console, where a visitor may type the node's reading
commands (a typed line is an action of the run, like a pulled plug, and a replay types it again);
the frames on the cables with their layers and bytes, read from the captures on demand, and any
link's capture saved as a `.pcapng` file; and the files the tab runs, with their sizes, SHA-256,
interfaces and compositions, which the build copies to `dist/files/` to download and check.

Its first tab is the Terminal (decision 0039, "The tab"): a laptop on the LAN of the place the
visitor stands at, running stock Linux programs (toybox's shell, `ping`, `curl`) on wasmshim's
node. Its component is the one input the page loads only when asked: `xtask web` stages it in
`inputs/on-demand/`, the build transpiles it like the others and lists it apart
(`assets.json`'s `onDemand`), and the page fetches it the first time the tab is opened, then
makes a laptop at each place as an action of the run. A visitor who never opens the tab
fetches none of it. A line typed is an action; the screen is the laptop's console output, read
by offset while the tab is on screen (and not journalled; the simulator keeps its newest 256 KiB,
so a laptop is heard however much it prints). Its console runs at 256 KiB a second
of the boxes' clock. A program busy 30 s of that clock, or that prints 1 MiB, is interrupted
(Ctrl-C) by the run, and if that does not end it the laptop is started again; it has 192 MiB,
past which it crashes alone and is started again. The screen says so above the next prompt.

The visitor's window has a second tab: Thicket, a game, the first view (decision 0098): a component
that draws through `wasi:webgpu`. It is on no box of the run and knows nothing of it. It runs in a Worker of its own on an
OffscreenCanvas; the page gives it its size, its input and its frames, and keeps the way out: "Leave Thicket"
above the whole screen, and Escape, held if the view wants it for itself. Nothing of it is fetched before
its tab is opened, and a view that hangs is left and then ended without the boxes noticing. It needs
WebGPU, which browsers give to secure pages alone (https, or localhost); without it the tab says so in one line.

Two tabs can be one mesh (decision 0058), only with a switch in the page's address: `?tabs=host`
in one tab, `?tabs=join` in another. Each is then a ground of its own (its seed drawn unless
`&seed=` gives it, and from it its home routers' outside addresses, its boxes' system addresses
and its places' labels), the two meet through a `BroadcastChannel` named for `&room=` (two tabs of
one browser), or by hand with `&meet=hand` (each tab shows its envelope to copy into the other),
and link by the browser's own `RTCPeerConnection`: each tab's Internet carries the other's frames
over a data channel that neither orders nor sends again. The joining tab's boxes join the host's
mesh with invites the link carries; the host applies the noticeboard with a replica at each place
of both. `&keep=1` keeps the frames a tab puts in, so that its run can be replayed. A line at the
top of a linked tab says the link's state, the frames each way, how its boxes see the other
tab's, and what is not supported: "Start over" loads a linked tab again; a joining tab whose host
is gone must be loaded again once the host is back. Without the switch none of it is fetched.

Two tabs on two machines meet through a signaller (siggy, decision 0060), with
`?tabs=host&meet=signaller`: the host tab makes a room and shows an invitation, a link with the
other tab's credentials in its fragment; opening it in any browser is the whole of joining. The
signaller's SDK makes and negotiates the connection through the relay and its doorbell, and the
page adds its two channels to it. The relay, and STUN servers for two networks, are set when the
page is built (`BRAMBLE_RELAY`, `BRAMBLE_STUN`), none by default (as is the phone's app that "Take it home" leads to:
`BRAMBLE_APK`, its address on a release, and `BRAMBLE_APK_BYTES`, its size; `scripts/apk.mjs`): a page built without a relay
says that meeting through the signaller is not configured. Its content security policy allows
the page itself and that relay alone; the policy does not govern the link itself, so a STUN
server, when one is set, is asked too, and the page says what each learns. The SDK is on no registry: `node scripts/signaller.mjs`
packs it from the revision `signaller.json` pins, checks its SHA-256, and puts it in `vendor/`
for pnpm.

Every tab holds an owner key from the moment it loads (decision 0064, `src/owner.ts`): a random
one by default. Its first box is entered by an admission the page makes with it (`enter
BRAMBLE-ADMISSION:…`, an action of the run; the key itself never reaches the run), and box 0
invites the others, so every tab's mesh is rooted in its key. A page built with a relay shows one
small control at the right end of the header's top row, "Expand mesh", whose dialog offers where
the key comes from (a passkey, under the page's own PRF input `bramble/v1/owner`; a key pasted or
opened from a file) and to share this tab's key (Copy, Download; never shown whole, only its
tail). A tab that shares, imports or logs in expands: it goes to its key's door (decision 0061),
whose rooms come from the key's signaller root whatever its source, and its run starts again as
a linked tab's (a tab that shared its key keeps its notes: the page puts them again); tabs that
hold one key are one mesh by construction. The key is in the tab's memory while it is open;
storage keeps only `bramble.key-source=passkey`, so that the next load offers "Log in". The
passkey belongs to the host name the page is served under: on GitHub Pages the account's, which
every project page of that account shares, so any of them can ask the passkey for the same secret,
read what this page keeps in storage, or open this page in a frame and act in it as the page
itself, the key in its memory included; the dialog's (i) says so there. While the replication mark
says `starved`, closing the tab asks the browser to confirm, and starting over or taking another
key asks in the page's own words. A tab that never expands fetches nothing of the signaller, the
door or the link, and closes without a question.

A tab runs an app's image it was not built with (decisions 0070 and 0071), as a box does: the
page grants each box's node `supply`, so the node states that it runs images; the simulator admits
a supplied component by an ordinary device's imports (`DEVICE_IMPORTS`, wasmnet's
`ImportPolicy::devices()`); and when a replica is first made from an image the node read from the
store, the simulator asks the run's `supply` hook, which checks the bytes against their digest and
translates them in a Worker of its own (`src/translator.ts`), ended after each translation and past
5 s. The glue is loaded from a `blob:` URL, revoked when the simulator lets the component go
(`component-dropped`). The translator is jco's code generator, the WASI shim it runs on and the
kit's patches, copied by the build to `dist/tx/` (8.8 MB) and listed in `assets.json` as
`translator`, on demand: a tab no image is asked of fetches none of it. A translation that fails
(the translator not fetched, a component the generator refuses, one too slow) fails that replica,
in the node's line, and the tab runs on.

"Add an app" (decision 0108, `src/apps.ts`), the "+" beside the visitor's window's tabs, is what asks for
an image: a file that somebody chooses is put into the store and applied, and has a tab with its page,
Reload and Remove. The owner's puts, a Deployment, taking either away and a visitor's request by app name
are actions of the run (`put`, `apply`, `remove`, `visit`). A view (decision 0098) opens in a tab of this
page alone.

| Path | What |
|---|---|
| `src/world.ts` | the network and the app as data, and every address and config key derived from them |
| `src/run.ts` | the run (a Worker): the network, the owner, the visitor's requests, pacing, the person's actions |
| `src/protocol.ts` | what crosses between the page and the run; how a line is read |
| `src/reader.ts` | folds the run's lines into the view and the story; everything it keeps is bounded |
| `src/frames.ts` | the packet tail: reads the drawn cables' captures, decodes them, gathers a request's frames into its journey |
| `src/shelf.ts` | the target's drawing, laid out from the world, drawn from the view |
| `src/room.ts` | the machine room's records of the run: each box's console, the devices, what each box said of its links, tunnels, paths, replicas and way in; bounded |
| `src/drawer.ts` | the machine room (decision 0038): Terminal, Wiring, Node console, Packets, Components and the story whole, in a drawer docked to the bottom |
| `src/term.ts` | the Terminal's screen: a laptop's console bytes turned into lines (CR, LF, backspace, tabs, erasing a line; other escapes dropped); bounded |
| `src/ground.ts`, `src/edge.ts`, `src/tabs.ts` | two tabs linked, only with `?tabs=host` or `?tabs=join` (decision 0058), fetched only then: a tab's ground (its seed, outside addresses, system addresses, labels), the run's edge at its Internet, and the page's link (the meeting, the `RTCPeerConnection`, the owners' lines) |
| `src/signaller.ts`, `signaller.json`, `scripts/signaller.mjs`, `scripts/policy.mjs` | two tabs through the signaller (decision 0060), fetched only with `meet=signaller`: the room, the invitation, the SDK's driver and what the line says of it; the pinned revision; the tarball packed from it (and with `--relay` the relay for the check); the settings and the content security policy the build writes |
| `src/owner.ts`, `src/expand.ts` | the tab's owner key (decision 0064): its text, the mesh, the signaller root, a passkey's key and each box's admission, with WebCrypto, byte for byte as `bramble-owner`; the header's control and its dialog (sources, Copy, Download, import, "Add a device" first: decision 0090, section 8), what storage remembers |
| `src/name.ts` | the names boxes give themselves (decision 0093): what a tab calls its boxes, from the browser and the system its user agent string names, and the other boxes as a list in "Expand this mesh", each with the start of its id |
| `src/qr.ts` | a join code's QR code (decision 0090, section 8): `bramble-qr-modules` instantiated on the main thread, which imports nothing, and its modules drawn as one SVG, dark on white with a quiet zone of 4 in both themes |
| `src/passkey.ts`, `src/door.ts` | the door a key opens (decisions 0061 and 0064), fetched only when the tab expands: the passkey's ceremony under Bramble's own PRF input, the door's line and the replication mark, the confirmation while starved; the door, the roster, the pair rooms, the links and which frame goes over which |
| `src/meet.ts`, `src/peers.ts`, `src/mark.ts` | a tab that meets through its own node (decision 0067, section 13.4), only on a page built with `BRAMBLE_MEETING=device`: in the run, what the page serves the two devices box 0's node starts through its fabric (the HTTP edge device's `fetch` and its WebSockets by number, the meeting device's peers, real wall clock and random bytes) and the meeting disk's images (the signaller root, and what the tab's boxes hold); the replication mark weighed from the meeting device's lines (`mark.ts`, whose words the page's own door uses too); on the main thread, the meeting device's peer connections, the browser's own `RTCPeerConnection` with the three channels |
| `src/supply.ts`, `src/translator.ts`, `scripts/translator.mjs` | an image the boxes' nodes supply (decision 0071): the run's `supply` hook, which starts a translator Worker for each translation, ends it, compiles the core modules and loads the glue from `blob:`; the Worker, which imports the generator from `tx/` the first time and translates with the options the kit's `transpile` gives jco; the build's copier of the generator's modules into `dist/tx/` |
| `src/apps.ts`, `src/wintabs.ts` | "Add an app" (decision 0108): its dialog, what a file is, an app's tab and its page in a frame without scripts, by the visitor; the tabs of the visitor's window |
| `src/game.ts`, `src/view-host.ts`, `src/view.ts`, `src/view-gpu.ts`, `src/view-keep.ts`, `src/view-text.ts`, `src/view-audio.ts`, `src/view-sound.ts`, `src/view-worklet.ts`, `scripts/view.mjs` | the visitor's second tab and the host of its view (decision 0098), all but `game.ts` fetched only when the tab is opened: the tabs, the whole screen and the ways out; the person's side of the canvas (size, focus, input, a view that hangs); the Worker the component runs in; `wasi:webgpu` over the browser's own, the one file that knows `wasi-gfx-shim`, and what it puts right in it; what a view writes, plays and hears by (decision 0112): an unseen box that the browser's keyboard writes in, the browser's sound and its microphone on the page's side, the streams in the Worker, and the two rings on the thread for sound; a view's translation when the page is built |
| `src/main.ts`, `page/` | loading, the visitor's pane, the controls, the tail, `window.bramble` for tests |
| `page/site.css`, `page/type/`, `page/film/`, `src/film.ts`, `src/play.ts` | what lies around the playground: its type (Fraunces and DM Sans, OFL, their texts in `licences.txt`), the banner, in whose place the playground opens (`#playground`), the band where Fireflies runs, the doors to the guides, and the films, each behind a button and fetched when it is pressed |
| `src/home.ts`, `page/index.html` (`#home`) | "Take it home" (decision 0066, "As built"; decision 0067, section 11.14), first under the playground, in three steps: `brambled`'s install line for the visitor's system as the README has it, chosen from the user agent (both on a system the page has nothing for), the other behind the card's switch; on a page built with the phone's app (decision 0066, "The phone's app"), that file with its version and size on an Android phone, and behind the switch elsewhere; on a page built with a relay, the line that starts a box meeting at that relay and the line that enters it with the tab's downloaded key file (`chmod 600` first on macOS and Linux), the relay and the key's mark filled in; a Copy beside each; fetches nothing |
| `scripts/build.mjs` | `dist/`: tsc, the kit's browser modules, the translator's modules (`tx/`, on demand), the simulator, each component transpiled with the kit |
| `scripts/serve.mjs` | a static server for `dist/` under `/bramble/`; also the test's |
| `scripts/licences.mjs`, `licences/`, `test/licences.mjs` | the licences of what others wrote and the page serves, in one file, `licences.txt`, that a word in the footer leads to (decision 0066, "The licences of others"): what `xtask web` has said of the components and the terminal's programs, and the npm packages of which the build took a file. `licences/` has the text of a package that carries none, and what the WebAssembly in one was made of, by its version; one without either stops the build. Such a text is made of the package's source, at the tag of the version that `pnpm-lock.yaml` has, in a folder to be deleted after, and without its `rust-toolchain.toml` (rustup would follow it): `cargo fetch --locked` there, nothing of it built or run, then here `cargo run -p xtask -- licences web/licences/<package>-<version>.txt of <folder> <target> <package>...`. The translator's: github.com/bytecodealliance/jco, `jco-transpile-v0.24.0`, `wasm32-wasip1`, `js-component-bindgen-component wasm-tools-js`. The check has made-up packages, and the page's own file opened from the footer |
| `test/run.mjs` | the check, in headless Chromium: the page used as a person would; it never opens the Terminal, and checks that nothing of it was fetched |
| `test/terminal.mjs` | the Terminal's check: its fetch (and a failed one), lines typed and answered, a delete from the laptop refused, the cabin's laptop, the guard, memory, a replay |
| `test/home.mjs` | "Take it home", in headless Chromium: below the playground and not above the title; the line for a Windows, a macOS, a Linux, an iPhone's and a tablet's user agent, the switch; the phone's app alone for an Android phone's on a build with one, and no word of Android on a build without; what the build takes for such a file; each Copy byte for byte the line read out of the public README (`inputs/public/`); no preview or loopback-only words; on a build with a relay the box's line at this page's relay and the key's line with this tab's mark, each Copy the README's line, Windows' without `chmod`; without a relay neither shows; its links' places in the README; the installers' own lines after each; one line rows at 390 wide; only the page's own files asked for, nothing when used; screenshots `home-*.png` in `shots/`, light and dark |
| `test/box.mjs` | the page's box (`boxConfig`) against `bramble-box`'s golden vector `site-home-host-2.txt` (decision 0057, way (a)): every key, the devices and the cables, with the few differences it names and why |
| `test/signaller.mjs` | two tabs through the signaller (decision 0060): pages in browser contexts that share nothing, against a standalone relay on loopback; the policy, a relay that never answers, none, one; the link and one mesh by the invitation alone, the check code, notes across; an expired invitation, one opened twice and by two at once, a clock ahead, a relay unavailable, proof of work |
| `test/owner.mjs` | the page's owner key against `bramble-owner`'s golden vectors (decision 0064): the text, owner key, mesh, signaller root, a passkey's key, an admission byte for byte, and every refused text refused for the same reason (no browser) |
| `test/passkey.mjs` | "Expand mesh" (decision 0064), with Chrome's virtual authenticator, against a standalone relay on loopback: the control and dialog at a phone's width (screenshots in `shots/`); a key copied and imported, one mesh, a note across; the first tab closed once replicated, a third importing from a downloaded file and shown the note; no eight characters of the key anywhere on a tab; the confirmation while starved and none once replicated or never expanded; another key apart; a passkey refused, made, remembered and "Log in" in a second tab; two at once; an authenticator without PRF |
| `test/tabs.mjs` | two tabs, one mesh (decision 0058): two pages of one browser linked through a `BroadcastChannel` (the link, one mesh, every box up, one map, the app in both, notes across, a box added in the joining tab, a replay of the joining tab, the joining tab closed and another in its place, a page without the switch untouched), then two browser contexts met by hand, and "Start over" in a linked tab |
| `test/meeting.mjs` | a tab that meets through its own node (decision 0067, section 13.4), against a standalone relay on loopback, on a page built with `BRAMBLE_MEETING=device`: tab a copies its key and expands, its meeting device reads its root, reaches the relay through its node, its edge device and the page's `fetch` and `WebSocket`, and keeps the door; tab b, in a context that shares nothing, imports the key and links; one mesh of both tabs' boxes, one map, a note written in each read in the other; both marks replicated, tab a closed without a question, tab b starved asks on close and stays; a tab 10 minutes ahead and one 10 minutes behind told so in the dialog, in the meeting's words; the time from a key to the door, to linked and to one mesh, what the page fetched on expanding |
| `test/meeting-box.mjs` | a tab and a `brambled` box of one key, one mesh (decision 0067, section 11.12), and the names every box shows of the others (decision 0093), on the same build: the relay with a TLS front for the boxes (the made-up authority of `components/bramble-http-client/tests/tls`), a key from `brambled key new`; box A entered by `ctl enter` keeps the door, box O of another key keeps its own; tab a imports the key and links to box A (the box offers its loopback as `127.0.0.1`); one mesh of four, one map, a note written in the tab in the box's store, a value put on the box read in the tab; the tab's mark replicated and its close without a question; box A alone keeps both; tab b, opened after, gets the note back from the box; box A stopped, tab b starved (alone) asks on close; box O never linked; the time from the key to linked and to one mesh. Needs `cargo build -p brambled` and `cargo run -p xtask -- build` (`BRAMBLED`, `BRAMBLE_COMPONENTS` to point elsewhere) |
| `test/images.mjs` | a tab runs an image it was not built with (decision 0071), on the build with `BRAMBLE_MEETING=device`: the build holds no Pages and fetches nothing of the translator until an image is asked for; the owner puts a site and two images through box 0 (each one object, in pieces, in one helper), wrong bytes under a name refused by the store; the translator taken from the server, a replica fails in the node's words and the tab runs on; Pages by its hash, supplied by the node, translated by the hook, a replica ready and a visitor answered with the site's page; the first image running once the translator is back; the name of those bytes `image-absent`; the tab's translation of the client equal to the build's, byte for byte; the translations' times and the renderer's memory. Needs `cargo run -p xtask -- build` (`BRAMBLE_COMPONENTS`) |
| `test/game.mjs` | the game's tab and the host of its view (decision 0098), on any build and Chromium's WebGPU in software: nothing of it fetched before; a round by a finger at a phone's width and one by keys at a desktop's, in time the check lets pass; hidden or still, no frame; the whole screen and its ways out; the probe in the game's place: input of every kind, a hang, a trap, a lost device, what a view keeps over a page loaded anew (decision 0107); as a view that takes text, sounds and hears (decision 0112), on Chromium's made-up microphone and a tape of what it plays; the ranges of a mapped buffer, and the package as published still wrong there; the line without WebGPU and at a plain http address. Screenshots in `shots/game-*.png` |

`network.ts` and `codec.ts` (wasmnet's TypeScript binding) and the host kit's tarball are not
in this tree: `cargo run -p xtask -- web` copies them from the pinned wasmnet revision, with the
inputs below.

## Build and test

Two steps: the Rust inputs wherever the workspace builds, then the page in a Linux environment
with Node 24, pnpm and Chromium. The page's packages are installed with pnpm, at the version
`package.json` names (`packageManager`; `corepack enable` provides it), from `pnpm-lock.yaml`.

```sh
cargo run -p xtask -- web      # components, wasmnet's page simulator with disks, staged in web/
cd web
node scripts/signaller.mjs     # the signaller's package from its pinned revision, into vendor/ (git, pnpm)
pnpm install --frozen-lockfile
pnpm run build                 # dist/
pnpm test                      # the box and owner key checks, "Take it home" (SHOTS), then both headless checks; CHROMIUM=/path/to/chromium; SPEED (default: the page's, 4); SHOT=<png>; REST_S=1800 for the memory at rest (the simulator, the devices and the run's Worker flat after 5 minutes, each within a ceiling; with the machine room open and the Terminal used once, REST_DRAWER=0 to keep it closed)
node test/box.mjs              # the page's box against bramble-box's golden vector alone (no browser)
node test/hears.mjs            # what a program behind a busy box says of its hearing (no browser)
node test/terminal.mjs         # the Terminal's alone; REST_S (default 20) for its rest with the terminal open
pnpm run serve                 # http://127.0.0.1:8080/bramble/ (?speed=1, ?seed=3; two tabs of one browser: ?tabs=host in one, ?tabs=join in the other, &room=<name>, &meet=hand to pass the envelopes by hand)
pnpm run test:tabs             # two tabs, one mesh (decision 0058), about 2 minutes; REST_S for their memory at rest, linked, as the page check measures it
# Two tabs through the signaller (decision 0060), about 2 minutes: the relay built from the pin
# (cargo), and the page built with a loopback relay, which the check starts there.
node scripts/signaller.mjs --relay
BRAMBLE_RELAY=http://127.0.0.1:47843 pnpm run build && pnpm run test:signaller
# "Expand mesh" (decision 0064): keys shared, imported and from a passkey, on the same build, about 2 minutes.
pnpm run test:passkey
# A tab that meets through its own node (decision 0067), its own build with the switch, on the same relay.
BRAMBLE_MEETING=device BRAMBLE_RELAY=http://127.0.0.1:47843 pnpm run build && pnpm run test:meeting
# A tab and a brambled box of one key (decision 0067, section 11.12), on the same build: after
# `cargo build -p brambled` and `cargo run -p xtask -- build` in the tree. About 2 minutes.
# BRAMBLED_V2 and BRAMBLE_COMPONENTS_V2, a brambled and its components of membership version 2
# (decision 0081): a box of that release meets a tab of its key, and the dialog says why they are
# not one mesh (a screenshot in shots/).
pnpm run test:meeting-box
# A tab runs an image it was not built with (decision 0071), on the same build: Pages from
# target/components (`cargo run -p xtask -- build`; BRAMBLE_COMPONENTS to point elsewhere). Its last part
# adds an app as a person does (decision 0108; alone, on any build: node test/added.mjs), with
# BRAMBLE_ADDED=<a small app as a file, `marks.wasm`, made in the development tree>, and is skipped, and said,
# without it.
pnpm run test:images
# One box stopped and started 50 times: the memories alive in the run's Worker do not grow. Half
# a minute, on any build.
pnpm run test:restarts
# The game's tab, on any build: 25 s. One part of it: node test/game.mjs phone (or desktop, host, without, gpu)
pnpm run test:game
```

`xtask web` writes `inputs/` (the simulator, the six components by the page's key, their
import names, their interfaces as `wasm-tools component wit` prints them, the compositions the
composed ones were made from, and each key's file name; in `inputs/on-demand/` the
terminal, stripped, with its import names, interface, composition and the wasmshim commit it
was built from; and in `inputs/vectors/` `bramble-box`'s golden vectors, which `test/box.mjs`
reads, and in `inputs/vectors/owner/` `bramble-owner`'s, which `test/owner.mjs` reads; and in
`inputs/public/` the public README and its two installers, which `test/home.mjs` reads; and the
two library components the main thread instantiates, `inputs/admission/` and `inputs/qr/`; and the views,
`inputs/views/` (the game) and `inputs/test/` (the one `test/game.mjs` puts in its place); and `inputs/licences/`, the
licences of what others wrote in all these)),
`src/network.ts`, `src/codec.ts` and `vendor/codelib-web-*.tgz`, all ignored. If
the Node step runs on another machine, copy `web/` without `node_modules/` and `dist/`.
