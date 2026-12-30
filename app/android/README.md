# Bramble on an Android phone

One Bramble box in an app of its own, let into its owner's mesh by a code; the mesh's apps, opened in the phone's browser or on
its own GPU; the phone's own apps, from files; and, if its owner brings one, a workbench. The box is `app/node` and the screens are
`app/screens`, the same two crates as on a computer (decisions 0114 and 0115). What is here is what a phone has of its own.

It runs on Android 14 or later, on 64-bit ARM.

## Build it

You need Rust, by [rustup](https://rustup.rs), with what it links programs with on your system (`cc` on Linux, Visual Studio's build tools on
Windows), and two of WebAssembly's tools:

```sh
cargo install --locked wasm-tools@1.261.0 wac-cli@0.12.0
```

No Android SDK, no NDK, no Java and no emulator. Then, in the root of this repository:

```sh
cargo run -p xtask -- build --without-image          # the box's components (some minutes the first time)
cargo run --release -p xtask -- android bramble.apk  # the app (some minutes more)
```

rustup fetches the Rust that `rust-toolchain.toml` here names, with its libraries for a phone. Beside `bramble.apk` go its SHA-256
and `bramble.so`, the app's library with the names of all its functions: keep it with every APK you give away ("A crash", below).

- `BRAMBLE_RELAY=<url>`, set for the second command, is where a mesh meets that the phone enters by its owner's key; a code names its
  own relay. Without it such a mesh is found by no other device.

**Copy the APK to the phone and open it**, or use `adb install`. It is signed with a key that is made for your machine
(`.oxidroid/tried.pem` in your home directory). Android updates an app only by one with the same `package` and the same key, so yours
does not go over a published one: remove that first, and with it its box and all that it keeps, or give yours another `package` in
`AndroidManifest.xml`. To sign with a key that is kept elsewhere, use [oxidroid](https://github.com/backkem/oxidroid)'s own tool
at the revision that `Cargo.toml` names. The bytes are those of a build with that key:

```sh
oxidroid-build sign bramble.apk --key mine.pem --out bramble-signed.apk
```

## What it may do

The app asks these permissions, and `permissions.txt` holds the manifest to them.

| Permission | What for | When you are asked |
|---|---|---|
| `INTERNET` | the relay, the other boxes, an address that the workbench calls | Android does not ask |
| `ACCESS_LOCAL_NETWORK` | other boxes on the same Wi-Fi | when the box is first to reach its mesh; Android 17 and later |
| `ACCESS_NETWORK_STATE` | to say why another box was not reached | Android does not ask |
| `CAMERA` | to read the code of "Add a device" from another screen | at "Scan a code" |
| `RECORD_AUDIO` | an app of the phone's own, or the workbench, that listens | when one first wants to, on a press of yours |
| `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_SPECIAL_USE` | the box runs on while the app is away | Android does not ask |
| `POST_NOTIFICATIONS` | the notice that is there meanwhile | when you turn "Keep running" on |

## How it behaves

**It turns with the phone** where Android's own switch lets it. What is on the screen follows the room there is, one is where one was, and
the box does not notice. A camera in the edge and the system's bars are kept clear at each side.

**A box in no mesh has no network** and stands at the way in. *Scan a code* reads the code that another of your screens shows; the
camera is open only while it looks, and nothing it sees is kept. *Enter from clipboard* takes the same code as text, or the lines that
`brambled admit` prints, or the owner's key; the clipboard is read on that press alone and cleared at once. Which text is a code, who is let
in and what a refusal says is not decided here: the node's core does (`spec/`). A no, a room that nobody keeps, Back, or an app that ends in the
middle leave the box as it was.

**Open** shows an app of the mesh in the phone's browser, at `http://<app>.localhost:47080/`, always the same port, on the phone's own address
alone; or, if it draws, on the phone's own GPU over the whole window but a bar (decision 0125). Any other app on the phone that may use the Internet can open
the mesh's apps at that address too. The workbench it cannot: that answers this app, and the browser it sent there (decision 0127).

**An app is added** by opening its `.wasm` file with Bramble, by sending it there, or by "Add an app to this phone". It is looked at, you are
asked, and it is compiled here, if the phone has the memory for it. It reaches no network. What it keeps is its own (0107), and goes with
it. The keyboard, the speaker and the microphone of such an app are Android's (0112).

**A workbench** (0096, 0119) and its **development environments** (0117, 0124) are files too, added the same way. None comes with the app.

**The box stops** 5 s after the app is left, unless something keeps it: "Keep running", a page that is open in the browser, or a workbench
in the middle of something. Then a notice says so, with a Stop. It says goodbye to the others and starts again when the app is back.

**How the app last ended**, if it ended badly, is told on a card at the next start, with Share. Nothing is sent by itself.

## Parts

- `phone`: the app. `phone.rs` is the box and what each wish of the screens does; `place.rs` where the box lies; `scan.rs` the look for a
  code; `own.rs` and `added.rs` the phone's own apps; `keep.rs` the service; `network.rs` the words for a network that does not carry;
  `machine.rs`, `once.rs` and `in_place.rs` its machine code (below).
- `stage`: a view on a layer of an Android app, over `app/screen-host`. It knows nothing of Bramble's screens.
- `reader`: QR codes out of grey pictures. It wraps `rqrr`, which panics at some pictures and takes seconds at others: a look runs on a
  thread of its own, where a panic loses one picture, and one of more than a second is left to end alone.
- `make`: compiles the box's components for the phone on the machine that builds, and has oxidroid make the APK.
- `wasmtime-50.0.1-no-c.patch`: Wasmtime compiles a few lines of C, which would want a C compiler for Android. This does the same in Rust. It
  is laid over the published crate, known by its SHA-256, into `patched/`.

What Android itself is asked goes through oxidroid's bindings. The only Java is a small DEX of forwarders that oxidroid writes.

## Machine code and memory

A phone would take minutes to compile the box's components, so `make` does, and the library holds their machine code. On the phone, a
reference with its SHA-256 lies in the place of each component; the code is chosen among the library's own by that, and the APK's
signature covers it. Wasmtime refuses code of another engine.

It runs where it lies in the APK's file, whose pages Android may drop and read again. Copied, as Wasmtime does with bytes that it is handed, it was 48 MB
more of the app's own memory. Where a phone refuses that, or the same piece is in use already, a copy runs, and the app says so
among its lines. This and the entry from Java are the app's unsafe code (`machine.rs`, `in_place.rs`, `lib.rs`); `stage` has a few blocks for
the window and its compiled views.

What you add is compiled on the phone, and kept for the next start under `cache` and `apps` in the app's own directory.

## A crash

What the app shares after a crash gives each place as a number, with a `BuildId`. The `.so` of the same build, which the build
prints the id of, names the function:

```sh
llvm-symbolizer --obj=bramble.so 0x<pc>
```

## Checks

`cargo` wants Wasmtime's patched crate here first: `cargo run -p xtask -- android ready`, in the repository's root. Then, in this folder:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --target aarch64-linux-android -p bramble-android -p bramble-android-stage -p bramble-code-reader -- -D warnings
cargo test --workspace
```

They run on the machine that builds: the look for a code with a made-up camera, codes of every size and pictures that make `rqrr` panic, the
code that is in use twice, what a stage keeps. Nothing here checks the app on Android by itself.

Licences of what is in the APK: `LICENCES.md`.
