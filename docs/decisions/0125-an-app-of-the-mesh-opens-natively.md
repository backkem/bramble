# 0125. An app of the mesh that draws is opened natively

Status: accepted, 2026-12-28. Built for the computer's program and for the phone's app. Builds on 0105 (the page around a
view), 0108 (an app as a file), 0092 (the port for a machine's own browser), 0102, 0107 and 0114 (a view outside a browser, what it keeps, the app).

## Context

`deploy` puts an app that draws on the box, and the box opens it in the browser. The same component runs on a device's own GPU, but had to be fetched as a file and
added there by hand, once more for each version. Whoever had such an app made was shown a page, asked for a native version, and was offered a port: nothing said that there is
nothing to port.

## Decision

**One app, opened in two ways.** It is written once and tested once.

- **Natively**: Open on its card in Bramble, on any device of the mesh, from 0.14.0 on. Full screen, on that device's own GPU, with no browser and no
  download; the next Open has the newest version. On a device outside the mesh: the file `<address>view.wasm`, opened with Bramble there.
- **In a browser**: the address `deploy` prints, on the device that has the box. The page is made around the app. "In the browser" on the page behind the card
  leads there too.

What it keeps natively and what it keeps in a browser are two stores. An app that answers with pages (HTTP) has the browser alone, and opens as it did.
The guides of the environments, the workbench's own text, `deploy` and the app's README say this in the same words. `deploy` knows a view by what every view exports, looked for
in the whole of what was built: an environment may put the page around a view itself.

**The view is had from the app, as the browser has it**: `GET /view.wasm` at the port that the box opened for this machine's browser. Any ready replica in the mesh
answers it, on every device that is a member, and no key is needed. So there is no new rule, and the node, its host and the access core are as they were. What 0105 says of that
path is what a device relies on now: a `200` with `Content-Type: application/wasm`, a `Content-Length`, and an `ETag` that is the SHA-256 in quotes, `"<64 hex digits>"`. Any other answer is
"no view": many a server gives its first page for every path. An app that was deployed before this has all that already.

**An app is asked** at two times, and never in turns. When it is first ready in a run of the box, by a `HEAD`, so that its card has no arrow out of the app and its page has "In the
browser". And at each Open, with `If-None-Match` of the version that is here: `304` opens that one, `200` brings the next, a "no view" goes to the browser. So a page that became
a view opens as one at the next press. An app that says nothing is given a second, ten if it is known to draw and nothing of it is here; then what is here opens, or its page.

**That an app has no view is taken from the app alone.** The box's own port answers `404` as well, to every path of a name it has not been told of yet, and that is just when an app
is new. So a `4xx` is believed only once the app's page answers and the same is said again after it; before that nothing is known, and what is here stays and opens. An app that did not say
it when it was first ready is asked once more, 5 s later.

**What came is weighed as an added file is**: its bytes must have that SHA-256, and the caller's own reader must find a view in them (`bramble_window::about`). What it has
against one is said above the cards, and the version before it stays. The view gets what one of the device's own gets: it reaches nothing.

**It lies in the box's directory** by the app's name and its hash (`views/mesh-<name>.<hash>.wasm`), one version of each app. With it the app opens when none of its replicas runs, or the box
is not up yet; the card says "As last opened here". It goes when the next is there, when the app is gone from the mesh or draws no more, and when the box leaves its mesh. Whoever
keeps more of a view, as the phone keeps its compiled code, keeps it for those that `Home::views` lists.

**What a view keeps goes by the app's name** (`mesh-<name>`), so that the next version finds it. It is not deleted because an app is missing from a list, which a mesh cut in two or a
remove and a new deploy do as well: it goes when its owner presses Remove on this device, and when this device is out of the mesh for good.

## What was seen

On a PC, with the real page component around a small view: found within the second in which the app was ready; from the press to the view's own frame about 0.25 s, first or next version.
The next version found what the first kept, a component that is no view was refused, the page opened from behind the card, the noticeboard in the view's place opened as the page it is; removed, or the mesh left, nothing lay there any more.

On an emulated phone, with the same kind of app, by its own clock and with a program in the GPU's place: compiled in 137 ms at the first press, the first picture after 243 ms, 79 ms at the next
opening; the next version compiled anew, with what the first kept, and the first one's view and compiled code gone.

## What is left

- The computer's program keeps no compiled code, of these views as of others: each start compiles.
- An app without an address (no HTTP) has no view that could be found. None is made so.
- On the emulated phone "In the browser" opened the browser, which was told "no replica could be reached" (`502`): the way in gave a replica 300 ms to be reached, which a busy machine did not keep. Since then the last
  replica that is left to ask is given 3 s. It was not opened on that phone again. The phone's refusal for want of memory has not been seen for such a view.

## Not chosen

- **Out of the store, by the app's image**: the overview names no image, the whole image would be read for the view within it, and a device would take an object that its
  apps' own box is asked for anyway.
- **A word of the node's about which app has a view**: the app says it itself, and the node need not know what an app is.
- **Asking whether to run it**: it is an app of the person's mesh already, and the press is the yes.
- **One store for what is kept natively and in a browser**: a browser's is the browser's, and a box holds neither.

## Checks

`app/node`: what counts as a view and what does not, a next version, one that lies or is cut short, no answer, and those that go with their apps. `app/screens/tests`: the card and the page behind
it at 360 and 412 points and at the computer's widths, and what is pressed there. `app/desktop/tests/steps.rs`, by hand with the page component: the whole way above.
`crates/bramble-workbench-commands`: `deploy`'s last lines.
