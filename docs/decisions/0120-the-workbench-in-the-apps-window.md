# 0120. The workbench in the app's window

Status: accepted, 2026-12-27: the terminal's view reaches a workbench by itself, outside a browser, and Bramble's
app for a computer opens one as it opens an app. Builds on 0096 (the workbench), 0102 (a view outside a browser), 0114 (the app) and
0116 (the terminal as a view).

## Context

One sits at a workbench in a browser: its page asks for `GET /screen`, sends keys by `POST /keys`, and draws the terminal by the view
`bramble-vt-view`. The app on a computer hosts the same view, and had nothing that is the program's side: in the page that is
TypeScript (`web/src/view-tty.ts`).

## Decision

**The program's side is a component**, `components/bramble-tty-http`: it exports what the view imports of a program (`bramble:tty/program` and
`hearing`) and speaks the workbench's requests over `wasi:sockets`. `compositions/bramble-tty-view.wac` plugs it into the view, and
`node-bramble-tty-view.wasm` is a terminal that is whole for a host outside a browser. The host's own code is what the platform leaves no choice about:

- **`bramble:tty/around`** (`wit/tty`), new and small: the host says where the program is now (a port of the loopback address, and the host the
  requests are for), and hears what there is to say of it: why it is not joined, that it is, what it tells, which link is followed, where speech goes.
- **A linker of its own.** `Host::reaching` makes a host whose views have `wasi:sockets` and `around` beside what any view has; its socket check lets a view
  connect to that one port of the loopback address, as it is named at that moment, and refuses to listen, UDP and names. Every other view is
  refused a socket by name, as before. That is no rule of who may do what: the workbench's requests arrive at the box's own port, and there the access core is asked as for
  any (0092, 0096). They say neither `Origin` nor `Sec-Fetch-Site`, which are a browser's.

**A program that is lost is joined again by itself**, once a second, wherever it is by then: a box that was started anew has another port perhaps. Its screen
begins empty, since the program writes it whole. What was typed meanwhile goes to it.

**In the app the workbench is a card among this computer's own**, opened within the window, in a window of its own or on the whole screen (0113, 0114). A line
beside it says why it is not joined, or the program's notice.

**It is a file, added as any app is**, by the dialog or a drop (0119): the app looks whether it is a workbench before it takes it for a view, copies it into its own
directory (hundreds of megabytes, on a thread of its own) and has its box run the copy (`Home::works_at`). There is one: another takes its place after a question, and what was
worked on stays. Removing it keeps the work as well; deleting that is a second button of the same question. Work whose workbench is gone has a card of its own, "Your work", where it is deleted by one question that says what goes for good and what stays (`State::left`); "Leave this mesh?" says that it stays. The copy
before is deleted once the box has let go of it.
- **It is never still without a word.** A large one is made machine code for minutes on a slow machine, beside the box that runs on (0119, section 5): the
  card counts the parts ("Being made ready, 3 of 17"), and where there is one already, that one is sat at meanwhile ("The next one, 3 of 17 ready"). One that
  cannot be made leaves the one before in its place, with the reason. From joining until the program has something on its screen the view says "Starting", in
  the app and in the page.
- `--workbench <file>` runs the one in that file where it lies, and `--workbench <directory>` sits at the one of the `brambled` whose box is in that directory, on this computer (until 0127 it took the port).

- **Escape is the program's**, on the whole screen too; held for 0.8 s it leads out, as of any app.
- **A link** a program wrote opens in the person's browser if it is an address of the web of plain letters, and nothing else a system would open.
- **The microphone** opens by the view's own rule (0116): a program listens, and the person did something there just before. While it is open the bar says so, with a way to
  close it; on the whole screen that stands over the picture; a window of its own says it in its title. The first time, where speech goes is said by the workbench's own words.
- **Closing the window leaves the box and the workbench running.** "Keep running" (0115) turns itself on the first time a workbench is opened, seen in Settings; an owner who has once
  turned it off is not overruled. The view ends with the window: opened again, it joins anew.

## On a phone

The same card, the same `home::Bench` behind it, and the same component with what 0116 has for fingers, in the phone's app (its 0.11.0):

- **A file is copied into the app's own directory a piece at a time**, with its SHA-256 taken on the way: a workbench is larger than what a phone's app may have in memory. Its
  room is looked for before, and a copy that nobody decided about goes at the next start. A view comes the same way.
- **Its code is made by the app, piece by piece** (0119), and kept where what it was made of is: in the app's directory, in none of the system's backups, and only as long as a file
  there wants it. Android may end the app meanwhile; the next start goes on with the next piece.
- **The view hears that it is written to while the system's keyboard is up**, and is told what of it the keyboard covers.
- **The box goes on out of sight** by the service that keeps it for a page, with a notice, for as long as something goes on at the workbench and ten minutes longer (0115). Its Stop saves
  what was worked on, says so, and then ends.

## What it costs

On the PC's own graphics, with no window: a workbench is on the screen 0.25 s after its button is pressed, once the view has been compiled (the first time 0.9 to 1.4 s).
A key is with a made-up program on this computer 5.4 ms after it was pressed. Of a program that answers after 750 ms the letter is on the
screen within 5 ms, by the view's own guess (0116), here as in the page. The view with the program's side in it is one file of 0.8 MB.

A workbench of 259 MB in one file, the one 0119 measured, on the owner's PC (Windows; the release build of 2026-12-28), no window shown, nobody signed in and nothing let
out: from letting it fall on the window to a card that can be opened 9.4 s, seventeen parts counted; its first screen 23 s after "Open", 17 s in a run before by a test build whose names
were answered. The window closed and shown again: its screen 0.9 s after "Open". The program started again: the card after 0.6 s, the first screen 18 s after "Open". Of its own the program held
1,140 MB at rest the first time, 850 without a window, 820 once started again. One run each, with 0096's pace of today.

Checked by the remote control, with no window shown, no real microphone and no sound: a made-up workbench (`app/desktop/tests/bench`) typed to, pasted into, its
wheel, link, notice and microphone, within the window, in a window of its own and on the whole screen; and a real one, a shell in one file, let fall on the window of a box of its own:
what ran there went on while no window was open for 8 s, another version took its place with what was worked on, and it was removed both ways.

## What is open

- On a phone: what a large workbench takes there, how long a key is on its way through it, and whether Android lets it live, by its owner. Its GPU draws the
  terminal at the pace of its screen (0116).

## What was not chosen

- **The requests in the host**, over `hyper` or by hand: a second implementation beside the page's would be the third with the phone's.
- **The box's thread handing the streams over in memory.** Quicker by the loopback's part, some tenths of a millisecond, and it goes past the one place where access to the workbench is asked.
- **A web view of the system's**: another browser to trust, and the terminal is there already.
- **The page taking the composition too**: a page has no sockets. Its side stays `view-tty.ts`, checked by the same steps.
