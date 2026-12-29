# 0113. A window on the PC, and its remote control

Status: accepted, 2026-12-27 (rung G3 of the screen ladder, its first stage). Built: `app/window` (until 2026-12-29 `spikes/screen/window`). Builds on 0098 (a
view and its screen), 0102 (a view outside a browser), 0107 (what a view keeps) and 0112 (text and sound).

## Context

A view ran in the page and on the phone, and outside a browser in tests alone. The owner wants Bramble in a window on the PC,
and agents to try the games in it, instead of on an emulated phone: by something like a person's hands and eyes. The
app around it (Xilem's screens, a node) comes in the second stage.

## Decision

**One program, `bramble-window`, with a window and without.** What a view is told, and when, is in one place (`stage`), which
knows no window. Around it is either the system's window (`seen`, by `winit`) or nothing (`unseen`). Pictures, keys, fingers
and faults go the same way in both, so what an agent tries unseen is what a person has.

**The remote control goes in where the window's events do**, and so needs no permission to steer the PC's mouse and moves
nothing on the screen. A step is a line of text, an answer one line of JSON. A step ends when what it asked for is done
(`tap` once both halves were heard, `open` after the first picture), and there are four things to wait for: a time, so many frames, a
picture that stands still, and words beside the picture. `picture` writes the view's own picture as a PNG, not the desktop's.

**It is reached as `brambled`'s console is** (0053): a port of the loopback address, whose number and token are in a file of
the person's own directory. Whoever can read that file is that person already. The file goes with the program.

**It is steered only where somebody said so** (2026-12-29, when the program went public). A window takes the step `show` alone, by which a second start brings
it back; the rest wants `--steered`, or no window (`--unseen`, `play`). A program of the same person's could drive it before, at any time: type at the workbench, press Yes, and have
files written by it. The file is no less readable for that program now, but there is nothing behind it. And **the program proves itself too**, by a second secret of the
file: a port may be another program's by the time a step is sent, and that one heard the token and what was typed. Both secrets are the system's random bytes. The directory is made for
its person alone where the system says that of a directory; elsewhere the program says at its start if others may be able to read it.

**Time that is let pass.** With `--stepped` the view's clock and frames move by the steps alone, and with a seed the same
steps give the same pictures, byte for byte on one machine. Without it time is the wall's.

**Escape.** A short one is the view's if it takes it, else it leaves the whole screen. Held for 0.8 s it closes the
view, answered or not: that is counted outside the view, so an endless loop does not stop it.

**What the PC gives a view.** The speaker by the system's own interface (WASAPI); no microphone, for the program has no
question to ask yet, so a view hears `NotFound`; the clipboard on a key, as 0112 has it. Without a window, or with `--mute`, a
made-up speaker and microphone, which `sound` measures.

**New crates**: `winit` 0.30.13 with nothing but its window handles, and `copypasta` 0.10.2 for the clipboard, which Xilem's
own window takes too. `windows` was in the tree by `wgpu`. The PNG is written by ourselves, with runs of the same alone made short.

## Not chosen

- **The PC's own mouse and screen for an agent**: needs a visible window, takes the person's pointer, and photographs what else
  is on their screen.
- **An MCP server.** A command that prints a line is used by an agent, a script and a person alike. One can be put before it.
- **A pipe or a socket of the system's**: another way on each system, for what 0053 does on all.
- **`cpal`** for sound: a crate more for one stream on one system.
- **A second copy of the script player for tests**: the rounds of the host's own checks are said as steps, and go through the program.

## Open

- A view's last picture stays in the window after its end. With the app around it (0114) it goes.
- Only on Windows is there a speaker; the window was seen on Windows alone. On Linux it does not build: `winit`'s parts for X11 and Wayland are not taken.
- Larger views take 2.5 to 3.7 s in their own start before the first picture. Why was not looked into.
