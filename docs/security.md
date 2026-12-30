# Security

[Bramble](../README.md) · [Run a mesh](running-bramble.md) · [How it works](how-it-works.md)

Bramble is for machines and networks that you trust. This page says who can do what.

## Keys

| Key | Where it is | What it does |
|---|---|---|
| **The owner's key** | A file, or the memory of the tab that made it, or your passkey | Admits and removes boxes, writes to the store, deploys apps. Whoever holds it owns the mesh |
| **A box's key** | In the box's directory, readable by whoever can read that | Proves which box this is. Copy the directory and you copy the box |
| **An app's key** | Given to each replica by its box | Writes to the app's own bucket, and in the bucket `apps` to names that begin with the app's name and `.` or `-` |

Losing the owner's key, or showing it to somebody, means a new mesh. A passkey belongs to the page's origin, `backkem.github.io`, which every project page of that
account shares, and any of them can ask for the same secret.

## Who can do what

| Who | Reads | Writes |
|---|---|---|
| Anyone who reaches a box's store over HTTP | every bucket | nothing |
| Anyone who reaches an app | what the app shows | what the app lets them: the noticeboard is open |
| An app | every bucket | its own bucket |
| A box of the mesh | everything | everything |
| Whoever has a box's console or its `ctl` token | everything | everything |
| Whoever is on the path between two boxes | what passes | what passes: each end proves who it is when a link opens, and the traffic after that is neither encrypted nor signed |

- **Between machines**, boxes that meet with `--meet` link over WebRTC, whose channel is encrypted. The relay sees that they meet, and not what they say.
- **On one machine**, boxes find each other over the loopback address, and any other program there that sends to them becomes a peer.
- **Apps at `<name>.localhost`** are open to every account on that computer, and to any app on that phone: use `--localhost` on a machine that is yours alone. The workbench is open to its owner alone.
- **On a LAN**, a box says its id and its mesh's id to whoever listens.

## When a box goes

- A write is on one box when it is answered, and on two when it is **safe**.
- A box that is cut off hears of its own removal when it next reaches a member.
- A box is `down` only when the others stop hearing it. A member, or somebody on the path, can make one look doubtful, and no copy moves for that.
- A request in flight to a box that loses power is lost. The next one is answered.
- A closed tab takes with it what it alone held. Its mark says **replicated** when there is nothing of that kind.

