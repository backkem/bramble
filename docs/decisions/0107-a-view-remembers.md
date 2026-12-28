# 0107. A view remembers

Status: accepted, 2026-12-26 (rung G5f of the screen ladder: in the page, in the host outside a browser and in the phone's
app). Builds on 0098 (a view and its screen), 0102 (a view outside a browser) and 0103 (a plain module as a
view), and answers one of the questions 0098 left open.

## Context

A view had nothing from one opening to the next: what somebody found, unlocked or set in a game was gone with the page. It
needs a few bytes, not files. The access model has nothing to say on it: the store is the view's own, reaches no box and
no other view, and whoever can open the view on that machine has it.

## Decision

- **The published interface.** A view imports `wasi:keyvalue/store@0.2.0-draft2` as `wit/deps/keyvalue` has it, and of it
  what it uses: `open`, `get` and `set` do. No `atomics`, `batch` or `watcher`. `bramble:screen` is unchanged.
- **One store for each view, `open("view")`.** Its host ties it to the view's place there: the address of a page, the
  entry in a phone's list. Not to the component's hash, or a new version would have forgotten everything. Any other name
  is `no-such-store`.
- **It is small**: 65,536 bytes of names and values together, a name counted in UTF-8, and 256 names. A `set` past either
  is `other`, in words, and changes nothing.
- **A call answers at once**, as all of a view's do. The host has read the store before `start` and writes it down behind
  the view: `ok` from `set` says that the host has taken the value, and a `get` after it gives it back.
- **What is lost when the process is killed is only what was set since the last writing down.** A host writes soon after a change
  (the page at once, the native host within a second), and without delay when the view is hidden, which on a phone is
  the last moment one can count on, and when it closes or fails. It is written whole: the old store or the new one is
  there, never half. Two values set one after the other may be parted by a kill; what belongs together is one value.
- **A view must do without it.** Where the host has no place for the view, `open` says `access-denied`; where the writing fails
  later, nobody is told but the host's log. A view goes on, and begins anew next time. What it reads it checks: it may be
  from an older version of itself.

### In the page

`web/src/view-keep.ts`, in the view's Worker: one record for each place in the origin's IndexedDB, all names and values of
the store in it, written in one transaction. `ViewHost` takes the place's name; without one there is no store, and the
public page gives none. The Worker's `close` waits for the writing, within the second a view has. Two pages open at one
address each have the store as they found it, and the last to write is the one that is kept.

### In the host outside a browser

`bramble-screen-host` knows of no file. `Host::open_keeping` takes the bytes of last time, and the word `Kept` brings the
new ones when they are to be put down; the caller stores one blob for each view it lists, by writing another file and
renaming it, or however its system does that. The blob's form is the crate's alone: `KEPT`, a version, the names in
order with their values, and a sum over it all, one form for each store. A cut, changed or foreign one, or one of a
later version, is an empty store. `Host::open` gives a view no store.

### In the phone's app

A place is an app's entry in the list there: by a number for one that was added, by its name for one that is built in. The
blob is one file beside what else is the place's: written under another name, synced and renamed, on a thread that is
neither the view's nor the app's; a view opened before that is done has it from memory. A later version put in
the place of one finds it, and Remove takes it.

- **When the window goes**, the app tells the view that it is not seen, and waits for what it then keeps to be written, for at
  most 0.3 s: Android may end an app at any time after. A view that hangs costs that wait and nothing more.
- **Opened again at once**, a view waits until the one before it at that place is gone, or for 1.5 s: the last it says
  is what the next is to find. What an earlier opening says after that is not written.

### In the shell of a plain module (0103)

The module has two functions, one that reads a value and one that writes it; a missing store is to it a value that is
not there, and a `false`.

**Only a view that keeps something asks for the store.** A component whose import a host does not have is not started
there, and the first phone app has none. So the shell is built twice of one source, with the store and without, and
`make.sh` takes the one the module needs. The one without is byte for byte what it was.

## What this does not do

- **Apps made at a workbench** (0104, 0105): the builder has both shells and puts a view in the one with the store if its text
  names `view.Keep`. What it finds is the browser's, by the app's address there.
- **What a view keeps stays on the machine**: no box holds it and no other of the person's machines sees it. A game that
  is to go along with the person is an app with a bucket, by HTTP, which no view can do yet.
- **Removing a view** has to remove its blob; that is the caller's, with the list it keeps. The phone's app does it.

## What was not chosen

- **Two functions of `bramble:screen`'s own.** Small, and one more thing nobody else knows.
- **`wasi:filesystem` with one directory.** A page has none, and a view would get paths, sizes and errors that it does not
  need.
- **Async calls.** They would allow a store of any size, and in a browser make a promise of every call of the view's that
  can reach one (0098, "Found on the way").
- **A store named by the component's hash.** Safe from another version's values, and empty after every one.
- **A host that writes at each `set` before it answers.** A frame would wait for the disk.
