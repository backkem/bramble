# Fireflies

A meadow by a lake at dusk, and a swarm of lights over it. Left alone they wander and blink. A pointer that moves, or a
finger that stays, draws them near and round; a tap, a click or a quick stroke scatters them. Each finger has its share of them. The arrow
keys move a place that draws them, and the space bar scatters. Who asked for less motion has it slow, and nothing bursts.

It is one file, a view (decision 0098): the same on a phone, on a computer and in a browser. It reaches nothing but its screen, and keeps nothing.

```sh
cargo run -p xtask -- view bramble-app-fireflies     # target/components/bramble-app-fireflies.wasm
```

- **On a phone**: open the file with Bramble, or send it there, or "Add an app to this phone".
- **On a computer**: drop it on Bramble's window. With no Bramble around it: `bramble-window bramble-app-fireflies.wasm` (`app/window`).
- **In the page**: "Add an app", under Apps.

## How it is drawn

With `wgpu` over `wasi:webgpu`. The sky, the mountains, the lake, the pines and the reeds are triangles made for the size of the
screen (`src/view/landscape.rs`), drawn once into a texture and again when the size changes; its alpha says where there is water. A picture is then two
draws (`src/view/scene.wgsl`): that texture, its water moving, and 132 lights in one call, each with what the lake shows of it. How
the lights move is in `src/meadow.rs`, and what draws them in `src/lure.rs`: rules with no clock, input device or picture, which `cargo test -p
bramble-app-fireflies` checks. Out of sight it asks for no picture.
