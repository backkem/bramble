# Bramble on a computer

`bramble-desktop` is Bramble in a window: a box of your own in a mesh, the apps of that mesh, apps that draw on your graphics card, and a
workbench if you bring one. It is a preview: it is built from this source, nobody makes a download of it, and what it keeps may not be
read by a later one.

| | |
|---|---|
| Windows | where it is made and tried |
| Linux | does not build yet: its window comes by `winit`, whose parts for Linux are not taken |
| macOS | never tried |

## Build and start it

It wants what the tree's root wants (its `README.md`: Rust, `wac` and `wasm-tools`), and a graphics card by DirectX 12 or Vulkan. The first build takes some
minutes. In the tree's root:

```sh
cargo run -p xtask -- build --without-image       # the parts its box is made of, in target/components
cd app
BRAMBLE_COMPONENTS="$PWD/../target/components" cargo build --release -p bramble-desktop    # with them in it
target/release/bramble-desktop
```

In PowerShell, `$env:BRAMBLE_COMPONENTS = "$PWD\..\target\components"` first. Without that variable the program looks for `components` beside itself,
or where `--components <directory>` says. `BRAMBLE_RELAY=<url>` at the build, or `--relay <url>` at the start, is where a mesh that is begun here meets; without one
no other device finds it, and the program says so.

No app is built in (decision 0123): one is added by the button, or by dropping its `.wasm` on the window. One that draws is copied and stays here; one that
runs on boxes, as the noticeboard does, goes into the mesh, if this computer keeps the mesh's key. Files that lie beside the program or are named at its start are shown
too. A **workbench** and a **development environment** for it are files that are added the same way; no workbench comes with it.

Closing the window ends the program, unless "Keep running" is on: then its box goes on, and an icon by the clock opens the window again or quits.

## Where its data lies

In one directory of yours: `%LOCALAPPDATA%\bramble-desktop` on Windows. In it are the box (`box`, with the key by which it is known and what a workbench worked on), **the
owner's key of a mesh that was begun here** (`keys`; whoever has it owns the mesh), the apps that were added (`apps`), what they keep
(`keeps`), and the way to the program that runs (`main.control`). Deleting the directory deletes all of that for good.

`--home <directory>` names another. On Windows a directory outside your own folder can as a rule be read by everybody with an account on the computer, the keys in it too;
the program says so when it starts there. On Linux and macOS it makes the directory for you alone.

## Who else is on this computer

Do not run it on a computer that others have an account on: every app of the mesh is open to all of them, at `http://<app>.localhost:47090/`. Your workbench is not: it
answers you alone, in this program or in a browser that came by a link from it (decision 0127).

## Steering it

The program has a remote control, for tests, scripts and agents: a second start of it with `do` has the first one press, type, wait and take pictures.

```sh
bramble-desktop --made-up --unseen app.wasm &              # with a made-up mesh, no box and no window
bramble-desktop do tree                                    # all that has a name on its screen
bramble-desktop do press Open app
bramble-desktop do wait open
bramble-desktop do press Own window
bramble-desktop do window own                              # the steps after this are about that window
bramble-desktop do picture now.png
bramble-desktop play steps.txt app.wasm --size 420x860 --dark    # the steps by itself, with no window, and it ends
```

**Who can steer it.** Nobody, unless you say so at its start. A window that was started as usual answers one step, `show`, which brings it to the front. One started with
`--steered`, or without a window (`--unseen`), does whatever it is told by a program that can read its directory, which is any program that runs as you,
an administrator's, and with `--home` somewhere open, others' too. That is much: such a program presses Yes in its dialogs, reads what is on its screen, types into a workbench, and
has files written where it says. So use `--steered` for a test and with a `--home` of its own, not for the mesh you live with. It listens on this
computer's own address alone, never on the network; the port and two random secrets, made anew at each start, are in the
directory, and each side has to know its own before a step is sent.

A check or a trial names a directory of its own (`--home <directory>`, for `do` too), or it is about your own mesh.

All steps: `bramble-desktop help`, and `../window/README.md`. All options: the top of `src/main.rs`.

## Licences

Bramble is under MIT or Apache 2.0, as you choose. The crates of others that go into the program are under licences of the same kind, which let it be used and
passed on as long as their texts go along. `cargo run -p xtask -- licences <file> desktop` in the tree's root, after the build above, writes every
one of them with its version and its text; give that file along with a program that you give to somebody.

## Checks

With the others of `app` (`../README.md`), on a machine with a GPU, after `cargo run -p xtask -- web` (it stages Thicket) and `-- build` in the tree's root. Nothing is
shown or sounded and no browser is opened. About two minutes; the pictures go to `target/pictures/desktop` in the tree's root.

By hand, the whole way from the file of a real environment to an app opened (seconds; the environment is made by `cargo run --release -p xtask -- javascript <file>`, the commands by
`cargo run -p xtask -- program bramble-workbench-commands bramble-bench <file>` in the tree's root), how a large one is made ready and stopped in
the middle (`PIECES`: the workbench's device composed around its component in pieces, then the pieces), and an app of the mesh that draws, opened natively in three
versions, one of them a lie (`PAGE`: a component that is such an app's page):

```sh
ENVIRONMENT=<javascript.wasm> COMMANDS=<bramble-bench> cargo test -p bramble-desktop --test steps -- --ignored --nocapture a_project
PIECES=<device.wasm> cargo test -p bramble-home-node --test meshes -- --ignored --nocapture a_large
PAGE=<page.wasm> cargo test -p bramble-desktop --test steps -- --ignored --nocapture an_app_of_the_mesh
```
