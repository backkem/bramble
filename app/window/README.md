# A view in a window, and by a remote control

`bramble-window` runs a view, a WebAssembly component that draws (`wit/screen`), in a window on a computer, or with no window for a script or
an agent, which then touches it, types, waits and takes pictures by the remote control (decision 0113).

```sh
cargo build --release -p bramble-window          # in `app`; app/target/release/bramble-window
bramble-window <view.wasm>                       # a window; another .wasm dropped on it takes its place
bramble-window <view.wasm> --unseen &            # no window, for a script or an agent: the same but for that
bramble-window do tap 200 400                    # one step to the program that runs; one line of JSON back
bramble-window do picture now.png
bramble-window do sound heard.wav                # what it played since this was asked last, as a file
bramble-window do pace                           # pictures a second and the milliseconds of each: its own code, then the GPU
bramble-window do --file steps.txt               # or a step to a line, `-` for standard input
bramble-window do quit
bramble-window play steps.txt --size 390x844 --scale 2   # no window and no second program: the steps, and it ends
```

`bramble-window help` names every step and option. Places are in pixels of the picture. A step that fails ends the
rest, and the command's exit says so. With `--stepped --seed <n>` time goes by the steps alone, and the same steps give the
same pictures. How fast a view can go at most is `wait 600 frames` and `pace` with `--stepped`; its
sound is recorded without. `--mute` keeps a window silent; without one nothing is ever sounded or heard. Several run beside each
other under names (`--name <n>`, and `do --name <n>`), or each in a directory of its own (`--home <dir>`, the same for `do`), which
then has the way to it and what views keep. An option of `do` comes before the step. F11 is the whole screen; Escape held closes the view.

The crate is a library too, for a program with something around the view (`Program`, `Front`; decision 0114): Bramble's own is
`app/desktop`. There, places are in pixels of the window, `press <name>` clicks what is called so, `tree` says all that has a name,
and `window own` turns the steps after it to the window a view may have of its own. `drop <file>` lets a file fall on the window, and
`close window` does what its cross does, after which such a program may go on without one; `show` brings it back.

A view to give to somebody is built by `cargo run -p xtask -- view <package>` in the tree's root, never by cargo alone,
which leaves the paths of the machine in it.

**Who can steer it.** A window takes one step from outside, `show`, by which a second start brings it back. All other steps are for one that was
started with `--steered`, or that has no window. Such a program does what it is told by whoever can read its directory: on a system
where that directory is its person's alone, that person's own programs. Its steps write files where they are told to (`picture`, `sound`, `pace`, `clipboard to`), as the person
that runs it. How the two find each other, and prove themselves, is at the top of `src/control.rs`.

On Windows alone so far. On Linux it does not build yet: its window comes by `winit`, whose parts for Linux are not taken. On macOS it was never tried.

## Checks

With those of `app` (`../README.md`); they open no window. They want the game that `cargo run -p xtask -- web` stages in the tree's root, and a GPU. The pictures go to
`target/pictures/window` there.
