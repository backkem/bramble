# 0022. The playground is the target for opening up

Status: accepted as the direction for "The opening-up ladder" in `PLAN.md`. Replaces the page
described under M5 there. Decides no protocol.

## Context

`PLAN.md` ends with "Opening up later": at the point something works, publish. Much works, all
of it in simulation, and none of it can be seen without building the tree. The public
repository still says there is no runtime.

M5 planned a page in the banner's language: berries as nodes, canes as links, a journal pane.
Trying it as a mock-up showed that a visitor could not tell what a berry or a cane was, and
that a page about membership has nothing a visitor cares to break. The first app (decision
0018) changed what there is to show: a site that stays up.

## Decision

The public release works toward one page, kept as a mock-up in `docs/target/playground.html`.

1. **One experience.** Three boxes keep a small shared noticeboard. The visitor adds a note,
   pulls a plug and sees it still there; then cuts the two places apart, adds a note on each
   side and joins them again. Everything else on the page follows from that.
   A noticeboard and not a static page, because a page that only reads shows failover and a
   page that also writes shows two sides working alone and then agreeing. Each note is its own
   key, so nothing has to be merged. It is a small thing a household would have, not a product.
2. **Plain things, plain words.** Computers on a shelf, routers, a power strip. Behaviour is
   said in plain language. The bramble is the name and the mark, not the explanation.
3. **The larger claim is places and kinds of device.** The boxes sit at two places joined over
   the internet, and a phone or a browser tab can join. Both are ahead of what is built; the
   ladder builds them or the page changes.
4. **The visitor is on a LAN.** The page shows someone at home reaching the site. Serving the
   public internet is not a goal.
5. **The page is wired to the node.** What ships runs the component bytes in the tab. A page
   that acts the boxes out is not published as the product.
6. **The runtime opens first.** The public tree is the protocol crates, the components, the
   apps and the page. The seeded simulator, the scenarios and the measures stay in this tree
   while they still change.
7. **Reproducible runs are wasmnet's to show.** The page does not sell seeds or replay.

## What was not chosen

- **The page as M5 described it.** A good picture of a topology, a poor explanation of
  behaviour.
- **A recorded run only.** Easier to ship, and nothing a visitor can break.
- **Publishing the simulator first.** It is the strongest evidence that the protocols hold, and
  the hardest thing to read. It follows when it has stopped moving.
- **Waiting for real boxes.** The page is honest about running in a tab, and the README states
  the limits. Real boxes are the next ladder, not a condition for this one.

## What this leaves open

For the owner, listed in the ladder: where exactly the publish line is, what the added phone
may be relied on for, what "take it home" means in a tree without the
scenarios, and whether the public repository keeps its history.
