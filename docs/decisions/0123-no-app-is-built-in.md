# 0123. No app is built into the program

Status: accepted, 2026-12-28 (the owner: the small apps as files, so that Bramble itself is smaller). Built for the computer's program and the
phone's app. Builds on 0070 and 0072 (an app's image from the store), 0108 (an app from a file, in the page), 0114 and 0115 (the app, and
its box). Changes 0115: a new mesh has no noticeboard.

## Context

The computer's program and the phone's app had the noticeboard and Pages among the components of their box, named by a catalog name
(`board:1`), and the phone's had Thicket too: 7.5 MB of the phone's 85. Each is an app like any other. Thicket is a view, which one adds from
its file already. The other two run on boxes, and there an app has a second way: its file in the store, named by its hash.

## Decision

**A program has the components of its box and no app.** A box that a mesh asks for `board:1` says that it has no such component, and runs on;
another box that has it stands in, as for any app a box cannot run. A mesh keeps nothing on purpose for the change: there is no data of value yet
(the owner). `brambled`'s releases and the page stay as they are, and so do the checks that use the three.

A box that is updated loses the files of the apps its program had before, or it would go on running them: a noticeboard of such a mesh says
"Not running", and is removed and added anew.

**A new mesh is empty**, and its screen says how an app is added.

**On the computer that keeps the mesh's key, a file is added in one way, whatever it is**: dropped or picked. A view goes to this computer's own
apps. Any other component is an app for the mesh's boxes: it goes into the store by its hash, and a Deployment of two replicas names it,
as the page does it (0108). Its name in the mesh, and so its address, is its file's. An app of that name is replaced once the owner says so. Behind
an app's card is Remove. What it kept stays in the bucket of its name, and an app of that name finds it.

**Files that lie beside the program are offered.** A view there is opened as before. An app for boxes has a card with Add, while the mesh has none of its
name; nothing is added before that is pressed.

**Each is a request signed with the owner's key**, for that request alone, carried by the box's visitor (`host visit`), as `brambled ctl image`
does; the access core decides on it. The key does not reach the box. Where no key is kept, which is every phone and every computer that joined, the screens say
that apps are added where the mesh was started, in one line, and offer nothing.

**An app told nothing keeps its things in the bucket of its own name**, the one its key is for (0052). The noticeboard and Pages did not: one took
`board`, the other had to be told. Now a file of either is enough.

## What it costs, and what is left

- The visitor's component (1.8 MB) is in the computer's program in the place of the two (3.4 MB). It is a stopgap of 0068, and here too. The phone has no use for it.
- The image of an app that was replaced or removed stays in the store. The page takes it away while its tab is open; here nobody does yet.
- A computer that joined by the key's file holds no key (0115), and so adds no app.

## Not chosen

- **`object-put-start` and `app-apply` on the box's console**, which takes every command today: that is the way the access rule ends.
- **The files put into a new mesh by themselves**: that would be the built-in noticeboard again.
- **The node's own components as files**: the owner's decision for later; its questions are in the plan.

## Checks

`app/node/tests/meshes.rs`: a box with none of the apps' files: a new mesh without an app, one asked for by `board:1` and the reason said, the
noticeboard from its file, a note across two boxes, a box without the key refused in words, the app removed and added again with its note.
`app/desktop/tests/steps.rs` and `two.rs`: the file beside the program offered and not added, added, replaced, removed, and dropped.
`app/screens/tests/desk.rs`: the cards and what they wish.
