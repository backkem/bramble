# 0071. A component loaded in a tab: translated where it runs

Status: accepted as a spike's answer, 2026-12-11, for rung S10b of the self-building ladder
(`PLAN.md`, "A new component in a tab"). Spike in `spikes/tab-image`. Builds on 0070 (an image by
its hash: the node, its fabric and wasmnet's `components.supply`), 0039 (the terminal, the one
component the page loads late), 0058 (how the page runs components) and 0056 (an earlier browser
spike). No new word.

## Context

The owner, 2026-12-11: "A browser tab cannot run a component it was not built with: is this
absolutely fundamental or can we get dynamic component loading figured out in the browser as
well?"

What a tab runs today is translated when the page is built: `web/scripts/build.mjs` calls the host
kit's `transpile` (`codelib-web/transpile`, Node only) on every component, which runs jco's code
generator and the kit's patches and writes a JS module (the glue between the component's core
modules and the host's imports) beside the core modules. The page fetches those; wasmnet's page
binding instantiates them through the kit's `instantiate(url, imports, { modules })`. Since 0070
the mesh hands a box an image by its hash (`sha256:<hex>`), its bytes from the store, through
`components.supply`; the page grants its node `infra` and not `supply` (`web/src/run.ts`), so a
tab states nothing and is never asked. The mesh side is done; the question is the tab's host.

## The answer in brief

**It is not fundamental, and it works now, with nothing new from anyone.** A tab can be handed a
component's bytes while it runs and translate them itself, in a Worker, with the same code the
page's build uses:

- jco's code generator (`js-component-bindgen`) is itself a WebAssembly component, which
  `@bytecodealliance/jco-transpile` ships as core modules and an instantiation module written to
  run in a browser (its `component.js` fetches its core modules by `new URL(..., import.meta.url)`;
  jco's own package has a `browser` export). The kit's patches are string edits with no Node in
  them. The kit's Node-only part is a thin wrapper: options, the jco version check, writing files.
- **The tab's translation is the build's, byte for byte**: for Pages' image and for the node's, the
  glue and every core module the tab makes have the SHA-256 the kit's Node path gives for the same
  bytes (the check compares them).
- **The result runs on wasmnet's page binding as it is**: the glue loaded from a `blob:` URL, the
  core modules compiled from the bytes the generator wrote and handed over as
  `ComponentSource.modules`. Pages, given only as bytes and a digest, became a device beside a
  visitor and answered the visitor's request.
- **It costs about 0.4 s for Pages and 0.7 s for the node** the first time, the same as under
  Node, and 0.13 s and 0.4 s once the generator is warm; about 70 to 155 MiB more at the tab's
  peak. The generator a tab must fetch to do it is 8.8 MB, once.
- **The page's content security policy holds unchanged** (it sets only `connect-src`). A policy
  that names its scripts (`script-src 'self'`) would refuse the `blob:` glue; the record says what
  that would cost below.
- **wasmnet's page binding needs nothing**: it already has `NetworkOptions.supply(digest, bytes)`,
  which asks the embedder for exactly what the spike's `sourceFor` answers.

So S10b's build rung is the page's, with two small asks that make it clean rather than possible.

## What was measured

Headless Chromium 154 in the guest (Linux, 24 cores), Node 24.21, pnpm 10.12.4; jco 1.42.0 with
jco-transpile 0.24.0, as the kit 0.1.3 pins them; components from the tree at `69f00f9`. Times
are wall milliseconds inside the Worker; memory is the renderer process's peak resident set
(VmHWM), a browser launched for each case. The check prints them (`pnpm run check`); two runs,
each about 8.3 s for all its cases:

| | Pages' image | the node |
|---|---|---|
| component bytes | 1,671,467 | 8,452,470 |
| glue, core modules | 753,551 B, 10 | 1,490,799 B, 19 |
| SHA-256 check | 2 ms | 8 ms |
| translation, first in the tab (the generator fetched, compiled, instantiated) | 364 to 371 ms | 681 to 686 ms |
| the same bytes again (the generator warm) | 125 to 129 ms | 399 to 403 ms |
| core modules compiled (`WebAssembly.compile`) | 5 ms | 17 to 18 ms |
| the kit's Node path, for comparison (`scripts/reference.mjs`, five runs) | 348 to 363 ms, peak 222 to 233 MiB (the whole process) | 701 to 729 ms, 265 to 286 MiB |
| the tab's peak: a page that loads nothing | 140 to 161 MiB | the same |
| the tab's peak: translated (twice, cold and warm) | 228 MiB | 295 to 296 MiB |
| the tab's peak: translated and run beside a visitor | 241 to 242 MiB | (not run) |

So about 240 ms of the first translation is the generator's own start (its 5.7 MB of core
modules fetched from loopback, compiled and instantiated), paid once per tab; then Pages takes
about 0.13 s and the node 0.4 s. What translating adds to the tab's peak is about 70 to 90 MiB
for Pages and 135 to 155 MiB for the node, over an empty page's, and it is held by the generator's
instance in the Worker (a dedicated Worker ended after would give it back; section "Not chosen").
Making Pages a device on the binding took 87 ms (its instantiation), and the run to the visitor's
answer 73 to 75 ms of wall clock for 20 s of the network's own time. The answer is
`response id=g1 method=GET path=/index.html status=503 instance=web-0`: no store is behind the
replica in the spike, and Pages answers `503` when it cannot reach its store, as it documents. Its
`instance` is the name its config gave it: the answer is the replica's.

What a tab must fetch to translate: 8.81 MB (the generator's core modules 5.7 MB and its
instantiation module 0.56 MB, the WASI shim it runs on, the kit's patches), fetched only by a tab
that is asked to run an image, as the terminal's component is fetched only when its tab is opened
(0039).

## Decisions

### 1. The tab translates, with the kit's own code (point 1 of the brief)

The translation runs in the tab, in a Worker: `jco-transpile`'s `component.js` (the generator),
`preview2-shim`'s browser modules (the WASI it runs on), the kit's `transpile/patches.js`, and the
options the kit's `transpile` hands jco, written once (`spikes/tab-image/src/translate.js`). A
Worker has no import map, so the spike's build copies those modules next to the page and makes
their bare imports relative, as the page's build already does for the signaller's package (0060).

The one difference from the Node path is that no TypeScript declarations are written; the glue is
the same bytes, which the check asserts. Since the output is the same, a component translated in a
tab and one translated when the page was built are one thing, and the page's build-time
translation can stay for the components its build knows (it saves the tab 8.8 MB and 0.4 s each).

The translation is deterministic and happens inside the simulator's step: the binding's
`js_compile` is a suspending import, so the network's time does not move while the tab
translates, and a replay is unchanged. A paced run stops for the translation's wall time (under a
second for the node).

### 2. The glue from a `blob:` URL, the policy unchanged (point 2)

Three ways were weighed for loading generated glue:

- **A `blob:` URL** (chosen): `URL.createObjectURL(new Blob([glue], { type: 'text/javascript' }))`,
  imported by the kit's `instantiate`; the core modules are compiled from the generator's bytes
  and passed as `modules`, so nothing is fetched by a URL relative to the blob. The page's policy
  is `connect-src 'self' [relay]` and no `script-src`, so this needs no change to it. (By the
  specification a policy in `<meta>` reaches the document only, and a Worker loaded from the
  page's origin is governed by the headers it is served with, which GitHub Pages does not set; the
  spike did not test the `<meta>` case apart, since the page names no scripts.) The check asserts
  the converse: under a header `script-src 'self' 'wasm-unsafe-eval'` on every response, the
  translation still runs (compiling WebAssembly needs only `'wasm-unsafe-eval'`) and importing the
  glue fails (`Failed to fetch dynamically imported module: blob:…`). A page that ever names its
  scripts must add `blob:` to the run Worker's `script-src`.
- **Glue written to Cache Storage and served by a service worker** from the page's own origin, so
  that `script-src 'self'` holds to the letter. Not chosen: it makes the letter true and changes
  nothing of substance. The glue is still generated at run time by the page's own code; whatever
  can write to the origin's Cache Storage can already run script there; so what the service
  worker must check (that the module it serves is what the page's translator wrote from bytes
  whose SHA-256 was the digest asked for) it can only take from that same code, unless it
  translates again, at the translation's full cost. It adds a service worker's lifecycle to a page
  that has none, a cache to bound and evict, and a first-load race (a page not yet controlled by
  its worker cannot import from it). Worth it only if the page's policy is tightened for another
  reason; then `blob:` in the Worker's `script-src` is the smaller change.
- **A fixed glue that interprets a component's shape**, no generated JS: core modules compiled
  with `WebAssembly.compile` and linked by data (the component's sections read at run time:
  instances, aliases, canonical lifts and lowers, resources, the async ABI). Not chosen: neither
  the kit nor jco nor wasmnet has one, and it is a component-model runtime written in JS, the size
  of jco's generator's runtime part and of the same subtlety, to avoid one `blob:` import. Its only
  gain is a policy with no generated script at all, which the page does not have and has not
  asked for.

### 3. wasmnet's page binding needs nothing (point 3)

The binding already does what `supply` by digest needs. A controller's `components.supply` reaches
the simulator, which checks the digest, the size limits and the import admission, and then calls
the page's `js_compile`, which asks `NetworkOptions.supply(digest, bytes)` for a `ComponentSource`
(the glue's URL and the compiled core modules) and keeps it under the digest; a device made from
that digest is loaded like any other. The spike's `sourceFor(digest, bytes)` is that function
(`spikes/tab-image/src/translate.js`). The same fabric component and the same node code then run
in a tab as on a box: what changes is two lines of the page's host (the grant and the hook), no
line of the node. The spike added Pages with `addComponent`, the way the page adds the terminal
late, because no controller in its world supplies. wasmnet's own page test covers a controller's
supply reaching `js_compile` and two devices made from the digest (`web/test/run.mjs`, the
replicas step), but answered from a source its page translated at build time under that digest
(the binding's fallback when `supply` is not given), not through the `supply` hook. So the hook
itself has run in no test that this spike found, and the spike's translation has not been reached
through it: two halves, each shown, not joined. S10b's build rung joins them, and its check is the
first to run the hook.

One gap, small: the binding keeps a supplied component's source for the page's life
(`this.sources[digest]` is never deleted), so its compiled modules and the `blob:` URL outlive
`components.release` and `component-dropped`. That is the first ask below.

### 4. No one else's translation (point 4)

A box or another tab could translate once and put the result in the store under the image's hash,
so that a tab fetches glue instead of the 8.8 MB generator. Not chosen, and not to be built:

- **Who vouches for it?** The image's hash names the component's bytes, not the glue. A glue put by
  another member is code the tab would run that nothing checks: the store's rule that bytes match
  their name does not reach it. To check it the tab must translate the bytes and compare, which is
  the work it was meant to save. A signature by the owner on the glue would move the owner's trust
  from bytes they put to code a member generated.
- **It breaks a mesh of tabs alone.** A mesh of tabs (0058, 0062) has no box to translate; every
  tab would wait for some other tab, the first never served.
- **It saves little and costs room.** Measured above: under a second and 8.8 MB once per tab.
  Stored, a translation is the component's core modules again plus a glue of half (Pages) to a
  fifth (the node) of the component's size, per jco and kit version (the generator's output changes
  with either, so the store would hold one per version in use).

What does help, later and in the tab's own hands: keep a tab's translation in its own storage by
`(image digest, kit version, jco version)`, so a tab opened again does not translate again (the
page's equivalent of 0069's compile cache). Not needed for S10b.

### 5. What a tab is to the mesh

Until S10b's build rung lands, as 0070 left it: a place that holds copies and runs no image by
reference, stating nothing. After it, a tab's node probes its fabric at boot as a box's does, finds
it may supply, and states **runs images**; placement then treats it as any member, a tab being in
reserve as before (0031). A tab that cannot translate (a browser without JSPI is already refused by
the page; a component the generator refuses; memory) fails the replica as a box would
(`image-refused why="…"`), and the others stand in. (As built, a failed translation is a failed
start in the hook's words, not `image-refused`: "Built", below.)

## Not chosen

- A blob of glue and no check of its source: every byte the tab runs is either the page's own
  code or generated by it from bytes whose SHA-256 is the name it was asked to run. The tab checks
  the digest itself before translating (the simulator also checks it before calling `supply`).
- Translating on the main thread: a Worker keeps the page answering; the spike translates in the
  run Worker. A dedicated translator Worker (compiled `WebAssembly.Module`s and the glue's text are
  posted to the run Worker) would let the page end a translation that runs away (a hostile image)
  and free the generator's memory after; the build rung should take it.
- A bundler (esbuild, rollup) for the translator's modules: a new dependency of tens of MB to do
  what 80 lines of the spike's build do, as the page's build already does for the signaller.
- Asking codelib or jco for anything before the build rung: nothing is missing. The asks below
  make it cleaner.

## What S10b's build rung would be

Small, and in `web/` and the page's build only (no node, fabric or wasmnet change):

- `web/scripts/build.mjs`: the translator's modules copied to `dist/` (the spike's copier, or the
  kit's export if the second ask lands), listed in `assets.json` as on demand.
- `web/src/run.ts`: the node granted `infraSupply`, the simulator given the supply admission 0070
  states (`setSupplyAdmission`, an ordinary device's imports), and `Network.create` given
  `supply`, which fetches the translator the first time, translates in its own Worker and answers
  the source.
- A check in the page's tests with the done-when of S10b: a box or a tab puts Pages' image in the
  store, a Deployment names its hash, a replica runs in the tab and serves a visitor; the tab's
  facts say it runs images.

About 150 lines of the page's code and a test, one pair, a day; the risk is in the page's tests
(timing of a paced run that stops while it translates), not in the translation.

## Built (S10b's build rung, 2026-12-11)

A tab runs an app's image it was not built with, by the same node and fabric code a box runs. What
the page adds is host glue in `web/` only; no line of the node, the fabric or wasmnet changed.

- **The grant and the rule.** Each box the page makes is granted `infraSupply` (the simulator's
  default limits: 16 MiB a component, 8 at once, 64 MiB in all), so its node's probe at boot finds
  that it may supply and states **runs images** (0070, section 5), as a box's does. The simulator
  admits a supplied component by what an ordinary device imports, as on a box (0070, section 4):
  `setSupplyAdmission` with wasmnet's `ImportPolicy::devices()` patterns, copied into `world.ts`
  as `DEVICE_IMPORTS` because the page binding has no name for them.
- **The hook** (`web/src/supply.ts`). `NetworkOptions.supply(digest, bytes)` starts a translator
  Worker (`web/src/translator.ts`) for each translation and ends it when it answers, so the
  generator's memory goes with it; the core modules are compiled in the run's Worker, the glue
  loaded from a `blob:` URL (the page's policy unchanged). The translator checks the bytes against
  the digest before anything else (the simulator checked them too).
- **The time bound: 5 s of the wall clock**, past which the translator Worker is ended and the
  translation fails. The simulator waits for `js_compile` inside a step (JSPI suspends it, which is
  what keeps virtual time still and a replay identical), so a translation that does not end holds
  the whole run; the page stops a run whose step takes 6 s (`STALL_MS`, decision 0027). The bound
  sits under that, so a runaway translation fails one replica and never the tab. Measured cold, the
  node's translation takes about 0.7 s and Pages' 0.4 s on a desktop: a phone at five times slower
  still fits.
- **The memory bound** is not one a page can set: a browser gives no cap on a Worker's memory. What
  bounds it is the input (16 MiB a component, the supply limits above) and the Worker's end after
  each translation. Measured below.
- **The revoke, by counting.** The binding keeps the source it was given for the page's life (ask
  72, `docs/wasmnet-needs.md`), and says nothing when the simulator drops a component. The run reads
  the journal instead: it counts, per digest, the boxes that journalled `infra-supply` of it, takes
  one away at each `component-dropped`, and revokes the glue's URL when none is left. A supply of
  the same digest again revokes the URL it replaces. The compiled modules stay in the binding's
  map until ask 72 is met.
- **On demand.** The build copies the translator's modules to `dist/tx/` with the spike's copier
  (`web/scripts/translator.mjs`) and lists them in `assets.json` as `translator`, `onDemand: true`.
  A tab no image is asked of fetches none of it. A tab that cannot fetch it fails that replica and
  runs on.
- **The owner's puts go through box 0's node**, as the page's other owner commands do
  (`object-put`, typed by the run): a client device signing as the owner would put the owner key
  into the run, against 0064. A console line is at most 64 KiB and a byte may take three characters
  in the node's text, so a put is at most 16 KiB (`OWNER_PUT_MAX`), and the check's image is cut
  in 16 KiB parts (Pages: 103 parts and a manifest), in one helper of the test (`putImage`), which
  the store's own large objects (the route's step 1c) will replace. Nothing on the page asks for an
  image yet: `put`, `apply` and `visit` are actions of the run the check sends.
- **No drift.** The check asserts that the tab's translation of a component the build translated
  (the client) is the build's, byte for byte: the glue and every core module. The tab's copy of the
  generator's options cannot part from the kit's without it failing. The codelib ask stands (below).

**What differs from a box.** 0070's table names the refusals a node hears when it supplies:
`replica-failed reason=image-refused why="…"`, the simulator's words for bytes over a limit or
imports the rule does not admit. Those are the same in a tab, which has the same rule. What a tab
adds is work that can fail later: wasmnet compiles a supplied component when a device is first made
from it, after the supply was taken, and on a box that compile of admitted bytes is wasmtime's,
which a component that passed the checks rarely fails; in a tab it is the translation, which needs
the translator fetched, the generator to accept the component, time and memory. The node has then
already said `image-supplied`, and a translation that fails reaches it as a failed start:
`replica-failed reason=<the hook's words>`. Those words are all a person sees, so they say it:
`this tab could not translate it: <why>`, with `why` one of: its translator could not be fetched;
its translator could not be started; its bytes are not those of its name; the generator refused it;
it took over 5 s and was ended; a core module did not compile. They are short because they arrive
after the fabric's and wasmnet's own (`the fabric failed it: ` and `` `sha256:<64 hex>` is not a
component this host compiles: ``), and wasmnet keeps a device's message to 200 characters: the
first run of the check cut longer words mid-word. As the node printed it in the check, its
escapes read:

```text
replica-failed app=other replica=… reason=the fabric failed it: `sha256:a7b171c3…` is not a component this host compiles: this tab could not translate it: its translator could not be fetched
```

The reconciler's backoff answers it as any failed start. A tab's failure does not
become `image-refused` without a change to how the node reads a failed start of an image's
replica; not made here.

**What the check shows** (`web/test/images.mjs`, `pnpm run test:images`, headless Chromium 154 in
the Linux guest on the published page's build, 2026-12-11; four runs, the times from all four,
the rest from the last, the first three slowed by the check itself, below):

- Each translation takes 465 to 518 ms of the wall clock in a fresh Worker: the digest 2 ms, the
  generator loaded 34 to 44 ms (from the HTTP cache after the first), translated 402 to 454 ms,
  the core modules compiled 4 to 6 ms. The client for the drift check: 403 to 420 ms.
- The supply hook is the path: n2 says `image-supplied`, the run translates that digest once, n2
  says `replica-ready` 208 ms of the boxes' clock later and 333 ms after the Deployment, and the
  visitor's `GET /` by the app's name is answered 200 with the site's page by the replica.
- With the translator gone from the server the replica fails in the words above, each box in turn
  (3 attempts, 12 to 14 ms each), and the tab runs on; once it is back the same image runs.
  wasmnet's refusal by digest does not stick: the node releases the image when its replica fails,
  and the next start translates again.
- Wrong bytes under a name: `image-mismatch` on every box that tried, nothing translated.
- Memory: the renderer that runs the page (the page, the run's Worker, the simulator and every
  device), resident: 405 MiB with the playground running and no image; 616 MiB once the owner put
  the site and three images (3.3 MB, typed to box 0 as about 10 MB of the node's text; the
  simulator's own memory, which holds the disks, 3 to 28 MiB, the devices 128 to 148 MiB);
  646 MiB with Pages translated and its replica ready, a peak of 713 MiB during the translation;
  659 MiB once a visitor was answered (devices 172 MiB, the replica among them); 709
  MiB after two more translations and the drift check, a peak of 745 MiB. A sampler of every
  Chromium process each second agrees (the renderer's largest resident 730 MiB). So one image
  translated and running costs the tab about 40 MiB resident, and the translation about 70 MiB
  more for half a second, the generator's Worker and its copies; the owner's puts through the
  console cost more than the image.

Two things the first runs showed, fixed. The run's watch for slow steps read the network's clock
and memory every 2 s, and the network refuses a call while it waits on a translation: the run
failed (`refused: a network call is still running`); the watch now uses what it read between
steps. And `window.bramble.view()` turned each byte of a `put` into a key of a JSON object, so a
check that polls it five times a second kept the renderer at up to 3.3 GB and stretched steps to 3
to 5 s, in which three translations ran past the 5 s bound and failed. That load is the check's own,
but it shows what the bound does on a tab whose thread is starved: the replica fails, the others
stand in, the tab runs on. (Chromium resets a process's VmHWM, so the peaks above are the largest
of a sampler's and the check's readings, not the kernel's high-water mark.)

**A phone-class device.** From the numbers, not measured on one. The translation is not what
decides: a phone two to five times slower than this desktop translates Pages in 1 to 2.5 s, under
the 5 s bound, and its 70 MiB for that time is small beside the tab. The node itself (8.5 MB,
0.7 s here) would take 1.5 to 3.5 s; an image near wasmnet's 16 MiB limit could pass 5 s on the
slowest phones and fail there, which is what the bound is for. What decides is the playground: 405
MiB resident before any image, about 700 MiB with an image running, in one renderer. A phone with 3
to 4 GB gives a tab in the foreground that much; a 2 GB phone may have the tab discarded in the
background. The 8.8 MB translator is fetched once per tab, on demand. And a phone states the low
power label (decision 0031) as a tab does today: placed in reserve, it runs an image only while no
box can, so the translation is rare where it costs most. Nothing about reserve changed.

## Asks

- **codelib (the kit)**: a browser entry for the translation, `codelib-web/translate` (bytes in;
  the glue's text, the core modules' bytes and the manifest out; no files, no Node), sharing its
  options with `transpile` so the two cannot drift, and listed by `browser-files` with the
  generator's modules it needs. The spike copies those options by hand from jco 1.42.0's
  `prepOpts` and jco-transpile 0.24.0's `transpileBytes`; a jco upgrade that changes a default
  would change the Node path's glue and not the tab's.
- **wasmnet (the page binding)**: drop a supplied component's `ComponentSource` when the simulator
  drops the component (`component-dropped`), and tell the embedder (an optional
  `NetworkOptions.released(digest)`), so the page can revoke its `blob:` URL and let the compiled
  modules go. And a step of its page test that supplies through `NetworkOptions.supply` (the page
  translating there, or at least answering a source from the hook), so the hook is covered where
  it is defined.
- **The browser**: nothing. JSPI, which the page already requires, `WebAssembly.compile` and
  module Workers are all that is used.

## The spike's check

`spikes/tab-image` (`README.md`): `sh scripts/stage.sh <web> <components>`, `pnpm install
--frozen-lockfile`, `pnpm run build`, `pnpm run check`. Its build holds nothing of Pages or the
node; the check serves their bytes apart and asserts: a page given nothing says so; Pages checked,
translated (glue and every core module equal to the Node path's), loaded from `blob:`, run, no
device crashed, the visitor answered, no page error; translated only, for its peak; the same bytes
under a wrong digest refused before translation; the node translated and compiled, equal to the
Node path's; under `script-src 'self' 'wasm-unsafe-eval'` the translation runs and the `blob:` glue
is refused. It prints the measures above. Not done: a controller's `supply` joined to the tab's
translation in one run (above), and a tab of the playground itself.
