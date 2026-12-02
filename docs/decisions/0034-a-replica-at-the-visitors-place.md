# 0034. The layer 7 router prefers a replica at its own site

Status: accepted, 2026-12-01: the owner's decision 14 ("The opening-up ladder", `PLAN.md`).
Amends 0015 ("Layer 7: a router in every node", balancing); settles 0032's finding 1. The rule is
in `components/bramble-node/src/net.rs` (`Net::pick`) and `ingress.rs`.

## Context

The layer 7 router took an app's live replicas in turn, wherever they were (0015). With an app at
two sites (0026), a visitor at home was answered by the cabin's replica every other request, over
the Internet. The noticeboard (0028) records with each note the site of the box whose replica took
it, so in the page's runs a note added at home was shown "Cabin" in half the runs (0032,
finding 1). The owner decided (decision 14): the router prefers a replica at the visitor's place.

## Decision

`Net::pick` takes the app's live, untried HTTP endpoints as before (0015, 0017), and if any of
them is owned by a box **at this box's site**, it keeps only those; else it keeps them all. Then
the next in turn, as before. A box's site is the label its facts state (0026); boxes that state
none are one site, so a mesh without labels routes as it did. A box whose facts the map does not
hold counts as another site. Nothing new is sent or stored: the router reads the facts the map
already holds (the front reads the same ones, 0030).

- **Balancing.** Two replicas at one site share that site's requests in turn, exactly as two
  replicas shared all requests before. Replicas at other sites take none of this box's requests
  while one at its site is live.
- **Retries.** A request is tried on at most three replicas (0015). A replica tried for this
  request, or left out after a failure here, drops out of the choice, so the next try goes to
  another replica at this site if one is live, and only then to another site. A site's replicas
  all down by gossip's health (5 s to `suspect`), or failed here, sends requests across.
- **A replica that is slow but up** is not left out (a missing answer head is `504`, not
  retried: 0015). Before, it took half its site's requests; now it takes all of them, until it
  fails a connection. Accepted: liveness stays passive, and the choice by measured round trip
  that 0015 lists as later work is still later.
- **Whose place.** The router has no view of the visitor, only of itself: "the visitor's place"
  is the site of the box whose router took the request. A visitor who comes in by the site's
  front (0030) reaches a router at its own site, since a front relays to its own box's router. A
  visitor who asks a box at another site directly (by its address, across a tunnel) is served as
  if at that box's site. The front hides the visitor's address from the router (0030, finding 5),
  so nothing better is available without new bytes.
- **During a cut** nothing changes: the other site's replicas are not `up` and were never chosen.
  A stand-in started at a site (0026) is at that site, and takes its requests.

## What the page will see

Every request is answered by a replica at the place the visitor stands, while one is up there:
the `x-bramble-replica` instance names a replica on a box of that place, and a note
added at home always says "Home". Requests at a place with two boxes but one replica all go to
that replica.

## What was not chosen

- **The visitor's own address**, carried by the front to the router: new bytes (a header or a
  framing of the front's relay) for a case a direct visitor at another site barely has.
- **Locality by measured round trip** (0015, "Toward other sites", item 7, second half): it needs
  measurements nothing takes yet; sites give the same answer on the cases there are.
- **The app records the visitor's place** instead of its box's (0032, finding 1, the other way
  out): the app would need to be told the place, by the same new bytes.
- **Weights** (most requests local, some across): there is nothing to balance across a site's
  edge that would justify the Internet's latency for a visitor.

## Scenarios

- `scenarios/tests/noticeboard.rs`, `a_note_carries_the_visitors_site` (`noticeboard-place`):
  three boxes, a replica at each site, no cut; a visitor at each site adds four notes (home's
  through both home boxes' routers), and each site views the board twice. Every add and view is
  answered by a replica at the visitor's site, and every note carries its visitor's site. With the
  rule switched off it fails at once ("h note 2 taken by n2", seed 1).
- `scenarios/tests/sites.rs`: before the cut every visit is now served at its own site, and none
  is in flight across sites when the cut comes (it asserted the opposite: that some visits were
  served across). Cross-site routing of app traffic is still checked, in `sites-unlabelled`:
  with no labels every box is one site, both replicas land at home, and every visit of the
  cabin's client is served across the Internet.
- `front`, `labels` and `noticeboard`'s other cases pass unchanged, with byte-identical reruns.
  Their journals change wherever a request used to go to the other site's replica.

## Measures

Seeds 1 and 2, the same numbers at both unless said; before is the rule switched off on the same
tree.

| | before | after |
|---|---|---|
| `sites-cut`, `/` at each site before the cut (medians) | 24 ms locally, 108 ms across | 24 ms, none across |
| `sites-cut`, visits lost in flight at the cut | 1 (the cabin's) | 0 |
| `sites-cut`, slow visits after the cut (count, worst) | home 1 (324 ms), cabin 2 (320 ms) | none |
| `sites-slow` (10 Mbit/s, 1 % loss), `/` | 24 ms locally, 110 to 111 ms across | 24 ms, none across |
| `sites-unlabelled`, `/` at the cabin, served by home's replicas | (not measured) | 108 ms (median of 28) |
| `noticeboard-cut`, a view of one note, home / cabin | 76 / 28 ms | 34 / 28 ms |
| `noticeboard-cut`, a note added at home, acknowledged `safe` | 224 ms | 96 ms |
| `noticeboard-place`, views of eight notes, home / cabin | (fails) | 86 to 90 / 32 ms |

In the "before" runs of `noticeboard-cut` the home view and add happened to go to the cabin's
replica; that is where the difference comes from.
