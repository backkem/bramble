# 0114. The app around a view, in a window on the PC

Status: accepted, 2026-12-27 (rung G3 of the screen ladder, its second stage, first half: with a made-up mesh). Built: `app/`,
and `Front` in `spikes/screen/window`. Builds on 0098 (a view and its screen) and 0113 (the window and its remote control).

## Context

0113's window has a view and nothing else. The owner wants about what the phone's app has, drawn by Xilem, with a view open
beside the app's own things, in a window of its own, or on the whole screen. The phone's app has those screens already, in
another repository.

## Decision

**The look and the screens are one, for a phone and a computer**: `app/look`, `app/motion`, `app/screens`, moved here with no
word of either system in them. A state says which it is on (`Here`), and that chooses the words and the layout. The phone's
layout is as it was, pixel for pixel but for five pictures whose words were changed on purpose; a computer's (`desk`) follows the
width of its window: from 1000 the places have their words beside them and two columns, from 620 a rail, under it a bar below.
Every length of it is in `layout.rs`.

**A workspace of its own**, `app/`: Xilem 0.5 wants a newer Rust than the tree is on, and `brambled` takes none of its crates.

**Xilem's views are driven by `oxidroid-xilem`'s `Ui`**, which the phone's app is drawn by, and not by `masonry_winit`: one way
from a finger to a picture on both, pixels made by the processor, and a window that is ours, which a view has to share.
It got a mouse, a keyboard, a wheel, a clipboard and names for what is on the screen.

**A program around a view is a trait, `Front`**, in the window's crate. It draws into the same `Glass`, says where the view is
(in this part, on the whole screen, apart) and what it wants. Which of the two a key or a finger is for is decided in
one place, `stage`: a pointer belongs to whoever it went down on until it is up, and keys to whoever was touched last.

**Two devices, one window.** A view brings its own GPU device, and a driver was seen to refuse a window to one device while
another that had it is there. So while there is a view, what the program draws is on the view's device too, also when the
view's pictures go to a window of their own; after it, on the program's again. The two are put together by copying. What the
program draws may lie over the view in rectangles: rows of them round the corners, and hold "Hold Esc to leave".

**Things are pressed by their names.** The remote control has `press <name>`, which scrolls to it and clicks its middle by
the mouse as a person would, and `tree`, which says all there is. Both read the tree that Masonry makes for who does
not see the screen: what an agent cannot find there, a screen reader cannot either.

**One leaves a view by leaving its place.** Back, or another place in the list, ends it; in a window of its own it goes on.
Closing that window ends it. Escape as in 0113, and a short one leaves the whole screen for the window first.

## Not chosen

- **`masonry_winit`**: it owns the window and its surface, and draws by a device of its own; a view could then only be in another window.
- **A child window for the view**: it is another thing on each system, and is not there without a window.
- **The view's picture as an image in Xilem's scene**: each picture would go through the processor.

## Open

- The node behind it, and the system's dialog for a file: decision 0115.
- What `app/` needs of oxidroid and is not public yet is in one crate, `oxidroid-xilem`: its changes since the revision in
  `app/Cargo.toml`, laid over that revision with no other crate changed, build `app/` and oxidroid's own example for a phone.
- The phone's app still has its own copy of these screens, until it takes these.
- The edge of a round corner over a view has no half tones.
- The system's own screen reader is not told of the tree yet.
