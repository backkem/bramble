# 0115. The box behind the app's screens

Status: accepted, 2026-12-27 (rung G3 of the screen ladder, its second stage, second half). Built: `app/node`, and
its wiring in `app/desktop`; the apps of a computer's own, `app/desktop/src/shelf.rs`. Builds on 0114 (the screens), 0089 and 0090 (a box that meets, and joins by a code), 0092 (apps in
the machine's browser).

## Context

0114's window had a made-up mesh. The phone's app had a box behind the same screens, in another repository and mixed with its
system. A computer needs that box, and more: a phone only joins, a computer is also where a mesh is begun and others are let in.

## Decision

**One crate runs the box for any app of ours**: `app/node`, on `bramble-native-host`, with no system in it. What it wants of one
comes by values and closures (`Place`, `Device`). It gives `State` and does `Wish`; each wish is done on a thread of its own, so
that nobody who draws waits. The phone's app takes it, in the place of a copy of its own that it had until 0.10.1; a home that one made is gone on with.
What a phone does otherwise is a setting of its caller's: a name that is asked for in a dialog of the system's, an engine that has the code of the box's own components from
the build (`Place::machine`), no key kept there.

**A box rests when nothing keeps it** (`home::away`): out of sight for 5 s, it stops, unless it is on its way into a mesh, a page of its is open, or its
workbench is in the middle of something. That is what the box says of it: `at-work`, when some ten seconds long more than 30 million instructions a second were computed there or a
connection to elsewhere is open, `at-rest` otherwise. A program that waits for its person ticks: one of them, a large one, signed in nowhere, with no network and asked for
nothing, is over that bound for 6 to 12 s of every 13 to 19 s (2026-12-28, on a PC). So it is taken to be in the middle of something once it has been at work for half
a minute, which no tick is. What is given up: work that begins in the last half minute of a phone's ten (0120) may be cut; it is saved, and goes on at the next start. A stop waits for as long as what was worked on takes to be saved (`Shown::saving`), and not for a time set beforehand.
A computer's app asks for none of this: its window's end is its owner's word.

**The box is in the program's process and in a directory of its own**, `bramble-desktop` beside what other programs keep, never
a `brambled`'s: its disks in `box`, what was compiled in `compiled`. The directory is locked while the program runs. The browser's port
is 47090, so that a `brambled` beside it keeps its own. The components are in the program where the build named them.

**A new mesh makes the owner's key here and keeps it**, in `keys/<the mesh's first 16 digits>.key`, readable by its owner alone where the
system has that, as `brambled key new` writes it. It is never written over and never removed, also not when the box leaves the
mesh: without it nobody is let into that mesh again. Settings copies it to a file. **A key that is opened from a file is used once and
not kept**: a computer that joined holds none, says so when a device is to be added, and asks for the file.

**A new mesh has no app.** The noticeboard was applied to it at first, as the page does; since 0123 no app is built in, and one is added from its file.

**Letting a device in is the page's part of 0090** done by files on the meeting device's disk: asked, the code, the characters both
show, the owner's yes, which is an admission of that one device signed by the key. The key is held while the code is there. A meeting
device that starts takes away what it was asked before; it is then asked again.

**Nothing of a key, a root or a code is in a line, an error or a picture.** What comes from a clipboard is spoken of by its line's number. The
checks look for all three in every line and file.

**The system's own things are in one module**, `app/desktop/src/windows.rs`, by the `windows` crate that the window has already: the
browser, the picking of a file (a dialog on a thread of its own, over the window), the clock on the wall. The browser is given nothing but
`http://<name>.localhost:<port>/`, whatever the mesh calls an app. With no window nobody is asked and no browser is opened: the remote
control picks the file (`pick <file>`) and is told the page (`page`).

**Where a new mesh meets is the build's to say** (`BRAMBLE_RELAY`), or the command line's. Without one other devices cannot find it, and Add a device says so.

**An app that is added has a place, and the place outlives its file.** The file is copied into the app's directory (`apps`) by its
SHA-256; its place, `added-<n>`, says which file is there, what its mark is drawn from (the first file's hash) and its name. A
file with the name of an app that is there is asked about: a later version has the place, the card and the mark of the one before,
or it is another. What a view keeps goes by the place (`keeps/<place>.keeps`), so a later version finds it, and Remove, which asks first,
takes both. The rules and the layout are the phone's. The views beside the program are shown and not copied; what they keep goes by their
files' names. Of one that was added too, by its name, the one that was added is shown alone.

**Closing the window ends the program, unless Keep running is on**, which is off at first and a file of the app's own. Then the window goes, with
the app that was open in it, and the box stays: an icon by the clock opens the window again or quits. A second start does the
first, too. Either end is the same, and the box tells the others that it leaves. Nothing is drawn while nobody sees it. On Linux there is no icon:
the switch says that Bramble started again shows the window.

**It starts with the computer only while its owner has that on**: one value, `Bramble`, under the `Run` key of this person alone,
written when the switch is turned on and taken away when it is turned off. It names this very program with `--away`, which begins with the window out of sight. One
that names another program is not taken away. Without a window there is a made-up key in its place, so no check touches the real one.

**`--home` is the window's own option**: the remote control's way in, what views keep and the box are all in that directory, so that a check or a
second Bramble is apart from the owner's.

**Its box may have a workbench** (0096), in one file (0119) that its owner brings: `Place::workbench`, `Home::works_at`. The app knows such a
file and no more of what is in it than its name, what it is about and its version; a phone takes the same code.

- **What it may do is the access core's answer, the same as under `brambled`.** The box has a way out to public addresses for it. Once the box meets
  others its way out holds the home's networks too, and the core refuses the workbench those, and this machine, whatever the
  way out holds. Its grant for apps on the mesh is `WORKBENCH_GRANT`, one text in the core, for every program that starts a box.
- **The box does not wait for it** (0119, section 5): it runs, and `Workbench::Comes` says how many of the parts are ready.
- **Another file is another start of the box, once it is ready.** Until then the one before works on, and `Shown::next` says how far the next is, or why it cannot be had,
  and then the box stays with what it has. `Shown::workbench` says `Changes` before the box stops, so that a window can close the old one's terminal. Taken away in the
  middle, or the app closed, what was made is kept.
- **A file that is gone, or is none, does not keep the box from its mesh**: it runs without, and says why.
- **What was worked on is its person's, not the mesh's**: leaving a mesh forgets what the box had of it (0092) and leaves the workbench's home, and what
  the devices beside it kept, and so does taking the workbench away. `Home::deletes_work` deletes it, for the one who asks for just that: at once, with the box running on, where no workbench has it open. A box in no mesh opens no workbench's page: there is no owner yet whose word its core could go by.

## Not chosen

- **Starting a `brambled` beside the window**: two programs to install, to keep in step and to end; the host is a library.
- **Keeping a key that was opened from a file**: convenient, and one more place that lets anybody in. The owner has the file.
- **A crate for dialogs, or for the icon by the clock**: a few calls of the system's, in a tree that has the bindings.

## Open

- The icon by the clock, its menu and the `Run` value were never seen at work by a check: those have no window. The icon's window is
  checked without the icon.
- When Windows itself shuts down the box is not told, and the others find out by its silence.
- On Linux: no dialog yet (a drop works), times in UTC, and it was not built there yet.
- Windows may ask once whether the program may be reached from the network. Without that, boxes still meet by calls that go out.
- Which boxes are phones no box says, so all others have one drawing.
