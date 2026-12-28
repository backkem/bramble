# 0109. An app's file, out of the workbench

Status: accepted, 2026-12-26 (rung Z8 of the workshop ladder). Builds on 0070 (images in the store), 0096 (the workbench and
its page), 0104 (apps from the workbench), 0105 (the page around a view) and 0108 (an app from a file, in the page).

## Context

What is made at a workbench runs on its box. The page of a mesh takes an app from a file (0108), and the phone's app a view from
one. Nothing gave its owner that file: it lay in the store as `_images/<hash>`, which the owner's key reads and no browser, and in
the workbench's home, which nobody is to look into.

## Decision

- **A link on the workbench's own page**: `http://workbench.localhost:<port>/apps/<name>.wasm`. `deploy` prints it and `apps` lists it.
  A browser saves it under the app's name. It is the app as it was brought, byte for byte: what `sha256:` in its status names.
- **The node hands it out**: `GET /_apps/<name>/image` of its store interface, to whoever may read that app's status. That is
  the owner with a signature, and the workbench for an app it made. The node reads the hash from the app's desired state
  and answers with that object, a part at a time as any (0072), from another box if need be.
- **The workbench's page passes the question and the answer on**, and reads neither. It takes a name of small letters, digits and
  `-`, asks for that, and has no other path to a file: not to its home, not to a hash, not to a bucket.
- **Who may** is the access core's, twice, and nothing in it is new: the visitor at the loopback for the workbench's page, where a request
  that another site's page made is refused (0092), and the workbench at the node, for an app of its own by its grant (0104).
- **A view alone** is where it was, at the app's own address, `/view.wasm` (0105). It is what the phone opens. New is that a
  browser saves it as `<name>-view.wasm`, apart from the app's own file, and that `deploy` prints it.

## What this does not do

- Shut (0096, section 7), a workbench hands out nothing: it may not ask its node.
- A phone gets the file by whatever way its owner moves files. A box's pages are on its own machine's loopback alone.
- An app the owner made is not to be had here, nor a version before the one that runs.

## Not chosen

- **`_images/<hash>` opened to the workbench**: then it reads any image of the mesh whose hash it learns, the owner's among them.
- **The app handing out itself**: it would hold itself once more, and give up a path of its own for it.
- **A second app that serves the file**, made with 0105's page: nothing new in the node, but two apps to bring, to count and to take
  back for each one.
- **The file from the home**: whatever the page can read there, whoever finds a way to its path can too.
