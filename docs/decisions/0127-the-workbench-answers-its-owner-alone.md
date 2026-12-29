# 0127. The workbench answers its owner alone

Status: accepted, 2026-12-29. Built: `bramble-access` (`opened`), the layer 7 router, `bramble-native-host` (`WorkbenchKey`), `brambled ctl <dir> workbench
address`, the app on a computer and on a phone. Builds on 0081 (the access core), 0092 (the port of this machine) and 0096 (the workbench).

## Context

A box opens a port of the machine's loopback address, and until now whoever reached it was let in. Every program of every user of a machine
reaches it: on a computer that others have an account on, they could type at the owner's workbench, where the owner may be signed in to things, and read its
screen; on a phone, any app that may use the Internet could. That a page of another web site is refused (0092) helps against browsers alone.

Nothing that arrives at such a port says whose program sent it, and no system tells it alike for all. So the program has to show something.

## Decision

**A box has a key for its workbench's page**, 32 random bytes that the host makes the first time there is a workbench and keeps in `<box>/workbench-key`, for its
owner alone (`0600`). It is kept over a start of the box, so that a page that is open goes on when the box is back; and it is made anew if others could read it.
On Windows the file has the rights of its folder, as the box's secrets do.

**A request shows one of three things made of it**, and is refused by the access core otherwise, whatever its path: the page, its screen, its keys, the files
of apps, the microphone's way.

| What | Who has it |
|---|---|
| `Authorization: Bearer <key>` | the app's own terminal, which has it from the box in the same program, or from the file |
| `?ticket=` in an address: a time and its HMAC under the key | a browser that was sent there: good once, for ten minutes, on a `GET`, and not over a start of the box |
| a cookie of `workbench.localhost`: another HMAC, `HttpOnly`, `SameSite=Strict` | that browser from then on, for a year |

A browser with a ticket is answered by the node, not by the workbench: the cookie, and a page that leads on at once to the address without the ticket. So the ticket is
in no `Referer`, not in the address bar, and of no use in the history. It is a page and not a redirect, since a browser that came from elsewhere may not send a strict
cookie along at the end of one. The key itself is in no address and in no cookie, so what leaks from a browser does not open the
box to a program for longer than that browser is trusted.

**`brambled ctl <dir> workbench address` prints such an address**, and the box says at its start that this is the word. The apps make one when their owner follows a link
of the workbench's to its own page. Nothing else changes for who sits there; there is no account, no password and nothing to set.

Whoever is refused is told where the page opens. Where the box is an app's, that is the app alone: nobody types a command there. The host says which it is
(`workbench-opener`), and the core, whose words they are, says it.

**The workbench has no part in it.** The router takes the two fields out before a request goes on, so a workbench made before this works as it is.

**The bare addresses are closed** (`127.0.0.1`, `[::1]`, `localhost`): a cookie of theirs would go to whatever listens at any other port of the machine.
A browser that does not resolve names under `localhost` cannot open the page any more; those of today do.

## What it does not do

- **The apps of the mesh are as open at that port as they were.** The key is of one page; an app's visitors are asked for nothing (the rest of this work, below).
- **Whoever is the owner, or the machine's administrator, reads the file.** So does a program that runs as the owner.
- **A program that takes the port while the box is off is sent what a page that is still open, or a terminal waiting for the box, shows.** HTTP does not say
  who answers. It needs a program of somebody else on the machine, there at that moment, and gives it the workbench until `workbench-key` is
  deleted and the box started again.
- **A link on a page of another site to the workbench is refused at first**, though the browser is let in: a strict cookie does not go along with it. The address typed, or opened again, does.
- **A ticket is in the arguments of the program that opens the browser**, which on some systems every user can read. It is used within a second or so, and then of no use.

## Not chosen

- **A new key at each start**: a page that is open would be lost whenever the box restarts, which a phone's does many times a day.
- **The key in the address**, as some notebooks have it: it stays in the history, and whoever sees it once has it.
- **The user of the program at the other end of the connection**, asked of the system: another way on each, none for a container or a phone's app, and a second place
  that decides.
- **A Unix socket or a named pipe**: no browser opens one.
- **A question to the person at each new browser**: one more thing to answer, on a screen that may not be there.

## What is left

The same for the mesh's apps: an app says whether its visitors are known, and the router asks the core with what a browser holds for that app. Until then a box
with `--localhost` does not belong on a machine that others use.
