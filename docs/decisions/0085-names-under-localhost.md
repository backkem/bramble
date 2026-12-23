# 0085. Names under localhost: one loopback port, a page or app per name

Status: accepted for rung A6f's Bramble half (a rung of the Android app's plan), 2026-12-21. Builds on 0015
(the layer 7 router), 0030 (the front) and 0067 (`bramble-http-wire`).

## Question

A device serves its own browser over one loopback port: a phone's app today, any host later. How
does each page and app get a name of its own there, without a second copy of the node's router and
without a node, which the phone does not have yet?

## Answer

**`http://<name>.localhost:<port>/`, told apart by a component of its own**, `bramble-localhost`.
A browser takes every name under `localhost` for the device it runs on (RFC 6761, section 6.3), on
any network and with nothing configured, and as a secure context. The component is composed with
the netstack into one device, which stands where the host's loopback port leads. It reads each
request's head, and carries the connection to the address its settings give for the name.

| `Host` | answer |
|---|---|
| `<name>.localhost`, a name it holds | that page's own |
| `localhost` | the names it holds, as links |
| any other name under `localhost` | `404` |
| any other host, an IP address too | `421` (RFC 9110, section 15.5.20) |
| none, or several | `400` (RFC 9112, section 3.2) |

Case, port and the root's dot make no difference. **The `421` is for DNS rebinding**: a web site
may point a name of its own at the loopback address, and its page then reaches this port, but says
its own name, and gets nothing.

**One request per connection.** The head goes on with `Connection: close`, so no second request
follows on a connection whose first was looked at. What comes after the head is not read: bodies
of any length, chunks and streams pass as they come, and so does a WebSocket, whose handshake
keeps its upgrade. Other upgrades are left out. A body framed twice over is refused, since the
page could read it the other way.

## What is shared with the node, and what is not

**Reading a `Host` is written once**, in `bramble-http-wire`: `Host::read` takes the one field,
and `Host::pick` says what the name is to a list of `Ending`s its caller gives. The node's router
gives a name alone, `.local`, `.localhost` and `.home.arpa`; this component gives `.localhost`
alone. Both leave out the root's dot first. The move itself changed none of the node's answers
(`components/bramble-node/src/ingress/tests.rs` was run before it and after); the owner's decision
below then changed them on purpose.

**The relay is not shared.** The node's (`ingress.rs`) sends a request to one of an app's live
replicas on any box and tries again elsewhere. For that it holds the request whole, to 1 MiB, and
takes neither an upgrade nor chunks. This one has one address per name, nothing to try again, and
must hold nothing. Two rules in one state machine would serve each worse.

**Who else has to do with a `Host`:**

- `bramble-front` reads none: it relays each connection unread to the node's router. It knows its
  names by Multicast DNS only.
- The store interface (`clients.rs`, `s3.rs`) looks for an IP address in it and for its presence,
  to check a signature. It picks nothing by it, and does not use this.
- The page (`web/`) reads none: its visitors are devices on its simulated network and reach the
  node's router, so they are read by the node's use of this.

## What it does not do

- **It is no access rule.** Whoever reaches the port and says `Host: pages.localhost` gets that
  page: on a phone every app can. A web site can make a browser send requests to
  `http://pages.localhost:47080/` too, with the right name. It cannot read an answer, but it can
  hold a WebSocket open. A page that changes something, or talks over one, must have the access
  core asked who is there, as anywhere.
- **It takes its names from its settings**, once. A changed set of names is a new device, as a
  front's is (0030).

## The node's own router: closed the same day

It took any host by its first label, so a site that pointed `web.evil.example` at a box's address
reached the app `web` there from a visitor's browser. Asked here, the owner decided to close it: the
node takes the names it knows and answers `421` to any other (0015, addendum of 2026-12-21).

## What was not chosen

- **The node's router in its place**: it takes a name under `.localhost` too.
  It is the relay that would not do, and the phone has no node.
- **The pages linked into one component with the router**: the set would be fixed when it is
  built, and a page that is a device of its own runs here as it runs anywhere.
- **`.local` on the phone itself**: Android looks up no `.local` name on mobile data.
- **Reading requests on through a kept connection**: every body would have to be framed here, for
  a connection that costs nothing on the loopback.

When a node runs beside it, a name can lead to the node's router, which picks the app by the same
name.

## What was checked

`cargo test -p bramble-localhost` holds the rule, name by name; `bramble-http-wire`'s tests, that
nothing but a label and the ending is picked whatever the bytes, and that a head passed on reads
the same. `scenarios/tests/localhost.rs`, on wasmnet, twice per seed and identical: two pages by
two names on one port; 3 MB whole; an event stream arriving as it is made while other requests are
answered; a body that trails its head; a WebSocket with bytes both ways; the list; every refusal,
none of which reached a page. The loopback port itself is the host's, and is checked with the app.
