# 0060. The signaller in the page: its SDK makes the link, an invitation carries the room

Status: accepted and built for rung T3 ("The signaller in the page", the tabs ladder in
`PLAN.md`), 2026-12-06. Taken at the checkpoint as proposed; the relay and the STUN server the public page ships with
were chosen by the owner the same day ("The owner's questions"). Builds on 0058 (two tabs, one mesh: the page's link, its meeting, its roles) and 0056
(the meeting seam). Its words are the glossary's; new: **signaller**, **invitation**,
**doorbell**.

## Context

0058 links two tabs by a `RTCPeerConnection` whose offer and answer pass through a meeting with
two stand-ins: a `BroadcastChannel` (two tabs of one browser) and the person (envelopes copied by
hand). Two tabs on two machines need a meeting point on the Internet. The owner's signaller,
siggy (`github.com/backkem/siggy`, public since 2026-12-06), is one: a relay that forwards
envelopes sealed end to end between a room's two peers, buffers nothing, and is left once their
data channel is up; a room is a key pair made offline, each peer holds a credential bundle whose
text form can travel in a link's fragment; its doorbell lets a waiting peer hold one cheap
subscription and be rung. Nothing of it is on a registry. Revision pinned here:
`412424c85135e91cb138fe4e00b25b4529f29980`.

## The answer in brief

- **The SDK negotiates; the page adds its channels.** The signaller's driver makes the
  `RTCPeerConnection`, negotiates it through the relay and hands signalling over to its own
  channel; the page adds `owner` and `frames` to that same connection as it is made. One
  connection; the SDK's check code (its short authentication string) is shown as the link's.
  `frames` moves from id 0 to id 2 (the SDK holds id 0) for every meeting.
- **The room by an invitation.** `?tabs=host&meet=signaller` makes a room when the tab starts
  and shows an invitation: this page's address, `?tabs=join&meet=signaller`, the joining peer's
  bundle in the fragment. Opening it is the whole of joining. The host tab is the room's
  initiator and waits on the doorbell; the joining tab is its responder and rings.
- **Carried as a tarball packed from the pin.** `web/signaller.json` names the repository, the
  revision and the tarball's SHA-256, once; `node scripts/signaller.mjs` (Node, pnpm, git: the
  sandbox guest here, the runner on GitHub) fetches that commit, builds the SDK and packs it, and
  checks the SHA-256; pnpm installs it from `vendor/` with its integrity in `pnpm-lock.yaml`. The
  build copies the modules the SDK can load (it and three `@noble` packages) to `dist/siggy/`
  behind an import map: a page that does not ask fetches none of it.
- **The relay and STUN are build settings, none by default.** `BRAMBLE_RELAY` and
  `BRAMBLE_STUN` when the page is built; the page's content security policy allows the page
  itself and that relay's two origins, nothing else. A page built without a relay says that
  meeting through the signaller is not configured.
- **Measured** (section 8): through a standalone relay on loopback, two pages in two browser
  contexts that share nothing link about 0.4 s after the second page loads, and every box of both
  says every other `up` 4.2 s after it; the same with proof of work required.

## 1. Carrying the SDK

| Question | Chosen | Not chosen |
|---|---|---|
| Where the tarball is built | `web/scripts/signaller.mjs`, run before `pnpm install` wherever the page is built: the sandbox guest here, the workflow's runner on GitHub. Node only there, never on the Windows host. | `xtask web` (runs on the host, where Node may not run); a tarball checked into this tree (a 316 kB binary that a reader cannot check against its source without building it anyway). |
| Where the revision is pinned | `web/signaller.json`: repository, revision, package path, tarball name, SHA-256. Nothing else names the revision. | `package.json` (a `git+` specifier there makes pnpm build the subdirectory with npm, and installs no `dist/`, as the SDK's README says); xtask (host-side). |
| How the bytes are checked | Twice: the script checks the packed tarball's SHA-256 against `signaller.json`; `pnpm install --frozen-lockfile` checks its sha512 against `pnpm-lock.yaml`. The SDK's own dependencies come from the registry under its lockfile (`--frozen-lockfile --filter @siggy/client...`). | Trusting the revision alone (a rebuild with other tools would go unnoticed). |
| What the page's build takes | The SDK's `dist/` and the modules it imports (`@noble/hashes`, `@noble/curves`, `@noble/ciphers`, 2.4.0), walked from its index along their `import` and `export … from` lines and copied, each package in its own directory under `dist/siggy/`: 78 modules, 1,013 kB unminified. An inline import map names the four packages. The SDK's two Web Workers (its timers, its proof of work) start from its own sources as `blob:` URLs. | A bundler (a new tool for one package); copying whole packages (1.4 MB, most of it curves the SDK never imports). |
| When it loads | Only `meet=signaller` imports `signaller.js`, which imports the SDK. The import map fetches nothing. | Loading it with the link's code (`tabs.js`): a tab linked through a `BroadcastChannel` would fetch it for nothing. |
| `xtask web` | One line changed: it removes only stale tarballs of the kit from `web/vendor/`, not the signaller's. | |
| The public workflows | `ci.yml`'s and `pages.yml`'s page jobs run `node scripts/signaller.mjs` before `pnpm install`, fetching from the public repository. `pages.yml` names `BRAMBLE_RELAY` and `BRAMBLE_STUN` (empty when this was built; the owner's choice since, "The owner's questions"). Neither runs `test:signaller`, as neither runs `test:tabs` (0058's question 6). | |

**Reproducible, and what happens when it is not.** The pack is the same bytes every time from one
set of tools: its entries carry a fixed date (1985-10-26), its compiler is pinned by the SDK's
lockfile (TypeScript 7.0.2), and the guest packed it twice with one SHA-256. Another pnpm may pack
other bytes, so the script pins what it can: the SDK's workspace names its pnpm
(`packageManager: pnpm@10.12.4`, which corepack follows, as the page's own `package.json` names
its), and the script stops before building when the pnpm it finds is another, saying which it
found and which the workspace pins. When the bytes still differ, it removes the tarball and stops
with: "the tarball packed from <revision> has sha256 <got>, not the <pinned> signaller.json names;
removed, and nothing installs without it", naming the pnpm and Node it ran with and what to do if
the sources are the revision's (check the difference, set the new SHA-256 with the
`pnpm-lock.yaml` it gives). The build never goes on with a tarball it did not check, and
`pnpm install --frozen-lockfile` refuses one whose sha512 is not the lockfile's.

## 2. Who negotiates

Read both codes (the page's `tabs.ts`, the SDK's `session/driver.ts`, `session/peer.ts`):

- **The SDK owns the negotiation (chosen).** Its driver needs a `PeerConnectionFactory`; its
  browser adapter (`rtcPeerConnectionFactory`) has an `onCreate` hook, which hands each new
  `RTCPeerConnection` to the page before the offer is made. The page creates its two negotiated
  channels there (`adopt`, the same function its own exchange now uses), and listens to the
  connection with `addEventListener` (the SDK sets the handler properties). Costs: `frames` moves
  to id 2 (the SDK's `siggy-signaling` is negotiated id 0), in every meeting, so one layout serves
  all three and R11's carrier; candidates trickle through the relay (faster than 0056's wait for
  the gathering); the SDK's signalling channel stays open beside the page's two, carrying its
  check code exchange and nothing after. Gains: one connection; the end-to-end sealing, the
  forward secrecy, the retransmission and the role contention are the SDK's, tested there; a
  check code the two tabs can compare.
- **The page keeps its own exchange, the signaller only carries `bwm1` envelopes (not
  chosen).** The driver offers `sendApplication` (sealed application data, by the relay before
  handover), but always makes its own connection and negotiates it: there is no mode in which it
  only carries. The page's offer would ride beside the SDK's, and a second `RTCPeerConnection`
  would be made for nothing, or the SDK given a stand-in connection that never connects (its
  session then abandons and restarts). Taking it would need a carrying-only mode in the SDK.
- **0058's meetings stay.** `&meet=channel` (the default) and `&meet=hand` keep the page's own
  exchange (`Meeting`, `bwm1`, the joining tab offering every second); the signaller is not a
  third `Meeting` but a third way to the same connection. `pnpm test` and `pnpm run test:tabs`
  pass unchanged (135 and 23) with `frames` at id 2.

## 3. The room, by hand first

- **Made by the host tab** when it starts, offline (`createPkRoom`): valid for a day, both bundles
  naming the one relay the page was built with. The host keeps the initiator's bundle in memory
  (a host tab that reloads is a new mesh, 0058, so a new room too).
- **The invitation** is `<this page>?tabs=join&meet=signaller#<the responder's bundle>`, shown
  with a button to copy it. The fragment never reaches a server. The joining tab reads it, takes
  it out of the address bar and its history (`history.replaceState`), keeps it in memory, and
  refuses an invitation that names another relay than the page's (it was made by another build).
  "Start over" in the joining tab loads the invitation again; a reload by hand forgets it, and the
  line says to open the invitation again.
- **Roles.** The host tab is the room's initiator and the joining tab its responder: the SDK's
  initiator offers once a responder greets, so the offer's direction turns from 0058's (the
  joining tab offered), which nothing after the channels open notices. Both follow the presence
  schedule with the relay's doorbell, each knowing the other rings (`peerRings`): the host tab
  starts first, rings no one, and holds one Listen; the joining tab rings and connects at once;
  the ring brings the host to the relay within a second; the schedule bounds the wait if every
  ring is lost.
- **After the link.** Both tabs leave the relay once handed over. The host meets again when its
  link closes (a new driver with the same bundle, as the SDK asks), so a second joining tab (the
  invitation opened again, or the first reloaded) links after the first is gone; a joining tab
  whose host is gone does not (0058: its boxes joined that host's mesh).

## 4. Which relay

- `BRAMBLE_RELAY=https://host[:port][/prefix]` when the page is built (plain `http:` only on
  loopback, for the checks; `scripts/policy.mjs`). **None in this tree's build, and none in the
  workflows until the owner chose** ("The owner's questions": `pages.yml` alone names one now). A page built without one says, when asked to meet through the
  signaller: "Meeting through the signaller is not configured on this page: it was built without
  a relay", and names the two ways that still work.
- **The content security policy** (a `<meta>` written by the build into every page, linked or
  not): `connect-src 'self' <relay origin> <relay's WebSocket origin>`, for example
  `connect-src 'self' https://relay.example wss://relay.example`; without a relay,
  `connect-src 'self'`. Only `connect-src` is set: the page loads its own scripts, Workers,
  `blob:` modules and WebAssembly as before. **Both origins are named because Chromium does not
  let one stand for the other**: CSP level 3 lets an `https:` source match `wss:`, but Chromium
  blocked the relay's WebSocket under a policy naming only `http://127.0.0.1:…` (found here), and
  the SDK's Connect then waited forever (section 6). Nothing wider: no scheme alone, no wildcard,
  no path; the relay's own host and port. Checked: the built page's policy is exactly that, and
  the build's rule gives `'self'` alone without a relay and refuses a plain relay off loopback.
- **What the page tells a person**, under the invitation, from the signaller's `spec.md` section
  19.1: the relay carries the meeting sealed end to end and is left once linked; its operator
  learns the tab's address, when it waits and meets, its clock offset, how long its proof of work
  took, which other address it meets in the room, and the sizes and timing of what passes; never
  the invitation, the candidates or anything after.

## 5. Across two networks

- `BRAMBLE_STUN=stun:host[:port],…` when the page is built, none by default, used by the
  signaller's connection only (two tabs of one browser need none; the by-hand stand-in stays as
  0058 has it). No check contacts a STUN server.
- **Without one:** two tabs on one machine, and two machines on one LAN, link by host candidates
  (Chromium's are multicast DNS names, resolved on the link). Across two networks, IPv6 included,
  they do not: Chromium hides every host address behind such a name, so a peer elsewhere learns no
  address it can reach. **With one:** each tab learns its outside address (server reflexive),
  enough unless both sides translate in the way that changes the port per peer (then a TURN
  server, which neither the signaller nor this rung has).

## 6. What a person meets

The line at the top of a linked tab (0058) carries it. Every row is checked
(`test/signaller.mjs`).

| What | What the line says |
|---|---|
| No relay in the build | "Meeting through the signaller is not configured on this page: it was built without a relay. Two tabs of one browser can still link without one (leave out &meet=signaller), and two browsers by hand (&meet=hand)." Nothing of the signaller is fetched past its module. |
| A relay that accepts and never answers, or a connection the browser holds without closing | "The relay at … does not answer: its connection has not opened in 20 seconds; trying again." **The page's guard, until the SDK has its own** (below). |
| The relay unreachable | "The relay at … cannot be reached; trying again." (the SDK retries with its backoff) |
| The relay refusing: `unavailable` (over its daily allowance, or down for now) | "The relay is unavailable (refusing for now, or over what it serves in a day); trying again." Likewise `rate_limited` and admission refusals, in their own words. |
| Proof of work | nothing: the SDK solves the relay's offers in a Worker (18 bits a Connect under the standalone relay's `--public`); an offer over the SDK's 24 bits gives "The relay asks more proof of work than this page will do". |
| The other tab not there yet | the host: "waiting for the other tab to open the invitation, on the relay, listening on the relay's doorbell"; the joining tab: "waiting for the host tab, on the relay, listening on the relay's doorbell; rang 2 times" |
| The invitation opened again while linked | the second tab waits; when the first is gone the host meets again and the second links and joins |
| The invitation opened by two tabs at once | one links; the other does not, and its line never says linked: it waits, met by the host for a moment and then left (the host's session ends at its handover), and returns to waiting when its own attempt times out (the SDK's minute). One of its rings may be refused (`rate_limited`: the relay counts rings per room and role, and both ring as the responder). The SDK's role contention ("Another tab seems to hold this invitation too") is shown when the SDK reports it; it did not in the checks. |
| A clock minutes off | "This device's clock is about 5 minutes ahead of the relay's, and the relay refuses its requests: set the clock right and reload." |
| The invitation expired (a day) | "The invitation has expired: make a new one in a new host tab." |
| Linked | "linked; check code XXXX XXXX (the same in both tabs: nobody sits between them)". Nothing in the page acts on the code. |

**The guard is the page's until the SDK has its own.** The SDK's Connect waits for its WebSocket
to open or close and has no handshake timeout; a socket that does neither holds the driver in
"connecting" for good (its Listen gives up after its own 30 s). The page watches the driver's
relay state: past 20 s connecting without an answer while it greets, it says so and starts a new
driver; events of a driver it stopped are dropped. 20 s is well past an answer on any network and
a proof of work at the most the SDK solves. The missing timeout is filed with the signaller; when
its SDK has one, the guard can go.

**Corrected on 2026-12-06, before publishing: an answer outranks "cannot be reached".** One
attempt against a relay that refuses fails twice, its refused request (`503`, `unavailable`) and
the WebSocket that then does not open, and the page put on the line whichever it handled last.
When the transport failure came last, the line said "cannot be reached" for a relay that was
answering, and `test:signaller`'s row for `unavailable` failed in two of about a dozen runs. Now what
the relay answered (a refusal, `unavailable`, the clock, proof of work) stands against a failure to
reach it for 10 s, longer than one attempt's two failures lie apart, and "cannot be reached" (and
the guard's "does not answer") is said only when the relay has not answered within that. The check
now also watches the line for 20 s of attempts after it says `unavailable`, and fails if it ever
says "cannot be reached".

## 7. What the next rungs change, and what R11 needs

- **T4, a passkey finds the tabs.** The room comes from the passkey (the SDK's `passkeyRoot`, a
  room derived per pair or per home label, `room.bundle(role, expiry, { relays })`) instead of
  `createPkRoom` and an invitation; no fragment, nothing passed. Roles come from the meeting: one
  tab keeps the door (the waiting side) and the others call in, and the door moves when its tab
  closes. The host then answers more than one joining tab: `TabsLink` holds one connection today,
  and would hold one per tab that calls in. **What does not change:** `adopt` and the channel
  layout, `SignallerMeeting`'s driver (schedule, doorbell, proof of work, timers, the guard), the
  line's words for the relay, the carry, the build settings and the policy.
- **R11, a box's carrier at the other end.** What it needs from this code: the channel layout
  (`siggy-signaling` negotiated id 0, the SDK's; `owner` id 1, reliable, lines of JSON as 0058
  states; `frames` id 2, unordered, no retransmission, one Ethernet frame a message); the
  signaller's protocol on the box's side (the signaller's Rust client, `siggy-client`, speaks it:
  greeting, sealed offer and answer, trickled candidates, handover on id 0); a room whose bundles
  name the relay the page was built with (the page refuses an invitation naming another); and the
  invitation's form (`CredentialBundle.toText`, the joining side's bundle in the fragment of
  `?tabs=join&meet=signaller`). What it does not share: the page's run and edge, its ground, the
  line.

## 8. The checks and measures

`web/test/signaller.mjs` (`pnpm run test:signaller`), in headless Chromium in the guest, every
page in a browser context of its own; the relay built from the pin by
`node scripts/signaller.mjs --relay` and started by the check on loopback (`--doorbell`; then
`--daily-allowance 0`; then `--public`). The page is built with
`BRAMBLE_RELAY=http://127.0.0.1:47843`. At the page's pace, four to one.

Three runs at the rung's last code change (2b6ed27), 33 checks each, all passed, 103 s, 119 s
and 103 s of wall time, the host machine busy meanwhile with the Rust checks:

| What | Run 1 | Run 2 | Run 3 |
|---|---|---|---|
| **From the joining page's load to the link** (its own clock; the check's, from before its navigation) | 423 ms (524) | 427 ms (539) | 381 ms (508) |
| **From the joining page's load to every box of both saying every other `up`** (6 members) | 4.4 s | 4.5 s | 3.6 s |
| **The same, with proof of work required** (`--public`: 18 bits a Connect, 10 a Ring): to the link | 642 ms (753) | 477 ms (532) | 496 ms (507) |
| and to every box `up` | 4.1 s | 4.0 s | 4.5 s |
| Two pages opening the invitation at once: from their load to one link | 20.9 s | 21.3 s | 22.5 s |

What else each run checks, the same in all three: the built page's policy is
`connect-src 'self' http://127.0.0.1:47843 ws://127.0.0.1:47843`, and the build's rule gives
`connect-src 'self'` without a relay; a page served without the relay says meeting through the
signaller is not configured; a relay that accepts and never answers is reported by the guard, a
relay not running as unreachable, and once started the host waits on its doorbell, where the
joining page's first ring reaches it; the same check code in both pages; both pages leave the relay once
linked; one map; a note written in each page read in the other; an invitation past its day,
opened twice, and by two at once (rows of section 6); a clock five minutes ahead; a relay over
its daily allowance; a page without the switch fetches nothing of the signaller (74 requests);
no page errors (the console lines a refused, rate-limited or unreachable relay causes are
expected in those pages and not counted).

The page built without a relay (`pnpm run build`, as `ci.yml` builds it): policy
`connect-src 'self'`, no relay `<meta>`; `pnpm test` 135 passes and `pnpm run test:tabs` 23 (link
366 to 479 ms after the pages load, every box `up` 4.1 s after the link): unchanged by `frames`
at id 2. The tarball packed in a fresh checkout matched the pinned SHA-256; the relay for the
check built from the pin with `--relay` in 22 s.

Two pages opening one invitation at once meet the slowest: both ring as the responder, the host
hears from both (each page's steps show contact), one ring may be refused by the relay's count of
rings per room and role, and one page links after about 21 s; the other waits. Two machines on two
networks were not tried: that needs a STUN server and a relay on the Internet, which are the
owner's to choose; nothing in this rung's code differs between one machine and two once a
candidate pair is found.

## Not chosen

- **The page's `bwm1` exchange through the signaller** (section 2).
- **The tarball in this tree; a git dependency** (section 1).
- **A default relay or STUN server in the page's build** (sections 4 and 5): the published
  page's are named in `pages.yml` alone.
- **The bundle kept in storage** for a reload: `sessionStorage` of a `github.io` origin is shared
  with every project page of the account (the tabs ladder, T4); in memory only.
- **A policy naming the relay by scheme or wildcard**: it would allow any relay an invitation
  names.

## The owner's questions

Answered at the checkpoint: the SDK negotiates; one connection; `frames` at id 2 for every
meeting; the check code shown and nothing acting on it; `test:signaller` apart from `pnpm test`
and out of the workflows for now. Answered after it (2026-12-06):

1. **Which relay the public page ships with.** The one the owner hosts (proof of work on), named
   in `pages.yml` as `BRAMBLE_RELAY`, and nothing in `ci.yml`.
2. **Which STUN server.** A common public one: Cloudflare's (`stun:stun.cloudflare.com:3478`),
   named in `pages.yml` as `BRAMBLE_STUN`. The relay runs on Cloudflare's platform too, so a tab that meets through
   it has already shown that company its address; the STUN server adds no further party. The
   page says what the relay's operator and the STUN server each learn.

Tried once with both, 2026-12-06: the page built as `pages.yml` builds it, two headless pages in
browser contexts that share nothing, one rendezvous through the hosted relay. The joining page
linked 0.9 s after its load (1.1 s by the check's clock), both ends on the addresses the STUN
server told them, every box of each page `up` 4.9 s after, the same check code in both, no page
errors. The machine's clock was four minutes slow, so the pages' `Date.now` was moved by the
offset from the relay's `Date`; a person's tab on that machine is refused and told to set its
clock, as section 6 says. `pnpm test` passes on that build (135).
