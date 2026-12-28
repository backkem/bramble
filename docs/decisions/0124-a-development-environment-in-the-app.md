# 0124. A development environment is added in the app

Status: accepted, 2026-12-28. Built for the computer's program and in the parts that the phone's app shares with it. Builds on 0117 (the file and
the device), 0119 (code in pieces), 0114 and 0115 (the app, and its box), 0120 (the workbench there).

## Context

A box takes a development environment as one file: `brambled ctl <box> devenv add` copies it into the box's directory, and the box starts it beside
its workbench. The app on a phone and on a computer has the same box and the same workbench, and had no way to such a file. A large one, with a
compiler in it, is 132 MB with its code in 25 pieces, takes about 98 MB of memory while it is made ready and 243 MB of the disk, and a phone makes it ready slowly.

## Decision

**It is taken wherever an app's file is** (opened, dropped, picked), and asked about first of all: whether a file is one is said by
the box's own reader (`bramble_native_host::devenv::find`), from what it says of itself and never from its name. A file that says it is one and is wrong, or
a component that was cut short, is refused in the reader's words. Without a workbench it is refused too, and what to add first is said.

**One question, before anything is copied**: add it, or replace the one of its name. It says that the workbench starts anew and comes back by itself with its files, and that any other program there ends; that something runs there now, if so (`Node::works`, as a phone asks it before it lets a box
rest); and in the colour of a warning that there may be no room (`Installed::tight`). That warning forbids nothing: what is free comes and goes.

**The box starts anew, not the program.** A box gives its workbench the devices beside it when that starts, and one more while it runs would be a second way
in the switch, the access core's picture and the host. A restart takes seconds, and is safe to do: the home is saved, and the program there goes on from it.
The restart is right after the copy. What is slow comes after it, on the host's own thread: the environment's code is made ready beside the running
workbench, piece by piece, each kept in the compile cache. So the workbench is there again at once, and an install that a phone interrupts goes on at the next start with the pieces
it has. While the first workbench is still being made ready nothing is started twice: the environment is put there, and that start takes both.

**It is seen on the workbench's page**, which the workbench's card leads to: a line for each environment with its version, how far it is, or why it fails, and Replace and Remove; and one button to
add. The main screen has nothing new but the card's own line while one is being made ready. Removing the workbench leaves them; "Remove, and delete all that is in it" takes them too.

**On that page is also** what the workbench takes of memory, and where the words go that are said to it. The memory is that of the whole program: workbench, box and
screens are one process, and nobody can tell them apart, so the line says so. Over the terminal there is the workbench's name, and one line where there is something to say now.
What is longer, such as why it does not answer, is read whole there, in the name's place; beside the largest letters there is room for its beginning alone.
Before the microphone is opened for it the first time its person is told where their words go (`Bench::asks_to_hear`), and again only when that is another place.
The computer's program opens no real microphone yet, and has nothing to ask.

**The room of a disk is asked by `statvfs`** on a Unix (`rustix`, which wasmtime brings), for `brambled` too, in the place of the program `df`: an app on a phone starts no
program for that. The module that asks, `free`, is `bramble-native-host`'s now.

**A clock's zone may be told by whoever starts the box** (`Settings::zone`). An Android has neither `TZ` nor `/etc/localtime`: its apps are told the name.
Its table of zones is one file for all, from which the host takes the zone's own; the workbench gets both as before (0096).

## What was seen

On a PC, a made-up environment of 132 MB in 43 pieces and a component: found in 1 ms, taken by a rename, the call back in 0.05 ms; the box there again and the first piece begun
0.8 s later; each piece about 40 ms, during which the state the screens draw was had in 4 ms at most, and the whole program held less than 290 MB. Stopped at 22 of 44, it went on
at 23.

JavaScript's environment (30.8 MB, all in one piece), dropped on the window: ready 2.9 s later, a project checked, tested, built and put on the box by what was typed at a workbench that is a
plain shell, and opened from its card, in 17 s with the start of the box.

## What is left

- The large environment itself was not run by this, only one made up of its size. It is the same path from the file on.
- A phone's app has its own hand in it: the question is a dialog of the system's, and so are the words before the microphone.
- An environment's file that is copied says no progress of the copy itself.
- A Windows gives the workbench no zone: it calls its zones by names of its own.

## Not chosen

- **The environment started beside a running workbench**: above. It can come later without a change to the file or the screens.
- **Refusing a file for want of room**: the numbers are estimates.
- **A tab or a tile of its own for environments**: they are nothing without the workbench.
- **Asking again before each start of the microphone**: the system asks too, and the head says that it is open.

## Checks

`crates/bramble-native-host`: a file found among others, taken by a move, refused and left where it was; the numbers of the disk and the memory; the zone out of an Android's table.
`app/node/tests/meshes.rs`: refused without a workbench, put there while the first is made ready with one start for both, asked by its name, another version, a cut file that leaves
nothing and stops nothing, removed, gone with the work; and by hand the large one, stopped in the middle.
`app/desktop/tests/steps.rs`: the same on the window, and by hand the whole way with a real environment. `app/screens/tests`: the page and the question at three widths and on a phone, and what is over the workbench at 360 and 412
points with ordinary and large letters.
