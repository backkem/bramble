# 0116. A terminal as a view

Status: accepted, 2026-12-27 (rung Z12 of the workshop ladder): the terminal, its letters and the view, in the
page and outside a browser; what a person does in it; and its place in the workbench's page, behind `?view`. Builds on 0098 (a view and its screen), 0102 (a view outside a browser) and 0112 (text for a view).

## Context

The workbench's page shows a terminal by xterm.js, in a browser alone. The owner wants one terminal for the page, the window
on a PC and the phone, drawn by the graphics hardware, and it has to be fast before all else: no memory taken in a steady state,
nothing told twice, everything a stream.

## Decision

**Three parts, each of which knows nothing of the next.**

| | What it is |
|---|---|
| `bramble-vt` | The terminal: bytes in, cells out. No clock, no socket, no picture |
| `bramble-glyphs` | Letters: a character in a face, as how much of each pixel it covers. JetBrains Mono, and lines, blocks and dots computed to the cell |
| `bramble-vt-view` | The view of `bramble:screen` that puts the two on the GPU, and takes keys |

**The seam to the program is `bramble:tty/program`** (`wit/tty`): `join` gives the program a stream of what is typed and gets one of what
it writes; `resize`. Both are `stream<u8>` of WASI 0.3, so a program that writes faster than it is read waits. A view that
imports it is a terminal; the host gives it the program, or a composition does.

### What the GPU holds

The GPU holds the same rows at the same places as the terminal, those above the screen among them. So:

- a cell is four bytes, a glyph's number and a style's, and goes to the GPU as it lies in the terminal;
- of a changed row what goes is the span between the first and the last cell that changed;
- a line further, or a finger's scroll, is one number in 96 bytes of settings, and the rows that are new to the eye;
- a style is told once, as three colours and its lines; a letter's picture is drawn the first time a cell asks for it.

A picture is one draw of one triangle. For each pixel the shader finds the cell, the style, the glyph's tile and the pixel of it:
four look-ups. Cursor, choice and scroll are settings and move nothing. Text is as sharp as the screen: a change of
scale draws the letters anew at that size.

What is told, and how it is drawn, meet in one trait (`Glass`), so that rectangles for each cell could replace the look-ups if a
phone's GPU does badly with them.

### When a picture is made

A frame is asked for when something was read, and not otherwise: nothing runs at rest. What comes in between two frames is
read whole, 32 KB at a time, and the host has its turn after each. In a picture the program marks as one (mode 2026) the last whole
one stays; one that is begun and not ended within 200 ms is shown as it is.

### What a person does

- **All that is typed goes through a field of the host's** (`bramble:text`), of which nothing is drawn. With a real keyboard its text is empty
  whenever the program has what was typed. A key that does nothing to a text comes as a key, by 0112's contract: so in an empty text Backspace, the
  arrows and Control's letters are keys, and what a keyboard composes comes as well. A keyboard on the screen tells only what became
  of the text: for one, 32 unseen spaces stand before it, which it can delete, and each change is said as the letters, deletions and arrows
  that make it so at the program. Nothing composed waits there: a word appears as it is written, and is put right by deletions.
- **Which of the two it is**, the last deed says: a finger brings the one on the screen, a key or a mouse the real one.
- **The field is there before anything is done**, unless the main pointer is a finger: a paste may be the first thing done on a page just opened, by keys,
  by the browser's own menu or by the second button, and without a field it went nowhere in silence. The page tells the view of the keyboard by a key
  that does nothing (Shift). On a phone the field waits for a touch, or its keyboard would come unasked. A browser that refuses the clipboard is said so in
  the page.
- **A paste** is told from typing by its new line, and said to be one if the program asked for that (mode 2004), without the
  control characters in it.
- **Escape** leaves a field, by 0112's contract, and so does a keyboard put away. With a real one it is given to the program, and
  the field is there again.
- **A finger** scrolls, and the rows glide on; over a program that has the whole screen it is that program's arrows. Scrolled up, what is
  read stands still while more is written, and a small key leads down; so does typing. A tap opens a link or brings the
  keyboard.
- **Choosing**: a mouse, by letters, words and rows, or a finger held for 350 ms, by words. What is chosen is laid into the field, so that the host's
  own way to copy finds it, Android's bubble or the page's (which offers no Cut there; one gives the program nothing). Without a keyboard there is no field: then it is copied when the
  finger is lifted. Control and C copies what is chosen, and is the program's when nothing is.
- **A program that asks for the mouse hears it**, as xterm says it: presses, releases, drags or every move, and the wheel, in decimal numbers or the older
  way. A tap is a click there, and a finger that scrolls is the wheel. With Shift held, and while the terminal is scrolled up, the mouse chooses as ever;
  with Control a click on a link opens it. A finger that is held chooses always.
- **Eight keys** that a keyboard on the screen lacks (escape, tab, shift and tab, control, the arrows) are drawn in a row above it, and only while it is
  there. Control holds for the letter after it, and an arrow that is held repeats.


### What is typed, before the program says it

A program that is slow or far away shows a letter late: on the owner's phone by 84 ms at times and by 750 at others. So a plain letter
typed at the end of a line is laid over the terminal's cells at once, and the cursor stands after it (`src/guess.rs`).

- **The terminal holds what the program said and nothing more.** What lies over it goes to the GPU's cells alone, and its row is told
  anew when it goes. So nothing wrong can be left behind, and what is chosen or copied is the program's.
- **Never where nothing is echoed.** After any key that is no plain letter (Enter, Escape, an arrow) nothing is shown until the program
  has written one of the letters typed since. A password's prompt comes after an Enter, a command of one key after an Escape. That
  letter also says the style. A program that stops its echo with no key pressed would have the next letter seen until it is given up.
- **Where a letter belongs** is the cursor's place, if all that was typed before has had its time. If not, two different letters that
  the program wrote say it: who types on while a line is being emptied has nothing shown at the wrong place.
- **Compared at every picture**, several letters at once, for a program may answer them so. Something else in their place, and they
  are gone in that picture. If nothing comes for three times as long as the last echo took (0.6 to 3 s) they are gone too, and are
  shown again only after an echo. While they wait a picture is made each time the screen has one.
- Not in the middle of a line, nor in its last two columns, where a program may break it; not where an echo takes less than 30 ms;
  at most 64 letters.
- After the first 4 echoes and after every 16 the program is told how long the last 64 took, the middle and the longest, in ms (`told`, number 7773): from a
  letter to the picture with its echo. Letters echoed in one picture count as one: 60 typed in a row were 15, so with 16 alone nothing was told. The phone's app shows it on the workbench's card, for nobody measures there with a cable.
- A space bar that is held shows nothing: it may mean something else.
- A program that hides the cursor and draws its own, as some do, has that one moved along.
- **Switched** by the program, or by whoever stands between, with a mode of ours: `CSI ? 7772 l` and `h`. It is on.

### Speaking

A program at a terminal may want to hear. `bramble:tty/hearing`, beside `program`, says whether it can, tells when something of it opened what it takes
for a microphone, and takes 16-bit samples at 16,000 a second. The view has them of `bramble:microphone` (0112), so that a page, a window and a phone are one way.

- **No program opens a microphone by itself.** It is opened when the program wants to hear and the person did something in that terminal in the 5 s before
  (`src/voice.rs`). Whatever a program wants without that hears nobody.
- **A ninth key in the row above a phone's keyboard**, where the program can hear at all: to the program it is the space bar, held for as long as
  the finger is, for no keyboard on a screen repeats a space. It means nothing else, so the microphone opens at its press, and the program is given
  what was said since then. If none comes for it within 15 s it is closed, and what was heard thrown away: a slow machine takes that long. After any other key it opens only when the program
  wants it: the space bar is mostly a space.
- **It is open until** the program ends or wants no more, or the person closes it. The page shows that the whole time, by a red button in the middle above that
  closes it. The first time a page is open at a program that can hear, it says where that goes, in the words of the workbench's settings.
- A page has a microphone at `localhost` or by https alone. Elsewhere the program hears nobody, and the person is told so.

**In a workbench** (0096) the guest has no sound card. It has a device whose reads wait until there is sound, `/dev/hidraw0` of wasmshim's, and a file,
`/run/microphone`: a program opens the one, writes its process number to the other and reads, up to 32 KB at a time. A read of nothing is the end. A nought in the file says
that it only tries whether it could, and opens nothing. Such a program is a line of shell in the image. A view asks `GET /hears` whether there is one. A 502 or 504 is no answer: the box did not
reach the workbench in time, as it may not while that is busy, so the view asks again. (Until 2026-12-28 it took that for a no, and the row had no `mic` until the terminal was opened anew.)
The page is told by the console,
`OSC 7771 ; <n>`, and sends what is said by `POST /hears/<n>`. A line `microphone <words>` in the workbench's settings gives a guest all this, and none has it
without. Four seconds without a word of a page, and the program is told that nobody is there.

### In the workbench's page

- **Behind `?view`**, until it has everything: xterm.js is the terminal without it, without WebGPU, at a plain http address of another machine,
  and when the view does not start. The browser loads the files of one of the two.
- **The view's files stand on the workbench's disk** beside the image, as xterm.js's do: `web/scripts/workbench.mjs` makes them of the component and the
  page's own host of a view, 33 files of 1.8 MB. `GET /view/<path>` is one of them (`page.rs`). The page's policy allows
  WebAssembly of its own, and no script else.
- **A program that cannot be reached is asked for again each second**, and what is typed meanwhile goes to it then, in order. A
  program that is joined again begins on an empty screen.
- **What the program says beside its screen** comes to the page as a number and a text (`told`), and a link that the person
  follows as an address (`follow`). The page opens those of http and https, and nothing else that a program may choose.
- **`bramble:tty/seen`**, which the view gives, says what stands on the screen: for a check now, for a screen reader later.

## The numbers

Measured 2026-12-27 on the development PC (its own GPU natively, Chromium with a GPU in software in a guest), while other builds ran
beside it; times are the least and the most of three runs. A phone's are further down.

| A picture after | Calls out | Bytes to the GPU | Memory taken | Its own time, native | In the page |
|---|---|---|---|---|---|
| a typed letter | 16 | 100 | 3 times | 0.2 to 0.6 ms | 0.3 to 1.0 ms |
| a new line at the end | 15 | 96 | 3 | 0.2 to 0.35 | 0.4 to 1.4 |
| every cell changed, each in new colours, 124 by 46 | 38 | 114,080 | 3 | 0.2 to 0.3 | 0.3 to 0.7 |
| a scroll by 18 rows not seen before | 92 | 14,344 | 3 | 1.3 | 3.2 |
| a flood of 16 MB | 16 | 23,408 | 3 | 0.2 to 0.4 | 0.2 to 0.4 |

| | Native | In the page |
|---|---|---|
| from a letter's arrival to its picture handed over | 0.3 to 0.7 ms | 0.6 to 1.7 ms |
| the flood, read and shown | 200 MB/s, a picture every 17 ms | about 75 MB/s, 11 pictures, two of them more than 40 ms apart |
| to the first picture | 0.35 to 0.4 s, 0.26 to 0.29 of it the GPU's device | 0.05 s after it is translated; that takes 0.5 s, once |
| the GPU's time for one picture of 1000 by 800 | 0.1 to 0.8 ms, up to 2.8 after a flood | not measured |

**On a phone**, 2026-12-28: a Pixel 10a (Mali-G715, 120 pictures a second), the terminal that measures itself (`spikes/terminal`) opened as an app's file
in Bramble 0.10.1, 48 columns by 42 rows. In ms, the middle, 99 of 100 and the longest, read by its owner from its screen:

| | Every line new (593 pictures) | Every cell in new colours (513) |
|---|---|---|
| from one picture to the next | 8.4, 8.7, 25.1 | 8.4, 16.7, 33.4 |
| until it is drawn | 0.8, 2.0, 6.7 | 0.6, 1.2, 2.8 |
| until the GPU is done with it | 4.9, 7.5, 21.2 | 5.8, 14.7, 19.3 |
| from a touch until drawn | 7.0, 14.6, 14.6 | 7.6, 22.8, 22.8 |
| from a touch until the GPU is done | 11.2, 19.5, 19.5 | 14.2, 27.2, 27.2 |

It keeps the screen's own pace, with half of a picture's time left when every line is new. Not measured there: a finger that pulls the text, and a key's whole way
through a workbench and back.

From a key to its picture in the page, a sentence typed at 60 ms a key to a program that writes each letter after so long:

| The echo takes | In the middle | Without | Letters shown late |
|---|---|---|---|
| 84 ms | 10 ms | 97 ms | 1 of 27, the first |
| 750 ms | 27 ms | 765 ms | 11 of 27, those before the first echo |

The terminal alone, as wasm, reads 660 MB/s of lines, 160 of words in eight colours, 150 where every letter has a 24-bit colour of its own and 84 of
wide characters. The longest 16 KB took 3.5 ms, in those 24-bit colours: a sweep that takes back the numbers of styles no longer there.

The component is 502 KB, of which 250 are the font's outlines. A terminal of 240 columns holds 5 MB on the GPU, 5,000 rows above
the screen included; one of 1,000 columns 24 MB, where every GPU allows 128.

**The budgets**, held by tests: a letter costs 16 calls, 100 bytes and 3 times memory, a line no more than its row beside that, a
screen no more than its cells. In the terminal and in what the GPU is told no memory is taken in a steady state.

**The three times memory** are the bindings': two lists in the description of a pass and one of what is submitted. Together 44 ns,
of 200 to 600 µs. An allocator of our own for them would be unsafe code for less than a part in 4,000: not built.

**Slower than hoped**: a letter's picture was to take 0.1 ms and takes two to six times that, nearly all in the thirteen calls
that every picture makes. The component was to be under 600 KB and is; with a player's session in it it is 615.

## Found on the way

- **A composition of view and program does not run in the page.** Its translator makes a promise of every export of a component that
  has calls between components in it (0103), and a frame must be answered at once. So the page itself is the program's side there
  (`web/src/view-tty.ts`, three requests that the workbench answers already), and outside a browser the two are composed.
- **A view should not import `wait-for` of `wasi:clocks`**: by what 0098 found, an async function of the host's that gives nothing back
  has the same effect. It was taken out unseen, with the composition, and not tried alone. The time that a picture may stay unfinished is counted by frames instead.
- **The page's kit takes a stream's bytes one by one.** 75 MB/s is far more than a program at a terminal writes. If it is ever too
  little, that is the place.
- **WGSL that one compiler takes another refuses**: the browser's wants brackets that the native one does not. A shader is right
  when both have had it.

## How it is held to be right

- The terminal is compared cell for cell with xterm.js on recorded sessions and on made-up ones (`spikes/terminal`).
- What the GPU was told is compared with the terminal after every step of made-up sessions, with numbers taken back and with more
  letters than there is room for (`components/bramble-vt-view/src/tests`).
- The GPU's picture is compared, pixel by pixel, with one drawn without a GPU from the same bytes, at four sizes and with
  four cursors: at most 0.6 of 255 off (a check of the development tree's `spikes/screen`). The page's differs from the native one by 1 at most.

- What is typed, composed, pasted, chosen, copied and scrolled is played over a program that writes down what it is given, in the
  workbench's own page at a desktop's width and a phone's (`spikes/terminal/bench.mjs`, 20 s).
- What a program wrote while somebody typed is played again with its echo later by 84 and by 750 ms: nothing is ever seen that was not
  typed, and no letter later than without. In the page: the same picture afterwards, pixel by pixel, and a password never seen.

## Limits

- No picture of Chinese, Japanese or Korean characters nor of emoji: an empty box as wide as they are.
- **No keyboard of a phone was tried.** The check composes as Android's does and says where one would lie; a headless browser shows
  none. A keyboard that rewrites what it finds before its text would find spaces.
- A real keyboard whose composition is under way shows nothing of it until it is done.
- What was chosen is copied as it lies on the screen, a row that goes on in the next as one.
- Right-to-left text stands as it was written, as in xterm.js. No ligatures.
- At most 2,048 different letters in sight at once, fewer at a very large size.
- **Speaking was tried with a made-up microphone alone**, in a headless browser. A program that tells a held key by its repeats needs them on time: Claude Code none further apart than
  about 200 ms, which a slow machine does not keep.

## What was not chosen

- **A sound card in the emulated machine**, for programs to record with as from any: ALSA's kernel side, for one program that runs `arecord`.
- **The microphone open only while a key is held**: a program may be told to listen by one press and to stop by another.
- **Deletions shown before the program says them**, as mosh does: what was deleted may be more or less than a letter there. Not until
  typing asks for it.
- **A rectangle for each cell**, drawn as instances: a buffer of rectangles to fill where now the terminal's own cells are the
  buffer. A phone's GPU does not ask for it (the numbers above).
- **A crate for the terminal or the atlas**: the owner's rule on small crates, and none keeps its cells as a GPU can take them.
- **`wgpu` above `wasi:webgpu`**: 166 functions imported where this needs about thirty (0094).
- **The bytes by calls of the host, `hear(list<u8>)`**: a copy less in the page, but no program could then be made to wait.
