# 0094. A view draws through `wasi:webgpu`

Status: a spike's answer, 2026-12-25 (the screen ladder's G4a and G4b), promoted the same day (G4d): the
bridge is `components/wgpu-wasi`, the game `apps/thicket`, the page's side `web/src/view*.ts`. What the
spike was, with the meter that took the numbers below, is in the development tree's history. The contract
between a host and a view is decision 0098, which dropped `wasi-gfx:surface`; what is said of it here is as
measured before. Decision 0098 also says what became of the shim and of its faults.

## Question

Can a component draw on a page through the published `wasi:webgpu`, can Rust's `wgpu` run on it, and
is what comes out fast and small enough for a tiny game on the public page?

## Answer

**Yes: on a GPU in software, where the numbers are from, and by hand on a real one, where the owner played it.** Two components draw on an
OffscreenCanvas in a Worker of their own, by `wasi:webgpu` 0.3.0-rc.2 and the picture half of
`wasi-gfx:surface` 0.2.0, neither edited:

- **a triangle**, with no toolkit and no `wgpu` (G4a): the interface alone is enough to draw;
- **Thicket**, a bramble that grows (G4b), drawn with `wgpu` 31.0.1 on a bridge of ours. A whole round
  is played by a script by keys and by a finger, ends as its rules say, and is seen in the pixels.

A frame of the game costs the Worker 0.3 to 0.4 ms at the median, 13 calls to the host and 8 to 33 KB
copied, at a card's size and at a full screen's alike. The page fetches about 210 KB for it (brotli).

## The parts

| Part | What it is | Lines |
|---|---|---|
| `wgpu-wasi` | `wgpu`'s API over `wasi:webgpu`, by `wgpu`'s own seam for a backend from outside (its feature `custom`). It knows no screen: a surface's owner gives it a frame's texture and takes its device. No word of Bramble in it | 2,148 |
| `thicket` | the game's rules, sans-IO, no dependency, no unsafe code: a fixed step of 1/120 s, so a round is the same however often it is drawn | 863 |
| `thicket-view` | the picture: one pipeline, one list of shapes, one instanced draw a frame; and the component's face | 1,018 |
| `page` | the Worker, the surface over an OffscreenCanvas, the page around it | 715 |

The host's side of `wasi:webgpu` is the WebGPU half of `wasi-gfx-shim` 0.1.0 as published.

## Measured

Headless Chromium 154 in the Linux guest, a Ryzen 9 5900X, two runs of the committed build with nothing
else in the machine's queue; the numbers are the second run's. The medians of the whole call differ from
the first run's by at most 13 %. **"First" and "right after a key" are one frame each** and say an order
of size: their wait
for the GPU was 3.9 ms in one run and 42.5 in the other for the card's first frame.
**The GPU is Chromium's in software (SwiftShader)**, so the wait for it is this processor's work and
says little of a GPU. The browser's clock counts in steps of 5 µs, and the measuring itself is in the
times. Milliseconds, medians of 259 frames ("growing"), 60 ("nothing changed", "19 berries"), or the one frame.

| Frame | Whole call | in the component | boundary (glue) | the browser's WebGPU | then, the GPU | calls | bytes copied |
|---|---|---|---|---|---|---|---|
| card, 360 × 420: first | 0.85 | 0.17 | 0.57 | 0.12 | 3.9 | 13 | 6160 |
| card, 360 × 420: nothing changed | 0.29 | 0.05 | 0.15 | 0.08 | 4.1 | 13 | 8052 |
| card, 360 × 420: right after a key | 0.66 | 0.27 | 0.26 | 0.14 | 5.2 | 13 | 8140 |
| card, 360 × 420: growing | 0.29 | 0.06 | 0.15 | 0.08 | 5.1 | 13 | 9592 |
| card at a phone's scale, 1080 × 1260: first | 0.88 | 0.14 | 0.62 | 0.13 | 6.9 | 13 | 6160 |
| card at a phone's scale, 1080 × 1260: nothing changed | 0.38 | 0.08 | 0.19 | 0.11 | 11.8 | 13 | 8052 |
| card at a phone's scale, 1080 × 1260: right after a key | 0.67 | 0.27 | 0.26 | 0.14 | 7.8 | 13 | 8140 |
| card at a phone's scale, 1080 × 1260: growing | 0.37 | 0.08 | 0.18 | 0.12 | 11.9 | 13 | 9592 |
| 1080 × 2400: first | 0.90 | 0.12 | 0.65 | 0.13 | 8.4 | 13 | 6292 |
| 1080 × 2400: nothing changed | 0.41 | 0.09 | 0.20 | 0.14 | 18.5 | 13 | 8184 |
| 1080 × 2400: right after a key | 0.65 | 0.26 | 0.25 | 0.15 | 14.2 | 13 | 8272 |
| 1080 × 2400: growing | 0.41 | 0.09 | 0.19 | 0.13 | 18.5 | 13 | 8492 |
| 1280 × 800: first | 0.87 | 0.12 | 0.63 | 0.12 | 4.8 | 13 | 6688 |
| 1280 × 800: nothing changed | 0.36 | 0.07 | 0.18 | 0.10 | 7.9 | 13 | 8580 |
| 1280 × 800: right after a key | 0.64 | 0.26 | 0.26 | 0.12 | 4.5 | 13 | 8668 |
| 1280 × 800: growing | 0.34 | 0.08 | 0.16 | 0.10 | 8.2 | 13 | 10076 |
| card, 360 × 420: 19 berries | 0.34 | 0.11 | 0.12 | 0.10 | 11.4 | 13 | 33352 |

- "First" is the first frame of that size on a view already started. "Nothing changed" is drawn only
  because the measure asks: a sprout that waits, or a withered round, asks for no frame, and gets none.
- **By the clock**, at a card's size for 4.8 s of steering: 288 frames, 16.67 ms apart at the median and at
  the 99th in a hundred, no frame missed; the call 0.28 ms, 0.41 at the 99th. From a key on the page to
  the page hearing of the frame drawn for it: 1.8 ms, one try in each run.
- **Start**: 78 ms to load and instantiate over loopback, 72 and 97 ms for the adapter, the device and the
  pipeline, 5 ms for the first frame.

| Size, bytes | raw | gzip | brotli |
|---|---|---|---|
| the component, Thicket | 375,318 | 124,121 | 100,839 |
| the component, the triangle | 104,441 | 38,245 | 31,644 |
| Thicket translated: core modules | 292,797 | 107,060 | 87,691 |
| Thicket translated: glue | 1,839,868 | 146,766 | 92,224 |
| the kit's browser modules | 80,365 | 27,720 | 24,080 |
| the shim's WebGPU half | 64,722 | 8,330 | 7,116 |

A tab fetches the last four: 290 KB by gzip, 211 KB by brotli. The published page has the kit already.
The translation takes 0.5 s when the page is built. The tasks for `wgpu`'s callbacks (wit-bindgen's
`async-spawn`) are 25 KB of the component; without them callbacks do not work.

**What a real GPU has to confirm**: the GPU's own wait (at 1080 × 2400 the software one takes longer
than a frame of 60 a second has), the time to make a device and a pipeline, and the pace of a phone's
screen at 90 or 120 a second. What a phone's processor makes of the 0.3 ms is not measured either.
**Inferred, not measured**: the boundary costs about 10 to 20 µs a call here, so some hundreds of calls
a frame would fit and thousands would not. Drawing in few, large calls is what keeps a view cheap.

## What the surface lacks

`wasi-gfx:surface` serves its pictures here (size, resize, frames, the texture of a frame, present). Its
input is not served. What a view needs and it does not say, for G4c, in no browser's terms:

1. **The canvas**: size in pixels **and scale**, told together and at any moment, also between two frames;
   the safe area. Whether a view configures its surface again after a resize must be said (here: no).
2. **One stream of input in one order**: the surface has a stream per kind, and the order of a press and
   a move is lost. A pointer needs an id, whether it is a finger, a pen or a mouse, its buttons, a wheel,
   and being **taken away** by the host, which is not the same as lifted (lifted without a drag is a tap).
3. **Keys**: by place and as text, repeats marked, and **all let go when the focus is lost**. A host that
   must decide at once whether a key is its own or the view's cannot wait for the view's answer: the view
   says beforehand which keys it uses.
4. **Frames**: the host asks, with a time from a clock that only goes on; the view answers whether it
   wants another. This is how a still view costs nothing. A stream of frames, the surface's way, can be
   not read, but cannot say "none until something happens".
5. **Shown or hidden, focused or not, light or dark, less motion wished**: each told at the start and on change.
6. **Words beside the picture**: one line for the eye and for a screen reader, which the host shows. The
   game has no font for this reason.
7. **The whole screen**: the way in and out is the host's, and to the view a resize.
8. **Errors and the end**: a start that fails in a sentence; asked to close, a moment, then ended; a lost
   GPU device, which today ends the view.
9. Not for the contract: the seed the spike's view is started with. A view takes randomness from WASI.

**Input and frames as calls, not streams**: a frame asked of the triangle over the surface's stream
reached it and was presented in 0.5 to 0.9 ms at the median and up to 5.4 ms, since the component's task
is woken by its loop. The game's view exports plain functions instead, and the whole of a frame is one
call of 0.3 ms.

## Found on the way

- **The kit decides whether a plain export answers at once, and a view depends on it.** Built with the
  tree's Rust (1.98.1), `frame` returns its answer. Built with 1.100.1, the same source is translated so
  that every export returns a promise, and a frame would be drawn after its turn. The page refuses such a
  build in words. The cause was found with G4c: the component encoder that comes with the newer Rust, not
  its compiler (decision 0098, "Found on the way"). **To settle before the tree's Rust moves.**
- **A finger that taps and does not drag** did nothing at first: the scripted round only dragged, and a
  random one found it. A tap now sends the vine to its place, and the check has one.
- **The shim** (0.1.0): its surface makes a `<canvas>` in the document, so it cannot serve a Worker, and
  is replaced here. Its WebGPU half has no pipelines made aside (`create-…-pipeline-async`) and no
  `on-uncaptured-error`; `get-mapped-range-set-with-copy` ignores its offset after the first call; asking
  for one ASTC feature throws. The game needs none of these.
- **`wasi:webgpu` spells limits by its own methods' names** (`max-texture-dimension1-d`), features by the web's.
- **`wgpu` asks a buffer's size with every slice of it**: three calls a frame until the bridge kept it.
- **The bridge is for wasm alone**: on other targets `wgpu` always brings `wgpu-core`.
- **A headless Chromium** has WebGPU in software only with four switches together (`page/test/browser.mjs`).
  Under an emulated scale it counts device pixels as CSS pixels; the page then takes its own product.
- The repository of `wasi-gfx:surface` states no licence; the WIT is taken from the runtime's, which
  carries it under Apache-2.0 with the LLVM exception.

## What was not chosen

- **`wasdk-wgpu`**, which bridged the same way up to 0.7: tied to its own
  system's views, and on another interface since (the owner's word).
- **Drawing by `wasi:webgpu` without `wgpu`**, as the triangle does. It imports 15 functions of the
  interface where Thicket, through `wgpu`, imports 166 whether it calls them or not, and most of the glue
  is for those. But every view would be written against a release candidate's bindings, on no other host
  than ours. What Thicket would weigh that way was not tried.
- **A `wgpu` surface in the bridge.** It would tie the crate to one surface interface. A frame's texture
  goes in by `texture`, and the bridge stays about the GPU.
- **Xilem and Vello in this step**: dropped for the game by the owner's milestone (G1 keeps them).
- **A font in the game**: size, and words a screen reader could not read.
