# 0093. A box's name for people

Status: accepted and built, 2026-12-23 (rung E2c of the Android app's plan). Builds on 0031 (node
facts and their labels), 0081 (the access core), 0090 (a phone joins by a code) and 0092 (what a
host can show of its mesh).

## Question

Every list of a mesh's boxes showed node ids. A person knows "Pixel 10a", not `2ade71c6`. The
name a phone sends when it joins was shown once, to whoever said yes, and forgotten. Where is a
box's name kept, who says it, and what may it be used for?

## Answer

A box says its own name, in its own facts record in the shared map: a new field, tag 6. Only the
box can write its facts, and every member holds them already. Nothing else changed: not the
membership's version, not gossip, not the access core.

### 1. It is text nobody trusts

- Nobody checks a name. Two boxes may have one, and a box may take another's.
- It is read for a list a person looks at, beside the start of the box's node id, and for nothing
  else. No part finds, addresses, places on or lets in a box by its name, and no line of the
  access core holds one.
- **One rule for the text**, the one 0090 wrote for the name in a join, now in a crate of its own
  (`bramble-name`) that the join line, the facts, the node's config and the native host share:
  1 to 32 characters, each a Unicode scalar value, so at most 128 bytes of UTF-8; not all white
  space; no control, direction-changing or invisible character, no `"` and no `\`.
- **No name is no field.** An empty name is never written, so a box without one has one encoding.
- **A name never refuses the record.** A field that breaks the rule reads as no name, its bytes
  kept. A reader from before the name takes such a record whole; if a newer one refused it, the two
  would read one box's site and labels differently, and place apps and copies differently.

### 2. How a box gets it

- **At its start:** config `app.bramble-node.name`; `Settings::name` of the native host;
  `brambled --name <name>`.
- **While it runs:** `name <text>` on its console (a space as `%20`), `name ""` for none;
  `Handle::rename`.
- **By itself, no:** a box given none has none. The machine's host name tells others something its
  owner did not choose to tell.
- **It is kept where it is said.** A box started with no name states the one its own record in the
  map holds. So a name typed once lasts, and there is no second copy to disagree with it.
- **At a join by a code** (0090), `ctl join --name` gives the box that name, typed before `enter`
  so that the first facts it writes hold it: one name at the question's answer and in every list
  after. Without `--name` the join sends the box's own name if it has one, else `a brambled box`,
  which is said once and kept nowhere. It sent the machine's host name before.

### 3. Who shows it

- **The node:** `overview` gives it with each box (`/name=<text>`), and a line says when it is
  another: `named node=<id> name=<text>`.
- **The native host:** `Peer::name` in the `Overview`.
- **The page:** each box of a tab is called by the browser, the system and the page's own word for
  the box: `Chrome on Windows · shed`. The user agent string says no more than that, and the mesh
  is the person's own. "Expand this mesh" lists the boxes of other devices and tabs under the
  count of links, those it hears now: a tab that closed leaves its boxes members, and a list of
  them would only grow.

### 4. An older box

A box of a release from before the name keeps the field as bytes it does not know (tags it does not
know were always kept), shows ids as before, and states no name. It stays a member, and it reads
every other field as before. `tests/names.rs` has a check, run by hand, of a new pair of boxes
beside one of an older release: labels stated by either side, a name field that is broken, and
the older box's own facts written again, are read the same by all three, and an app is placed on
the same boxes in every one's view.

## Not chosen

- **In the membership's records** (the grant that admits a box): a name would then be the word of
  whoever admitted it, changed only by a new grant, and a new version of the membership for older
  boxes to refuse.
- **A key of its own in the map:** a second record to write, read and forget with the box, for a
  text of a few bytes.
- **A name the owner gives a box** (a nickname, kept by the one who gives it): a list of one's own
  that no box could change. It may come later beside this one, and would be shown first.
- **Unique names:** nothing here decides between two boxes that want one, and nothing needs it.
- **The name in the join's question:** 0090, section 7, has why it is not there.

## Open

- **A long, or odd, but allowed name** can still look like another box's (letters of another
  script), which is why the id stands beside it everywhere.
- The page's older door (`passkey.ts`, a build without `BRAMBLE_MEETING`) lists no boxes.
