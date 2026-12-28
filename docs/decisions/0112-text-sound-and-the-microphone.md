# 0112. Text, sound and the microphone for a view

Status: accepted, 2026-12-26 (rungs I1 to I4 of the screen ladder); built in the page, in the host outside a browser and in the
phone's app. Builds on 0098 (a view and its screen) and 0102 (a view outside a browser).

## Context

A view heard keys, and nothing of a keyboard on a screen that composes, corrects and guesses. It could make no sound and
hear none. The owner asked for the most canonical worlds: WASI has none, published or proposed, for text or for sound. The
W3C has said all of it for the web, and WASI 0.3 has streams.

## Decision

**Three packages**: `bramble:text`, `bramble:speaker` and `bramble:microphone`, each `0.1.0` in a directory of its own under
`wit/`, with a world to include beside `bramble:screen/graphical`. None knows another. A view that does not import one
cannot do it, and a host sees that in the file before it starts it. `bramble:screen@0.1.0` is unchanged, and
components built for it run as they are.

### What follows which text, and where not

| | Follows | Not as there |
|---|---|---|
| A field, an edit | EditContext API: the view holds and draws its text and says it with its selection and its bounds; each change is its `textupdate` (range, text, selection), counted in UTF-16 code units | The view is on a thread of its own, so an edit is numbered and a field says the last one that is in it. The host does the later ones again on the text that the view says, clamped as the view does: both end with the same. The composed range comes with the edit; no formats for its underline, no bounds for each character |
| `mode`, `enter`, `secret`, `corrected` | HTML: `inputmode`, `enterkeyhint`, `type=password`, `autocorrect` with `autocapitalize` and `spellcheck` | `corrected` is one yes or no for the three |
| `entered` | Input Events: `insertLineBreak` in one line | |
| `copy`, `paste` | Clipboard API, text alone, on transient activation | What is pasted comes as an edit. A view never reads the clipboard |
| `play` | Web Audio: samples from -1 to 1 at a rate of the caller's; the names of its exceptions | A stream, not a graph: no nodes, no clock of its own. Samples turn about in one stream, where Web Audio has a buffer for each channel |
| `listen` | Media Capture and Streams: `getUserMedia` for sound, the names of its exceptions | One channel. `voice` is `echoCancellation`, `noiseSuppression` and `autoGainControl` together. No other constraint, no device |

Edits are calls (`bramble:text/typing.hear`, which a host makes only if the view exports it) and not a stream: their order
among touches, keys and frames is what they mean (0098). Samples are a stream: they have an order of their own, and a pace.

### What a host does

- **While there is a field**, what a key does to its text is an edit and never a key as well. A key that does nothing to it
  (the arrows up and down in one line, Tab, a function key) is a key as before. Escape leaves the field first.
- **A keyboard on the screen covers** what it lies over: `setting.covered`, as anything else that does.
- **Sound does not wait for the view.** The host has a ring of a twentieth of a second. A view that is late makes a gap, which
  begins and ends within a few milliseconds and not at once: no crackle. After a gap the ring fills to its half, or for a
  fortieth of a second.
- **A view has one sound at a time**; mixing is its own.
- **Out of sight nothing sounds**, and the sound goes on where it was. For a game that is a twentieth of a second of old sound
  when it comes back. Of a long recording it is more: the `now` of a frame has gone on and the sound has not, so a view that shows
  the one beside the other counts what it wrote.
- **The microphone has a ring of a second.** From a view that reads later the oldest is lost, and `lost` counts it. A view that
  measures or holds a call needs that number to keep its time, and it could not have been added without a new version.
- **Out of sight the microphone is closed**, not still: nobody is to be heard after a pause who has forgotten it. The stream ends,
  and the view asks again.
- **All of that holds for a view that hangs**: the closing is not on its thread.
- **While the microphone is open the host says so**, with the view's name, where the view cannot draw.

### Who may

The access model has nothing to say on it, as on a view's screen (0098) and on what it keeps (0107): the microphone is the
person's own, on the machine before them, and the question is the system's. No part of ours holds a rule for it.

**The gap that leaves.** A browser asks once for an address and Android once for an app. The Yes is Bramble's and not the
view's: after one, every added view that imports `bramble:microphone` may open it without a question, as long as it is in front.
What stands against that today is the import, which its file shows, the mark, and that out of sight it is closed. What an app may
do is to be said by the worlds it is given, for all of them alike, and is not begun here.

### In the page

- **Text**: `web/src/view-text.ts`. One `<input>` or `<textarea>`, unseen, laid over the view's caret, holds the same text; what
  is another in it after each `input` is told as an edit. So the browser's keyboard, its corrections, its clipboard and its undoing
  are its own, in every browser. Only Chromium has EditContext itself.
  The box takes no touches, so that the view hears them, and a browser's own bubble never comes: a finger held on the field's
  place, or the second button of a mouse, brings one of the page's, with Cut, Copy, Paste and Select all (2026-12-27).
- **Sound**: the page opens it (`view-audio.ts`), an `AudioWorklet` plays or records it (`view-worklet.ts`), and the Worker of the
  view fills and empties the ring by a port of its own (`view-sound.ts`). No shared memory, which would need headers that a
  static host does not send. The page stops it without either.
- **A browser lets nothing sound before the first touch**; a sound begun sooner waits for it.
- Each part is fetched when a view first asks for it.

### Outside a browser

`spikes/screen/host` knows no system's keyboard and no sound device; its caller has both.

- **Text**: `Word::Write` says where the view writes, `View::hear` tells it what was done there. `text::Writing` stands between a view that
  is behind and an editor that does not wait, and makes the least edit from what stands in it: whatever a system's field is, it need
  only say its text, its selection and what is composed.
- **Sound**: `Audio` opens a speaker and a microphone. What fills the one and hears the other never locks and never allocates; the ring,
  its gap and its joins are the page's, in Rust. A speaker stays open for ten seconds after a sound, so that the next begins at once.
  Closing either hangs on no view.
- **On the phone** the field is one of Android's own that nobody sees, since the window shows what the app draws: every keyboard and a
  person's own corrections work as in any app. The speaker is asked for with the least delay Android has, begins with two of its bursts
  and grows by one at each gap of its own. Android is not told that something plays (it asks for no audio focus): a view's sound mixes
  with another app's. What `speaker.wit` says of a call or another app that has the sound therefore holds there only once that app is in
  front, and the view out of sight.

**`apps/try-it`** is the smallest view with all three: a line to write in, a button that sounds, and one that records three seconds and
plays them back. It is a test and an example, and in no build that is given away; as a file it can be added anywhere.

### In a view

**What waits must belong to a task that `start` left running.** `take` and `hear` are answered at once, and in the
component model a call answered at once has no task that could wait. In Rust that is one future which begins the jobs it is
given (`bramble-screen-probe` has it in thirty lines, with wit-bindgen's `inter-task-wakeup`). The page's Worker turns the kit's event
loop after whatever may have moved such a task; until now it turned only while a call was awaited.

### In a view of one plain module

A module of 0103 that has a function `view_sound` is one that sounds: it fills a piece of 240 samples a side with what is to
be heard next, and says whether there is anything. The shell around a plain module (0103) has the stream and the task, and is built
in two forms more, `sounds` and `keeps sounds`, as 0107 did for what a view keeps: the two that were are byte for byte the
same, and a view without a sound starts where it did. While the module is quiet there is no stream; it is asked after each
call to it, and what it gives begins one. The kit such modules are written with says it as one function beside `frame`: `sound(mut s, mut out) -> bool`.
Always two channels: one form fewer, and one voice is written twice.

## Checked

In the page, `test/game.mjs`, part `senses`: a word typed, composed, put right and pasted, a character of two units deleted whole, several lines, a
password, and the view changing the text while it is written. Every sample of a sound in its place, a gap, no step greater than a
hundredth. The microphone refused, allowed, late, out of sight and under a view that hangs. Chromium's made-up microphone has holes of
its own, so that ours has none is checked on the ring alone.

A key to its first sample, in Chromium in software with no sound card: 58 to 78 ms, and 110 to 170 ms for the first sound of a page. No
measure of a real machine.

**Not tried**: an on-screen keyboard over the page (no check raises one), and Safari. On an iPhone a page's field may need the
finger itself to raise the keyboard, and here it is focused a moment after it.

A module that sounds, by the check of 0103: a finger that rings a bell twice in a browser, with the stream ended between.

## What was not chosen

- **What we had.** `wasmnet:audio` stamps its chunks with a run's virtual time to be recorded: output alone, no pace. `bramble:voice`'s
  `sound` (0083) is the nearest, and it is a call's: 16,000 samples a second in frames of ten milliseconds, speaker and microphone in
  one. It can move onto these two: a frame is 160 samples of them, `voice` its echo cancelling, `lost` its `lost`.
- **`wasi:webgpu`'s neighbours**, the unfinished proposals for windows and input beside it: they have keys and pointers, and nothing for a
  keyboard that composes.
- **Edits as a stream**: a touch would overtake what was typed before it.
- **The keyboard's whole text after each change**: simpler, and a view could not tell what was changed, nor could two changes meet.
- **Our own question for each view** before the system's: a second question for one thing; see the gap above.
- **Volume, devices, a mixer, codecs**: the person's, the system's or a library's.
