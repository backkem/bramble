# 0114. The app around a view, in a window on the PC

Status: accepted, 2026-12-27 (rung G3 of the screen ladder, its second stage, first half: with a made-up mesh). Built: `app/`,
and `Front` in `app/window`. Builds on 0098 (a view and its screen) and 0113 (the window and its remote control).

## Context

0113's window has a view and nothing else. The owner wants about what the phone's app has, drawn by Xilem, with a view open
beside the app's own things, in a window of its own, or on the whole screen. The phone's app had those screens already, in
another repository. (It takes them from here since 0.10.1, and is in this tree since 2026-12-29: `app/android`.)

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

## Addendum, 2026-12-29: the room chooses, never the device

Rung G5h, its first part. The phone's app was held upright, and `app/screens` had two sets of screens, chosen by `Here`; the
computer's had a narrow form that was a second copy of the phone's. The owner wants the phone's app to turn, and one set.

- **`Room`** (`layout.rs`) is all that chooses: the width between what reaches in from the sides, the height, and the letters.
  Under 620, or with the largest letters at any width, everything has the phone's screens; from 620 the rail, from 1000 the
  list, on a phone too. The computer's narrow form is gone. The same page is open in each form, rolled as far, with what was
  typed: one `Nav` for all.
- **What a device can do is data** (`Can`): scan, hand a text on, ask in a sheet, give an app a window of its own, let devices
  in. A form shows what is there and asks for no device.
- **Height counts.** A window lower than 480 and wider than high has smaller margins and rolls, and an app that draws in it has its
  bar as a strip at the left: a bar above would take a sixth of 412. What reaches in counts at all four sides, in sheets too.
- **A finger decides sizes**, by the theme (`Theme::fingers`): what is pressed is at least 44 high on a phone in every form.
- `tests/turned.rs` draws every place at ten sizes, by day and by night. It goes to all that is pressed and finds it whole, clear
  of the edges, and not over another thing; and turns there and back in every place, to the same picture.

A phone's upright pictures are the same to the byte. A computer's at its two wide forms are too, but for the way into a mesh, which
got the way to the settings that its narrow form had: a window made wider would have lost it.

Not chosen: a second threshold for a phone on its side. 915 is a window of 915, and what differs there is its height.

**On the phone** (the rung's second part) the app turns as Android's own switch says, and stays the same activity.

- **What reaches in** is the system's bars and the camera, on all four sides, as Android says it for the window there is. From
  Android 15 the window is laid out under the camera on its side too; on 14 it is beside it, and nothing reaches in there. Android is
  asked again each time it wants the window drawn anew, so also where a phone goes from one side to the other.
- **A keyboard is no part of that**, and no screen of the app moves for one. Who writes hears of it: a name is written in a dialog of
  Android's, which makes its own room, and a view is told how much of it the keyboard covers (0112). As one of the insets it would lay an
  app that draws out anew, and make its surface again, each time it comes or goes.
- **An app that draws lies at `Screens::spot()`** on the phone as on a computer. Turned, its fingers are lifted, its layer and its size
  are the new ones, and it is asked for a picture at once; until that is there Android scales the last.
- **The camera's pictures** are turned by how the camera sits less how the screen is turned, looked at ten times a second while it
  is open.
- **A frame before `App::window`**: `oxidroid-xilem` tells the size after the first frame of it. Nobody sees that one: Android shows a
  turned window after it has asked for a frame itself, which is the next.

## Not chosen

- **`masonry_winit`**: it owns the window and its surface, and draws by a device of its own; a view could then only be in another window.
- **A child window for the view**: it is another thing on each system, and is not there without a window.
- **The view's picture as an image in Xilem's scene**: each picture would go through the processor.

## Open

- The node behind it, and the system's dialog for a file: decision 0115.
- The edge of a round corner over a view has no half tones.
- The system's own screen reader is not told of the tree yet.
