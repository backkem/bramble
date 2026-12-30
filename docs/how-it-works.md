# How it works

[Bramble](../README.md) · [Security](security.md) · [Words](glossary.md) · [Wire formats](protocol.md)

You are at home, and you write "Pancakes at eight" on the noticeboard. This is where it goes.

```mermaid
flowchart LR
  you(["You, at home"]) -->|"noticeboard.local"| front
  subgraph home [At home]
    front["The way in<br/>on Shed"] --> board["Noticeboard<br/>on Barn"]
    board -->|"your note"| one[("Copy on Barn")]
  end
  subgraph cabin [At the cabin]
    two[("Copy on Attic")]
  end
  one -->|"safe"| two
```

1. **You find a way in.** Your browser asks the network for `noticeboard.local`. One box of each place answers, and knows which boxes run the app.
2. **The app writes.** The noticeboard puts your note into the mesh's store, over HTTP in the shape of S3. The first box answers at once. When a second one has
   the note, it is **safe**. That one is at another place, if you have one.
3. **You pull Barn's plug.** The others stop hearing from Barn. Each works out from the same shared records what is missing, and they come to the same answer without a
   vote: another box starts the noticeboard, another copies the note, and the way in moves if it was Barn's.
4. **You plug Barn back in.** It compares its records with the others', takes what it missed, and is one of them again.

Cut the internet between home and the cabin, and each side goes on as a small mesh of its own. When they meet again, the notes of both are there.

## In a box

A box is a composition of WebAssembly components, the same bytes on a server, on a phone and in a browser tab. The machine underneath lends it a network cable, a
disk, a clock and a screen.

| Part | What it does |
|---|---|
| [`bramble-node`](../components/bramble-node) | The box itself, made of the crates below |
| [`bramble-access`](../crates/bramble-access), [`bramble-keys`](../crates/bramble-keys), [`bramble-owner`](../crates/bramble-owner) | Who is in the mesh, and who may do what, decided in one place |
| [`bramble-gossip`](../crates/bramble-gossip) | How news spreads, and who is up |
| [`bramble-state`](../crates/bramble-state) | The records every box shares |
| [`bramble-store`](../crates/bramble-store) | Your data: whole objects by their content, each on two boxes or more |
| [`bramble-apps`](../crates/bramble-apps) | Which box runs what |
| [`bramble-appnet`](../components/bramble-appnet), [`bramble-front`](../components/bramble-front), [`bramble-localhost`](../components/bramble-localhost) | How a request finds its app, by name |
| [`bramble-fabric`](../components/bramble-fabric), [`bramble-disk`](../components/bramble-disk), [`bramble-mdns`](../components/bramble-mdns), [`karyon-wasi`](../components/karyon-wasi) | Its devices, its disk, its neighbours on the LAN, its links |
| [`bramble-peers`](../components/bramble-peers), [`bramble-meeting`](../components/bramble-meeting) | How it meets boxes elsewhere: through a [siggy](https://github.com/backkem/siggy) relay, then directly by WebRTC |
| [`bramble-workbench`](../components/bramble-workbench), [`bramble-devenv`](../crates/bramble-devenv) | The terminal on a box, and the environments beside it |

The crates take time, randomness and storage from whoever calls them. So the same code runs in a component and in a test that plays ten thousand
runs of power cuts and splits in two minutes, and any of them can be played again step by step.

## Where it runs

| Host | |
|---|---|
| [`web`](../web) | A browser tab: the playground |
| [`crates/brambled`](../crates/brambled) | A process on Linux, macOS and Windows |
| [`app/android`](../app/android) | A phone |
| [`app/desktop`](../app/desktop) | A window on a computer, on the same screens as the phone |

[wasmnet](https://github.com/backkem/wasmnet) is the network under all four: links, switches, routers and a TCP/IP stack, each a component. In the playground
and in tests it is simulated whole; on a real box its edge is a real network. [wasmshim](https://github.com/backkem/wasmshim) runs the workbench's Linux programs.
[codelib](https://github.com/backkem/codelib) brings components into the browser, and JavaScript into an app.

An app is a component too. [How an app travels](how-an-app-travels.md) says what each host gives it.

[The design notes](README.md) say where this is going. [The decisions](decisions/README.md) say why each part is as it is.
