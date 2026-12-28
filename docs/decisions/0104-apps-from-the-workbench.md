# 0104. Apps from the workbench

Status: accepted, 2026-12-25. Builds on 0070 (images in the store), 0077 (the app grant), 0092 (apps in the
machine's browser) and 0096 (the workbench). A shortcut as 0077 is: the model's grants replace it (rung W4).

## Context

Whoever works at a workbench wants what was made there to run on the box, at once: a line typed, an address to
open. The owner's word is to get that working first and to restrict little. Two rules stand: a workbench's
apps are its own, never one the owner made; and the owner can take them back.

## Decision

- **The app grant of 0077, given to the workbench.** Its field `app=<name>` may be `service=workbench` instead,
  and `image=any` takes any image by its hash. A box started with `--workbench` has one unless it is told
  otherwise: `service=workbench prefix=lab- count=20 replicas=16 image=any`, which the core writes out of
  `service=workbench` alone. `--grant '<fields>'` replaces it, for the workbench or for an app; a box has one.
  Nothing is asked at a deploy.
- **Where the workbench asks.** The node takes its store requests at its own address on the system segment,
  `http://box:8080/` in the workbench. It knows the workbench by where it is plugged in, so a request needs no
  signature, and there is no key there to lose.
- **What it may ask**, answered by the access core alone, in words when it refuses: bring an image
  (`PUT /_images/<hex>`); apply, read and delete its own apps (`/_apps/<name>`); and list them (`GET /_apps`).
  Of what is kept, only what its own apps keep: get and list in their buckets, nothing written and nothing
  removed (2026-12-28; below). Nobody else's app. Its own is an app that carries its maker's mark, as in 0077: one of
  the owner's called `lab-...` is refused to it. What the host asks of an image (0070, 0091) is asked of
  these as of any.
- **What it made** has 0077's closed shape, runs as any app and is reached by its name: a page at
  `http://<name>.localhost:<port>/`, a store place of its own.
- **Why an app does not run** comes back: the status of an app now carries `ready`, `older` (replicas of the
  version before), `image`, `why` (what its box said) and `cannot-run`. A new version starts beside the old one,
  which goes on until the new one is ready. One that cannot start replaces nothing.
- **Removing.** The workbench removes what it made and leaves the app's bucket, so an app deployed again under its
  name finds its data. `brambled ctl <box dir> made workbench <key file> --remove` removes apps, places and
  buckets, with the owner's key.

`GET /_apps` answers in lines, for a script to read:

```text
apps boxes=1 prefix=lab- made=1/20 page-port=8023
app name=lab-notes ready=1 image=sha256:...
```

`page-port` is the port the owner's browser opens the box's pages at: `--localhost`'s, or `--opened-at`'s when a tunnel gives it
another.

The command that builds a folder and asks these is the workbench's own, in its files ("One program", below). It looks at what a
component asks of its host before it sends it, and does not take every component for one that answers HTTP: one
that draws (0094, 0098) gets its page first.

**The page around a view is part of the app** (0105, which replaced a sentence here that made it the box's to
serve): that costs a few megabytes an app and nothing new in the node, the host, the core or the grant. An app's
own files stay in its component or its bucket.

### One program (2026-12-27)

What somebody types at a workbench is one program, `bramble-bench` (`crates/bramble-workbench-commands`), told by the name it is called
by: `deploy`, `apps`, `source-of`, `remove`; `dev` and each environment's name (0117); `arecord`, `rec`, `sox` (0116). It took the
place of shell scripts that lay in one workbench's image, and says the same words: its tests pass on them too, but for a space at a
line's end, how an environment that is named and not there is refused, and who puts a page around a view: the environment that explains how a view is
written, where the script went by one environment's mark.

- **It is a library with a program around it.** A workbench whose work is a program of its own builds one binary of both; one whose
  work is a shell takes `bramble-bench` as it is, whose `start PROGRAM` lets go of root and goes on in `~/work`.
- **`std` alone, and the machine's own `curl`, `tar`, `base64`, `sha256sum`** for what these do well: code that is new in the
  machine is interpreted at first, so there is as little of it as can be.
- **One line is unsafe**: `waitpid` for any child. The first program of a machine is given every orphan, and `std` waits only for
  what it started.
- `xtask program <package> <name> <file>` builds such a program for the machine inside, static, with no path of who built it.

## Who made an app reads what it keeps

Added 2026-12-28. An app that is put on the mesh to find something out, a project's tests above all, has its answer in its
bucket, and the one that put it there could not read it.

- **The rule**: who made an app may read that app's bucket, get and list, and nothing else there. It is the
  access core's (`AppGrant::reads`), asked at the hook that serves objects, with the mark on the app of that
  bucket as what arrived. It holds for an app's grant (0077) as for the workbench's.
- **It lasts as long as the app is there.** The mark goes with the app, and so does the reading; the bucket stays, as
  above, and an app made again under that name is read again.
- **It gives no power that was lacking.** Whoever may put an app there may put one there that reads the bucket and
  answers with it. This is that, without the detour.
- **Refused, as before**: another's app and the owner's own under the prefix, any write and any removal, the
  places in `apps`, an image by its hash.
- Not chosen: a place of a fixed name in every bucket, `tests/`, which is one tool's name in the core; the lines
  that an app writes (0101), which the box that runs it has alone, and in a mesh that may be another box; a
  rule that puts such an app on the box of its maker, for which nothing speaks but the lines: a phone's tests may well
  run on the computer beside it.

## What this does not guard

- An app made here can open connections to other apps' replicas on the app network, as any app can until rung W8.
- Whoever works at the workbench, a program with its own mind among them, deploys without a question. What it can
  reach that way is what an app can: its own store, the app network, and no way out, unless the owner wrote
  a rule for an app of that name.
- An owner's own app named `workbench` under an app grant of its own would leave the same mark. A box has one grant,
  so it takes two boxes with different ones to meet this.
- The number of apps and replicas is bound, the bytes of images are not: 0077 states none. Images nobody runs stay in
  the store until the owner removes them.

## Not chosen

- **The host or `bramble-workbench` letting go of root**, a user and whose the home is as lines of the settings: two seams of the host's,
  for what three lines of the machine's own first program do.
- **The owner's key at the workbench**, or a service beside it that holds it: whoever runs a program there would be
  the owner of the mesh.
- **A question at each deploy**: it stops the work for the answer the grant gave already.
- **A signature of the workbench's own**: a key to make, keep and end, that proves what the port says already.
- **What an app writes (0101), read at the workbench**: the host has the lines and the node never sees them. Its own rung.

## Tried

On one box in a Linux container, a workbench with a compiler beside it, by the commands somebody there has: a
first app from its text to a page in 24 s, a change of it in 11 s, another after an error in 25 s; a text that does not build and a file that is no component each refused in words, the page
before them still answering with its notes; listed and removed. The compiler takes most of that time.
`crates/brambled/tests/workbench.rs` checks the same with an app of this tree and plain requests.
