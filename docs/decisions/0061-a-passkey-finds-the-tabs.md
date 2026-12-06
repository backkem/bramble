# 0061. A passkey finds the tabs: rooms from its root, one tab at the door, pair rooms after

Status: accepted and built for rung T4 ("A passkey finds the tabs", the tabs ladder in
`PLAN.md`), 2026-12-06. Builds on 0060 (the signaller in the page: its SDK makes the link, the
page adds its channels) and 0058 (two tabs, one mesh: grounds, the edge, the link, invites over
`owner`). Its words are the glossary's; new: **login**, **passkey root**, **door**, **keeper**,
**roster**, **pair room**, **fingerprint**.

## Context

T3 meets two tabs through the signaller by an invitation that a person carries. The owner wants
tabs logged in with one passkey to find each other with nothing carried, on the public page,
which stays on GitHub Pages for now. The signaller (siggy, revision `412424c`, still the head of
its public `main`) has a passkey convention (`specs/passkey-keys.md`): a WebAuthn ceremony with
the PRF extension gives a 32-byte root, and every `pk` room, both of its roles' keys and its
signalling secret are derived from the root and a label. Its rooms hold two peers, an initiator
and a responder. Membership (one mesh by construction) is T5's; here the joining tab's boxes
still join by invites, as in 0058.

## The answer in brief

- **The login is optional, by a passkey only**, offered on a page built with a relay and opened
  without `?tabs=`. A page not logged in is the page as before and fetches nothing of it.
- **The ceremony and the derivation are siggy's**, unchanged: `registerPasskey` and
  `passkeyRoot` for the page's own host name, the PRF input `siggy/v1/root`, and
  `PasskeyRoot.room(label)` for every room, under the application `bramble-tabs`.
- **The root is in the tab's memory only.** Nothing is stored, not even the credential id; a
  reload logs the tab out.
- **One tab keeps the door**, the home room `bramble-tabs/home/door`, as its responder; a tab that
  logs in calls in as its initiator and, heard by nobody within 5 s, keeps the door itself. The
  first tab in runs the mesh; every tab that calls in joins it.
- **Pair rooms after.** The keeper keeps a roster and sends it over every link; each two tabs
  meet in the pair room of their two names, so every two are linked directly.
- **The door moves** when its keeper closes: the next tab of the roster takes it at once. Tabs
  that come in after the tab running the mesh closed are linked, and since decision 0062 their
  boxes join through the keeper's box 0 (section 3; as first built they could not).
- **Measured** (section 8): a second tab is linked about 0.15 s after its login, and every box
  of both is `up` about 3 s after it.

## 1. The root, and what is derived from it

| What | How |
|---|---|
| The passkey | Discoverable, user verification required, the PRF extension (siggy's `registerPasskey`); relying party: `location.hostname`, written nowhere. On GitHub Pages that is `<account>.github.io`, shared by every project page of the account: any of them can ask the same passkey for the same secret. The page says so where it offers the login. |
| The root | `prf.results.first` of a ceremony with the input `siggy/v1/root` and the UV flag checked (siggy's `passkeyRoot`); 32 bytes, held by siggy's `PasskeyRoot`, which never shows them. |
| The rooms | siggy's derivation: `PRK = HKDF-Extract("siggy-passkey-v1", root)`; each room's keys `HKDF-Expand(PRK, CBOR["siggy-passkey", 1, purpose, label, 0])`. Labels: `bramble-tabs/home/door`, `bramble-tabs/pair/<a>/<b>`, and `bramble-tabs/fingerprint` (never a room: the fingerprint shown). Capabilities are minted for each driver from the room key, valid an hour, and minted again when one expires; the room's keys are wiped once the bundle is made. |
| **T5's owner key** | **Not from this root.** T5 takes a second PRF input, `bramble/v1/owner`, in the same ceremony (WebAuthn evaluates `first` and `second` at once: no second prompt), and derives the owner key from that output by its own labelled derivation (HKDF with the salt `bramble-owner-v1`, labels of its own). Two PRF inputs give independent secrets (the authenticator's HMAC over `SHA-256("WebAuthn PRF" ‖ 0 ‖ input)`), so the two can never collide, and neither is computable from the other. siggy's `passkeyRoot` evaluates one input; T5 either has siggy accept a second, or runs the ceremony in the page and gives siggy its root (`PasskeyRoot.fromBytes`, which its spec allows). |

**Not chosen for T5's key:** deriving it from siggy's root with another salt. It would not collide
either, but every holder of that root could compute it: siggy's SDK, and any application on the
same relying party that follows siggy's convention (whose root is the same by design). The key
that admits boxes into the mesh should be computed by Bramble's code alone.

## 2. What a logged-in tab keeps, and where

- **In page memory:** the `PasskeyRoot` (siggy's), its fingerprint, the tab's name (8 random hex
  digits, drawn at the login), the bundles of the meetings under way. Each room's keys exist only
  while a bundle is minted.
- **In storage: nothing.** Not the root (the owner's recommendation, taken for T5), and not the
  credential id: the passkey is discoverable, so the browser offers it without one, and storage
  under `<account>.github.io` is every project page's. The cost is the browser's account chooser
  at each login, which is also where a person with two passkeys picks one.
- **A reload logs the tab out** (and "Start over" in a logged-in tab reloads). Logging in again
  makes a new tab with a new name and a new ground.
- **A lost passkey is a lost root**: the rooms cannot be found again, and a new passkey finds
  none of the old tabs. The page says "One should not lose the passkey".

## 3. The door, with rooms of two peers

| Question | Answer |
|---|---|
| Who keeps it | The door is siggy's home room of a device named `door`: the keeper is its responder, waiting on the relay's doorbell; any other tab calls in as its initiator. The first tab to hear nobody keeps it. |
| A tab logs in | It calls in, ringing, for `FIND_MS` (5 s). Answered (the SDK's first contact), it waits for the link; heard by nobody, it keeps the door. Its run, which went on unlinked meanwhile, starts again as a linked run then: as the mesh's (it keeps the door first) or to join (it called in). |
| A second tab | Calls in; the ring brings the keeper to the relay; linked about 0.15 s after its login; its boxes ask for invites over `owner` and join, as in 0058. One that logs in while the keeper is away checking (section below) waits for it to come back: up to about 4 s (seen once: linked 3.6 s after its login). |
| A third and a fourth | Each calls in at the door. The keeper adds each to the **roster** (its own name first, then each tab in the order it came in) and sends the roster over every link; every tab meets every tab of the roster it is not linked to in their **pair room** (`pairRoom`: the label names both tabs, the first in byte order is the initiator). Every two tabs are linked directly, and a frame goes over the link to its destination (each tab learns which link leads to which MAC from the frames it brings; broadcasts go over all); no tab carries another's frames. Invites are asked of the keeper one tab at a time. |
| After each link | The keeper starts a new driver at once (the SDK's session ends at its handover), so the door is kept for the next tab within a second. |
| Two at the same instant | Both call, nobody answers (two initiators never meet), both keep a door. **A tab that keeps the door alone checks it**: twice, at random moments 2 to 16 s after it took it, it leaves the door for one call of 4 s. Heard by the other, it is that tab's caller; its run, a mesh of its own boxes alone so far, starts again to join the other's. In the checks the two were linked 6 to 20 s after both logins, and every box of both was `up` 9 to 23 s after them (section 8). |
| Rings | The relay counts rings per room and role (six a minute by default) and refuses the rest (`429`). A tab calling in rings up to twice (the SDK's default), a check once, a pair meeting once, the keeper never (it is the one rung; ringing at each of its restarts spent the door's allowance in the first runs and delayed a second tab's link by seconds). |
| Two calling in at the same instant at a kept door | They contend for the initiator's role (siggy's spec, 13.2): the SDK backs one off, and it links when the keeper is back at the door; not measured here (T3 measured its like at about 21 s). |
| The keeper closes | Its links close. Every tab drops it from its roster; the first tab of the roster that is still here (itself, or one it is linked to) takes the door at once; the others are linked to that tab already and do nothing. In the check the next tab was waiting on the doorbell about 0.25 to 0.4 s after the keeper closed (the check's polling included), and a tab that logged in after linked with it and with the third. |
| **A reachable box after the mesh's tab closes** (was this record's limit; settled by 0062) | A box at another place joins through a contact, a box with an entry tunnel at its home router's outside address (0019). As first built, only the first tab's box 0 had one, so once the tab that ran the mesh closed no newcomer's boxes could join; giving a joined tab's box 0 an outside address as well made joins fail in two of three runs. The cause was not the entry's route for the whole system prefix but a relay loop: with two reachable boxes, the founding box routed a newcomer it reached only through its entry tunnel through the other reachable box, and that one routed it back (0062). Since 0062 a reachable box never relays, every tab's box 0 is its place's reachable box (an outside address and the forward, and the keeper's contact in a tab that joined), a tab's other boxes join through their own box 0, and the keeper answers an ask for invites with its own box 0's contact whether its tab founded the mesh or joined it: after the founding tab closes, a fourth tab's boxes join through the second tab's box 0 and every box of the tabs left is `up` (`test:passkey`, section 4). |
| What is not handled | Two keepers that are linked to each other (a roster the tabs do not agree on, after a link that failed on one side): nothing resolves it, and a tab that calls in then meets both. The checks never produced it. |

**Not chosen:** a star around the keeper (one link per caller, the keeper carrying frames between
them): when the keeper closes, every other tab would be cut off and would call the new keeper at
once, all as initiators of one room, which is the contention above; and every frame between two
callers would cross the keeper. A random role per round for every tab until settled (symmetric,
but it delays the first tab's mesh by rounds); a lock at the relay (siggy keeps no state, and its
limit on a role's connections per room is four, for rollovers); `navigator.locks` or a
`BroadcastChannel` (one browser only).

## 4. What the relay's operator learns that it did not in T3

In T3 each invitation is a fresh room. Here the door's room is the same every time any tab of the
passkey logs in, from whichever address, on whichever day: the operator can link all those
sessions as one person's (when and from where they log in, how many tabs), across days and
devices, though never what passes. siggy's derivation does nothing against that by itself; its
spec suggests a period in the label (the month, say), tried with the previous period during a
grace window. **Not taken here:** the door must be one room for every tab at every moment, and a
period in its label moves it at the period's end, where two clocks a minute apart would stand at
two doors; doing it right means keeping both doors around the change. The pair rooms name the two
tabs' names, drawn at each login, so each is new. The page says this under the login line. The
operator also sees, as in T3, the `Origin` (the page's name, and so the account).

## 5. What a host tab that reloads is now (0058 left it to T4)

A logged-in tab that reloads is logged out; logged in again, it is a new tab that calls at the
door, and nothing is pasted or reopened. If no other tab of the passkey is open, it keeps the door
and its mesh is new. If the tab that runs the mesh is open, the reloaded tab's new boxes join it
(its old ones stay members, `down`). If the reloaded tab was the one that ran the mesh, the door
has moved to the next tab, the tabs left keep their mesh, and the reloaded tab links with them and
its boxes join through the keeper's box 0 (decision 0062; section 3). 0058's `?tabs=host` is unchanged.

## 6. What the page shows

- Where the login is offered: what it does; that a tab not logged in stays as now; whose name
  the passkey belongs to (on GitHub Pages: shared with every project page of the account); that
  nothing is kept and a reload logs out; "One should not lose the passkey".
- Refused (each says "This tab stays as it is", and the run goes on): no passkey yet or the
  prompt closed (with "Make a passkey"); a passkey without PRF, at its making or at a login;
  user verification missing.
- Logged in, one line: the fingerprint ("the same in every tab of this passkey"), the tab's name
  and what it does at the door (calling, keeping, checking, called in and who keeps it), the
  tabs linked and being met, whether its boxes run the mesh or joined it, frames each way, how
  its first box sees the other tabs' boxes; under it, what the relay's operator learns.

## 7. The check, and why its tabs are frames

`web/test/passkey.mjs` (`pnpm run test:passkey`), on the build with a loopback relay (the same as
`test:signaller`), the relay built from the pin and started by the check, no STUN, nothing beyond
loopback. The passkeys are Chrome's virtual authenticator (`WebAuthn.addVirtualAuthenticator`
with `hasPrf`, resident keys, user verification).

**Found here:** a virtual authenticator belongs to one page (its frame tree), and the secret
behind a credential's PRF output cannot be moved: the protocol's `Credential` has no field for
it, and a credential copied to another page's authenticator (`getCredentials`, `addCredential`)
answers no PRF result (Chromium 154, with `hasPrf` and with `hasHmacSecret`). So one
authenticator cannot stand for one passkey in two browser contexts. The check's tabs of one
passkey are therefore **frames of one page**, which share its authenticator; it holds that
nothing else passes between them: each frame is the page's own address with no query and no
fragment, opens no `BroadcastChannel`, and keeps nothing in `localStorage`, `sessionStorage` or
IndexedDB. A second passkey, and an authenticator without PRF, are pages in browser contexts of
their own.

**Also found here:** a frame out of the viewport ran its run at about an eighth of its pace (a
third tab's boxes at 123 s of their clock after 240 s, the others at four to one), and its boxes
were then not heard `up` in time; the check keeps every frame on screen. A tab in the background
may be slowed the same way, which its boxes' peers see as a slow or absent box (parking lot).
And every page of the check is one source to the relay, as the tabs of one home are behind its
router: with four tabs and their meetings at once, the relay refused some Info, Listen and Ring
requests over its per-source budget (`429`; 2 Connects or Infos a second, a burst of 30); the SDK
retried them and every link was made. The check counts them and does not take them for errors.
Before the keeper stopped ringing (section 3), a second tab that logged in within a minute of the
first was delayed by the door's spent ring allowance.

**Not the door's, and so measured rather than checked: three tabs' boxes.** In three of eleven
runs of three linked tabs, one or two boxes of the third tab typed their `join` and asked for
their contact tunnel, and their router never reported it added; those boxes never joined, and
that tab's run stopped advancing at 2:03 of its clock every time (a step of 3.2 s inside its
Worker, then none; the page takes the run to have stopped). In one more, all nine boxes were `up`
and the two tabs left after the keeper closed did not see each other `up` again within a minute. The links, the roster and the frames
were as in the runs where all nine boxes were `up` within 4 to 6 s. The check prints whether
every box of the three tabs is `up`, and later whether the two tabs left still are, as notes, not
as checks; what it counts does not depend on the third tab's run. The node's and wasmnet's to
look at (parking lot), with 0058's late joiner unheard.

## 8. Measured

`pnpm run test:passkey` in the sandbox guest (headless Chromium 154, the page at four to one, the
relay on loopback), runs 1 to 3 at `9c48065` (the page's code as merged), each a minute and a
quarter of wall time. Times are the page's own clock from the click on "Log in" (the check's,
from before its click, in brackets), and from the event to every box of the tabs named saying
every other `up`.

| What | Run 1 | Run 2 | Run 3 |
|---|---|---|---|
| The first tab: from its login to keeping the door (its call of 5 s heard by nobody) | 5.18 s | 5.14 s | 5.19 s |
| **A second tab: from its login to the link** | **390 ms** (771) | **216 ms** (433) | **148 ms** (417) |
| **and to every box of both `up`** (6 members) | **4.8 s** | **3.1 s** | **3.7 s** |
| A third tab: to its first link (to both, the check's) | 281 ms (936) | 235 ms (719) | 268 ms (954) |
| and every box of the three `up` (9 members; a note, section 7) | 6.0 s | not within 240 s | 5.1 s |
| **The keeper closed: to the next tab keeping the door, waiting on the doorbell** (the check's polling) | **257 ms** | **255 ms** | **245 ms** |
| A fourth tab after it: to its first link | 281 ms | 188 ms | 224 ms |
| Two tabs logging in at the same instant: to one link | 7.9 s | 19.4 s | 9.4 s |
| and every box of both `up` | 11.9 s | 22.9 s | 12.5 s |
| Requests the relay refused over its per-source budget (all retried) | 1 | 0 | 11 |

What each run also checked, the same in all three: the login offered with the words of section 6;
no passkey: said, and the run untouched; the same fingerprint in every tab of a passkey, another
for another passkey, which kept its own door and linked with none; nothing passed between the
frames (no query or fragment, no `BroadcastChannel`, no storage); the roster the same in every
tab; the closed tab's boxes `down`; the fourth tab told its boxes cannot join; an authenticator
without PRF refused at the making and at the login, the tab untouched; a page not logged in
fetching nothing of it (74 requests, as before); no page errors but the relay's counted `429`s.
Run 2 lost its third tab's run (section 7), and with it the checks that then leaned on it, which
are notes since.

At `b5ca621` (the check as it is, 23 checks and two notes), four more runs, all 23 passed:

| What | Run 4 | Run 5 | Run 6 | Run 7 |
|---|---|---|---|---|
| A second tab: to the link (the check's) | 146 ms (413) | 173 ms (423) | 182 ms (418) | 146 ms (416) |
| and every box of both `up` | 3.1 s | 3.3 s | 3.9 s | 4.4 s |
| A third tab: to its first link; every box of the three `up` (note) | 202 ms; 5.6 s | 212 ms; no (stopped at 2:03) | 341 ms; 5.8 s | 218 ms; 5.2 s |
| The keeper closed: to the next keeper on the doorbell | 242 ms | 247 ms | 367 ms | 245 ms |
| A fourth tab: to its first link | 200 ms | 145 ms | 711 ms | 254 ms |
| Two tabs at the same instant: to one link; every box `up` | 5.7 s; 8.8 s | 5.6 s; 10.5 s | 12.8 s; 16.6 s | 11.2 s; 21.7 s |
| The two tabs left `up` after the keeper closed (note) | yes | no | yes | no |
| Wall time of the check | 75 s | 259 s | 97 s | 144 s |

The page's other checks at `9c48065`, unchanged: `pnpm test` 135 passed, `pnpm run test:tabs` 23,
`pnpm run test:signaller` 33.

## Not chosen

- **The credential id kept** for a reload without an account chooser (section 2).
- **T5's key from siggy's root** (section 1).
- **A star around the keeper; random roles; a lock** (section 3).
- **A period in the door's label** (section 4).
- **A login on every linked tab** (`?tabs=host` with a passkey): the switch keeps 0058's and
  0060's ways as they are.
- **The tabs of one passkey in separate browser contexts in the check** (section 7).
