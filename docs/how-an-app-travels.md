# How an app travels

[Bramble](../README.md) · [Make an app](make-an-app.md) · [How it works](how-it-works.md) · [Security](security.md)

You type `deploy` on your phone, and the laptop on your desk can open the app. Nothing was installed on the laptop, and nothing was built for it.

```mermaid
flowchart LR
  made["Made on your phone<br/>one .wasm file"] -->|"deploy"| store[("The mesh's store<br/>on two boxes")]
  store --> server["Home server"]
  store --> laptop["Laptop"]
  store --> phone["Phone"]
```

1. **It becomes one file.** `deploy` builds a WebAssembly component. Its name is the SHA-256 of its bytes, so everybody who has that name means exactly that file.
2. **The mesh keeps it** as it keeps your notes: on two boxes, when you have two.
3. **A record says what should run**: this name, on so many boxes. Every box reads the same record, and works out for itself whether it is one of them.
4. **The box that takes it fetches the file**, checks it against its name, and makes machine code for its own processor.
5. **You open it** on any device of the mesh. Deploy again, and the next one you open is the new one.

## The same file, wherever it lands

An app is never told which system it is on. It meets a **host**, and every host gives it the same things by the same names.

| Host | How it runs the file | Where the pixels come from |
|---|---|---|
| **A browser tab** | Translated to what a browser runs | The browser's WebGPU |
| **A phone** | Compiled on the phone, by Wasmtime | The phone's GPU, full screen |
| **A window on a computer** | Compiled on the computer, by Wasmtime | Your graphics card |
| **A box with no screen** | Compiled there, by Wasmtime | A browser that asks it for a page |

[Thicket](../apps/thicket), a game, is one file on the first three: play it in [the playground](https://backkem.github.io/bramble/#playground), beside the noticeboard.

## The contract

Those names are written down in **WIT**, a small language for interfaces, and most of them are **WASI**, the standard set for WebAssembly outside a
browser. A component carries its own list: what it wants from its host, and what its host may call. You can read it before it runs:

```sh
wasm-tools component wit app.wasm
```

An app that **answers requests** brings its own TCP/IP stack. It asks its box for a network cable, a clock, random numbers, its settings and a place
for its log.

An app that **draws** asks for more of the machine in front of you, a piece at a time:

| It wants | It imports |
|---|---|
| Your GPU | [`wasi:webgpu`](https://github.com/WebAssembly/wasi-webgpu) |
| A screen, fingers, mouse and keys | [`bramble:screen`](../wit/screen/screen.wit) |
| To remember something here | [`wasi:keyvalue`](https://github.com/WebAssembly/wasi-keyvalue) |
| What you type, sound, the microphone | [`bramble:text`](../wit/text), [`bramble:speaker`](../wit/speaker), [`bramble:microphone`](../wit/microphone) |

## It has what it is handed

A program on your computer starts with your files, your network and your name. A component starts with nothing, and its list is all it can ever ask for.

- **No file interface on the list, no files.** The host refuses an app that wants more than it lends, by the name of what it wanted, before a line of it runs.
- **A cable, not your network.** An app that answers requests sits on a network inside its box. It reaches the store and the apps beside it, and out on the Internet only the
  addresses you allow.
- **One bucket to write.** Its box gives it a key for the store, and with it an app writes to its own bucket. What the others hold it can read ([Security](security.md)).
- **A screen it can lose.** Your way out of a full-screen app belongs to the host. The app is asked, and cannot say no.

## What travels, and what stays

| | Where it is | So |
|---|---|---|
| **The app** | In the mesh | Every device opens the version you deployed last |
| **What it puts in `store`** | In the mesh | A note written on the phone is on the laptop, and outlives either |
| **What a view keeps** | On the device | Your high score on the phone is the phone's |
| **What is in its memory** | Where it runs, until it stops | Put what must last in one of the two above |
| **The machine code** | On the device | Made again from the file wherever it is missing |

That is the one choice to make when you start: an app that **shares** something answers with pages and uses `store`; an app that **draws** has the whole screen, and keeps
what is this device's.

**[Make one →](make-an-app.md)** The reasons are in the decisions: [a file by its hash](decisions/0070-an-image-by-its-hash.md),
[a view and its screen](decisions/0098-a-view-and-its-screen.md), [what a view remembers](decisions/0107-a-view-remembers.md),
[opened natively](decisions/0125-an-app-of-the-mesh-opens-natively.md).
