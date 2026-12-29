# Bramble's app

What a person sees of Bramble on a phone and on a computer, drawn by Xilem (decision 0114). A workspace of its own, on the Rust
that `rust-toolchain.toml` names. What runs a Xilem view (`oxidroid-xilem`) is oxidroid's, public, at the revision that `Cargo.toml`
names.

- `look`: colours, letters, buttons, cards, lists, sheets and dialogs; and `tree`, all on the screen by its name.
- `motion`: how lists are thrown and things come and go.
- `screens`: Apps, Mesh, Settings, the way into a mesh. `State` is what they show, `Wish` what they ask for; they do nothing
  themselves. A phone's are in the files of their names, a computer's in `desk/`, by the lengths in `layout.rs`.
- `node`: the box behind them, run by `bramble-native-host` in the app's own process (decision 0115): a mesh begun, joined by a
  code or the owner's key, others let in, left; and its workbench, one file that the
  owner brings (`Home::works_at`). It knows no system either.
- `screen-host`: a view outside a browser, on the device's own GPU (decision 0102): what runs one within the app.
- `android`: the app for a phone, and how its APK is made; a workspace of its own (`android/README.md`).
- `window`: a view in a window on a computer, or without one, and a remote control for either (decision 0113; `window/README.md`).
- `desktop`: the program for a computer, a preview that is built from here; `desktop/README.md`.

An **app of the mesh that draws** (a view, decision 0105) opens in two ways, and is one app (decision 0125): written once, with nothing to port.

- **Natively**: Open on its card, on any device of the mesh, from 0.14.0 on: full screen on a phone, in the window on a computer, on the device's own GPU, with no browser and no
  download; the next Open has the newest version. The version opened last opens without the mesh too. On a device outside the mesh: the file `<address>view.wasm`, opened with
  Bramble there.
- **In a browser**: its address, on the device that has the box; the page is made around it. "In the browser" on the page behind the card leads there.

What it keeps natively and what it keeps in a browser are two stores. An app that answers with pages (HTTP) has the browser alone.

A **workbench** (decisions 0096, 0119 and 0120) is one file too, added the same way: the box runs it, and one sits at it here as at an app, on a computer in the window, in one of its
own or on the whole screen. The first time one is opened "Keep running" turns itself on.

A **development environment** for it (decisions 0117 and 0124) is one file as well, added the same way, and seen on the page behind the workbench's card.
The box starts anew for it, and makes it ready while the workbench is worked at.

## Checks

After `cargo run -p xtask -- build --without-image` in the tree's root. Nothing is shown or sounded, and the boxes meet on the loopback address
alone, at the relay of `brambled`'s checks.
Those of `desktop` want a GPU too, and `cargo run -p xtask -- web`.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --features bramble-screens/made-up -- -D warnings
cargo test --workspace --features bramble-screens/made-up
```

The pictures go to `target/pictures/` in the tree's root: `phone` and `desk` (the screens of a phone and of a
computer, at three widths, by day and by night), and `turned` (every place at ten sizes, a phone on its side among them). `SCREENS_LIKE=<directory>` holds the phone's against earlier ones;
`SCREENS_FONTS=system` draws the computer's in the system's letters.
