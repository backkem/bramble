# Upgrading

## From v0.1.0-preview.4 or later

Update your boxes one at a time, in any order: stop a box, update `brambled` and its `components/`,
as the installer does, and start it as before. Boxes of both releases link and share everything
meanwhile. There is nothing to `cross` and nothing to type.

A workbench of v0.1.0-preview.5 or earlier opened to every program on its machine. It now opens by the link that
`brambled ctl <box> workbench address` prints, once in each browser.

## From v0.1.0-preview.3 and earlier

v0.1.0-preview.4 changed how boxes agree on who is a member (membership version 3, decision 0081).
Boxes since then and boxes of an earlier release do not link to each other. Your boxes keep
their keys and what they hold: the map's values, the objects, the apps, a secret and a lease.

### Boxes entered with an owner key

The README's first five minutes made such a mesh (`brambled ctl <dir> enter owner.key`).

1. Stop each box and update `brambled` and its `components/`, as the installer does.
2. Start the boxes as before. Each says it waits:

   ```
   host crossing awaiting: this box was a member of mesh <old> in membership version 2
   (<n> members) and waits for its owner to cross it to mesh <new>; at this box or another of
   the mesh, type: brambled ctl <box dir> cross <owner key file> ...
   ```

   While it waits it serves no other box. Its disk is as it was.
3. At one box, with the key file you entered them with:

   ```
   brambled ctl <box dir> cross owner.key
   ```

   The other boxes follow by themselves, within seconds, and each says
   `host crossed: this box is a member of mesh <new>, crossed from mesh <old> ...`.
   A box that is off when you type it crosses when it next starts.

`--leave-out <node id>` (given once per box) leaves a box out: one lost or stolen. A box left
out says so when it next starts, and stays out until you enter it again
(`brambled ctl <dir> enter owner.key`).

A key file that is not the mesh's owner key is refused; the tool says which mesh each side names.

### Boxes founded by `claim`

A mesh a box claimed has no owner key, so it does not cross by itself, and `claim` is gone.
Each box says so when it starts (`host crossing claimed: ...`). Make an owner key once and enter
each box with it:

```
brambled key new owner.key
brambled ctl <box dir> enter owner.key        # for each box
```

They become one new mesh and keep what they held. Keep the key file safe: whoever holds it owns
the mesh.

### What changes

- **The mesh id**, and so the mark the page shows: it is now a function of the owner key alone.
- **The app network's addresses**, which come from the mesh id. Apps start again on their new
  addresses by themselves.
- **The page and the boxes change together.** A tab of the page as it is and a box of such a release
  meet and do not link; the tab's "Expand this mesh" dialog says that a box or tab of this key
  runs an older release. Update every box.
- Who admitted whom is not kept: every box is now admitted by the owner. Invites not yet used are
  gone.

### Removing a box is for good

`brambled ctl <dir> remove <node id> owner.key` takes a box's key back, and
`brambled ctl <dir> leave --for-good` takes back a box's own. Nothing undoes it: that key can never
be a member again. To use that machine again, start it with a new directory and enter it. A removed
box is refused every read and write and has no links, but nothing is erased: its copies, map,
secrets and leases stay on its disk. If that matters, erase its directory. Keep the
owner key, or at least one other member, so that you can always admit a box again.

### The boxes' LAN moved

A box's LAN inside `brambled` was `10.0.0.0/24`, which many homes use too: a peer on such a home's
network was taken for a box inside and never reached. It is now `203.0.113.0/24`, its router's way
to its uplink `192.0.2.252/30`, ranges for documentation that no machine has (decision 0089).

- Update every box of one machine together: a box of such a release (at `10.0.0.<N>`) and one
  of a later one (at `203.0.113.<N>`) do not reach each other on that LAN until both are later ones.
  They find each other again by themselves: the hello and the LAN's mDNS say the new addresses.
- `--dial 10.0.0.<M>:7000` is refused, naming the new form: type `--dial 203.0.113.<M>:7000`.
- A new box also draws its address in the mesh once (`system-address` in its directory), so the
  first box of every home may be `--box 1`; a box made before keeps the one it had.
