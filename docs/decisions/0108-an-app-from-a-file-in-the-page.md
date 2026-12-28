# 0108. An app from a file, in the page

Status: accepted, 2026-12-26 (rung Z8 of the workshop ladder, its first half). Builds on 0070 and 0071 (an app's image from
the store, and in a tab), 0092 (the mesh's apps, and what opens them), 0098 (a view and its screen), 0099 (a plain module as
an app) and 0107 (what a view keeps).

## Context

The workshop gives an app as one file. What is made there is to run on the owner's other devices, and their mesh is today a
phone and a tab of the page. The tab holds the owner's key; the phone never does. So the tab is where an app is added, and the
phone runs what the mesh wants of it.

Nothing was missing in the node. It takes an image as an object named by its hash and a Deployment that names it, both typed
by the owner to a box of the tab; the store takes only the bytes a name names, and the access core decides on both. An app
wrapped by 0099's shell needs no grant: a box gives every app the key of the bucket of its own name. What was missing was the
page's: a way to choose the file, and a place where an app that is not the noticeboard is seen.

## Decision

**A "+" beside the visitor's window's tabs opens a dialog**: a file, a name, one button. The button says what it will do: Add,
Replace where the mesh has an app of that name, or Open for a view. The noticeboard's name is not taken.

**An app** is put into the store as `_images/<hash>` and applied, two replicas and nothing in its environment, through the first
box of the tab that is on and in the mesh: no box is the one it depends on. Every app of the mesh but the noticeboard has a tab
beside it, wherever it was added: one box of the tab is asked for the list (`overview`) and for each app's image
(`app-status`) every 2 s of the boxes' clock.

**Its page is a visitor's**: asked for by the app's name at the way in of the place where the person stands, as the noticeboard's
is, and shown in a frame without scripts and without anything fetched (`sandbox`, and a policy of its own). The page follows
the links and sends the forms, by the visitor. An app's scripts would otherwise run in the origin that holds the owner's key.

**Remove** takes the Deployment and the image, the image only if no other app is made of it. What the app kept stays in its
bucket, and an app of its name finds it, as at a workbench (0104). A replaced app's image goes once every replica is of the new one.

**A view** is no app of the mesh. The page translates it as it does an image and shows it as it shows its own game, in a tab,
on this device alone. It keeps its little (0107) by the name it was given: another version under that name finds it.

**The page looks into a file only to tell the two apart** (a view exports `bramble:screen/view`) and to say what is neither.
Whether an app may be stored, applied and run is the boxes' to say, and the page shows their words. There is no bound of the page's on a
file's size.

## What this does not do

- **A tab's mesh lives in its memory.** An app added in a tab that is linked to no other device is gone with the tab, as its
  notes are. When the tab's boxes start again in the same mesh (it shares its key), it adds what was added there again;
  what those apps kept is lost with the boxes. So: the phone first, then the app.
- **A page that needs its scripts, a file it fetches, or more than 64 KiB** is not whole here; the page says where there are scripts or
  too much. It is whole on a phone or a box, at `<name>.localhost`. That holds for a view deployed as an app (0105).
- **A form is sent, and its answer's status read, no more**: the page it was sent from is asked for again. That is right for an app that
  answers with a redirect to itself, as the kit's do. A form's text is at most 4,000 characters.
- **A view's file is not kept**: after a reload it is opened again, and finds what it kept.
- **An image a tab replaced or removed goes only while that tab is open**; one left behind takes its room in the store.

## Not chosen

- **An app's page with its scripts, in a frame of another origin**: a sandboxed frame has none of the page's origin and no service worker,
  so nothing would answer what its scripts ask for; a second real origin is not to be had where the page is published.
- **The phone as the place to add an app**: it would need the owner's key, or a grant of a new kind. It adds views, which
  need neither.
- **The state of an app told by its boxes' lines alone** (`replica-ready` and the like): the tab sees only its own boxes' lines, and an
  app may run on another device alone.

## The rung's second half

Where an app's source is: kept in the mesh (Git, 0043), and each file with the hash of its source and of the compiler that made it, so
that what runs can be found again as text.

Done since, and otherwise: the text is in the file itself (0111).

## Checks

`web/test/added.mjs`, the last part of `pnpm run test:images`, or alone: at a phone's width, what is no app said in words; a small app added, its
button (a form with a field) and link used, its page loaded again, replaced, removed and added again with what it had kept; the page's game opened as
a view under another name and closed. The game's check and the run's, whose code this changes, pass too. The app is a module of forty lines, `marks.wat`, wrapped by the shell's
build. Not tried: a phone linked to the tab.
