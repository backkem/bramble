# 0102: a view outside a browser

Rung G5 of the screen ladder, its first part: the game of the page, the same file, on a machine's own GPU without a
browser. A PC runs the checks; a test app has it on a phone. The host is `app/screen-host` since 2026-12-29, a member of `app`'s workspace; its checks stayed in the development
tree's `spikes/screen`, where it was. The contract is decision 0098's and did not change.

## Question

Can a host outside a browser run the component file the page runs, and what does that take?

## Answer

**Yes, that file.** Thicket as the page serves it, by its SHA-256 (0098, "One file on every host"), is compiled by
wasmtime for the machine and drawn by `wasi-webgpu-wasmtime` 0.8.0 on `wgpu-core`. The script that the page's check
plays, four rounds, ends in the same words.

Checked on Windows on an RTX 3070 Ti by DX12, and on Linux on SwiftShader, a GPU in software, by Vulkan (2026-12-25).
Measured in one run on SwiftShader, on a machine with other work:

| | 360 by 420 | the same at scale 3 |
|---|---|---|
| Start, compiled before | 44 ms | 50 ms |
| The view's own part of a frame, median | 0.08 ms | 0.08 ms |
| the same, 99th in a hundred | 0.15 ms | 0.50 ms |
| Calls out of the view, a frame | 21 | 21 |

On a phone, a Pixel 10a with a Mali-G715 (the owner's), in a test app: on 2026-12-25 60 pictures a second, 99 of 100
within 20 ms of the one before and none more than 32 ms; a day later, by the display's own signals, 120 a second
without asking for it: 14,268 pictures, half within 9 ms, 99 of 100 within 12, the longest 22.4, one over 20.

**The first picture came 150 ms after the press, and 102 of these were the making of a device**: from the view's
loading to its first command, its question for an adapter among it. The rest was the engine (4 ms, made before), the
view (3), the layer (11) and the first picture with its pipelines. On a PC (RTX 3070 Ti, Vulkan) a device is 50 to 60 ms
too (the first after a while 249), the second much as the first, with `wgpu-core`'s check of indirect draws and without it: it is the driver's
own work and not to be had cheaper, so it is to be done before it is waited for. A view is therefore opened without a
window and unseen, stands with its device, and is asked for its first frame when it is shown (`Host::open`, and
`shown` in its setting). Nothing in the contract or in the host is made for it.

The view's own part is its code and the calls it makes; what the GPU then does is not in it. The bytes a frame moves
were not counted again (0094: 8 to 33 KB on the page, by an earlier build of the game). Compiling took 52 ms.
A view in an endless loop was led out of after 0.3 s and ended after 3.3 s, while another went on. The machine code
for an AArch64 phone is 1.1 MB.

### The parts

`bramble-screen-host` runs a view and nothing more. What it is given: a component, a window as a raw handle, the
setting, input, and the moment of each frame. What it gives back: words (it started; it wants a frame; it says a line;
it ended, and how). It names no system: the glue between a system's windows and this crate is the app's.

- **A thread and a store for each view**, and an epoch by which it is ended wherever its code is. No call into a view
  is waited for by the caller. The way out of 0098 therefore holds here as on the page: out at once, and the view
  ended after.
- **What a view may import** is `wasi:webgpu`, `bramble:screen` and of WASI the clocks, randomness, streams and what
  Rust's `std` names besides (the seed it asks for its maps among them: a view that was the second to run here was
  refused for it). A view that wants a file or a socket is refused by name when it is opened.
- **A finger's last word is in the picture.** A frame waits for a texture to draw on, by which the display holds a view
  back. What was done on the view's screen in that time is told to it before it draws, not after.
- **Compiled before, or here.** What an app holds built in is machine code made on the build machine from the same bytes.
  A view that comes as a file is compiled where it is opened: the `compile` feature, and Cranelift with it, which
  Bramble's app on a phone has in it already, for the images of apps. `Host::engine` says by which engine, so what was
  kept of another is not loaded.
- **What a file is, before it is compiled** (`about`, `compile`): the first eight bytes say whether it may be a component
  at all, so a large file of another kind is not read to its end; then its sections, by `wasmparser`, which the compiler
  brings: the name it gives itself, and whether it is cut, damaged, no view, or a view of another version of
  `bramble:screen`, each a sentence for whoever opened it. `Host::fits` says of what was compiled whether all it asks
  for is there.
- **A panic of the GPU's library ends the view**: it is caught on the view's thread, and the host goes on.

### `wasi-webgpu-wasmtime`, read and tried

2,900 lines over `wgpu-core`, one person's for the most part, who also champions the proposal. It vendors the same
`wasi:webgpu` 0.3.0-rc.2, unedited. What this found:

- **Some calls stop the component with "TODO"**: `label` and `set-label` of most resources; `set-immediates` of the
  render pass, compute pass and render bundle encoders; `gpu-texture.texture-binding-view-dimension`;
  `gpu-uncaptured-error-event.error`; and `gpu-adapter.request-device` when it fails for another reason than a
  feature or a limit the adapter lacks. (`gpu-canvas-context` too, which is a page's.) The game makes none of these
  calls, so nothing is wrapped. `wgpu-wasi` passes `set-immediates` and the texture's dimension on for an app that
  asks. A host for views of others has to put these right first (the screen ladder, G2 and G7).
- **It asks for an adapter with no surface in mind.** On a machine with two GPUs, the one it gives may not be able to
  show on the window. Not met: the PC tried has one card.
- **Pipelines "made asynchronously" are made on the spot**, on the view's thread. The caller is not held up; the view
  is.
- **A surface is not its subject.** It lets its host connect a texture of `wgpu-core`'s own, and that is how a
  window's picture reaches the view here, by a documented call and no change to it.

**It is taken on conditions** (the screen ladder, "The crates of a view's host, judged"): held to `=0.8.0` and read
again at each change; only views of our own until the points above are put right; named by `bramble-screen-host` alone;
and **a panic in it is the end of the view and never of the app**. Some of what a view says reaches an `unwrap` there: a
bind group layout whose `min-binding-size` is 0, which the standard allows, is one. The panic is caught on the view's
thread, before its store goes, and the store then gives back the view's device and all it had of the GPU. What stays is
shared by all views, `wgpu-core`'s registries, whose locks are `parking_lot`'s: they open when a panic unwinds and are
not poisoned. So every app that carries a view **is built to unwind**, and its profile says so. The check does it with
a second view beside: the one ends with a sentence, nothing of it is left on the GPU, the other draws on, and so does a
view opened after. Not held by this: a panic on the one thread that asks the GPU what is done, which all views share,
and a crash in a driver (G7).

### What it brings

For Android's target, 37 crates that Bramble's app does not have yet (it has wasmtime). Five of them run at build time
alone. No C, nothing linked at build time: Vulkan's library is opened when the first view starts. No NDK's crate.

| Whose | Which | Licence |
|---|---|---|
| wasi-gfx, one person for the most part | `wasi-webgpu-wasmtime`, `wasi-gfx-runtime-shared` 0.8.0 | Apache 2.0 with LLVM's exception |
| gfx-rs, whose `wgpu` Firefox draws with | `wgpu-core`, `-hal`, `-types`, `-naga-bridge`, `-core-deps-…`, `naga`, `naga-types` 30.0.2, `spirv` | MIT or Apache 2.0; `spirv` Apache 2.0 |
| ash-rs; Traverse Research; Embark | `ash` (the names of Vulkan's calls); `gpu-allocator`; `presser` | MIT or Apache 2.0 |
| smol-rs | `async-broadcast`, `event-listener`, `event-listener-strategy`, `parking` | MIT or Apache 2.0 |
| the Rust project, Tokio, Google | `futures-executor`, `futures-macro`, `unicode-width`; `tokio-macros`; `zerocopy`, `zerocopy-derive` | MIT, Apache 2.0 or BSD 2 |
| one person each, or a few | `parking_lot`, `parking_lot_core`, `lock_api`, `half`, `bit-set`, `bit-vec`, `ordered-float`, `raw-window-handle`, `codespan-reporting`, `android_system_properties`, `profiling`, `static_assertions`, `document-features`, `litrs` | MIT or Apache 2.0, one of the two for some |

## Not chosen

- **`wasi-gfx-runtime`'s own surface and its event loop**: 0098 says why the contract is not `wasi-gfx:surface`; and it
  brings `winit`, a second loop beside the app's own.
- **A process of its own for a view.** It would hold what the epoch cannot, a driver that crashes. G7 decides it.
- **A build of the view for native hosts.** The owner: the same binary on any host.
