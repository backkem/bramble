# 0064. One key, wherever it comes from: the owner secret as text, a random one by default, a passkey as one source

Status: accepted for rung T5p ("Expand mesh: one key, wherever it comes from", the page's half of
T5 in the tabs ladder, `PLAN.md`), 2026-12-06. The export's form is the owner's, decided the same
day (section 4): one line of text with Copy and Download, a locked form specified and built
after the first version, the key never shown whole on screen. The other questions are built as
recommended (at the end). Changed at the checkpoint: a `brambled` box is not given the secret
(section 7: the owner's tool makes its admission off the box), and a secret must not survive
anywhere it was typed (section 7, "Where a secret could linger"). Builds on 0059 (a mesh rooted in an owner key; its
seam "What the page hands the node"), 0061 (the passkey login, the door, pair rooms), 0060 (the
signaller in the page), 0052 and its addendum (who may write; keys by hand) and 0054 (found on the
LAN; the dial rule of rooted meshes). Changes 0061's derivation of the rooms and the page's offer
of a login. New words, in the glossary: **owner secret text**, **locked owner secret**, **key
source**, **mesh mark**, **expand**.

## Context

On the published page, T4's login sat above everything as a paragraph of nine lines and a
button. On 2026-12-06 the owner asked for a login that takes less room, perhaps under another
name such as "Expand mesh"; for the key's source to be a choice among a passkey (remembered in
local storage), an imported key and an exported one (by default a random key made when the page
loads, export disabled for a passkey's key); for the same to work with `brambled`, a passkey
there perhaps later; and for the explanation to move off the main page, into a dialog or behind
an (i).

Binding from earlier the same day: the mesh belongs to the owner and depends on no node; each tab
is its own place; replication to two tabs is enough; a passkey must not be lost; the page stays
on GitHub Pages, so its origin, browser storage included, is shared with every project page of
the account. 0059 kept the owner secret in the page's memory only; export and import change what
leaves memory: by a person's own act, as text.

On the export's form the owner, the same day, took the suggestions of this record (section 4):
the key never fully shown on screen, and a button to copy it.

## The answer in brief

- **Every tab has an owner secret from the moment it loads**: 32 random bytes by default. Its
  boxes enter by admissions (0059's seam), so the page's mesh is always rooted and never claimed.
  **Expanding** a mesh is one idea: give another tab, device or `brambled` box the same secret,
  and it is in the same mesh by construction, with no member inviting it.
- **Three key sources, one derivation after.** Random (the default), imported (an owner secret
  text pasted or opened from a file) or a passkey (its PRF output under Bramble's own input,
  through one HKDF step). From the 32-byte owner secret on, everything is the same: the owner key,
  the mesh's nonce (so the mesh id), and the **signaller root**, from which every room of the tabs
  is derived by the signaller's own convention. The signaller's code is given the signaller root
  and never the owner secret or the passkey's output.
- **The text**: `BRAMBLE-OWNER-SECRET:` and 60 characters of base32 over a version, the 32 bytes
  and a 4-byte check: 81 characters, one line, one valid encoding per secret. A new crate,
  `bramble-owner`, holds it and the derivations, sans-IO, with golden vectors that the page checks
  its own code against.
- **Export** is a Copy button and a Download button; the key is never shown whole, anywhere. It
  is disabled for a passkey's key: there the passkey is how another device comes in.
- **Remembered in browser storage: only that the passkey was chosen**, never a secret. A reload is
  a new mesh for a random key, a new mesh again for an imported key (import it again), one tap for
  a passkey.
- **Small on the page**: one control in the header's top row, "Expand mesh", which opens a dialog
  with the three sources; the explanation is in the dialog, behind an (i). T4's paragraph and
  button are gone.
- **A tab speaks to the signaller only once it has expanded**: a visitor who never opens the
  dialog fetches nothing of it, as before.
- **`brambled` takes the same file**: `brambled ctl <dir> enter <file>`, the owner's tool, reads
  the text, asks the box its node id (`id`), makes the box's admission off the box and types
  `enter BRAMBLE-ADMISSION:…`. **The secret never reaches a box**, a simulated device or a run's
  record: a node refuses any line holding one, without repeating it. Boxes of one key on one LAN
  find each other (0054, merged).
- **Old logins**: tabs of the page as published (T4) derived their rooms from the signaller's own
  root, and do not find tabs of this page. Nothing is kept by either, so it ends at their next
  reload; this early it does not matter.

## 1. The owner secret and its three sources

The **owner secret** is 0059's `OwnerSecret`: 32 bytes, the RFC 8032 private key whose public half
is the **owner key**. It is what the page calls "the key" (the owner's word) and what a person
copies, keeps and imports. Where it comes from is the tab's **key source**:

| Source | The 32 bytes | When |
|---|---|---|
| **random** | `crypto.getRandomValues` | at every load, before the run starts; the default |
| **imported** | the bytes of an owner secret text (section 3) | when a person pastes one, or opens a file holding one, in the dialog |
| **passkey** | `HKDF-SHA256(salt = "bramble-owner-v1", IKM = P, info = "owner secret", L = 32)`, where `P` is the 32-byte `prf.results.first` of a WebAuthn assertion evaluated with the PRF input `bramble/v1/owner` (UTF-8) and user verification checked | when a person logs in with a passkey in the dialog |

All strings are ASCII bytes, without a terminating zero. HKDF is RFC 5869 with SHA-256.

**Why HKDF for the passkey and not the PRF output itself:** the output is the authenticator's
HMAC, already uniform; the step costs nothing and keeps the owner secret a Bramble derivation
under a Bramble label, as 0059's seam (item 1) asked, so that a second use of the same PRF output
could never be the owner secret by accident.

**The ceremony is the page's own**, not the signaller's `passkeyRoot`, which evaluates the
signaller's input `siggy/v1/root` only. Registration stays the signaller's `registerPasskey`
(discoverable, user verification required, PRF enabled checked); the assertion is
`navigator.credentials.get` with `allowCredentials: []`, `userVerification: "required"`,
`extensions: { prf: { eval: { first: "bramble/v1/owner" } } }`, the relying party the page's host
name, and the same three refusals as the signaller's: the UV flag (bit 2 of the authenticator
data's flags byte) not set, no `first` result, a result that is not 32 bytes. About forty lines;
section 9 names the call the signaller could offer instead.

## 2. What is derived from the owner secret

Let `S` be the owner secret and `O` its owner key (RFC 8032 public key, 32 bytes).

| What | Bytes | Who needs it |
|---|---|---|
| **owner key** `O` | Ed25519 public key of `S` | every place: it is in the rooted seed |
| **mesh nonce** `n` | `SHA-256("bramble-owner mesh nonce" ‖ 00 ‖ O)` | every place: the rooted seed's nonce |
| **mesh id** | the id of the rooted seed of `(O, n)`: `SHA-256("bramble-membership grant id" ‖ 00 ‖ 01 04 ‖ O ‖ 0000 ‖ n)` (0059) | shown, compared |
| **mesh mark** | the first 4 bytes of the mesh id, as 8 lower-case hex digits | shown on the page and printed by a box (`reply command=enter mesh=<64 hex>` begins with it) |
| **signaller root** `R` | `HKDF-SHA256(salt = "bramble-owner-v1", IKM = S, info = "signaller root", L = 32)` | the page's door and pair rooms (section 6); R11's native client |

- **The nonce from the owner key, not from the secret**: one key roots one mesh (0059's question
  8, as recommended), and a tool that holds only the public owner key can compute the mesh id and
  recognise the mesh. The nonce is not a secret (every member holds the seed). 0059's proposed
  label `"bramble-page mesh nonce"` is not taken: the nonce is no longer the page's alone.
- **The signaller root from the secret**: whoever holds the owner secret can meet the tabs, and
  nobody else can. The signaller's SDK receives `R` through `PasskeyRoot.fromBytes`, which its
  revision `412424c` (the page's pin) already exports, and derives every room from it by its own
  convention (`specs/passkey-keys.md` §2). It never sees `S`, `P`, or anything that gives either:
  HKDF-Expand under another info is one-way.
- **No passkey in the derivation after `S`**: a passkey's tab and an importing tab are the same
  from here on. That is the "key source independent" the owner asked for, and why a `brambled` box
  can be in a passkey's mesh without a passkey (it is given the text; section 7), had export been
  allowed for a passkey: it is not (section 4).

**Not chosen:**

- *The rooms from the passkey's own signaller root* (`siggy/v1/root`, T4's way): tabs of an
  imported or random key would have no rooms, and a passkey's tabs would find each other by a
  root that the owner's text does not carry. One derivation from `S` for every source.
- *The nonce random and carried in the text*: it would allow several meshes per key, which no one
  has asked for, at the cost of a longer text and a nonce to get wrong; the version byte (section
  3) leaves room for it.
- *The owner secret derived from a further root* (a "mesh key" from which both `S` and `R` come,
  and `S` never exported): it would add a word and a secret, and the exported text would then be
  a key that is not the owner's, while 0052's addendum already copies the owner secret by hand to
  the tools that sign (`bramble-sign`). The text is the owner secret.

## 3. The text: `BRAMBLE-OWNER-SECRET:`

```text
BRAMBLE-OWNER-SECRET:<base32 of the 37-byte body>
body  = version ‖ S ‖ check
version = 01
check = SHA-256("bramble-owner secret text" ‖ 00 ‖ version ‖ S)[0..4]
```

- **Base32** as every text of the family (`BRAMBLE-INVITE:`, `BRAMBLE-ADMISSION:`): RFC 4648's
  alphabet, upper case, no padding. 37 bytes are 296 bits, 60 characters, the last carrying one
  bit of the body and four bits that must be zero. With the prefix of 21 characters: **81
  characters, one line**. Every character is in a QR code's alphanumeric mode, for later.
- **Canonical**: `decode` takes exactly what `encode` writes and refuses everything else, saying
  which, in this order: longer than 1,024 characters (`TooLong`); a locked text (`Locked`); not
  the prefix (`NotASecret`); a character outside the alphabet, or a number of characters no byte
  string encodes to, or a non-zero spare bit (`BadCharacters`); a first byte other than `01`
  (`UnknownVersion`, so that a later version is told apart from a typo); not 37 bytes (`Length`);
  the check not matching (`BadCheck`). No lower case, no spaces, no line breaks inside. The
  reasons' words never repeat the text. `refused.txt` among the vectors holds one text per
  reason.
- **Whitespace around it is the caller's**: the page trims ASCII whitespace at both ends of what
  is pasted, and a file holding the text may end with one line break (`\n` or `\r\n`), which
  `brambled` and the page take off; anything else around the text is refused.
- **Why a check**, which an invite and an admission have not: they are signed, and a damaged one
  fails to verify. Any 32 bytes are an owner secret, so a damaged text without a check would be
  another valid key, a different mesh, silently. Four bytes make a damaged text pass about once in
  four billion.
- **The prefix names what it is**, in the glossary's words: the owner *key* is the public half,
  which is no secret; this is the owner *secret*. The page's buttons say "key", the owner's word;
  the text says what it holds. A secret scanner finds it by its prefix. The export's scan
  (`xtask/src/bin/dev.rs`) flags a line holding the prefix followed by a text that decodes (so a
  real key, by its check), other than the vectors' two made-up keys (`0e`×32, already the made-up
  key of `bramble-membership`'s vectors, and the one the PRF output `50`×32 gives); damaged and
  partial texts (the vectors' refused ones) and docs' `BRAMBLE-OWNER-SECRET:<…>` hold no key.
- **Golden vectors** in `crates/bramble-owner/tests/vectors/` (section 8): the text of `0e`×32,
  its owner key, nonce, mesh id and mark, its signaller root, and the owner secret of the PRF
  output `50`×32; the page checks its encoder and derivations against them, as it checks its box
  config against `bramble-box`'s (0057).

**Not chosen:** JSON (a file of fields, which the owner asked about): the prefix carries the one
field of metadata there is (a version); a JSON file is not one line to paste into a password
manager and has many encodings of one value. Hex (64 characters): no prefix a scanner knows, no
check, longer. A key file in PEM (the armoured block TLS keys come in): the format of TLS keys, which this is not,
and two encodings (PKCS#8 and others) to accept or refuse.

## 4. Export and import: the key never shown whole

The owner's rule: the key is **never fully shown on screen**, in any state.

**What is shown of a key**, and nothing more:

- the **mesh mark** (8 hex digits of the mesh id, which is public): "mesh `1a2b3c4d`", the same
  in every tab, device and box of one key;
- once a key has been copied or downloaded, beside "Copied" or "Downloaded", its **tail**: the
  prefix and the text's last four characters, the rest masked,
  `BRAMBLE-OWNER-SECRET:••••…••••WXYZ`, so that a person can tell which line they hold. The last
  four characters are bits 280 to 299 of the body: the check's last two bytes and the four spare
  zero bits, nothing of `S`.

The secret, its text and any run of the text's base32 longer than those four characters are
nowhere in the page's DOM as text, in an input's readable value, a `title`, a tooltip, an
`aria-*` attribute, a log line, the console, an error, the run's recorded actions or
`window.bramble.*` (the state the checks read). **The checks assert** that none of these holds
any eight consecutive characters of the body (a bound with margin: shorter runs of base32 can
match by chance among the admission texts a box console shows), reading the key itself from the
clipboard or the downloaded file, as a person's tools would.

**Export** (random and imported keys; disabled for a passkey's, saying "This tab's key comes from
a passkey: log in with the same passkey on the other device."):

- **Copy**: a button; from its click, `navigator.clipboard.writeText(text)`; then "Copied: the
  key is on your clipboard" with its tail. Refused (no permission, a page that is not a secure
  context, a browser that has no clipboard API): "The browser did not let the page copy it. Use
  Download instead." The page never falls back to showing the text.
- **Download**: a button; a `Blob` of the text and one `\n`, `text/plain`, handed to the browser by
  an `<a download="bramble-owner-<mark>.key">` clicked from script and its object URL revoked at
  once; then "Downloaded: bramble-owner-<mark>.key, in your downloads folder" with its tail. The
  file's contents are never rendered.
- **Said once, plainly**, above the two buttons: "Whoever holds this key owns this mesh: they can
  bring in any box and act as its owner. Keep it in a password manager; give it only to your own
  devices." After either, where the copy now lies: "a copy is now on your clipboard" or "a copy is
  now in your downloads folder".
- Exporting starts the tab's door (section 6), if it has not: a key that has left the tab is about
  to be used elsewhere.

**Import**:

- **A paste**, into a field of type `password` with `autocomplete="off"`, `spellcheck="false"`,
  outside any `<form>`: masked, and kept out of the browser's form history. A browser's or an
  extension's password manager may still offer to save what is pasted into a password field;
  saved, it is kept where the export's words tell the person to keep the key, a password
  manager, under the page's host name
  (on GitHub Pages, every project page's). *Not chosen* (looked at on 2026-12-06, before
  publishing): a `text` field masked by `-webkit-text-security`, which password managers do not
  take for a password field. A phone's keyboard is told that a password field is one and learns
  nothing from it, and is not told so of a text field masked by a style; and what the change
  would avoid, a password manager's offer, cannot be shown in the headless Chromium the checks
  run in, which has none. Or **a file**,
  through `<input type="file" accept=".key,text/plain">`, read with `File.text()`, at most 4 KiB.
- The text is taken at once (on the paste, or the file's read), trimmed (section 3) and decoded,
  and the field is **cleared** whether it decoded or not. A text that does not decode says why in
  words, from the decoder's reason alone ("That is not a Bramble key: it does not start with
  BRAMBLE-OWNER-SECRET:", "That key is damaged: its check does not match", "That key is of a
  later version than this page knows"), never echoing what was pasted.
- A key that decodes and is the tab's own already: "This tab already holds that key", nothing
  changes. Another: the tab's **run starts again** with new boxes entered by that key (a box does
  not move between meshes, 0059: `enter` of another mesh is refused); the dialog says so before
  the person confirms: "This tab's boxes start again in the mesh of that key. What this tab's own
  mesh holds now stays behind."

### The locked form (specified; built after the first version)

For a file kept where a password manager does not reach, a passphrase may lock the text. Offered
on Download only ("Lock with a passphrase", two masked fields), in a later version:

```text
BRAMBLE-OWNER-SECRET-LOCKED:<base32 of the 86-byte body>
body  = version ‖ iterations ‖ salt ‖ iv ‖ sealed
version    = 01
iterations = u32, big-endian; 600,000 when written; read only from 600,000 to 10,000,000
salt       = 16 random bytes
iv         = 12 random bytes
key        = PBKDF2-HMAC-SHA256(UTF-8 of the passphrase in Unicode NFC, salt, iterations, 32 bytes)
sealed     = AES-256-GCM(key, iv, aad, plain), with its 16-byte tag: 53 bytes
plain      = the 37-byte body of the plain text (section 3)
aad        = "BRAMBLE-OWNER-SECRET-LOCKED:" ‖ version ‖ iterations ‖ salt ‖ iv
```

86 bytes, 138 characters of base32 (two spare bits, zero), 166 with the prefix. Opening checks
the tag (a wrong passphrase and a damaged text are one error: "wrong passphrase, or a damaged
file"), then the plain body as section 3 does. All of it is in WebCrypto (`PBKDF2`, `AES-GCM`), so
the page gains no dependency; one secret has many locked texts (the salt and iv are random), and
each decodes canonically. 600,000 iterations are OWASP's figure for PBKDF2-HMAC-SHA256 (2023);
the count is in the text so that it can be raised without a new version.

What `brambled` would need to open it: PBKDF2 and AES-GCM (RustCrypto's `pbkdf2` and `aes-gcm`, a
dependency of weight that is welcome for cryptography) and a passphrase read from a terminal
without echo. A box without a screen or keyboard takes the plain file, readable by its user only
(`0600`), and is told so. The scan's pattern does not match a locked text (it is meant to be
kept).

**Not chosen, and not now:** scrypt or Argon2 (not in WebCrypto: a dependency in the page); a
JSON keystore in the shape of early wallets (a file of fields, several encodings); a word list of
24 words over the same 32 bytes, for paper, and a QR code for a phone (later, when someone asks:
both are other renderings of the same body); **never** a link that carries the key, in its query
or fragment (it would be in the browser's history and synced with it, and in whatever the link is
pasted into).

## 5. What the page keeps, and where

| What | Where | For how long |
|---|---|---|
| `S` (any source), `R`, the room keys while a bundle is minted | the tab's memory | while the tab is open; never stored, never typed into the run |
| The admissions of its boxes | the run's recorded actions (0038), as the `enter` lines | as the run; they are not secrets (0059) |
| **The source, when it is the passkey** | `localStorage`, key `bramble.key-source`, value `passkey` | until the person chooses another source in the dialog, which removes it |
| Nothing else | | |

- **The origin is shared** with every project page of the account (GitHub Pages): anything in its
  storage, any of them can read. `passkey` there says only that someone used a passkey on this
  page; a secret there would be every project page's. So no secret, no credential id (0061's
  rule), and not that a key was imported.
- **What a reload is**, by source:
  - **random**: a new key, so a new mesh, alone. Any tab that imported the old key keeps that mesh
    without this one.
  - **imported**: a new random key, as any new tab. Proposed, against asking for the key again on
    load: the page cannot keep the key (above), so a prompt on load could only ask for a paste,
    which the dialog's Import is already one click from; and a tab that loads with a random key
    does not lose anything the import would have brought (its boxes are new either way). The
    header's control shows "Expand mesh" as for any new tab.
  - **passkey**: the stored source makes the header's control "Log in" (one tap, the passkey's
    prompt) instead of "Expand mesh". Until the tap the tab runs with a random key, alone, as any
    tab; the tap starts the run again in the passkey's mesh (WebAuthn's prompt needs a person's
    gesture in some browsers, and holding the run for one would leave the page empty for a
    visitor who only looks). Choosing random or import in the dialog clears the stored source.
- **A tab's boxes are new at every load** (0059, section 3, "A cost that grows"): in a random mesh
  that costs nothing (the mesh goes with the tab); in an imported or passkey's mesh every reload
  leaves its boxes members, `down`, as 0059 accepted until T6 or R7.

## 6. The door and the rooms

The rooms are 0061's, from the signaller root `R` in place of the passkey's signaller root, for
every key source: the application `bramble-tabs`; the door `bramble-tabs/home/door`
(`homeLabel(APP, "door")`), its keeper the room's responder; pair rooms `pairRoom(APP, a, b)`, the
label `bramble-tabs/pair/<a>/<b>` of the two tabs' names (8 random hex digits drawn when the tab
expands), generation 0. Labels, roles and the door's rules are unchanged; the signaller's
fingerprint (`bramble-tabs/fingerprint`) is no longer shown: the mesh mark takes its place, and it
also matches a `brambled` box.

- **A tab goes to the door only once it has expanded**: it exported its key, imported one, or
  logged in with a passkey. Before that it makes no request to the relay: a key nobody else holds
  has no one to meet, and a visitor who never opens the dialog fetches nothing of the signaller
  (0061's "74 requests, as before" holds).
- A tab that exported keeps the door when nobody answers (it is normally the first); a tab that
  imported calls in and is answered by it. From there, 0061's door, roster and pair rooms, and
  T4b's way in, which this record does not change.
- **How the tabs' boxes meet** is 0059's seam, items 3 and 4: each box, once it printed `booted`,
  is typed `enter BRAMBLE-ADMISSION:…` made in the page with `S`, `n` and the box's node id (seed
  alone as parent); over each link the two pages exchange their box 0's contact, and the one whose
  box 0 has the higher node id types `contact <the other's>`. No invite crosses a link.
- **The tabs of the published page (T4) find none of this page's**: their rooms come from the
  passkey's `siggy/v1/root`, these from `R`; and their meshes are claimed. Nothing is stored by
  either, so they are gone at their next reload; a passkey made there works here unchanged (the
  credential is the same; the page asks it under another PRF input). Nobody depends on them yet.
- What the relay's operator learns is 0061's section 4, per key: the door of a key is the same
  every time any tab of that key expands. For a random key that is one tab's lifetime.

## 7. `brambled`: the same file, and the secret never reaches a box

**The rule: an owner secret is never typed to a box**, real or simulated. Every line typed to a
box passes through things that remember lines: on wasmnet (the scenarios and the page) the record
of what was typed to a device (decision 0041) and the journal; on `brambled` the fabric's
bounded journal of the node's input; any echo, reply or error. So the secret stays with the
owner's tool, which makes each box's admission off the box (the page in the page, `brambled ctl
enter` in its own process), and only `enter BRAMBLE-ADMISSION:…`, which is no secret, is typed.

- **`brambled ctl <dir> enter <file>`**, the owner's tool: it reads the file (the text and at most
  one line break; a file over 4 KiB is refused), decodes it, connects to the running box as `ctl`
  does, types `id` (new: the node answers `reply command=id node=<64 hex> mesh=<64 hex|none>`),
  makes the box's admission from the secret and that node id (`bramble_owner::admission_text`:
  seed alone as parent, the same bytes every time), drops the secret, types `enter
  BRAMBLE-ADMISSION:…`, prints the node's `reply command=enter …` and exits `0` when it names a
  mesh, `1` otherwise. A box already of that mesh answers the same and changes nothing; a box of
  another mesh refuses (`Claimed`). The file is the one the page's Download writes. The secret is
  read from a file, never from an argument or the environment (both visible to other processes).
  **What "never reaches a box" covers**: the box's process and its directory. `ctl` reaches a box
  only at the loopback address its `<dir>.ctl` names, so the tool, and the key file, are on the
  machine the box runs on. As built, nothing makes an admission elsewhere: no command takes a
  box's node id on another machine and prints its admission, though the node's `enter` takes one
  however it came (it is no secret). A person who does not want the key on the box's machine at
  all has no way to admit a box yet (below, "Open").
- **The node refuses a secret typed to it anyway**: a line with any word starting
  `BRAMBLE-OWNER-SECRET` (plain or locked) is refused whole, before any consumer sees it, with
  `command-error reason=an owner secret is never typed to a box; …`, which does not repeat it. Its
  stdin reader overwrites its buffers once a line is handed on, and the refused line is
  overwritten after it is handled: best effort (the allocator may have copied it, and the host's
  bounded in-memory journal may still hold it until newer lines push it out; `brambled`'s README
  says so).
- **The key file's permissions**: on Unix, `ctl enter` refuses a file that its group or others
  may read (`chmod 600`, as `ssh` refuses such a private key), saying so. On Windows there are no
  such bits; the file is as private as its folder. Deleting the file afterwards is the person's:
  the box needs the key once, and is a member from its own state from then on, across restarts.
- **Where the key lies on disk**: wherever the person put the file, in the clear (0052's
  addendum: keys by hand). `brambled` writes it nowhere: not in the box's directory, not in
  `<dir>.ctl`, not in a log. `ctl enter` overwrites the file's bytes in its memory once decoded,
  and the secret wipes itself when dropped (`OwnerSecret`): best effort. A file left beside a box
  carries the owner's power with it if the box is stolen, which 0059 (section 6) did not choose
  for a box; the README says so in those words.
- **The host stays without protocol logic**: the box's process routes lines and never sees the
  secret; `ctl enter` is the owner's tool in a process of its own, and links `bramble-owner` for
  it.
- **Checked** (`brambled`'s `ctl` check): two boxes given one key file enter one mesh and find
  each other on the LAN; a damaged file is refused saying why; on Unix a file others may read is
  refused; and nothing any of the processes wrote (stdout, stderr), and no file in the boxes'
  directories or their ctl files, holds eight characters of the key's text or its 32 bytes. The
  node's own check: two boxes admitted by the tool from one secret are one mesh, and the secret
  typed five ways is refused without a line holding eight characters of it.
- **On one LAN**, boxes entered with one key find each other: each says the same mesh in its
  advert, and a member dials a box that says its mesh (0054's rule for rooted meshes, built in T5).
- **A passkey for `brambled`** is not this rung. **Meeting a tab from a `brambled` box** needs a
  carrier and the signaller's native client (R11); what R11 uses is written here: the signaller
  root `R` of section 2, given to `siggy_passkey::Root::from_bytes`, the application
  `bramble-tabs`, the door `bramble-tabs/home/door` and pair rooms as in section 6, and a box's
  tab name drawn as a tab's is.

## 8. `bramble-owner`, the crate

"The owner's secret as a person carries it: its text, and what a place derives from it." Sans-IO,
`#![no_std]` with `alloc`; depends on `bramble-membership` (`OwnerSecret`, `OwnerKey`,
`GrantSet::admission`) and `sha2`. HMAC-SHA256 and HKDF are a few lines copied, checked against RFC
4231 and RFC 5869's SHA-256 cases, rather than a dependency. Base32 is copied as `bramble-node`
has it.

- `encode(&OwnerSecret) -> String`, `decode(&str) -> Result<OwnerSecret, TextError>`
  (`#[non_exhaustive]` reasons of section 3), `PREFIX`, `TEXT_LEN`;
- `mesh_nonce(&OwnerKey) -> [u8; 32]`, `mesh(&OwnerSecret) -> MeshId`, `admission(&OwnerSecret, NodeId)`
  and `admission_text` (the `enter` line's text, as `bramble-node` reads it),
  `mesh_mark(MeshId) -> String`;
- `signaller_root(&OwnerSecret) -> [u8; 32]`; `from_passkey(prf: &[u8; 32]) -> OwnerSecret`,
  `PRF_INPUT`;
- vectors (`tests/vectors/`): `secret.txt` (the text of `0e`×32), `derived.txt` (owner key,
  nonce, mesh id, mark, signaller root), `passkey.txt` (`50`×32 to its owner secret),
  `refused.txt` (texts each decoder reason refuses);
- laws, as property tests: the text round-trips for every secret; no other string decodes (a
  changed character, an added or removed one, lower case, spare bits); a single changed character
  is refused, never another key (the check); the mesh of an admission made from a decoded text is
  the mesh of the secret's rooted seed, for every node.

Its words go to `docs/protocol.md` ("Owner secret text", under Membership) and the glossary.

## 9. What the signaller's SDK could offer (an ask, not a need)

Needed: **nothing**. The pin `412424c` exports `PasskeyRoot.fromBytes(bytes)` (the spec allows a
root from the application, §1) and `registerPasskey`; the page runs its own assertion (section 1).

Wanted, so that the page does not copy the ceremony's checks: one function in `@siggy/client`,

```ts
/** The 32-byte PRF output of a discoverable passkey for the application's own input, with user
 *  verification required and checked, as passkeyRoot does for PRF_INPUT. The caller wipes it. */
export function passkeySecret(options: PasskeyCeremonyOptions & { input: string | Uint8Array }): Promise<Uint8Array>;
```

with `passkeyRoot` becoming `PasskeyRoot.fromBytes(await passkeySecret({ ...options, input:
PRF_INPUT }))`, the same `PasskeyError` reasons (`unavailable`, `no_credential`,
`user_not_verified`, `no_result`), and one sentence in `specs/passkey-keys.md` §1, "Other uses":
an application that evaluates its own input may derive a root for its rooms from its own secret
and hand it to `fromBytes`. When it lands, the page's forty lines become one call; nothing of
section 2 changes.

## 10. What R6 is on a page that always has an owner

0052 (as its addendum has it): a rooted mesh takes the owner's signed requests through its store
interfaces, and no unsigned write; a claimed mesh takes no write from the LAN at all.

- **The page's mesh is rooted now, every tab**: its store interfaces take writes signed by `O`,
  and nothing else from the LAN. No device on the page's LAN holds `S`, so in practice what the
  LAN can do is what it could: read.
- **Who signs the owner's requests from the page: nobody, for now.** The page acts as the owner by
  typing on its boxes' consoles (`app-apply`, `front-set`), which needs no signature, as before.
  It could sign `BRAMBLE1-ED25519` requests with `S` in memory; nothing needs it yet.
- **The Terminal's laptop** (0039) holds no key: its `curl -X DELETE` is refused as before (now
  `403 AccessDenied` for an unsigned write in an owned mesh, where a claimed mesh refused it as
  having no owner); its reads are served. Giving the laptop the key (0052's `bramble-sign`) would
  be the person's act and a later rung's; not this one.
- **"A claimed mesh takes no write from the LAN"** stays true and now describes no page mesh:
  without the dialog a tab is a rooted mesh of a random key, which takes the owner's writes.

## 11. What a person sees

**The control**, in the header's top row, at its right end, after "the bigger idea" and "on this
page"; one line, never above the title, never wrapping the row on a phone (at most about 14
characters, a dot before it):

| State | The control | Beside it |
|---|---|---|
| Not expanded (any source, before export, import or a login) | `Expand mesh` | |
| The passkey remembered, not yet tapped | `Log in` | |
| Expanding (at the door, no link yet) | `Expanding…`, its dot pulsing | |
| Linked | `Mesh · 3 tabs` (the tabs linked, this one counted) | T4b's replication indicator (its pair's; this record only leaves it its place) |
| Linked, the door lost (the relay unreachable) | `Mesh · 3 tabs`, its dot hollow | |

Each opens the dialog.

**The dialog** (a `<dialog>`, modal, closed by Escape or its close button; full width on a phone):

- Title: "Expand this mesh". Under it: "mesh `1a2b3c4d`" and the source in words ("a random key
  made when this tab opened", "a key you imported", "your passkey"), then one line: "Every tab,
  device or box that holds this mesh's key is in this mesh."
- **Use a passkey**: "Log in with a passkey" (and "Make a passkey" after a refusal), with T4's
  refusals in words, shorter; for a passkey's tab, "Logged in with your passkey" and "Use a random
  key instead".
- **Bring in a key**: the masked field, "Open a file…", and what importing does (section 4).
- **Share this key**: the sentence of section 4, Copy and Download; disabled for a passkey's key.
- **(i)**, folded: what T4's paragraph said that still holds (the passkey belongs to the page's
  host name, on GitHub Pages shared with every project page of the account; nothing secret is
  kept; what a reload does for each source; "One should not lose the passkey": a passkey's mesh is
  found only through it), and what the relay's operator learns (0061's note, under the link line
  today).
- Linked: the tabs linked, their names, the roster, the door: 0061's line, moved here from the main
  page.

**Gone from the main page**: the offer paragraph, the login button, the login and relay lines
(`#passkey`, `#passkey-offer`, `#passkey-line`, `#passkey-relay`); their words live in the dialog.

## Not chosen

- **Not chosen for now: every tab one place, on a ground of its own, from its load** (option (b)
  of "As built"), so that expanding never starts a run again. The first screen would lose its two
  places: the cut between home and the cabin and its heal, moving to the cabin and the place
  picker, the cabin's visitor, way in and laptop. Something would replace them (the two-place
  story told with two tabs, or kept as a separate demo). About two to three days, most of it a
  rewrite of `pnpm test` (`run.mjs`, `terminal.mjs`), with a high risk to the checks that exist,
  and the first screen is the owner's to design first: a later question for the owner. A tab with
  a ground and an edge from its load but two places would still start again to become one
  place, and linking two places as such would put both copies of an object in one tab.
- **A login that stays optional, with a claimed mesh when there is none** (T4's page): two kinds
  of mesh on one page, and a tab that wants to bring in another must first make a key. Every tab
  rooted from its load makes "expand" one act.
- **A random key kept across reloads** in storage: the origin's storage is every project page's
  (section 5).
- **Export allowed for a passkey's key** (the owner: disabled): it would put the passkey's mesh in
  a file, outliving the passkey's protections (user verification at each use).
- **The secret on a box's disk by `brambled`** (a `--owner-secret` flag read at every start):
  0059 section 6; the person may still leave the file there, and is told what it means.
- **The node taking the secret on its console** (`enter BRAMBLE-OWNER-SECRET:…`, the checkpoint's
  first design, recommended there as question 5): it makes `ctl` simpler, but the secret then
  passes through the box's process, the fabric's journal of its input and whatever a console
  remembers, and a box would hold, for a moment, what 0059 keeps off every box. The tool makes the
  admission off the box for the price of one command, `id`.
- **The host reading the node's `booted` line** to make the admission itself: it would hold the
  secret in the box's own process and read the node's words, against `brambled`'s rule.
- **JSON, PEM, hex, a word list, a QR code, a link carrying the key** (sections 3 and 4).

## Open

- **An admission made away from the box's machine** (added 2026-12-06, before publishing).
  `brambled ctl <dir> enter` runs where the box runs, since `ctl` listens on loopback only, so the
  key file must be on that machine for as long as the command takes. A command that prints the
  admission for a node id carried to it (from the box's `id`) on another machine, to be typed
  on the box's console, would keep the key off the box's machine entirely; it is not built.

## Questions for the owner

Answered on 2026-12-06: question 1 by the owner (the locked form after the first version);
questions 2 to 4 built as recommended, as the orchestrator relayed; question 5 replaced by section
7's rule (the secret never reaches a box), which keeps what it asked: `brambled` works with the
same key file. As asked:

1. **The locked form: in the first version, or after?** Recommended: after. Copy and Download of
   the plain line now (a password manager is the place for it); the locked form as specified
   (section 4) when a file must live outside one.
2. **The control's words: "Expand mesh"** (the owner's), becoming "Mesh · N tabs" once linked.
   Recommended: yes. The alternative, "Add a device", says what it does for a person who does not
   know the word mesh, but reads as if devices were not tabs.
3. **A remembered passkey on load: run with a random key until the tap, then start again.**
   Recommended: yes, so the page is never empty while waiting for a gesture; the alternative holds
   the run until the tap.
4. **An imported key is forgotten at a reload** (a new random key, Import is two clicks away).
   Recommended: yes; keeping it anywhere would put it in the origin's shared storage.
5. **A `brambled` box given the owner secret on its console** (`enter BRAMBLE-OWNER-SECRET:…`,
   used once, never written to the box): recommended yes, since the owner asked that the key's
   sources work with `brambled` too; the alternative is admissions only, made by a tool off the box, which needs the box's
   node id carried to it.

## As built (2026-12-06)

Built on branch `t5p-expand-mesh`: `bramble-owner`, the node's `id` and its refusal of a typed
secret, `brambled ctl <dir> enter <file>`, the export scan (step 2, above), then the page on top
of T4b (decision 0062). Where the build differs from the sections above, this section is the
record.

### The page

- **Every tab's box 0 is entered by the tab's key; its other boxes are invited by box 0.** The run
  tells the page box 0's node id once it booted (`node`), the page answers with the admission it
  made (`enter`, an action of the run, so a replay types it at the same step), and the boxes of
  the start join with box 0's invites as before. A mesh rooted in the key, with the fewest
  changes to the run; members admit by invites in a rooted mesh (0059, question 2). A tab that
  joins another asks the keeper for none of its invites (`boxes: 0`) and gets its box 0's
  contact alone. 0058's `?tabs=` link still joins by invites.
- **The control is offered on a page built with a relay and without `?tabs=`**, as T4's login
  was. Every page holds a key all the same, and roots its mesh in it.
- **Expanding starts the tab's run again**, as T4's login did. The cause is the topology, not the
  key: an unexpanded tab is two places (home and the cabin) on the addresses every tab shares,
  with no edge, and a linked tab is one place on a ground of its own with an edge (0062), which a
  run's network fixes when it is built. A tab that imports or logs in with another key starts
  again in that key's mesh, and what it held stays behind; the dialog says so.
- **A tab that shares its key keeps its notes** (the owner's choice, through the orchestrator, the
  same day: option (a)). Its new run is the same mesh, so the page puts every note the old run
  knew again: those its boards last showed (oldest first), those the person added, and one asked
  for in the very instant of sharing. They go as typed notes go, through the visitor and the
  noticeboard, whose replica signs with its own app key (0052): no owner-signed request, no
  console. They are released once the new run's board is up, at most four on their way at once,
  and are idempotent by the notes' own ids (the page's 32 hex digits). The same holds when the
  door starts a tab's run again in the same mesh (a tab found keeping a second door). Nothing is
  carried on an import or a login with another key: that is another mesh, possibly someone
  else's. **What does not carry**: each note's time (it shows when it was put again) and its
  place (the tab's one place, not home or the cabin), which the dialog says in one sentence; the
  boxes (new keys: the old ones stay members, `down`, until R7), their addresses, the replicas'
  state, the story, the machine room's console history and captures, and anything put by typing
  on a console.
- **On a phone** the header's row stays one line: the nav's two links give way there while the
  control is shown (the link below the stage names both), and the replication mark shows a short
  form (`replicated`, `starved: N`), its words in full in its title and the dialog.
- **The (i)** is a folded `details` in the dialog: what a key is, where it comes from, what a
  reload does for each source, whose name the passkey belongs to (on GitHub Pages: every project
  page's), "One should not lose the passkey", and what the relay's operator learns.
- **A typed secret on the page**: the machine room's console refuses a line holding
  `BRAMBLE-OWNER-SECRET` (the run never records it), and so does the Terminal's laptop shell.

### Closing a tab that holds objects nowhere else

The owner asked the same day for the page to say `leave` when its window closes, and to ask for
a confirmation before a close while replication is below its target.

- **While the replication mark says `starved`** in a tab that expanded, the page asks the browser
  to confirm a close (`beforeunload`, `preventDefault` and `returnValue`); the handler goes the
  moment the mark says `replicated` or nothing is held (checked every second). A tab that never
  expanded never asks.
- **Its limits, said where a person finds them**: the browser shows its own generic words, never
  the page's; it asks only after the person has used the page; most phones do not ask at all. So
  the mark stays the signal, and its title says, in the page's words, "N objects are only in this
  tab; closing now loses them", and how long copies usually take (seconds once another tab is
  linked; after a tab that held copies closed, seconds if it said it was leaving and about 15 s
  more if it vanished, decision 0063's handover; first built here as "some 45 s", from before
  0063, and corrected on 2026-12-06 with the mark's `CLOSED_SHARE_MS`, 45 s to 20 s).
- **Where the page itself ends the run** (starting over, importing another key, logging in with
  another passkey), it asks with `confirm` in those words, and does not ask the browser again.
- **A person who confirms still loses** what only that tab held: no word of leaving saves it.
- **The word of leaving** (decision 0063's `leave`, another rung's) has its place: `pagehide`
  calls `leaving()` in `main.ts`, which has every box of the run that is on typed `leave` (an
  action of the run, `{ kind: 'leave' }`). Where the page itself ends a linked run (starting over,
  another key) it does the same and waits 600 ms before tearing the run down. Nothing is typed on
  `pageshow` from the browser's cache: the boxes are quiet for 15 s of their clock, then beat again.

### Checked (the guest, headless Chromium 154, the relay on loopback)

On the branch merged with `main` at `6cd7539` (decision 0063, its `leave` line in the node),
components built in the guest, the notes carried and the word of leaving checked:

| Check | Result |
|---|---|
| `pnpm run test:passkey` (reworked here) | 41 pass, 0 fail; 109 s |
| `pnpm test` (with `test/owner.mjs` and the new check of box 0 entered by the key) | 148 pass, 0 fail; 290 s |
| `pnpm run test:tabs` | 23 pass, 0 fail |
| `pnpm run test:signaller` | 33 pass, 0 fail (in one run before, 32: one `429` from the relay counted as a page error; the next run passed all) |
| `node test/owner.mjs` | text, owner key, mesh, signaller root, a passkey's key and an admission byte for byte as `bramble-owner`'s vectors; 15 of 15 refused texts for the same reason |
| Rust: fmt, clippy (native and wasm), doc; tests of `bramble-owner`, `-membership`, `-node`, `xtask --bin dev`, `bramble-owner` as wasm, `brambled` (with its `ctl enter` check) | all pass, on `6cd7539` merged: 177, 1, 11 and 14 tests |

Measured by the passkey check (ms of the check's clock; runs 1 and 2 before `e7c9878`, 3 on it,
4 on `6cd7539` with the notes carried and the word of leaving):

| | Run 1 | Run 2 | Run 3 | Run 4 |
|---|---|---|---|---|
| A second tab: its import to the link | 617 | 570 | 550 | 552 |
| and to every box of both `up` | 1,890 | 1,823 | 1,593 | 1,815 |
| A note in the first tab, shown in the second | 1,535 | 16,308 | 703 | 925 |
| A third tab, importing from the downloaded file with the first closed: to the note shown | 5,708 | 4,525 | 2,835 | 2,396 |
| A passkey's second tab: one tap on "Log in" to the link | | 484 | 484 | 481 |
| Two tabs of a passkey at the same instant: to one link | | 13,967 | 7,507 | 10,360 |
| A tab told it is hidden: to every one of its boxes `down` in the other tab | | | | 218 |

**The notes carried**: a note on the sharing tab's board and a second one added just before Copy
were both on its board after its run started again, and on the importing tab's, each once. In
that run the second note was already `safe` when the key was copied, so the case of a note still
on its way was not met; the page carries such a note all the same (it is among the notes asked
of the run, before the run has carried it out).

**A tab that founds a mesh applies its app at once** (the orchestrator, the same day: the sharing
tab must not lose its board until another tab imports the key, which may be never). As first
built here, the founding tab behind the door waited, as 0058's `?tabs=host` does, until a joining
tab had asked for its contact (and, in 0058, its boxes had joined) before it applied the
noticeboard: 0058's reason was that the app's first placement should spread its replicas over
both tabs' places, so that neither tab starts with both. That wait protected nothing a later
placement does not give: placement is a function of the members and their site labels (0026's
spread), so when a second tab's boxes come in under a label of their own, the reconcilers move
one replica there. The founding tab behind the door now applies as soon as its own boxes are
members (`TabsInit.alone`), as the page alone does; `?tabs=host` keeps 0058's wait. Seen in the
check (two runs): the sharing tab's board, with both carried notes, was back 7.1 and 6.9 s after Copy with no other
tab in, and its mark said `starved` (alone); 1.9 s after a second tab imported the key (both runs), a replica
was ready in it (barn there, shed left in the first), the second tab's visitor was shown both
notes, and the first tab's mark said `replicated` once the second held a copy of everything.

The key never showed: after each Copy, Download and import, no eight characters of its text in
the tab's DOM (text and attributes), any field's value, `window.bramble`, storage or the console.
The confirmation: a starved tab (alone with the note) raised `beforeunload`, and "Stay" kept it;
replicated, it closed without one; a page that never expanded closed without one. Screenshots at
390 by 844 in `web/shots/` (before the dialog, the dialog, a linked tab).

**The word of leaving, checked**: the first tab told it is hidden (a `pagehide` dispatched while
its run still goes on) typed `leave` to its three boxes; each answered `reply command=leave
incarnation=1 quiet-ms=15000`, and the second tab saw all three `down` 218 ms after the
`pagehide`, while the first tab was still open (before the node had the line: 5.2 s, the
silence after the frame was removed). What a real `pagehide` gets out before a page is frozen or
gone is not measured: the dispatched one leaves the run going.

**Not measured: the other tab's starved time after a close that said `leave`.** With two tabs the
one left is alone, and says `starved` because no other tab is open, at once, word or no word; the
time 0063 measured (about 12 s without the word) is that of a tab whose copies a third, open tab
takes over, and the check runs at most two tabs at once (three frames of one page run out of room,
decision 0062).

**`pnpm test`'s "a stand-in started", explained and fixed**: it failed in two runs of five. The
check looked for the stand-in at the moment the copies were restored and 38 s had passed since
the plug was pulled; the stand-in itself comes once the box has been `down` for the apps'
stand-in interval (about 14 s and 30 s), and in the run that waited for it, it came 44.5 s after
the pull. The check now waits for it (up to a minute more): 148 pass. Seen once and not again in
the same runs: "every request at home answered across the cable pull" (one request timed out).

### A passkey from a password manager's extension (2026-12-06, after publishing)

The owner's first try of the published page, logging in with a passkey kept in a password
manager's browser extension (not Chrome's own, not the virtual authenticator), said "The passkey
could not be used: TypeError. This tab stays as it is."

- **What was wrong**: the page read the PRF result with `first instanceof ArrayBuffer`, and took
  anything else for a view (`first.buffer.slice(…)`). An `ArrayBuffer` made in another realm (an
  extension's world, a frame) is not `instanceof` this realm's `ArrayBuffer`, so the page read
  `.buffer` of a buffer: `undefined`, and a TypeError. `authenticatorData` was read the same way,
  where a form it could not read would have said "did not verify you", the wrong sentence. The
  page also showed the error's name alone. (The signaller's SDK has the same line in its
  `bytesOf`; noted for its own repository, not changed here.)
- **Now**: `resultBytes` (`owner.ts`) reads an `ArrayBuffer` of any realm (by its tag,
  `Object.prototype.toString`, not `instanceof`) or any view (`ArrayBuffer.isView`) into a fresh
  `Uint8Array`, and refuses anything else as `UnreadableResult` (`unreadable_result`), naming its
  type only. Both the PRF result and `authenticatorData` go through it, and a credential with no
  `getClientExtensionResults` is refused as no passkey given. The words: "The passkey's manager
  returned its secret in a form this page cannot read. Chrome's own passkeys, or a security key,
  work here. This tab stays as it is." Anything still unknown says "The passkey could not be used:"
  with the error's own name and message cut to a line, and writes the whole error to the console
  (`console.warn`) for a person to copy; no path prints a result's bytes or the key.
- **Checked**: `test/owner.mjs` reads a same-realm `ArrayBuffer`, an `ArrayBuffer` and a
  `Uint8Array` of another realm (`node:vm`) and a `DataView` to the same 32 bytes, and refuses a
  plain array, a string, `null`, `undefined` and an array-like by reason. `test:passkey` logs a
  tab in with its PRF result an `ArrayBuffer` of a frame's realm (the same mesh mark as the tab
  logged in without the wrapper, and linked with it), and refuses one whose result is a string
  with the words above, the tab unchanged.

### The same passkey, again (2026-12-06, the second fix)

With the first fix published, the owner's password manager's passkey was refused as "a form this
page cannot read", and the console showed nothing: the refusal was not logged, and the form it
got was only in the error's message. So the form met on the owner's device was neither a buffer
nor a view, of any realm; which one is not known from here.

- **Every refusal is written to the console** (`console.warn`) with its reason and what was got,
  safe to copy: the value's form by `describe` (its tag, its constructor's name, its size: a
  string's length, an array's length, an object's count of own keys and whether all are array
  indexes) and the key names of `getClientExtensionResults()`, its `prf` and its `prf.results`.
  Never a character or a byte of the value. The page's sentence gives the form too: "…in a form
  this page cannot read (a string of 43 characters)."
- **Two more forms are read**, the ones WebAuthn's JSON serialisation gives, which a password
  manager that passes credentials through JSON hands back as they are: a **base64url string**
  (`PublicKeyCredential.toJSON()` gives `prf.results.first` that way; unpadded, or correctly
  padded; canonical: the text its bytes encode to, nothing else in it), and a **list of bytes**
  (an array, or an object with exactly the keys `0..n-1`, as `JSON.stringify` turns a
  `Uint8Array`; integers 0 to 255). Both for the PRF result, which must be 32 bytes, and for the
  authenticator data. No hex and no standard base64 with `+` and `/`: WebAuthn uses neither, and
  each would let some other text pass for bytes. Anything else is still refused.
- **Checked**: `test/owner.mjs` reads the base64url form with and without padding and both list
  forms to the same 32 bytes as the buffer, and refuses base64url with a stray bit, standard
  base64, 31 and 33 bytes, hex, a byte of 256, an object with a gap or an extra key, `null`,
  `undefined` and a number, each with a description that holds nothing of the value.
  `test:passkey` logs a tab in whose passkey answers with a base64url string (the same mesh mark
  as the tab without the wrapper, and linked with it), and refuses one whose answer is a text that
  is not bytes, with its form in the sentence and a console line that names its form and the
  extension results' keys and holds nothing of it.
