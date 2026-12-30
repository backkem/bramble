# 0090. A phone joins by a code: a room for one meeting, siggy's short code, the owner's yes

Status: proposed for rung Q1 of the Android app's plan ("A phone by QR code"),
2026-12-23. Read for security and amended (the question holds only the code; the code is bound
to its owner by a tag) before the bulk of the code. Builds on decisions 0062
(no place is special), 0064 (the owner secret in the tab and the tool), 0067 (the meeting), 0081
(the owner's admission) and 0089 (the meeting line).

*2026-12-30:* the page's button is "Add a device" now ("Add a phone" below): it adds a phone by its QR code and a `brambled` box by Copy code, and
the page's "Take it home" and the README lead there.

## Context

0089 gave the phone a pasted block: `enter <admission>` and `meet <signaller root> relay=<URL>`.
That block cannot be a QR code, for two reasons:

- The admission names the phone's node, which nobody knows until the phone speaks.
- The meeting line carries the signaller root, a secret that lasts. A photograph of it would be
  a way into every meeting of the key, for good.

The owner asked for joining by QR code, and will test it with the published page on their Pixel.
So the side that holds the key is first a tab: "Add a phone" in the page's "Expand this mesh"
dialog. `brambled`'s owner tool comes later (Q2t), as a second user of the same shared Rust.

This rung is the exchange and the code's text. Drawing the code and scanning it are Q2.

## Decision

### 1. The code: a version, a secret, the owner's tag, the relay

```text
 BRAMBLE-JOIN:<76 characters of base32> HTTPS://SIGGY.BACKKEM.ME
 body  = version (01) ‖ secret (32 random bytes) ‖ tag (10 bytes) ‖ check (4 bytes)
 tag   = SHA-256("bramble-access join owner tag" ‖ 00 ‖ secret ‖ owner public key)[0..10]
 check = SHA-256("bramble-owner join code text" ‖ 00 ‖ version ‖ secret ‖ tag)[0..4]
```

`bramble_owner::encode_join_code` and `decode_join_code` read and write it.

- **The tag binds the code to the owner** (section 7, "the phone's side"). The access core alone
  computes it and compares it (`bramble_access::join_tag`, `Admission::of_tagged_owner`;
  `spec/credentials.md`, "A join code's owner tag"). It is salted by the one-time secret, so a
  photograph names no key: it can only test a key already known to the one who holds it.
- **The check** catches a damaged copy, nothing else.
- **The relay's URL** is written in capitals and read back in small letters. So a code names only
  a relay whose URL is small letters, digits and `-./:`, at most 32 characters, `https://`.
  `http://` is allowed only for a loopback host (`127.0.0.0/8`, `localhost`; `[::1]` holds
  characters a code cannot carry), as siggy's section 4.1 has it. Anything else is refused at
  encoding and at decoding.
- **The characters.** Every character is in a QR code's alphanumeric mode. The published relay's
  code is 114 characters: a QR code of version 5 at error correction level M holds 122.
- **One text per value.** Anything else is refused, in words that never repeat the text.
- **Nothing else is in it:** no owner secret, signaller root, admission, node, mesh id, mark or
  time.
- **Its text is in no journal line,** on either side. `ctl join` takes it as an argument or from
  standard input.
- **The version is the lever.** A later format is a version `02`, and it may change everything
  after its version byte: the body, its length, the tag, the relay's part.
  - `decode_join_code` judges the prefix and the version byte (the first two characters of the
    code's part) before any length, check or relay. A code of another version is
    `UnknownVersion`, whatever follows, never "damaged" or a wrong shape. Its words are for a person
    holding a phone: "it is from a newer Bramble: update this app (or brambled), then use the code
    again". Those words are the one sentence an app already given out cannot mend.
  - **The code's version fixes the lines too.** A room speaks the lines of the version in its
    code: the room's lines (section 4) and the `join`, `join-answer` and `join-said` keys. A new
    field is a new version, and decoding stays strict.
  - **A newer page and an older app:** the app refuses the code before it calls, in the words
    above, and nothing reaches the relay. A newer page that wants to serve older apps shows a code
    of their version.
  - **An older page and a newer app:** the app reads a `01` code as today. It speaks that
    version's lines, or refuses it, in its own words.
  - A law states it: a body of any other version, of any length, with any tail, is
    `UnknownVersion` (`crates/bramble-owner/tests/laws.rs`).

**The room.** Both ends derive the room's keys for both roles from the secret, by siggy's
convention as the door uses it: `siggy_passkey::Root::from_bytes(secret).room("bramble-join/room",
0)`. The door's rooms come from the signaller root under `bramble-tabs/home/door` and the pair
labels.

The label of its own puts the room's purpose into its derivation. A join secret given where a
signaller root is expected, or the other way round, derives no room of the other kind. Every
derived key is bound to "join", whatever the bytes were meant for.

### 2. Who keeps the room, who calls

The **keeper** is the place that holds the key: the tab whose dialog drew the code (later the
owner's tool). It waits in the room as the session's **responder**.

The **phone** is the initiator. It is a box with no key and no root, its meeting device started at
the code's relay (the node app reads it from the code; a `brambled` box is started with `--meet` at
that relay, by whatever URL reaches it from there, as the checks reach theirs through a TLS front):

- the node app takes the code's text where "Enter from clipboard" takes the block today, the seam
  Q2's scanner fills;
- a `brambled` box takes it as `brambled ctl <dir> join [<code text>|-] [--name <name>]`, for the
  checks (`-` or nothing: one line of standard input).

**All of the exchange is in the meeting device's Rust** (`bramble-meeting`, the `join` module of
`Place`). It runs in the tab's box 0 (the published page is built with the device: `pages.yml`'s
`BRAMBLE_MEETING=device`) and in a box alike. A host gives it only files on the device's own disk
`meeting`, as it gives the root today:

- `join`, from the host, taken off the disk as it is read:
  - in the keeper: `keep <owner key, 64 hex>`. The device draws the room's secret from the
    system's randomness itself, so a host never chooses it, and its room's first line is the code;
  - in the phone: `call <node, 64 hex>`, then the code's text and the name, a line each;
  - `end`: the dialog closed;
- `join-said`, from the device: the room's lines, one per change, its first word for a program
  (`code <text>`, `keeping`, `calling`, `answered`, `asks <code> node=<hex>`, `check <code>`,
  `added <name>`, `declined`, `admitted <admission> <meeting line>`, `ended <words>`). The
  question's node is for the host to make the admission of, and is never shown;
- `join-answer`, from the keeper's host: `yes <admission text>` or `no`.

The device reads its two every half second. The device journals a line's first word alone (an
`ended` line with its words, which are the room's own). Whatever ends the room (section 5), the device leaves
it and says so in `join-said`, and the host removes the files. The core holds nothing only a tab
has: the tab's part is the dialog, the files and the admission it makes.

**Leftovers.** A device that starts and finds `join`, `join-said` or `join-answer` removes them and
keeps no room. A crash or a power loss therefore leaves neither a room's secret nor, on the phone,
the root in `join-said` beyond the next start.

**A node already in a mesh does not call.** `ctl join`, and the app, ask the node first and refuse
in words before any request: `this box is in mesh <mark> already: a code is for a box in no mesh`.

**A tab with no key yet** (nothing expanded, so no root and no owner key) offers no code. The "Add
a phone" section says that the tab first needs a key, and points to the sections above it in the
same dialog.

### 3. Siggy's short authentication string, as its spec has it

The comparison is siggy's short authentication string: its spec, section 10.6, through
`Session::sas_code` and `sas_failure` at our pinned revision. It is not a code of ours.

The meeting's sessions already run it, so the bytes on the link do not change: `SessionConfig::sas`
is on by default, and the initiator starts the exchange after the handover. Until now its outputs
were dropped. Now they reach the join; door links still ignore them.

- **Who starts it.** The phone, the initiator. The keeper must hear step 0 within 30 s of both
  handovers, or siggy reports `not_started`. The phone is told `timeout` if its steps go
  unanswered for 30 s. A party with the code cannot skip the comparison from either end.
- **What is shown.** Each side shows the 8 characters in two groups of four (`04HM ASW9`), and
  only once its code has appeared:
  - the keeper, in the question;
  - the phone: `check that the other screen shows 04HM ASW9`. These are not words claiming
    what the other side shows: that claim would be false exactly when it matters.
- **When it fails or never starts.** Each side says why in siggy's words, and that nothing was
  sent, then closes the link and ends the room. No code is shown for that session:
  - `the short code failed (<reason>): nothing was sent; make a new code`
  - `the short code never started: nothing was sent; make a new code`
- **A withdrawn code.** A code withdrawn after it appeared (spec 10.6: a step repeated with
  another value) ends the room the same way, before the yes or after it.

### 4. What is said before the yes and after

**Before the yes, only the phone speaks.** It sends one line on the link's owner channel, once its
own code has appeared: `{"join":{"node":"<64 hex>","name":"<name>"}}`.

- The keeper says nothing on the owner channel before the yes; it sends only siggy's SAS steps.
- It holds a `join` line that comes before its own code until the code appears.
- A second `join` line, any other line, or a line it cannot decode ends the room.

**The question holds nothing the caller chose.** In the tab, the dialog's "Add a phone" section
shows:

- "Add this phone?";
- the 8 characters, large;
- two buttons, "Add" and "No".

It shows no name and no id: section 7 has why. Closing the dialog is a No (section 5). After the
Add, the name is shown as text, as what it is: `"Pixel 10a" added`.

**On Add.**

1. The page makes the node's admission as it makes its own boxes' today. `Owner.admission` in the
   page's main thread: the `bramble-admission` component says what to sign, WebCrypto signs it
   with the non-extractable key, the component writes the text.
2. The page writes `join-answer`.
3. The device sends `{"admitted":{"enter":"<admission text>","meet":"<meeting line>"}}`. The
   meeting line is `bramble_owner::encode_meet_line` of the root the device holds and the relay it
   meets at. These are the two lines `admit --meet` prints.

The secret never leaves the main thread's closure. The Worker, the device and the link get the
admission and the meeting line only.

**On No.** The device sends `{"declined":true}`.

**After either.** The room has ended. The keeper closes the link once the phone has closed it, or
10 s after sending.

**The lines** are `bramble-door`'s, in a module of their own (`join`): canonical JSON as the door's
lines, golden vectors of their own, and decoding refuses every other text. The page's own TypeScript
copy of the door's lines does not need them: the device speaks them.

**The phone with `admitted`.** Nothing in it is used as it came. The meeting device links no
access core (`spec/enforcement.md`, section 7: the core's dependents are named, and a meeting device
is not one); it decides nothing of the answer, and its host asks the core, as the owner asked
("asked by the host with the expected mark").

1. The device decodes the meeting line by its decoder (`decode_meet_line`), a shape, and refuses an
   admission that is not one word of text. It writes into `join-said` the meeting line its decoder
   gives back, after the admission's text, and closes the link.
2. Its host (`brambled ctl join`, and the node app in its turn) decodes the admission by the access
   core's decoder (`Admission::from_text`).
3. It asks the core whether the admission's seed is rooted in the owner key the code's tag names
   (`Admission::of_tagged_owner(secret, tag)`), with the code it read. One that is not is refused:
   `the answer admits this box into a mesh of another owner: refused, nothing kept`.
4. It decodes the meeting line again by its decoder. Its relay must be the code's relay; one that is
   not is refused the same way. (This compares two texts of the owner's own answer, once the tag has
   proved whose answer it is: no access is decided by it.)
5. Then it does what the paste does today:
   1. types `enter <admission>` with the text the decoder gives back;
   2. only once the node says it is in a mesh, writes the root where `ctl enter` and the app write
      it;
   3. removes the files.


A refused admission leaves no root behind.

### 5. How the room ends

Each end is said in one line, on both sides where both can know it. The keeper's device never
makes a second session in a room.

- **Used.** The room ends with its first link, whatever came of it. After the handover the relay
  is closed to the session (siggy, section 14). The keeper leaves the room.
- **Five minutes** after the keeper started keeping it, the keeper leaves the room. The dialog says
  so and offers a new code.
- **The dialog closed, the tab reloaded or closed.**
  - Closing the dialog removes `join`, and the device leaves the room.
  - A reload or a closed tab takes the room with it: the secret was in the tab's memory and in
    box 0's disk, which is a page's memory too.
  - In the middle of a link, the phone sees the link close before an answer: `the owner's side
    closed before it answered; ask for a new code`.
- **The tab hidden.** The browser slows the main thread's timers in a hidden tab, not the Worker's.
  The device keeps its clock: siggy's timeouts and the five minutes run in the Worker. A question
  asked while hidden waits for the owner, within the five minutes.
- **A second caller.** Before the handover, a second caller's `hello` displaces the first's pinned
  key, and the attempt starts over (siggy, section 13.2). The keeper ends the room at any
  start-over after the first answer and at any role contention. Nothing is sent to either phone.
  - **Before any link,** a start-over is also what a path that fails looks like: siggy starts the
    attempt over when no link comes. The keeper cannot tell the two apart, so it says what a
    person can do: `your phone answered, but this computer cannot reach it. Put both on the same
    Wi-Fi and turn off any VPN, then make a new code`.
  - **Once linked,** the doorbell listens no more, so a start-over is another caller: `a second
    phone called: the room ended, nothing was sent; make a new code`.
  - After the handover no caller reaches the room, and a second caller is told `nobody keeps this
    room` (below). The question and the answer stay the first phone's.
  - Two phones that call in the same instant (a photograph of the code raced against the phone):
    the keeper asks at most once, with the code the linked phone shows. The comparison is what
    tells the owner which phone it is. The other phone, answered and never linked, cannot tell a
    phone that won from a path that failed either, so it says `the computer answered, but this
    phone cannot reach it. Put both on the same Wi-Fi and turn off any VPN, then make a new code` (its words since: the addendum below).
    "Another phone may have taken the code" is said nowhere: no device can tell that it is so.
- **Answered, and no link.** Both screens say the same, in those words, on each side's end of it
  (the keeper's five minutes, the phone's minute after the answer, or the meeting giving up). The
  link test's failed run (Open, one Wi-Fi) was such a case: the relay worked, no path did.
- **Nobody there.** A phone whose call nobody answers within 45 s says `nobody keeps this room:
  the code was used, ended, or its page closed`.
  - That is how a late code and a used code are refused: the code carries no time of its own, as
    asked ("nothing else in it").
  - The relay keeps nothing of the room once nobody listens. A phone that calls late therefore
    meets nobody: it cannot meet a stranger who kept the room in the keeper's place. That would
    take the code, and then the comparison catches it (section 7).

### 6. Who decides, and no place is special

Nothing new decides access.

- The owner's Add is the decision; the admission is its form.
- The admission is made by the access core's records (`bramble_owner` through `bramble-admission`
  in the tab), and judged by the access core in the phone's node when it types `enter`, as today.
- The room, the short code and the lines decide nothing. The short code is a check for a person,
  not a credential.
- That an admission is of the owner the code names is the access core's comparison
  (`join_tag`, `Admission::of_tagged_owner`), asked by the phone's host with what the
  code gave it; neither the host nor the meeting device holds a rule of its own.

**Two tabs of one key open.** Only the tab whose dialog drew the code keeps its room. Another tab
knows nothing of it and is asked nothing.

**The mesh does not depend on the tab that asked:**

- The admission is the owner's signed record. The phone's node holds it, and every member accepts
  it from the phone as from anyone.
- The meeting line takes the phone to the key's door, whoever keeps it then: another tab, a box,
  or the tab that asked.
- Once the phone has entered, the tab that asked may close: the phone meets the others.

The owner secret is in nothing sent, written or printed. The signaller root travels only over the
link, only after the Add, and is written by the ceremony only on the phone (section 4).

### 7. What each part's holder can do

- **A photograph of the code, alone.** Its holder may call the room first, or second.
  - First: the owner is asked about a node and a name of the photographer's choosing, with a short
    code that the phone in their hand does not show. Comparing, they say No. Before the Add the
    photographer learns nothing of the mesh: the keeper has said only its SAS steps.
  - Second: the room ends before the owner's own phone is answered. That is a denial, and a new
    code mends it.
  - After the room ended, the code holds nothing.
- **Someone in the middle**, who holds the code and carries both sides' traffic, a relay operator
  who saw the code for one: it runs one session with each side. The two short codes match with
  probability 2⁻⁴⁰ (spec 10.6); the owner, comparing, says No.
- **Why the question shows nothing the caller chose.** The one in the middle holds both sessions,
  and so both codes, before it sends its `join` line to the keeper. Suppose the question showed
  its name. It would name itself `Pixel, code 7K2M 0QXR`, the code the owner's phone shows. The
  owner, comparing, would find that code in the dialog and add it.
  - So the question shows only the keeper's own code, from siggy, and nothing of the line.
  - Whoever later wants the name back in the question must answer this first.
  - A check: a caller whose name is another code; nothing of the name is in the dialog before the
    Add.
- **The phone's side.** Whoever answers a phone's call could send `admitted` with an admission of
  its own key, and the phone would enter a stranger's mesh with no question asked of anyone. The
  code's tag closes this: the phone takes an admission only of the owner the tag names, asked of
  the access core (section 4). Without the code's secret, a key cannot be made to fit the tag. The
  one in the middle holds the secret, but not the owner's key, so it cannot make an admission of
  that key. The phone needs no tap for this; the comparison is the core's.
- **The relay operator without the code** sees a room id and sealed envelopes, and nothing of the
  root or the admission.
- **A stranger with no code, or with another's or a made-up one,** meets nobody. A damaged text is
  refused by its check.
- **The name** is untrusted text on the owner's screen, shown only after the Add.
  - It is 1 to 32 Unicode scalar values, not all of them white space.
  - It holds none of these:
    - control characters (`Cc`: C0, DEL, C1);
    - bidirectional controls (U+061C, U+200E, U+200F, U+202A to U+202E, U+2066 to U+2069);
    - line or paragraph separators (U+2028, U+2029);
    - invisible characters (U+00AD, U+200B to U+200D, U+2060, U+FEFF, the tags U+E0000 to
      U+E007F);
    - `"` or `\`.
  - A line that breaks these is refused at decoding, and the room ends: `the phone's name is not
    plain text: the room ended`.
  - The page shows it as text, never as markup; a terminal shows it in quotes.
- **What is written.**
  - The room's secret is in each side's `join` file for the room's life, at most five minutes. On
    a box that file is readable by the owner alone; in a tab it is in memory.
  - The phone's `join-said` holds the root from `admitted` until its host has entered, in the
    directory where the root is then kept.
- **A phone added** is a box of the mesh like any other, taken back by `remove`. That it still
  holds the signaller root is 0067's open limit (section 1), met sooner with phones.

**A box in no mesh has its way out.** The phone calls before it is a member, and its meeting
device reaches the relay through the box's router's uplink. A node used to make its router only
once it was a member, or when it kept a tunnel. Now a node with an HTTP edge device or a meeting
device makes it from its start, without its segment's address and routes, as a newcomer with a
contact does. Without that router, the edge device's connections timed out and every request of
the room was answered `502`.

**The relay's proof of work, a slice an instant.**
- **The fault:** siggy's solver finds a solution in one call. One late solution could spend a
  meeting device's whole fuel for its instant (4·10⁹, decision 0067, "Fuel"). The device then
  trapped, and the box stopped with it (0067, "A crash, found and fixed"). Measured by the
  link-test pair:
  - at 18 bits, 10 of 18 starts died;
  - at the published relay's 16 bits, 0 of 18 died. That is estimated at one start in several
    hundred, and again at each later listen: a box that keeps the door for weeks would meet it.
- **The mend:** the meeting device now finds proofs itself (`components/bramble-meeting/src/work.rs`).
  - A place spends at most 16,384 hashes an instant, all its meetings together, and goes on in
    the next instant, a millisecond later.
  - The credentials are tried in siggy's order, so the answer is the one siggy's `solve` gives.
  - Past 32 times its expected work, a search gives up in words. Its request is then answered as
    one the relay refused for its admission.
- **Not chosen:** more fuel. It moves the cliff, and the time an instant takes grows with it.
- **Laws:**
  - at 20 bits, no slice passes its bound wherever the solution lies, and siggy's `verify` takes
    the credential;
  - slices of any size give siggy's answer;
  - two places meet through a relay that asks 20 bits of every Connect and Listen, and no event of
    either place takes more than the slice.

### 8. Drawn: the code as a QR code, and the dialog

**The encoder** is `bramble-qr`, a crate of its own, sans-IO with no dependency.
- It takes alphanumeric mode, versions 1 to 6 and level M, and nothing else. A join code is all
  alphanumeric (section 1): upper case, digits, `:`, `/`, `.`, `-` and a space. 154 characters
  fit in version 6. A longer text or another character is refused, and the words never repeat it.
- It gives modules, not pixels, so a terminal can draw the same code later.
- **Laws without a decoder:**
  - the standard's worked example (its annex I's codewords and error correction);
  - for any text of the alphabet up to 154 characters, a reader written in the tests from the
    standard, not from the encoder's tables: the function patterns, both copies of the format
    bits and their BCH check, the unmasking, the zigzag read, every block's Reed-Solomon
    syndromes zero, and the data and the padding read back;
  - the smallest version that fits, and the mask the four penalties choose;
  - golden vectors (`tests/vectors/codes.txt`), 17 codes as rows of 0 and 1, every version 1
    to 6, one a whole join code of 114 characters.
  The node app reads the vectors back with a decoder of its own (`rqrr`). Bramble takes no
  decoder, not even as a dev-dependency.

**The page** draws it through `bramble-qr-modules`. That component imports nothing and makes one
call, `encode(text) -> modules`. The page's build translates it, and the main thread
instantiates it, as it does the admission component. The SVG is dark on white, with a quiet zone
of 4 modules, in both themes: nothing of the page's colours.

**The dialog**, "Expand this mesh":
- **"Add a phone" comes first.** Pressed, the dialog shows its part alone: a large QR code, one
  line ("Scan it with the Bramble app."), the time left, small, a quiet "Copy code", and Back.
- **The question takes the QR code's place:** "Add this phone?", the 8 characters, Add, No. Then
  '"<name>" added.' and Done. If the room ends without an add, its words, a new code and Back.
- **The code's text is never shown.** Copy is its second way, for a phone without a camera.
- **On a tab that has not expanded,** "Add a phone" expands it with its own key, as the first
  share does. The tab's boxes start again as the mesh's first place and the notes come along.
  One line says so while it happens, and the QR code comes once the meeting device is at the
  door. The key is neither shown nor copied. Back before a phone joined leaves the mesh as it is.
- **Back and the dialog's × each end the room** (section 5).
- **No scrolling** at a phone's width (390 by 844), on a desktop (1280 by 900) or in a small
  laptop's window (1024 by 600).
- **The other sections lose their paragraphs** to "What this is". One line stays where the key is
  copied: whoever holds this key owns this mesh.
- **The linked line speaks a visitor's words:** "No other device yet.", "1 other device linked.".
  Where the door is stays in `window.bramble.door()`.

**How it is checked.**
- Laws of the room in memory: `components/bramble-meeting/tests/join.rs`.
- Between processes: `crates/brambled/tests/join.rs`, at the relay of `tests/meet.rs`.
  - A box of the owner's key keeps the room, given `keep`, `join-answer` and `end` on its meeting
    disk as the page gives them. Its answers are made as the page's owner makes them.
  - Boxes with no key join by `ctl join`. The check covers the add, under a name that is another
    code's words, and each refusal: a box in a mesh, a used code, a closed room, a No, an answer of
    another owner's key, and two phones at one code.
- On the page, with a tab as the keeper: `web/test/join.mjs` (`pnpm run test:join`).
  - Its code is read from Copy, through the clipboard. A run of the code's text is in no element
    of the page.
  - It checks that the question takes the QR code's place, that Back and the × each end the room,
    and that the phone's part scrolls at none of the three sizes.
  - A fresh tab adds a phone with one press: one line, then the QR code, the key never said.
  - It takes screenshots light and dark at each size: before, the code, the question, added.
- The QR code: `crates/bramble-qr/tests/laws.rs`, and the component's `tests/modules.rs`.

## Not chosen

- **Secrets in the code** (0089's block, or the root): a photograph would be a way into the mesh.
- **A time in the code**, to refuse a late code by itself: asked against ("nothing else in it"). A
  late caller meets nobody (section 5).
- **A comparison code of our own:** siggy's is made for this, with its commitment.
- **The phone keeping the room:** the owner's side draws the code, so it is there first.
- **Typing the phone's code** instead of comparing it: `SasCode::parse` makes it possible later.
  Comparing asks less now.
- **The owner's tool first:** the owner tests with the published page. The tool (Q2t) is the same
  core, given `join` and `join-answer` by `ctl`.

## Open

- **One node shows the code, another keeps the room** (parked as Q4: a node with an open address
  keeps it). The bytes assume no single node:
  - `keep` carries the owner's public key, not the owner key;
  - `join-answer` carries an admission made wherever the owner key is;
  - `join-said` is lines for whoever reads them.

  The keeper's device needs only the signaller root, which every member's meeting disk holds. What
  does assume one node is the page's wiring alone, in `web/src/expand.ts`: `hooks.join` writes to
  this tab's own box 0's meeting device, the code shown is that device's `join-said`, and Add makes
  the admission with this tab's owner key and puts it on the same disk. Splitting them means
  carrying those three keys between two nodes, with nothing in the code or the lines changed.
- **A code shown before its room is heard.** The keeper says `code` and `keeping` when the room is
  made, not when the relay has subscribed the room's doorbell listen. If the relay refuses that
  listen (its admission, a fifth listener of the room) or cannot be reached, the page shows a code
  nobody hears until the phone's 45 s say so. The device's own six listens a minute do not reach
  the room: they count the door's meetings only. The mend, written and set aside for the first
  release: a word from the meeting when its first listen is subscribed and when its last one ends,
  `code` and `keeping` said then, the five minutes counted from it, a line when the room is heard no
  more, and the page showing "Making a code…" until `keeping`. Seen while this was looked into, and
  not this case: a second code right after a No failed on the owner's phone by the node app's own
  fault (its box, still starting again, was asked to call twice), not by the relay's cap or the
  page. With the app's start awaited, a No and a second code join.
- Chromium 154 has a local-network check for WebRTC, off by default. A page served from a public
  `https` address may meet it once it is on, on the published page's way to a phone on the same
  Wi-Fi. Seen once in a later run of the link test: Chrome 159 on Windows, the page opened from
  `file:`, its local-network permission at "prompt" with no question seen, sent 229 checks to the
  phone's one offered address (not its Wi-Fi's, so none was answered). That browser did not hold
  the checks back for a page from `file:`. For a page from a public `https` address it is untried.
- The node app's half: the code's text under "Enter from clipboard" (the node app, a file of our releases since
  2026-12-29: 0066, "The phone's app"; its sources are not public). Its
  host takes the answer as `ctl join` does, by `bramble_owner::take_join_answer`: the admission and
  the meeting line decoded, the relay the code's, then the core asked whether the admission is of
  the owner the tag names. The asking is written once, there: no host holds a copy, and the app
  names no part of the core but through `bramble-owner`.
- Drawing and scanning the code (Q2). The page's code as a link into the app (Q2p).
- A phone and a tab on one Wi-Fi: seen once, by the link test's build (the node app's box code on
  the phone, a plain page in a browser on a computer), not yet by the joining itself. Linked on
  its first attempt, 528 ms after it began. The page offered one `<uuid>.local` host candidate
  (which `bramble-webrtc` leaves out: a box cannot resolve it) and nothing seen by STUN. Its first
  check reached the phone after 445 ms, and the phone answered at the address it learnt from that
  check (peer-reflexive), as this record supposes. The run before it did not link: the page
  offered two `.local` names, the phone's port counted no bytes from the browser, and the relay
  worked throughout. A VPN client was on, most likely on the computer (the coordinator's
  inference). The browser and its version are not known. If a later Wi-Fi shows the checks not
  reaching the phone, the first fallback, before anything with STUN or TURN, is still to resolve
  that name by multicast DNS on the phone (`bramble-mdns`, or Android's own resolver if it
  answers `.local`), so that the phone checks towards the tab too. Parked.

## Addendum, 2026-12-23: the name is the box's own

The name sent with a join is stated by the box in its facts once it is admitted, and `ctl join`
without `--name` no longer sends the machine's host name but the box's own name, or `a brambled
box` (decision 0093).

## Addendum, 2026-12-23: what is really wrong

Three real cases were told as something else: a computer 4 min 20 s slow, whose code nobody could
use and which said nothing; a phone without Internet, told that nobody kept the room; and a page
that went Back while a phone linked, after which the phone waited a minute and spoke of Wi-Fi. The
meeting now keeps what it found of the relay, and both sides' `ended` line says it. The lines and
their first words are as before (section 4); only what follows `ended` is new.

| What happened | Who is told, when | The words after `ended` |
|---|---|---|
| The relay refuses this side for its clock | that side, at once | `this device's clock is 10 minutes behind the relay's, and the relay refuses its requests: set the clock right` |
| The relay was never reached | that side, after 20 s | `the relay could not be reached: look at this device's connection to the Internet, then make a new code` (keeper), `… then try the code again` (phone) |
| The relay answered and let nothing in, the clock not being why | the phone, after its 45 s | `the relay was reached and refused this device: wait a few minutes, then make a new code` |
| The other side left before there was a link | the one that stays, at once | `the owner's side closed before it answered; ask for a new code` (phone), `the phone left before the answer: the room ended` (keeper) |
| The phone was in the room, and nobody came | the phone, after its 45 s | `nobody keeps this room: …`, as before, and now in this case alone |

- **The clock** is measured by the `Date` of the relay's answer to the meeting's first request, and
  said by the one function that says it for every meeting (0067, section 11.14). A refusal of a
  socket says no reason in a browser, and only `401` to a box, so it is taken as the clock's when
  the clock is outside the relay's narrowest window (30 s slow, 10 s fast: siggy's specification,
  section 9). Every meeting says so now, from the first refusal, where before it said that the
  relay refuses only from five minutes on. Under a minute and a half it is said in seconds.
- **Set right while the box runs:** a slow box follows its machine at once, and joins. A fast one's
  own clock never goes back (`bramble-native-host`'s `wall`), so the words for a clock that is ahead
  go on: `…: set the clock right, and if this is said again, start Bramble again`. A tab reads the
  browser's clock each time and needs no start.
- **Leaving** is siggy's own `close` message, sealed as every other and sent through the relay: no
  change of the signaller. The device goes on for it, 5 s at most, after its room ended. It is sent
  when a person leaves (Back, the dialog closed, a new code), not when a side gives up on a path
  that failed: there both screens keep their words on what to try.
- **A page closed outright** cannot say goodbye, and the relay does not tell one side that the
  other's connection ended. The phone still waits its minute, and its words no longer take the page
  for granted: `the computer answered, but this phone cannot reach it. If its page is still open,
  put both on the same Wi-Fi and turn off any VPN, then make a new code`. To tell it sooner would
  need a word from the relay: a change of the signaller, not made.
