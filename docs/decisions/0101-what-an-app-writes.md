# 0101. What an app writes is said by its box

Status: accepted, 2026-12-25. Builds on 0015 and 0017 (apps and their host), 0053 (the box's console) and 0070 (an
app's image is not the box's). Somebody who writes an app must see what it says.

## Context

An app writes lines to its standard output. The network keeps them for a scenario to read; a `brambled` box kept
the last 64 KiB of each replica's and showed nobody any of it. What a box says *about* an app (started, ready, why
it ended) was all there was.

## Decision

The host says each line an app writes as one line of its own:

```text
host app-line box=2 app=notes replica=notes-1-2 text=a note of 4 bytes
host app-line box=2 app=notes replica=notes-1-2 stream=stderr cut=812 text=...
host app-lines-dropped box=2 app=notes lines=340
```

- **An app's line never reads as the box's.** The host's words come first, and `text`, the last field, is all the
  app has a say in. A line end, a control character, and what turns the direction of a text are escaped as Rust
  writes them (`\n`, `\u{1b}`); everything else stands as the app wrote it. A line is read from its left: a field
  after `text=` is the app's word. A line over 1,024 bytes is cut and says by how many.
- **It is bounded.** All replicas of an app on a box together say 100 lines at once and 10 a second after that. What
  is over is counted, not kept, and the count said once the app is quieter, at the latest every ten seconds. One
  app's noise takes nothing from another's.
- **Who sees it.** Whoever sees the box's console: its standard output, wherever its owner sends that, and
  `brambled ctl`. **So an app should not write what they may not read.** There is no switch: a box that hid its
  apps' lines would leave its owner to guess. No app reads another's lines, nor its own: the console is the host's
  and no replica reaches it. Asking for them over the network is not offered; when it is, it is an action on the
  app that the access core answers for (`spec/enforcement.md`).

## Not chosen

- **A file for each app**: a log of its own to rotate, bound and guard. Standard output has an owner already.
- **Escaping spaces and `=` too**, as the node's own fields are: safe for a reader that looks anywhere in a line,
  and unreadable for a person, for whom these are.
- **Through the node**, as a command or an effect: the host has the lines already, and the node would only carry
  them back.
- **The page**: its boxes run the same apps, and showing their lines there is the page's own matter.

## Open

- The bound is per box: an app of sixteen replicas says sixteen times as much in a mesh.
- A line is said when it ends: what an app wrote last without a line end is not. The network itself keeps at
  most 16 KiB of a line, so `cut` counts up to there.
- An app that writes more than 65,536 lines within one instant pushes the box's own lines of that instant out of
  the network's journal before the host reads them (read in the code, not tried).
