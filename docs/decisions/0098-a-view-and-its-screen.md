# 0098. A view and its screen: `bramble:screen`

Status: accepted and built, 2026-12-25: a spike's answer first (the screen ladder's G4c), then in the tree with
the first view that ships, the game on the page (G4d; "In the tree", below). The WIT is
`wit/screen/screen.wit`; one host serves it, a page's (`web/src/view-host.ts`, `view.ts`). After decision
0094, "What the surface lacks". What is said of "the spike" was seen there; its code is in the
development tree's history.

## Question

What do a host and a view say to each other beside `wasi:webgpu`, so that the same component runs as a
part or the whole of a window of `brambled`, of a page, of the Android app and of an iPhone, now alone
and later beside others, without the host pretending to be another?

## Answer

**One package of our own, `bramble:screen`, beside `wasi:webgpu` as published, and nothing of
`wasi-gfx:surface`.** The host calls the view, one call at a time, in the order in which things happened.

| The host calls (`view`) | |
|---|---|
| `start(setting) -> result<_, string>` | the error is a sentence for the person. What it leaves running goes on beside the calls |
| `change(setting)` | the whole setting: size, scale, what may be covered at each edge, shown, focused, dark, calm |
| `take(input)` | a pointer, a scroll or a key |
| `frame(now, picture)` | draw this `gpu-texture`, whole; it is shown when the call returns |
| `back() -> bool` | whether the view went a step back by itself |
| `close()` | a moment to put things away |

| The view calls (`host`) | |
|---|---|
| `draw-with(device)` | whose textures the pictures are; again after a lost device |
| `ask-frame()` | the picture is no longer right |
| `use-input(uses)` | which keys, and whether scrolling |
| `say(line)` | the words beside the picture |

**The spike shows it.** On one page the game stands twice, 360 by 420 and 260 by 400. One is played by the
keyboard and the other by a finger, turn about, and each ends as its own script says: the first heard 23
keys and no pointer, the second 20 pointers and no key. Then two of the smallest view, which says every
word it hears, hold the page to the rest. The check is the page's now (`web/test/game.mjs`).

### The way out

It is the host's, and the contract gives the view no word against it.

- **Back** (Escape on a keyboard, Android's gesture, whatever a host has) is offered: `back` answers
  whether the view went a step back by itself, out of a menu say. False, or no answer soon (the page
  waits 300 ms), leads out.
- **The host has a second way that asks nobody**: a handle of its own, and Escape held (800 ms on the page).
  The view hears of it only what follows: another size, no focus, not shown, or `close`.
- **Escape never comes as a key**, so no view can swallow it or be surprised that it is gone.
- **`close` cannot be refused.** The view has a moment (1 s on the page) and is then ended.

All of it works on a view in an endless loop, since the page does not wait in the view's thread: it was left
after 0.3 s and ended after 1 s, while the view beside it took keys. **What a host owes for this: a
view runs where the host's own input does not.**

In a browser's full screen Escape is the browser's own and leads out at once, unasked. Where a browser
lets a page have it (Chromium's keyboard lock), it is offered first. The contract covers both:
`back` is an offer a host may be unable to make. The lock itself was not checked: a headless browser has none.

### Why each thing is as it is

- **Calls, not streams.** A call answers within the frame, and the order of a press, a move and a change
  of size is the order of the calls. Over the surface's streams a frame waited for the component's own loop
  to wake, up to 5 ms (0094).
- **The host asks for frames, the view says when one is of use.** 0094 had the frame's answer say it; a
  call says it from anywhere: after a key, or when a picture has arrived. A view that stands still costs
  nothing, hidden or not. The host asks unbidden only for what the view cannot know.
- **A setting is told whole**, so that size and scale never disagree, and a host has one thing to compare.
- **`covered`, not "safe area"**: how far in from each edge the picture may be hidden, by a cut-out or by the
  host's handle. The host that lays a handle above the view says so with the same word.
- **A pointer that is `gone` is not one that is `up`.** Android and iPhone take a touch away for a gesture of
  their own. Lifted, a tap counts; taken away, it does not.
- **Keys are told beforehand.** A page and a window must decide at once whether an arrow scrolls what is
  around the view; no answer from the view comes in time. Keys held when the focus goes are let go by
  `focused: false` alone, which a host always knows, where the single `up` is often never heard.
- **A key's place is named by the W3C's table** (`KeyW`, `ArrowUp`). It is a published standard for keyboards
  and Rust's window crates use its names. Hosts that count otherwise (Android's key codes, the iPhone's
  USB usages) map by a table. This and `wasi:webgpu`'s own names are all that comes from the web.
- **`dark` and `calm`** are wishes; the game draws no bursts when calm.
- **Words** stand beside the picture for a screen reader, and because the game has no font.
- **Randomness is WASI's.** The spike's check fixes the seed there, in the host.

### Held against four hosts

By reading, but for the page. None has to pretend anything found so far.

| | A window of `brambled` | The Android app | An iPhone | A page |
|---|---|---|---|---|
| `scale` | the monitor's | the density | the screen's | device pixels |
| `covered` | the handle | cut-out, bars, the handle | the safe area, the handle | the handle; a phone's insets |
| `shown` | not minimised | the activity, and its surface being there | the scene in front | the tab, and in sight |
| back | Escape | the gesture or button | none: only the handle, and Escape on a keyboard | Escape |
| `gone` | seldom | `ACTION_CANCEL` | `touchesCancelled` | `pointercancel`, the mouse leaving |
| `frame` | the monitor's pace | the choreographer | the display link | an animation frame |
| a picture lost | uncovered, resized | the surface made anew | back in front | does not happen |

## In the tree

The noticeboard's card on the page has a second tab, and in it Thicket.

| Part | What it is |
|---|---|
| `apps/thicket` (`bramble-app-thicket`) | the game: its rules as a library with no dependency, its picture and the component's face for wasm alone |
| `components/wgpu-wasi` | the bridge from `wgpu` to `wasi:webgpu` (decision 0094) |
| `components/bramble-screen-probe` | the smallest view, which says what it hears and can be told to hang, to trap or to lose its device. For checks of a host; in no page |
| `wit/screen/` | `bramble:screen`, and `wasi:webgpu` as published beside it |
| `web/src/view-host.ts`, `view.ts` | a page's host: the canvas and the person's side of it, and the Worker the view runs in |
| `web/src/game.ts` | the tabs, the whole screen, the ways out, the line |

- **A view is built with a profile of its own** (`view`: small before fast) in a cargo run of its own, and
  `xtask` refuses one that imports more than the GPU, its screen and WASI's clocks, randomness and streams:
  no socket, no disk. The page's build refuses one whose calls came out as promises ("Found on the way").
- **One file on every host** (the owner, 2026-12-25). The page serves the component itself at
  `files/thicket.wasm`, says its SHA-256 in `assets.json`, and runs a translation of it. A PC, a phone and
  whatever comes after take that file by that SHA-256 and make their machine code from it: no host has a build,
  a feature or a patch of its own. **It is the one built on Linux**: `files/thicket.wasm` of the published page, from
  the first publication that has it, or what `cargo run -p xtask -- web` on Linux at the commit writes to
  `web/inputs/views/thicket.wasm`. Two so far, both built there with that command's cargo call and flags: 375,695
  bytes, SHA-256 `393dd8aff28a57c9e6023bcef13bc148cdcf96aa81a5e06dc1029193af0c5d7c`, whose three core modules are, by
  their hashes, those of the page published on 2026-12-25; and, not published yet, 376,412 bytes, SHA-256
  `6c413bb57e4b6e1e5e8eb312a55f8c1596676b854acdc6a0f28b48f7db7866e3`, in which a round that was out of sight stands
  until its player steers. Windows built other bytes of the first: 12 fewer, constants
  that differ, and paths with backslashes. Inferred, not shown: the constants are Rust's type identifiers, which
  follow the hash cargo gives `wgpu`, another there.
- **Nothing of it is fetched before its tab is opened**, the host's own code included.
- **A view that hangs is left first and ended after.** The way out never waits for the view. Once the person
  has left, by any of the ways, a view that has begun and gives no sign for 3 s is ended, and the line says
  so with a button to start it again. While the person stays, a slow view is only slow: they judge.
- **In the whole screen everything behind is out of reach** (`inert`), and the host's button stands above the
  picture and not on it, so nothing covers the picture and `covered` is nought here.
- **The page says why there is no game** in one line: a browser with no WebGPU, or a page whose address is
  not secure, which browsers give none.

### The browser's half of `wasi:webgpu`

**`@wasi-gfx/wasi-gfx-shim` 0.1.0, its WebGPU file alone, as published**, held to that version and its
hash by the page's lockfile and laid beside the page with its licence. Read whole before it came in: tables of
names for the most part, no network, no `eval`, built in public with provenance. One person maintains it,
who also writes the `wasi:webgpu` proposal, and it was published in August 2026. It is used because those
tables are 2,500 lines nobody should write twice, and the views' side of them is a standard's.

Everything that touches it is in `web/src/view-gpu.ts`, so that it can be taken out without a change to a
view. There, from outside, are put right:

- **a fault**: of a mapped buffer it kept the first range and gave it for every later one, whatever was
  asked, without an error: a second write landed on the first, a second read gave the first's bytes. Now
  each range is itself, may be asked again or lie across another, and a wrong one is answered in the WIT's word;
- **what it lacks**: a device's loss, the errors nobody caught, the two pipelines made without waiting for
  them; one feature's name it cannot pass on is said not to be there;
- **refusals** the WIT has a word for, which it let through as exceptions that end the view.

The check has the fault's case, and runs it on the package as published too: when that no longer goes wrong,
our part has had its time. **What would make us write our own**: a second fault of this kind, or no release
that follows the WIT when we move to the next.

## Not `wasi-gfx:surface`

0094 kept its half about pictures. It is dropped, for these reasons:

- Of 0.2.0 we used the size, the frames' stream, the texture of a frame and `present`. The first two say too
  little (no scale; no "none until something happens"), so `bramble:screen` says them again, and two
  interfaces would tell a view its size. What is left is a texture a frame: one parameter.
- **A host that serves half of it pretends.** Five streams of input would fail when called, and a view could
  ask for a size or change its format and be ignored.
- Its list of keys has the browser's own (`browser-back`, `browser-home`), it brings a second package for
  drawing without a GPU, and its repository states no licence.

**The cost**: a program written for `wasi-gfx:surface` does not run as a view unchanged. Drawing code does,
since all of it is `wasi:webgpu`: the game's painter and the bridge did not change. If the
WASI proposal grows a surface with a scale, ordered input and frames that are asked for, ours shrinks to
the way out.

## Left out, for a host or a view that needs it

- **Text from an on-screen keyboard**, with composing, and the clipboard. Needed by the first view with a
  text field on a phone. A keyboard's own text is there. Its place: another case of `input`, and a word of the view's saying where the text field is.
- **A tree for screen readers.** One line serves the game. A toolkit's view has more to say (Xilem makes such
  a tree): its own interface.
- **The mouse's shape**, hover styles, dropped files, a pen's pressure and tilt, a gamepad.
- **Asking for the whole screen.** It is the host's to give; the view sees a change. A view that must ask
  gets a word when there is one.
- **What to restore** when the view is opened again (answered by 0107: the view keeps a little itself), and links or
  addresses into a view.
- **Who may open a screen**: a resource kind and an action of the access core's, asked where the view is
  started (G6). The contract holds no rule.
- **How much GPU a view may use**, and a view's own device limits (G7).

## Found on the way

- **What `start` leaves running stops with it in the host kit**, which runs a component's tasks only while a
  call is open. A view that lost its device never asked for another. The page now lets the component run
  on each time the GPU answers. A native host must do the same.
- **The shim** (0.1.0) has no `device.lost` either; the page puts it in from outside, as it does
  `on-uncaptured-error`.
- **Why the translator makes promises of a view's calls: found.** Not the Rust compiler (0094 left it open)
  but the component encoder that comes with it. An async function of the host's that takes and returns
  nothing in memory, here `on-submitted-work-done`, is given by the newer encoder to the main module
  directly. The kit's translator then makes every export wait. The same core module wrapped by both encoders differs in this, and
  without that one import the newer encoder's component answers at once. The page's build stops and
  says so in words. Rust 1.98.1's encoder is the older kind; before the tree's Rust moves, the translator has to be
  mended or the import kept out.

## What was not chosen

- **Streams of input and frames**, the surface's way: slower to wake, and the order lost.
- **The view answers each key with whether it took it.** On a page and in a window the answer is too late.
- **`frame` answers whether another is wanted** (the spike's first form): it needs a second way for a
  picture that changes between frames, and one word serves both.
- **A `resource` for the screen**, so that a component could have several. A view has one for its life; two
  views are two components, each ended alone.
- **Lengths in the unit of `scale` rather than pixels.** A view draws in pixels; the other way each host would round by itself.
