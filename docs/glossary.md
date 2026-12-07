# Glossary

The words used in code, docs and messages. One word per thing; if a new thing needs a name, add it here first.

Register: plain technical names. The one garden word is **seed**.

## Membership

| Word | In code | Meaning |
|---|---|---|
| **Node** | | One running instance of the Bramble software, with one key. As a host runs it (the owner, 2026-12-07; decision 0067): a minimal host, its host components (the fabric adapter, discovery, the meeting device when it meets) and the box's own network (its switch, router, segments and replicas), all devices of one flat fabric on the host's one engine; `brambled` is one. No component instantiates WebAssembly: what a node holds is linked into a composition or started through the fabric's hooks. |
| **Node id** | `NodeId` | The node's Ed25519 public key, 32 bytes. |
| **Secret key** | `SecretKey` | The node's Ed25519 private key. Never called a "seed". |
| **Mesh** | | The nodes that share one seed grant. |
| **Mesh id** | `MeshId` | The id of the mesh's seed grant. |
| **Grant** | `Grant` | A signed statement about membership. Immutable; identified by its hash. |
| **Seed** | `GrantKind::Seed` | The grant that founds a mesh. It has no parents. `claim` creates it. |
| **Add** | `GrantKind::Add` | A grant that admits a node. It carries the invite that was presented. |
| **Remove** | `GrantKind::Remove` | A grant that removes a node. |
| **Grant id** | `GrantId` | SHA-256 over a grant, 32 bytes. |
| **Parents** | | The heads the issuer held when it signed a grant. They put grants in causal order. |
| **Heads** | | The grants in a set that no other grant in the set names as a parent. |
| **Grant set** | `GrantSet` | The grants a node holds for one mesh, always closed under parents. Merging two is a set union. |
| **Members** | `Members` | Who is in, derived from a grant set by one pure function. |
| **Invite** | `Invite` | A one-time token signed by a member. A new node presents it to any member. |
| **Issuer** | `Issuer` | Who signed a grant or an invite: a node, or for a rooted seed and an owner add, the owner key (decision 0059). |
| **Subject** | | The node a grant is about. |
| **Nonce** | | Bytes the caller supplies in a seed, so that every mesh id is unique. |
| **Token** | `Invite::token` | What makes an invite one-time. Identified by the invite's issuer and its 16-byte token id. |
| **Owner** | | The person a mesh belongs to. Not a node: the owner acts through a box's console, or from a device of their own with the owner key (decision 0052). |
| **Causal past** | | A grant's ancestors: its parents, their parents, and so on back to the seed. |
| **Conflict** | `Conflict` | One token used to admit two or more different nodes, by `Add`s that did not see each other. Only reported: every node it admitted stays, and the owner decides. |
| **Grant set digest** | `Digest` | SHA-256 over a grant set's ids in ascending order, for comparing two sets cheaply. |
| **Owner key** | `OwnerKey`, `OwnerSecret` | The Ed25519 key pair of a mesh's owner, a person: its secret half held by the owner's devices and tools (in a tab, from its key source: random by default, imported, or from a passkey), never given to a box, and never a member. It roots a mesh and admits boxes (decision 0059) and signs the owner's requests (decision 0052). |
| **Rooted seed** | `GrantKind::Root` | A seed signed by an owner key that names no node: the owner key and a nonce, so every place holding the key makes the same one, and so the same mesh id. It admits nobody (decision 0059). |
| **Rooted mesh**, **claimed mesh** | | A mesh whose seed is a rooted seed; and one whose seed a node signed with `claim`, its issuer the first member. Both remain (decision 0059). |
| **Owner add** | `GrantKind::OwnerAdd` | A grant signed by a rooted mesh's owner key that admits one node, its subject, with no invite. Admissible whatever its parents, since the seed that names the owner key is in every grant's causal past (decision 0059). |
| **Admission** | `BRAMBLE-ADMISSION:`, `enter` | A rooted seed and an owner add naming one node, as a grant set's bytes (341), carried as `BRAMBLE-ADMISSION:` and base32. A node given it with `enter` is a member at once, with no member reachable. It names its node, so it is not a secret (decision 0059). |
| **Owner secret text** | `bramble_owner::encode`, `BRAMBLE-OWNER-SECRET:` | An owner secret as a person carries it: one line, `BRAMBLE-OWNER-SECRET:` and base32 of a version, the 32 bytes and a 4-byte check, 81 characters. Whoever holds it owns the mesh. Copied or downloaded from the page, never shown whole; imported by a tab; given to `brambled ctl <dir> enter <file>`, which makes the box's admission off the box. Never typed to a box (decision 0064). |
| **Locked owner secret** | `BRAMBLE-OWNER-SECRET-LOCKED:` | An owner secret text sealed by a passphrase (PBKDF2-HMAC-SHA256 and AES-256-GCM), for a file kept outside a password manager. Specified, not built (decision 0064). |
| **Key source** | `bramble.key-source` | Where a tab's owner secret came from: random (made when the tab opened, the default), imported (an owner secret text), or a passkey (its PRF output under `bramble/v1/owner`). Everything after the secret is the same for all three (decision 0064). |
| **Signaller root** | `bramble_owner::signaller_root` | The 32 bytes derived from an owner secret from which the signaller's convention derives every room of the tabs (its `PasskeyRoot.fromBytes`): the signaller never holds the owner secret (decision 0064). Not the **passkey root** of decision 0061, which it replaces. |
| **Signaller root text** | `BRAMBLE-SIGNALLER-ROOT:` | The signaller root as one line of text with a version and a check, written by the owner's tool into a box's directory (`<dir>/meeting/signaller-root`, the meeting device's own disk) so that the box's meeting device meets the tabs and boxes of its key; never the owner secret, never typed to a node (decision 0067). |
| **Mesh mark** | `bramble_owner::mesh_mark` | The first 8 hex digits of a mesh id, shown by the page and the start of a box's `reply command=enter mesh=…`: the same wherever one key is held (decision 0064). |
| **Expand** (a mesh) | the page's "Expand mesh" | To give another tab, device or box the mesh's owner secret, so that it is in the mesh by construction, with no member inviting it (decision 0064). |
| **Generation** | `generations` (the simulator) | A place of boxes that comes, takes over the mesh's state, and is gone for good, its boxes still members, `down`: the owner's test that the mesh outlives the places that founded it, one tab after another (decision 0059, "Generations"). A **handover** is how long a place stays after the next one's contact. |

A grant is **admissible** if it is well-formed, correctly signed, and its issuer was a member in the grant's own causal past. Admissibility depends only on a grant's ancestors, so it never changes. A grant is **effective** if it still counts after the whole set is resolved; that can change as the set grows.

## Protocol

| Word | Meaning |
|---|---|
| **Input** / **Output** | What goes into a sans-IO state machine, and what comes out. |
| **Command** | An input from the owner: `claim`, `invite`, `join`, `enter` (an admission, decision 0059), `contact` (another place's box, at run time, 0059), `id` (the node's id and mesh, for the owner's tool, 0064), `remove`. Never an owner secret: a line holding one is refused and not repeated (0064). |
| **Event** | An output meant for people and tests: `member-added`, `peer-down`, and so on. |
| **Peer** | A node this node has a link to right now. |
| **Link** | An authenticated, ordered, reliable connection between two nodes. |
| **Health** | What a node believes about another's reachability: `up`, `suspect`, `down`. Health never changes membership. |
| **Unclaimed** | A node with a key and no grant set. |
| **Machine** | The sans-IO state machine of one node, `bramble_gossip::Node`: grant sync, health and joining. |
| **Reply** | The one output that answers a command, such as the invite. |
| **Hello** | The first message on a link, each way: the mesh the sender is in or is joining, and its digest. |
| **Of this mesh** | Said of a peer whose last hello named this node's mesh, member or not. Grants are synced with such peers. |
| **Beat** | A member's (incarnation, counter) pair. Beats are ordered; a beat **rises** when its member raises it, and a node holds the moment it rose, as best it knows. |
| **Incarnation** | The part of a beat raised at every boot and persisted, so a restarted node is never taken for its past. |
| **Leaving** | `leave` (`Command::Leave`): a member's word, signed by its node key, that it is about to stop (a box shutting down, a page hidden): every member that hears it passes it on once and sees the member `down` at once, and new links hear it while the member is `down` since. The member is then **quiet** for the `down` interval: no heartbeat (decision 0063). |
| **Signed incarnation** | A member's signature, by its node key, over the mesh, its node id and its incarnation (gossip kind 9): sent before its first heartbeat of that incarnation, relayed once, handed to new links. No beat of a later incarnation is taken, so others can relay a member's incarnation, never mint one (decision 0065). |
| **Rise** | A later beat of a member taken by a node, noted on that node's own clock: a member is `down` at a node only the `down` interval after its last rise there (or by its word of leaving), whatever others say of its beats' age (decision 0065). |
| **Counter** | The part of a beat raised every heartbeat interval, and reset at boot. |
| **Heartbeat** | The message a member sends its member peers every interval: its digest and a vector of beats, each with its age. |
| **Age** (of a beat) | How long ago, on the sender's clock, a beat in a heartbeat rose: zero for the sender's own. A receiver takes the beat as risen that long ago. |
| **Candidate** | The grants of the invite's mesh that a joining node gathers before it is a member. |
| **Proven** | Said of a peer whose node id is a member of the joining node's candidate. Only proven peers are shown the invite. |
| **Refusal** | Why a member did not admit a joining node: token used, inviter unknown, wrong mesh, not a member, other. |
| **Stored state** | The one blob a node persists and boots from: key, incarnation, and the grant set or a pending invite. |

## Shared state

| Word | In code | Meaning |
|---|---|---|
| **Shared map** | | The small replicated map the members share: node facts, desired state, the store's index. |
| **Replica** | `Replica` | One node's copy of the shared map, with its links and repair: a sans-IO state machine. |
| **Entry** | `Entry` | A key of the map as a node holds it: a value or a tombstone, and a version. |
| **Tombstone** | | An entry whose value is gone: the key was deleted. It wins and spreads like any version, and is kept. |
| **Version** | `Version` | A counter and the node that wrote it. The greater version wins; on equal counters, the greater writer id. The counter is a hybrid logical clock. Not a beat's counter. |
| **Logical clock** | | The greatest version counter a replica has taken in or written. A local write takes more: see *hybrid logical clock*. |
| **Hybrid logical clock** | `Wall` | How a writer picks a version's counter (decision 0033): the least counter greater than its logical clock and at least its wall reading in ms times 2^16. The top 48 bits count milliseconds, the low 16 writes within one. Of two writes to one key on boxes whose clocks agree, the later by the wall clock wins. |
| **Wall reading** | `Wall` | The writer's wall clock, in ms since the Unix epoch, passed with each write to the shared map. Zero, or 2^47 and more, is no reading. |
| **Owned key** | `owned_key` | A key that starts with `0x00` and a node id. Only that node may write it. |
| **Shared key** | | Any other valid key. Any member may write it. |
| **Node facts** | | What a box says about itself, under its owned keys: capacity, labels, whether to count on it. |
| **Map digest** | `MapDigest` | The XOR of the entry hashes of a map's entries. Equal digests, equal maps. |
| **Keyed store** | | The **state store** (see "Node"), as the replica sees it: records by key, written entry by entry and read back at boot. |
| **Push** | | The message that carries a local write to every member peer at once. |
| **Root** | | The message that tells a peer a replica's map digest and count. |
| **Branch** | | The key hashes that start with given nibbles: a part of the tree that repair walks. |
| **Session** | | One repair run of a replica against one peer: asks about branches until nothing differs. One at a time. |
| **Ask** / **Answer** | | A session's question (what the asker holds in some branches) and its one reply (which children differ, which entries the asker lacks). |

## Node

| Word | In code | Meaning |
|---|---|---|
| **Box** | | One machine that runs a node. In the simulator, one device: wasmnet's netstack composed with the node component, with a disk. |
| **Box wiring** | `bramble_box::wiring`, `crates/bramble-box` | What a box is made of, said once for every host that makes one (decision 0057): its node device and that device's config, its app and system segments, the node's two cables, and the names of the router and front the node makes, from the box's index and its host number on its LAN. |
| **Site** | | Boxes that share a LAN: a home, a cabin. Boxes at different sites reach each other across the internet. The playground says "place". |
| **Native host** | `crates/brambled`, `spikes/host` | The process that runs a box on a real machine: it embeds wasmnet's fabric, paces it by the wall clock and hands the components what only a host has (decision 0051). `brambled` is the first (decision 0053); its owner's console is stdin and `brambled ctl`. Not the node's **host loop**. |
| **Edge** | `spikes/host/src/edge.rs` | Where a box's fabric meets the real network (decision 0051). Three kinds: a **frame tunnel** (the box's frames in datagrams to other native hosts, which needs no privilege), a **gateway** onto the host's sockets, and a **bridge** onto the LAN at frame level. |
| **Advert** | `lan::Advert`, `bramble_mdns::Advert` | What a box says of itself on its LAN with discovery on: its node id, its links' port, and its mesh id or that it is unclaimed (decision 0054). |
| **Heard** | `lan::Heard`, `lan-found` | Said of a box whose advert this box received on its LAN and that has not run out or said goodbye (decision 0054). A box heard is shown to the owner; it is dialed only while joining its mesh, or as a member missing a link to it. |
| **Discovery provider** | `bramble:node/discovery`, `components/bramble-mdns` | The component composed into a box that serves the node's discovery interface: says the box's advert and reports the boxes heard. The first speaks DNS-SD over Multicast DNS (`_bramble._tcp.local`); a host may compose another (decision 0054). |
| **Hello** (of a native host) | `crates/brambled` | A datagram a native host sends from its frame tunnel's socket to a multicast group on its LAN, saying only that a frame tunnel listens there; a host that hears one takes the sender as a peer (decision 0054). Not mDNS, and not the node's. |
| **Forward** | proposed: `brambled --forward <loopback address>=<target>` | A loopback port on a native host whose connections the box's gateway opens again inside the fabric to one address there (its layer 7 router, its store interface), the host moving the bytes and reading none (decision 0055, a draft; not built). |
| **Release archive** | `crates/brambled/release/pack.sh` | One platform's `brambled` as the public repository's GitHub Releases ship it: `brambled-<tag>-<target>.tar.gz` (`.zip` on Windows) holding the binary, its components directory beside it with the components manifest, a README and the licences, and a `.sha256` beside the archive (decision 0066). |
| **Components manifest** | `components/SHA256SUMS` | The SHA-256 of each component a release's box reads, in `sha256sum`'s form, beside them. Its own hash is compiled into the release's `brambled`, which refuses to start on components that differ (decision 0066). |
| **Carrier** | `spikes/webrtc/carrier` | What moves a box's frames between two fabrics on different machines, one frame per message, unordered and unreliable as a cable is; replaceable without the fabric or the node noticing. 0051's UDP frame tunnel is one; a WebRTC data channel is the first that crosses into a page or between sites (decision 0056, spike). wasmnet's own word (`wasmnet:wan`) is the same idea for its lockstep runs. |
| **Data channel** | `webrtc_link::Link`, `RTCDataChannel` | WebRTC's message channel between two peers (ICE, then DTLS, then SCTP), here `frames`: unordered, never retransmitted, one frame per message (decision 0056). |
| **Meeting point** | `webrtc_link::meet::Meeting` | Where two peers without a link exchange an offer and an answer: a room of exactly two that forwards opaque envelopes and keeps none, so a peer resends until answered (decision 0056). The signaller; it carries no traffic. |
| **Ground** (of a tab) | `web/src/ground.ts`, `Ground` | What makes a linked tab's boxes other boxes than another tab's: its seed (the boxes' keys), its home routers' outside addresses and MACs, its boxes' system addresses and its places' site labels, drawn when the tab starts or derived from a given seed (decision 0058). A linked tab is one place (decision 0062): its boxes behind one home router, with one site label. A page that is not linked has none: it is the world of `world.ts`, two places. |
| **Ground** (of a box) | `bramble_box::Ground`, `<dir>/ground` | What makes a box that meets (`brambled --meet`) another place than any other of its key's: its home router's outer address in `198.18.0.0/15` and its MAC, drawn once from the machine's random bytes and kept in the box's directory as a canonical text, so that its contact and its neighbours' caches stay right across a restart (decision 0067, section 11.9). |
| **Host tab**, **joining tab** | `?tabs=host`, `?tabs=join` | The two roles of two linked tabs (decision 0058): the host answers the meeting and its mesh is the one joined; the joining tab offers, and its boxes join the host's mesh with invites the link carries. Not a **host** (the software that runs a box). |
| **Signaller** | `@siggy/client`, `web/src/signaller.ts`; `meet=signaller` | The owner's signaller, siggy: a relay on the Internet that forwards envelopes sealed end to end between the two peers of a room, keeps none, and is left once their connection is up (decision 0060). Its relay is "the signaller's relay", not a **relay** (a member that forwards between pair tunnels). |
| **Invitation** | `?tabs=join&meet=signaller#…` | The link a host tab shows to meet through the signaller: the page's address with the joining peer's credentials for the room in its fragment, which never reaches a server. Opening it is the whole of joining (decision 0060). |
| **Doorbell** | the signaller's Listen and Ring | The signaller's wake-up with no payload: a waiting tab holds one subscription on the relay and is rung by a tab that arrives, which brings both to the relay within a second (decision 0060). |
| **Login** (of a tab), **passkey root** | `web/src/passkey.ts`; siggy's `PasskeyRoot` | A tab's passkey as its key source: a passkey with WebAuthn's PRF extension, for the host name the page is served under, evaluated with Bramble's own input `bramble/v1/owner`; its output gives the tab's owner secret, and from it the **signaller root** (decision 0064). The secret is kept in the tab's memory only; storage keeps only that the passkey was chosen, so a reload offers "Log in" again (one tap). The **passkey root** was decision 0061's first design, the PRF output under the signaller's input `siggy/v1/root` used as the root of the rooms itself; the signaller root replaces it. |
| **Door**, **keeper** | `web/src/door.ts`; the room `bramble-tabs/home/door` | The one room every tab of a key derives alike (from its signaller root, decision 0064). The keeper is the tab that waits there as the room's responder; a tab that expands calls in as its initiator, and keeps the door itself if nobody answers. When the keeper closes, the first tab of the roster still there keeps it (decision 0061). |
| **Replication indicator** | `#replication`, `replication` in the door's state; `held` lines between tabs | A linked tab's small mark (decision 0062): `replicated` when every object its boxes hold has a copy at another place that is up (another open tab), the store's rule of two copies at two places met; `replication starved: N objects only in this tab` otherwise, with why (no other tab open, a closed tab's share not yet moved, copies on their way); nothing when the tab holds nothing. A tab is safe to close when it says `replicated`. |
| **Roster** | `DoorState.roster` | The keeper's list of the tabs in, itself first, then each in the order it came in; sent over every link. It says which pair rooms a tab meets in, and who keeps the door next (decision 0061). |
| **Pair room** | `bramble-tabs/pair/<a>/<b>` | The room two tabs of one passkey derive from their two names (8 hex digits each, drawn at the login), the first in byte order its initiator: every two tabs meet there once the roster names them, so each two are linked directly (decision 0061, siggy's passkey-keys §4). |
| **Owner channel**, **owner line** | the data channel `owner` (negotiated, id 1); `bramble-door` | The ordered, reliable channel beside `frames` on every link between two places of one key, and the lines it carries, one JSON object a message in one canonical form: a place's name, the roster, an ask for the keeper's contact, the keeper's contact, the objects a place holds. Version 1 is channel id 1 (decisions 0061 and 0067). |
| **Fingerprint** (of a passkey) | siggy's `PasskeyRoot.fingerprint` | Four groups of four hex digits shown by a logged-in tab, the same in every tab of one passkey: two tabs that show the same fingerprint derived the same root (decision 0061). |
| **Playground** | `docs/target/`, `web/` | The public page on which a visitor runs a small mesh in a browser tab. Its mock-up is the target (decision 0022); `web/` is the page wired to a run (decision 0027). |
| **Page** (as a simulation) | `web/` | The page is wasmnet's simulated fabric with n nodes on it (the owner, 2026-12-07; decision 0067): it stands in for the nodes' minimal hosts and for the wires between them, and for nothing else. A tab hosts no component of its own; what a node's device needs from a real host (the node's layer 7 way out, the meeting's peer connections, a real wall clock) the page's binding serves to that device. |
| **Meeting device** | `m<i>`, `bramble-meeting` | The device a node that meets starts through the fabric's hooks (decision 0067): the door, the owner lines, the signaller's session and doorbell, and every link of the place, whose frames enter and leave at its port 1. It reaches the relay by layer 7 out, through its node; its peer connections are linked into its image in `brambled`, served by the page's binding in a tab. |
| **Way out** | `h<i>`, `m<i>` | A place's home router and meeting device, started by the node that meets: the place's one way onto the key's shared Internet (decision 0067). The place's other nodes reach other places through it; pulling the meeting node's plug cuts the place off until it is back. |
| **Uplink** (of a router) | `router-uplink`, `port<N>.uplink` | The port of the meeting node's box router whose far side is the host's sockets (decision 0067, wasmnet ask 65): it translates flows from inside onto host TCP and UDP sockets and answers DNS and STUN on the router's address; the one device given the host's sockets: **layer 4 out**. A tab has none (a browser gives no TCP or UDP) and says so. The real network is a place's second outside; the key's shared Internet, through the meeting device's links, is the first. |
| **Layer 7 out** | `wasi:http/client`, `bramble:http/websocket` | A box's way out for HTTP and WebSocket, first class beside layer 4 (the owner, 2026-12-07; decision 0067, section 13): a component imports `wasi:http` and no socket; its image's adapter (`bramble-http-out`) sends each request to its node's layer 7 router as a forward-proxy request, and the node applies its rules and forwards it to the box's **HTTP edge device** (`x<i>`, started through the hooks only on a box with a way out), which makes the real request: by `bramble-http-client` (TLS ends there) in `brambled`, by the browser's `fetch` and `WebSocket` in a tab. |
| **HTTP out adapter** | `bramble-http-out`, config `app.bramble-http-out.proxy` | The component a requesting device's image links so that it can import `wasi:http/client`, `wasi:http/types` and `bramble:http/websocket` and no socket (decision 0067, sections 13.2 and 11.4): it implements those over the netstack's TCP, each request on a connection of its own to one forward proxy (its node's layer 7 router) in absolute form, each WebSocket an absolute-form upgrade and then RFC 6455's frames; bodies whole, within the node's bounds; no TLS, no name lookup. |
| **Meeting probe** | `bramble-meeting-probe`, `px` | The stand-ins of the meeting device's scenarios (decision 0067, sections 11.4 and 11.5): a device that stands for the world beyond a box's HTTP edge device, answering absolute-form requests by fixed rules with a forged `bramble-refused`, and journalling every request line; and peers that connect nothing, plugged into the trial's meeting image where a host would serve peer connections. Not part of any box. |
| **Stand-in relay** | `bramble-meeting-relay`, `relay` | The scenarios' signaller for places that meet (decision 0067, section 11.6): the signaller's own relay core behind HTTP/1.1 and WebSocket on a stand-in for the real network, reached by the boxes' HTTP edge devices. Not part of any box. (Its **pipes**, WebSockets through it that stood in for peer connections, went with section 11.8.) |
| **Peers** (of a box) | `bramble-peers`, `node-bramble-meeting-box.wasm`, config `app.bramble-peers.stun` | The meeting device's peer connections on a box (decision 0067, sections 12.3 and 11.8): str0m over the netstack's UDP, linked into the meeting image a box runs; its candidates each address its STUN servers reflect, all asked at once (on `brambled` the box router's uplink, which answers Binding requests itself, and the **STUN server** `--stun` names, decision 0067, section 11.10) and the socket's own when ICE can take one (not the link-local address of the system segment). A tab's are the browser's own, served by the page's binding. |
| **STUN server** (of a box) | `brambled --stun <host>:<port>`, `bramble_box::Stun`, `Uplink::stun` | A server of the Internet a box's peers ask, through the uplink, which address the home's router gives their socket: the address a box or a tab at another home reaches (decision 0067, section 11.10). Asked besides the uplink's own answer, which names the machine's address on its network. Its address and port alone are added to the grant; a name is looked up through the uplink. |
| **Device declaration** | `bramble-fabric`'s `device.<role>` | How an embedder says once what a box's own devices are, for the node to start by role (`start-device`; decision 0067): `<device> <catalog name> <key>=<value> ...`, values `%`-escaped, with `@<port>=<device>[:<port>]` for cables beyond port 0's to the system segment and `@disk=<name>` for disks of the device's own. `bramble-box` writes them: `edge`, and for a box that meets (`Meet`, config `meet=on`) `meeting` and `home`. |
| **HTTP edge device** | `x<i>`, `bramble-http-edge`, fabric `device.edge` | The device through which a box's requests out leave it, on its system segment at `169.254.1.3:3128` behind the node's layer 7 router, started by the node through the fabric (`start-device edge`) only on a box with a way out (decision 0067, section 13.4): a forward proxy the same on every host, whose two imports `bramble-http-client` serves in `brambled` and the page's `fetch` and `WebSocket` serve in a tab; in the scenarios `bramble-http-out` carries them to a stand-in (`node-bramble-http-edge-trial.wasm`). TLS ends there. It holds no rules of its own. |
| **Out side** (of the layer 7 router) | `bramble-node`'s `forward`, config `http-out`, port 3128 | The node's forward proxy for the box's own devices (decision 0067, sections 13.4 and 13.5): it listens on the node's address on its system segment only, takes one absolute-form request or WebSocket per connection, holds it to the allow-list (device, scheme, host and port, path prefix; empty but for the meeting device's one rule), answers a refusal `403` with `bramble-refused`, strips that field from every answer from outside, and sends what it allows to the HTTP edge device, or answers `502` on a box with none. It also serves the meeting device's two endpoints, the node's contact and `contact <text>`. |
| **System segment range** | `169.254.1.0/24`, `bramble_box::SEGMENT_RANGE` | The IPv4 link-local range of a box's system segment (decision 0067): the node at `.1`, the meeting device at `.2`, the HTTP edge device at `.3`; on a box with an uplink the router at `.254`, as a `/32`, routing only the meeting device and the edge device, and those only to and from the uplink (its LAN and app ports forward IPv6 alone). No other router forwards it, and the node's own address is never routed, so only the box's own devices reach what listens there. |
| **Way out** (of a box) | `brambled --way-out`, `bramble_box::Uplink` | A box's reach beyond its fabric on a real host, at both levels (decision 0067): its router is `router-uplink`, granted the host's sockets (layer 4), and its HTTP edge device runs `bramble-http-client` over them (layer 7). Off by default; a box without one answers every allowed request `502`. |
| **Host loopback** (inside address of) | `bramble_box::HOST_LOOPBACK`, `198.51.100.1`, wasmnet's `uplink.host-loopback` | The address a box's devices use for the machine's own loopback when the grant names `loopback`: the uplink sends its flows to `127.0.0.1`, port for port. From a documentation range, outside the key's shared Internet, so the router's default route (the uplink's) takes it and no place's outer address is it (decision 0067, section 11.9; it was `198.18.0.1`, inside that Internet, before). |
| **Own device** (of a box) | `brambled`'s `OwnDevices`, `host failed` | A device the node makes through the fabric for the box itself: its router, and its HTTP edge device, meeting device and home router when it has them; not a replica. When the fabric cannot make or program one, `brambled` says `host failed device=<d> ...` and stops (decision 0067, section 11.9). |
| **Grant** (of the host's sockets) | `HostSockets`, `brambled`'s `way_out` | What the host lets the box's router reach, deny by default: the destinations `--way-out` names (`any` public address, the machine's own `loopback`, a prefix, or `none`) and the host's name lookup; given to the router alone, by its name. A flow leaves only when both the grant and the uplink's egress rules (the node's, `bramble_box::UPLINK_RULES`) let it, and a datagram comes in only from an address the grant allows. For a box that meets (`--meet`: `any` unless `--way-out` says more), its peers' UDP reaches public addresses; its LAN only when its prefix is named (`any,192.168.1.0/24`), the loopback only by `loopback` (decision 0067, section 11.10). |
| **HTTP client** | `bramble-http-client` | The component that makes a box's real requests in `brambled` (decision 0067, sections 10.3 and 13.4): plugged into the HTTP edge device's image (`node-bramble-http-edge-client.wasm`), it reaches the server itself over the netstack's TCP through the uplink, names through the uplink's DNS, TLS by rustls with RustCrypto's provider and Mozilla's roots (and `app.bramble-http-client.roots`, `brambled --roots`). |
| **Fetch adapter** | `bramble-http-fetch`, `bramble:http-fetch/fetch` | The component a tab's HTTP edge device plugs in for `wasi:http/client` (decision 0067, section 13.4; `node-bramble-http-edge-page.wasm`): `bramble-http-exports`' `wasi:http` types and client, each request handed whole to its import `fetch`, which the page serves with the Worker's `fetch`, its answer whole within the node's bounds; and `bramble:http/websocket`, each WebSocket handed to its import `socket` a message at a time (sockets by number), which the page serves with the Worker's `WebSocket`. It opens no connection, and no type of `wasi:http` crosses into JavaScript. |
| **Held text** | the key `held` of the meeting's disk, `meeting-held` | What a place's boxes hold, as its host writes it on its meeting device's disk (`bramble-held/1` and the door's `held` line; decision 0067, section 11.11, a stopgap): the meeting tells its linked places, and journals what each said (`meeting-held`), from which a tab weighs its replication mark (decision 0062). A place that writes none counts as holding nothing. A `brambled` box, a place of one box, writes none: its meeting device is given `app.bramble-meeting.held=node` and reads the same from its node's out side, `GET /held` (decision 0067, section 11.12, the same stopgap). |
| **Loopback alias** | `bramble_box::HOST_LOOPBACK`, `app.bramble-peers.loopback`, `Link::loopback_at` | The inside address (`198.51.100.1`) at which a box reaches its machine's loopback when its host grants it (decision 0067, section 11.9). Its peers offer a candidate at the alias as `127.0.0.1`, where a browser or another box on the machine sends, and take a candidate heard at `127.0.0.1` as the alias (section 11.12). |
| **HTTP exports** | `bramble-http-exports` | The one implementation of `wasi:http/client` and `bramble:http/websocket` as a component exports them, over connections the component opens (`Way`) with TLS behind bytes in and out (`Seal`): `bramble-http-out` (to the node, absolute form) and `bramble-http-client` (to the server, origin form) are each a `Way` over it. |
| **Way-out probe** | `bramble-way-out-probe`, `p<i>`, `brambled`'s `host probe` | A device that tries a box's way out from the meeting device's address and journals what came back: requests and a WebSocket through the node, UDP and STUN through the uplink. For `brambled`'s checks; not in a release. |
| **HTTP wire** | `bramble-http-wire` | The one codec of a box's layer 7 way out (decision 0067): HTTP/1.1 requests and answers and RFC 6455 frames as a forward proxy and its clients speak them, both halves, sans-IO and `no_std`; the requesting device's adapter, the node's out side and the HTTP edge device all read and write with it. |
| **`bramble:http/websocket`** | `wit/http/websocket.wit` | Our WebSocket client interface, for a component that needs a long connection over HTTP and no socket (WASI has none): open with a URL, headers and subprotocols; send and receive whole messages; close with a code; a refused upgrade's status (decision 0067, section 13.2). |
| **Shelf** | `web/src/shelf.ts` | The playground's drawing of the boxes: computers on a shelf, their cables to a switch, their plugs in a power strip, a card under each with its status, the notes it holds and whether it holds its place's way in. |
| **Story** | `Story`, `web/src/reader.ts` | The playground's plain-language lines above the shelf, each written from one line of the run, which it names (its cause). |
| **Pace** | `speed`, `web/src/run.ts` | How fast the playground's run moves against the wall clock: virtual seconds per wall second, in steps of 50 ms of virtual time. Four by default (the owner's decision 8). |
| **Packet tail** | `web/src/frames.ts` | The playground's last frames on the cables it draws, read from the captures the simulator records and decoded as far as is honest (decision 0029). |
| **Journey** | `Trip`, `web/src/frames.ts` | A visitor's request's frames, cable by cable, from the request to its answer: the way in, the box it relayed to, each replica that box tried, the store reads; an unanswered attempt (a replica that never answered, a SYN sent again while no box held the way in) marked. "Watch it on the shelf" lights the cables it crossed. |
| **Drawn cable** | `cable`, `web/src/frames.ts` | A link the shelf draws, by the shelf's name for it: a visitor's (`visitor:<k>`), a box's (`box:<i>`: its own cable, its router's uplink and its front's cable, drawn as one), a place's home router's (`router:<s>`) and its uplink (`uplink:<s>`). |
| **Way in** | `way`, `web/src/reader.ts` | The playground's word for a place's front: the name and address at which a visitor there reaches the noticeboard, and the box that holds it (decision 0032). |
| **Machine room** | `Drawer`, `web/src/drawer.ts`; `Room`, `web/src/room.ts` | The playground's drawer docked to the bottom of the window, for a visitor who wants to see the machinery: the wiring as the run has it, each box's console, every frame with its bytes and a capture to save, the component files with their hashes and interfaces, and the story whole (decision 0038). |
| **Node console** | `Said`, `type` action | A box's own output and its own command line, in the machine room: the lines it printed and the lines typed to it, by the page playing the owner or by the visitor. Not a shell. A typed line is an action of the run, recorded with its step (decision 0038). |
| **Host loop** | `Host` | The node's framework: it feeds the machine and the other consumers their inputs and carries out their outputs in order. No I/O of its own; the component's glue does that. |
| **Consumer** | `Consumer` | A part of the node that speaks to other nodes over links, with a channel of its own and a prefix in the state store. Gossip, the shared map and the object store. |
| **Note** | `Note` | What one consumer tells the others through the host: the members, a health change, changed map entries, a write to the map and its answer. Delivered to every other consumer in channel order. |
| **Channel** | `Channel` | The byte in front of every frame on a link that says which consumer it is for. `0` is the link's own control channel. |
| **Frame** | | One message on a link: a channel byte and a payload, one karyon message of the `bramble` protocol. |
| **Link proof** | `SecretKey::sign_link_proof` | A node's signature over both ends' challenges and node ids, sent in the authenticated transport's exchange so the other end knows it holds the key of its node id. |
| **State store** | `StateStore`, `bramble:node/state` | The node's keyed store: records (values by key, both bytes), written in batches that are all or none and durable when the write returns, read back a page at a time. |
| **Node package** | `wit/node.wit`, `bramble:node@0.1.0` | Bramble's own WIT package: the interfaces the node imports beyond standard WASI (`state`, `objects`, `fabric`) and the worlds of the node, its adapters and its apps. Versioned as a whole; a change that breaks an interface or a world takes the next minor version while it is `0.x` (decision 0036). |
| **Record** | | One value under one key in the state store. Each consumer's records share its prefix (`gossip/`, `state/`). |
| **Queue** | `QUEUE_BYTES` | One channel's frames waiting on one link, at most 1 MiB. Each channel has its own, and they are served in turn. |
| **Window** | `WINDOW` | The frames of one link the host has handed the glue and karyon has not yet written (as the transport counts bytes): at most two. |
| **Ticket** | `Ticket` | Room for one received frame of a link, taken before the frame is taken from karyon and given back once the host has handled it: at most four per link. |
| **Channel reset** | `Control::Reset` | What a full queue does: the frame that did not fit is dropped, the consumer on both ends hears the link go down and come up again, and repairs what was lost. The link stays up. |
| **Byte text** | `text` | Keys and values of the shared map as text: printable bytes as they are, others as `%XX`, an owned key as `@<node id>/<name>`. One text per byte string. |
| **Facts record** | `bramble_facts::Facts` | A box's node facts as one record in the shared map, under its owned key `facts`: a version (2), its site label, the front field and its labels if it states them, room for more. |
| **Label** | `Facts::low_power`, `Facts::ephemeral`; config `low-power`, `ephemeral` | What a device may state of itself in its facts so that placement can take it into account, and nothing else (decision 0031): **low power** (it runs on a battery or is otherwise short of power: a phone) and **ephemeral** (it comes and goes, and may come back without what it held: a browser tab). A label makes no second kind of member. Replaces version 1's *intermittent* flag. |
| **In reserve** | `Facts::reserve` | Said of a member that states a label. Placement takes it after the members of its site that are not, and uses it where there is no other; the front's ranking puts it last; its `health` line says `away=yes` when it goes quiet (decision 0031). |
| **Away** | `health … away=yes` | Said of a member in reserve that health has `suspect` or `down`: it said it comes and goes, so this is normal, not a fault. |
| **Site label** | `bramble_facts::Site`, config `site` | The name a box states in its facts for the site it is at: a DNS label (`home`, `cabin`). Boxes that state the same label are at one site. Placement reads it to spread copies and replicas; it makes no other kind of member (decision 0026). |
| **Disk** | `wasmnet_disk::Disks`, `bramble_scenarios::disk` | A box's state store and object disk in the simulator: two of wasmnet's disks per box, `state` and `objects` (decision 0020), ordered maps under string keys that survive the box being stopped, started or crashing. A scenario can lose, corrupt or tear them with wasmnet's faults. Each has a **quota** in bytes. Since decision 0053 `bramble-disk` uses a disk as files only; on `brambled` a disk is a directory. |
| **State file** | `bramble_disk::format` | One of the files that hold a box's state, each written once under its own name and never changed (decision 0053): a **log** (one write), a **run** (writes merged), a **snapshot** (every entry, in parts, with its manifest). Each ends with its SHA-256. |
| **Linger** | `bramble_disk::store::Policy::linger` | How long, in writes (1,024), the state files a box's state opened from stay on its disk after the store is done with them, so that a copy taken while the box runs still finds them (decision 0053, "Found after publishing"). |
| **Set aside** | `bramble_disk::store` | What opening a box's state does with a file that is damaged or holds writes past the point it recovers to: copied to `lost-<name>`, then removed; kept for a person, never read again, said in the node's `disk-recovered` line (decision 0053). |
| **Disk adapter** | `bramble-disk` | The component composed in front of the node that serves `bramble:node/state` and `bramble:node/objects` over the box's two disks, writing byte keys as string keys (Latin-1: each byte as the code point of that number). |
| **Invite text** | `invite_text` | An invite as an owner carries it: `BRAMBLE-INVITE:` and the invite's bytes in base32. |

## Simulation

| Word | Meaning |
|---|---|
| **Seeded** | Driven by one random-number seed. Written "RNG seed" wherever it could be read as the seed grant. |
| **Scenario** | A topology, a script of operations, and assertions. |
| **Topology** | The nodes of a scenario and how they are wired. |
| **Lab** | The built components and the simulator host that runs them, loaded once per test binary. |
| **Run** | One execution of a scenario with one RNG seed, up to a virtual time. |
| **Journal** | The time-stamped record of a run: the simulator's events and each node's output lines. |
| **Capture** | The frames one link carried in a run, as a pcap-ng file. |
| **Replay** | Running a scenario twice with the same RNG seed and requiring identical journals and captures. |
| **Invariant** | A property checked during and after every run. |
| **Happening** | One timed entry in a run's schedule of the seeded simulator (`bramble-sim`): a delivery, a link change, a tick, a command, a fault. Ordered by (virtual time, sequence). |
| **Trace hash** | SHA-256 over everything that happened in a run, in order. Equal scenario and RNG seed give equal trace hashes (I6). |
| **Matrix** | The named scenarios of `bramble-sim`, run together over a range of RNG seeds. |
| **Asleep** | Said of a simulated node that is frozen: no inputs, links down, memory kept. It wakes to a later clock. |
| **Crash** | A simulated node loses its memory, and any write in progress; it restarts from its disk. On wasmnet a crash inside a write is the disk's `crash-at` fault (decision 0020). |
| **Quiet** | No link, power, grant or command change anywhere for a stated bound. Convergence and idle traffic are judged on quiet stretches. |
| **Settle** | The last stretch of a run, in which random faults stop: sleepers wake, crashed nodes restart, links heal. |
| **Mutation check** | Breaking the protocol on purpose, one change at a time, to show that some invariant catches each break. |
| **Measure** | A named stretch of a run over which the simulator counts state traffic: from a script's `Measure` until the members agree. |
| **Cross-level check** | One scenario script run in both simulators, `bramble-sim` (machines) and wasmnet (components over frames), which must end with the same members on every node. |

## Links (karyon)

| Word | In code | Meaning |
|---|---|---|
| **Runtime adapter** | `LocalRuntime` | karyon's `Runtime` on a component's one thread: a run queue and a timer table, drained by one future the component polls (its **driver**). |
| **Transport adapter** | `WasiTcp` | karyon's `Transport` over `wasi:sockets` TCP. |
| **Pump** | | The component task that copies one connection's bytes between its socket and the in-memory pipe karyon reads and writes. |
| **Probe** | `karyon-probe` | A spike component that exercises a library inside the simulator; not part of the node. |
| **Stand-in link** | | The node's links before decision 0021: karyon's framing over TCP, a handshake of the node's own with link proofs, no TLS. Replaced by karyon sessions. |
| **karyon session** | `karyon_p2p` `PeerSession` | karyon's one connection with a peer, from its handshake until it ends: one per peer, kept alive by karyon's ping. The node's link with a peer is the peer's current karyon session. Not a replica's repair **session**. |
| **Authenticated transport** | `karyon_wasi::auth::Authenticated` | A karyon `Transport` wrapped with the exchange by which each end proves the key of its node id (hellos and link proofs) before karyon reads a byte. |
| **Link certificate** | `karyon_wasi::auth::certificate` | The X.509 certificate in karyon's shape that the authenticated transport rebuilds for a peer from its node id and two signatures in its hello, and hands karyon, which then refuses a claim of another id. Proves nothing alone: anyone may copy it. |
| **Admission** | `links::Admission`, `Host::frame` | Who may speak on a link: karyon's access control holds a claimed id to the proven one; the host lets a non-member speak only gossip's channel (D8). |

## Store

| Word | In code | Meaning |
|---|---|---|
| **Object** | | Bytes stored whole, up to a cap, named by an object key and addressed by their hash. |
| **Object key** | | The name an owner puts an object under: 1 to 250 bytes. |
| **Object hash** | `ObjectHash` | SHA-256 over an object's bytes, with no prefix: its content address. |
| **Index** | | The part of the shared map under `store/`: for each object key, the hash, size and content type of the object that is current. |
| **Object disk** | `ObjectDisk`, `bramble:node/objects` | A box's store of whole objects by hash, kept by the host (in the simulator its `objects` disk). Survives a crash; gone with a wiped or destroyed box. |
| **Copies** | `Config::copies` | How many boxes should hold each object: 2 by default. |
| **Eligible** | | Said of a member that placement may choose: since decision 0031, every member. |
| **Reserve set** | `Input::Reserve` | The members in reserve, from their facts, as the store and the reconciler are given them. Placement ranks them after the others before the spread over sites (decision 0031). Replaced the avoid set, which left members out. |
| **Placement** | | Which boxes hold an object: the eligible members ranked by a rendezvous score of the object hash and the node id, the same on every node. |
| **Spread** | `place::walk` | Placement over sites (decision 0026): the ranking split into one queue per site label, taken in rounds, the next box of each site in turn, so the first copies or replicas go one to each site. Boxes that state no site are one site together. |
| **Chosen** | | The first `copies` boxes of an object's placement. |
| **Stand in** | `Config::stand_in` | Hold a copy for a chosen box that this node has seen `down` for the stand-in interval: the next box in placement order does. |
| **Active** | | The first `copies` boxes of an object's placement that this node has not seen down for the stand-in interval. |
| **Missing** | `Config::unheard` | Said of a member a node has had reported `down`, or has not heard of for `unheard` (15 s) since it learned of it: the covering boxes skip it (decision 0063). |
| **Covering** | | The first `copies` boxes of an object's placement that are not missing, while this node is in touch (some other member not `down` in its view), taken in once each instant of health reports has passed (decision 0063). |
| **Surplus copy** | | A copy a covering box takes for a chosen box that is missing, before the stand-in: let go when the box is back and its own copy confirmed, kept as the active copy once the box has been `down` for the stand-in interval (decision 0063). |
| **Holder** | | A chosen, active or covering box of an object, as a node sees it. A holder keeps a copy. |
| **Offer** | | A store message from a box that holds objects it is not a holder of: "I hold these; which do you?" |
| **Status** | | The answer to an offer, and a holder's word that it took a copy: per object, held or not. |
| **Confirmation** | | A peer's word, over the current link, that it holds an object durably. Forgotten when the link goes down. |
| **Fetch** | | A store message asking for pieces of objects; answered by exactly one **data** message. |
| **Piece** | | Up to 32 KiB of an object from an offset: what one fetch item asks for. |
| **Transfer** | | One object being fetched: its bytes so far, its source, the sources that lacked it. |
| **Stored** | `Reply::Stored` | A put's first acknowledgement: the bytes are durable here and the index names them. |
| **Safe** | `Event::Safe` | A put's second acknowledgement: `copies` boxes, the putting one counted, confirmed a durable copy. |
| **Unavailable** | `Reply::Unavailable` | The index names an object, and no linked box could give its bytes. Not the same as not found. |
| **Grace period** | `Config::grace` | How long bytes no index entry names are kept before they are dropped. |
| **Destroyed** | `Action::Destroy` | Said of a simulated box that is gone for good, with its disks. Its node id stays a member. |
| **Rot** | `Action::Rot` | A simulated fault: a box's object disk silently changes a byte of every object. |
| **Stat** | `Input::Stat` | What the index names under an object key (hash, size and content type), answered at once without reading or fetching the bytes. |
| **Content type** | `ContentType` | What an object is, as a media type (`text/html; charset=utf-8`): part of its index entry, kept as given, `application/octet-stream` by default. |
| **Listing** | `Input::List`, `Store::list` | The current objects whose keys start with a prefix, as this node's index names them, in key order, a page at a time. |
| **Page** | `Listing` | One answer of a listing: at most 1,000 entries, and where the next page starts. |
| **Common prefix** | `Listed::Prefix` | In a listing with a delimiter, the keys that hold it after the prefix, rolled up into one entry: the key up to and including the first delimiter. |
| **Continuation token** | `NextContinuationToken` | Over HTTP, where the next page of a listing starts: the hex of that key. |

## Store interface

| Word | In code | Meaning |
|---|---|---|
| **Store interface** | `clients.rs`, `s3.rs`, config `http` | A node's HTTP interface to its store, in the shape of S3: `PUT`, `GET`, `HEAD` and `DELETE` on `/<bucket>/<key>`, and `GET /<bucket>?list-type=2` for a listing. A way in to the store consumer beside the owner's commands, not a protocol among nodes. Who may ask is "The rule" (access), below (decision 0052). |
| **Bucket** | | The first segment of an object key, named as S3 names buckets. `/<bucket>/<key>` is the object key `<bucket>/<key>`. Nothing is stored about a bucket; one that no key names lists empty. |
| **Client** | | A device or program that speaks to a store interface. One TCP connection to it is a **client connection** (`ClientId`). |
| **Signed request** | `bramble_access::signer` | A request to a store interface that carries a signature in the shape of S3's Signature Version 4 (`Authorization`, `x-amz-date`, `x-amz-content-sha256`), covering its method, target, `Host` and body hash. Taken within 15 minutes of the box's clock (decision 0052). |
| **Owner's signature** | `BRAMBLE1-ED25519`, `sign_as_owner` | A signed request signed with the owner key: Signature Version 4's string to sign, signed with Ed25519 instead of a shared secret. |
| **App key** | `AWS4-HMAC-SHA256`, `sign_with_key` | A key id and secret a box issues to an app's replica it starts, for the app's bucket (and its places, pointer and records in the bucket `apps`). Signs as Signature Version 4 does; known only to that box, and gone with the replica. |
| **Seen** (signatures) | `bramble_access::Seen` | What a box remembers of the write signatures it took within the 15 minutes: each is taken once. Bounded; empty after a restart, so a signature dated at or before the box's start is refused. |
| **Desired state over HTTP** | `/_apps/<name>` | `PUT`, `DELETE` and `GET` on a store interface: the console's `app-apply`, `app-delete` and `app-status`, the owner's only (decision 0052). |
| **The rule** (access) | `bramble_access::allows` | Who may do what through a store interface: the owner anything; an app key its own bucket, to read and write; an unsigned request may read from the LAN, and nothing else. |
| **Keys by hand** | `bramble-sign` (a spike's) | How a tool that writes holds the owner's key for now: a copy of the owner's secret put there by the person, in a file the tool is told of. No narrower key and no way to take one back but a new mesh (decision 0052, its addendum; `PLAN.md`, parking lot, "Keys, in one sitting"). |
| **Client device** | `bramble-client` | Our component that runs as a device of its own on the fabric and makes the requests it reads on stdin: the stand-in for an app. |
| **Wait for safe** | `x-bramble-wait: safe` | A `PUT` that is answered only once the object is safe (`200`, `x-bramble-ack: safe`), or once its wait is over (`202`, `x-bramble-ack: stored`). |
| **Room** | `MAX_BODIES` | One of the four places for a request that holds object bytes in the interface: a `PUT` until its body is handed to the store, a `GET` until its answer is written. A request without one waits, unread. |

## Apps

| Word | In code | Meaning |
|---|---|---|
| **App** | `bramble-app-<name>`, `apps/<name>/` | A stateless component the mesh runs on several boxes, named by a DNS label. An app's crate and component are `bramble-app-<name>` in `apps/<name>/`, apart by name and place from the system's `bramble-<subject>`; `bramble-apps` is the subject (the reconciler), `bramble-app-<name>` one app. |
| **Desired state** | `apps/<name>` | What the owner wants run: an app's Deployment, as JSON text under a shared key of the map. |
| **Deployment** | `Deployment` | The Kubernetes `apps/v1` object that describes an app, in the subset `bramble-apps` reads; other fields are refused by path. |
| **Template** | `Template` | What each replica of an app runs: one container's name, image, arguments, environment and ports. |
| **Template id** | `TemplateId` | SHA-256 over a prefix and a template's canonical encoding. A changed id replaces replicas; a changed count does not. |
| **Image** | `Template::image`, `app.bramble-fabric.image.<name>` | A name the host resolves to component bytes. On the node: a component of the fabric's catalog and the settings it starts with, declared by the embedder in `bramble-fabric`'s config; nothing is fetched. |
| **App replica** | `ReplicaId` | One running instance of an app on a box: its own device on the fabric. In `bramble-apps` simply a replica; not the map's `Replica`. |
| **Reconciler** | `Reconciler` | The sans-IO machine on every box that decides from desired state which app replicas the box runs. No messages of its own. |
| **App host** | `apphost.rs` | The part of a node (or the simulator) that starts and stops app replicas and says when one is ready or has failed. On the node it asks `bramble:node/fabric` for each replica as a device on the box's app segment. |
| **Ready** (app replica) | `ReplicaEvent::Ready`, `replica-ready` | On the node: a TCP connection to the template's first port was accepted, through the box's router. |
| **Orphan** (app replica) | `replica-orphan` | A replica device the fabric still runs for a box that does not know it: left from before the box crashed. Removed at once. |
| **Placed** | `AppStatus::placed` | The boxes that should run an app now, in a node's view: the first `replicas` of the ranking that it does not skip (down, or without a valid endpoint, for the stand-in interval). |
| **Owed** | | Said of an app replica a box runs because it is placed in its own view. |
| **Step back** | `Event::StepBack` | Stop a ready replica a box no longer owes, once every placed box has a ready replica of the current template. |
| **Endpoint** | `Output::Publish` | A box's record in the shared map, under its own key, of its ready replica of an app: the template, its incarnation, and an address for the router. |
| **Valid endpoint** | | An endpoint published in the incarnation a node's gossip holds for its box now. One from an earlier boot counts as none. |
| **Backoff** | `Config::backoff` | The wait before an app replica that failed is started again; doubled at each failure in a row. |
| **Replica facts** | `app.bramble.*`, `apphost::FACTS` | What a box's app host tells every app replica it starts, as config keys after the template's environment: the app, the replica's name, the box's node id, where the box's store interface is (`app.bramble.store`), the site label the box states (`app.bramble.site`), if any, and the replica's app key (`app.bramble.access-key-id`, `app.bramble.secret-access-key`, decision 0052). A template may not set them. |
| **Store for apps** | config `apps-store` | The address at which a box's app replicas reach its store interface: the node's IPv6 address on the LAN and the interface's port. |
| **Pages** | `bramble-app-pages`, `apps/pages/` | The first app: serves static pages from one bucket of the store, through each replica's own box's store interface. First called `bramble-site`. |
| **Index document** | `app.bramble-app-pages.index` | The object Pages serves for a path that ends in `/`: `index.html` in that folder. |
| **Not-found document** | `app.bramble-app-pages.not-found` | The object Pages serves, with status `404`, for a path that names nothing: `404.html` under its prefix. |
| **Noticeboard** | `bramble-app-noticeboard`, `apps/noticeboard/` | The second app, and the first that writes: a shared board of short notes kept in the store, each note an object under its own key (decision 0028). |
| **Note** | `note::Note`, `notes/<id>` | One entry of the noticeboard: a text, the site label of the box that took it and when, stored under a key whose id the visitor chose. |
| **Mark** | `copied/<id>` | An empty object the noticeboard writes for a note once the store has answered `safe` to a write of it; the board shows a note as copied exactly when its mark is listed. |
| **Follow** | `board::Follow` | What a noticeboard replica does with a note the store answered only `stored`: write the same bytes again, waiting for `safe`, until it comes, then write the mark. |
| **Script runtime** | image `script:1`, `app.bramble-app-script.*` | The app image that runs JavaScript (decisions 0042 and 0046, spikes): wasmnet's netstack, codelib's engine and the two components between them. It reads an app place, serves its assets and runs its app script. "The runtime" in those records. |
| **App place** | `app.bramble-app-script.place`, `apps/<app>-<commit>/` | A bucket and a prefix of the store holding one version of an app's files, as its repository has them: `server.js` (its app script) and its assets. Written once and never again; another version is another app place (decision 0046, spike). Not the playground's "place", which is a site. |
| **App script** | `server.js` | An app's JavaScript backend, run by codelib's engine in the script runtime (decisions 0042 and 0046, spikes). It reaches only its own bucket, through `store`. Not a scenario's script. |
| **Store miss** | `StoreMiss` | An app script's read of a key or a listing not yet read for the request: it ends the run, the script runtime reads it, and runs the handler again (decision 0046). |
| **Manifest** (of an app place) | `.place` | The last object a build writes into an app place: every file with its SHA-256 and size. An app place whose manifest is missing, or whose files differ from it, is incomplete, and neither deployed nor served (decision 0047, spike). |
| **Build** (of an app) | `bramble-build` | Copy one commit's files to the app place named for the app and the commit, each put waiting for `safe`, the manifest last (decision 0047, spike). |
| **Runner** (of an app) | a Deployment of `script:1` | The one Deployment of the script runtime the owner applies for an app: it names the app's pointer, and is not applied again to change the app (decision 0047, spike). |
| **Pointer** (of an app) | `app.bramble-app-script.pointer`, `apps/<app>.pointer` | The one object of an app edited in place: it names the app place to serve and the deploy that wrote it. The runner's replicas read it every 2 s and change to what it names, one after the other (decision 0047, spike). |
| **Deploy** | `bramble-deploy` | Check an app place is whole, write the app's pointer to it, and wait until every replica has loaded it, or until one says it could not start it, when the pointer is written back (decision 0047, spike). Going back is a deploy of an earlier app place. |
| **Model provider** | `api.anthropic.com` | The service that answers an agent's model requests (Anthropic's Messages API, for Claude Code). Outside the mesh; reached through the edge (decision 0048, spike). "The provider" in that record; not wasmshim's image provider (the component that serves a laptop's root filesystem). |
| **Edge** (of the simulated Internet) | `spikes/prompt/edge`, `e0` | The device at the edge of the simulated Internet through which a laptop reaches the model provider: it lets through the provider's Messages API and nothing else, drops the laptop's credential fields, and sends what it lets through to the mock provider in a scenario, or to the host, which attaches the owner's credential, in a live run (decision 0048, spike). |
| **Mock provider** | `spikes/prompt/mock`, `p0` | A test device that stands where the model provider would in a scenario: it answers the Messages API from the scenario's own script with made-up values, and understands nothing it is sent (decision 0048, spike). Not a **stand-in** (a box that holds copies for another). |
| **Live run** (against the model provider) | `live_by_hand`, `BRAMBLE_LIVE_RUN_SPENDS_MY_ACCOUNT` | A run of a scenario's world in which the edge sends to the real model provider with the owner's credential: by the owner only, opted into in words, capped in requests; never a check, and nothing of it is kept but what it prints (decision 0048, spike). Not **Live** (an endpoint the layer 7 router may choose). |

## Git on the mesh

Words of decision 0043 (a spike): a Git repository kept in the store, for stock `git`.

| Word | In code | Meaning |
|---|---|---|
| **Pack piece** | `<repo>/objects/pack/pack-<hex>.pack` | A pack the Git server writes from what a push brought: at most one store object, self-contained, with its index beside it. A delta is kept only with its base in the same pack piece; a delta family goes into one pack piece when it fits. Not the store's **piece** (a part of an object that a fetch asks for). |
| **Delta family** | | An object of a pack and the deltas that rest on it, directly or through other deltas. |
| **Writer** | `--writer`, `<repo>/refs/<writer>/...` | Whoever takes pushes and writes refs under keys only it writes: a box's Git server. |
| **Ref record** | `<repo>/refs/<writer>/<refname>` | A writer's record of a branch: the head it took and the `(writer, head)` records it read and **superseded** when it took it, each an ancestor of the new head. |
| **Heads** (of a branch) | `<branch>@<writer>` | The distinct heads of a branch's ref records that no other record supersedes and that are no ancestor of another. One: the branch is that head. More: the branch has **diverged**, and each head is shown beside it as `<branch>@<writer>` until a push that has them all as ancestors is taken. |

## App network

| Word | In code | Meaning |
|---|---|---|
| **App network** | `net.rs`, `bramble-appnet` | The IPv6 network a mesh's apps live on, apart from the one nodes link over: an app segment and subnet per box, routes between boxes, a layer 7 router on every node. |
| **App space** | `bramble_box::Apps` | A box's part of the app network: its app segment, its router, the replicas its app host starts, its store interface as the replicas reach it, its layer 7 router and the images it may run. The app spaces of a mesh's boxes are one, joined by the app network (the owner's word, 2026-12-05; decision 0057). |
| **App replica** | `Placed`, the `<replica>` of an endpoint | One running copy of an app: a device of its own on a box's app segment. Always "app replica" where the shared map's replica could be meant. |
| **App segment** | `a<i>` in the scenarios | A box's own Ethernet segment for its app replicas: a switch on the fabric, behind the box's router. |
| **App subnet** | `box_subnet` | A box's /96 of the mesh's prefix, derived from the mesh id and its node id; every address on its app segment is in it. |
| **Mesh prefix** | `mesh_prefix` | The /48 in `fd00::/8` that holds every app subnet of a mesh, derived from the mesh id. |
| **Box router** | `r<i>`, `RouterPlan` | wasmnet's router on the fabric, one per box: port 0 on the link between boxes, port 1 on the box's app segment. Its routes are decided by its node and programmed through `bramble:node/fabric`. |
| **Transit address** | `net-transit` | A box router's address on the link between boxes: where other boxes send packets for that box's subnet. |
| **Network record** | `bramble_appnet::Net`, owned key `net` | What a box publishes about its network: its app subnet, its transit address and, if it has one, its system address. |
| **Endpoint** | `bramble_appnet::Endpoint`, owned key `ep/<app>/<replica>` | One app replica as its box publishes it: HTTP or socket, address, port, the incarnation it was written in, and, for the reconciler's, the template. |
| **Managed endpoint** | `ep/<app>/managed`, `MANAGED` | The reconciler's endpoint of an app on a box: one per box and app, with its template. Endpoints placed by hand use any other replica name. |
| **Live** (endpoint) | `Net::pick` | Said of an endpoint the layer 7 router may choose: its owner is up and has a network record that holds its address, it was written in its owner's current incarnation, it has not failed here in the last 5 s, and, if it names a template, its app is wanted and it names the wanted template or none that does is live. |
| **Replaced** (endpoint) | `replaced` in `endpoint-live` | Said of a managed endpoint of an older template while one of the wanted template is live: the router skips it. |
| **Layer 7 router** | `ingress.rs`, config `ingress` | The part of every node that sends an HTTP request for an app (named by `Host`) to a live replica on any box, in turn. Since decision 0067 (section 13) also the box's one HTTP edge out: a forward proxy for the box's own devices, by the node's rules. |
| **Fabric adapter** | `bramble-fabric` | The component in every box that serves `bramble:node/fabric` over `wasmnet:infra`, so the node imports nothing wasmnet-specific. |

## Between sites

Words for boxes that do not share a LAN (decision 0019).

| Word | In code | Meaning |
|---|---|---|
| **Site** | the `wan` and `sites` scenarios | A place whose boxes share a LAN, behind its own router (the home router). Boxes at two sites reach each other only across the Internet. Not an app. A box may name its site with a **site label** in its facts. |
| **System network** | `system_prefix`, `fd62:7261:6d00::/48` | The IPv6 network nodes link over across sites, apart from the app network and from every LAN: a prefix reserved for it. |
| **System address** | config `system` | A box's one address in the system network, where its node takes links: assigned by its host when the box is made (drawn once at install on a real host), published in its network record and looked up there by node id. Not derived from the mesh. |
| **System interface** | `port1` of the box device | The node's second network port, which holds its system address as a /128. |
| **System segment** | `s<i>` in the scenarios | A box's own switch between its node's system interface and its router's system port. |
| **System port** | port 2 of the box router, `fe80::1` | The box router's port on its system segment: the node's next hop to the system network. |
| **Tunnel** | `TunnelSpec`, `bramble:node/fabric` `tunnel` | A port of a box's router without a cable, whose packets cross the network in UDP to another box's router (wasmnet's tunnel port: Geneve for data, STUN for its checks). Keyless in this rung. |
| **Outer address** | config `outer` | Where a box's router's tunnel port is reached from other sites: its home router's address and a port it forwards, or a public address. A box that has one is **reachable**: at most one per place, any place (decision 0062), and on the page every tab's box 0. Not to be confused with the playground's **way in**, a place's front. |
| **Entry tunnel** | `entry`, `entry_tunnel_id` | The tunnel a reachable box keeps waiting on its router, with no peer, for newcomers from other sites: its id comes from the box's node id, and the first check that reaches it brings it up. |
| **Contact** | config `contact`, the line `contact`, `Contact` | A reachable box, at any place that is up (decision 0062), as a newcomer is told of it beside its invite (a box may have both a contact and an outer address: it joins through the one and is reachable at the other): its node id, its system address and link port, and its outer address, `<node id>@[<system address>]:<port> via <outer address>`. Given in the config from the boot, or at run time with the line `contact` (decision 0059: how the page brings two tabs' boxes of one owner together). |
| **Contact tunnel** | `contact` | A newcomer's tunnel to its contact's entry tunnel: the same id, the contact's outer address as its one candidate. |
| **Home router** | `gw<i>` in the scenarios | The router between a site's LAN and the Internet, which may translate addresses (`masquerade`) and forward ports. Not the box's router. |
| **Routes by command** | `routes-replace` | Changing a box's router's static routes in place with the router's own command, instead of recreating the router. |
| **Reach record** | `bramble_appnet::Reach`, owned key `reach` | What a box between sites publishes about where it can be reached from other sites: its outer address (**given**) and its **reflexive** endpoint, as another box's router saw it. |
| **Reflexive endpoint** | `reflexive` in `reach`, `tunnel-reflexive` | A box router's address and port as another box's router saw them answering a check: where the box's home router put it. Reached only by a box that checks it while the box checks back (hole punching), and only if the home router maps one endpoint for every destination. |
| **Pair tunnel** | `p-<id>`, `pair_tunnel_id` | The tunnel between two members at different sites, one per pair, its id drawn from both node ids. Both ends check each other's reach endpoints at once. |
| **Path** | `path` lines | Which way a box sends to a member at another site: `direct` over the pair tunnel, through a **relay**, or `none`. |
| **Relay** | `via=relay` | A reachable member through whose pair tunnels two other members' traffic goes when their own pair tunnel is not up; its router forwards between its tunnels. Only a box that is not reachable chooses one: a reachable box never relays (decision 0062), so relays never chain. |
| **At one place** | `Reach::same_place` | Said of two members whose reach records share an address: one router in front of both, so one site; no tunnel between them. |
| **Uplink** | the cable `gw<i>`–`wan` in the scenarios | A site's home router's cable to the Internet. Pulling it cuts the site off from every other (decision 0026's cut). |
| **System port route** | `fd00::/8 via fe80::1 port 1` | The host's route on a box's node for the unique local range through its router's system port: the system network and every app network, so the layer 7 router reaches a replica from the system address (decision 0026). |

## Visitors

Words for devices that use the mesh's apps without being members (decision 0023).

| Word | In code | Meaning |
|---|---|---|
| **Visitor** | | A device on a site's LAN that is not a member and has nothing of the mesh installed or configured: a laptop or phone with a browser. |
| **Terminal** | `bramble-terminal`, `t<s>` | A visitor that is a Linux laptop: wasmshim's node running stock programs (a shell, `ping`, `curl`) on the netstack, one more device on a site's LAN, a device of the playground and not of the mesh (decision 0039). In the page, the machine room's first tab: one at each place, made the first time the tab is opened, called the **laptop**. |
| **On demand** | `web/inputs/on-demand/`, `assets.json` `onDemand` | A component the page fetches only when a visitor asks for what runs it (the terminal's, when its tab is first opened); a visitor who never asks fetches none of it (decision 0039, "The tab"). |
| **Guard** (a laptop's) | `GUARD_MS`, `GUARD_BYTES`, `LAPTOP_MEMORY` (`web/src/world.ts`) | What keeps a program on a laptop from holding the run: the run interrupts it (Ctrl-C) once it has kept the shell busy 30 s of the boxes' clock or printed 1 MiB since its line, and starts the laptop again if it is still busy 30 s after that; the laptop's memory is bounded, past which it crashes alone and is started again (decision 0039, "The tab"). |
| **Root filesystem** | `components/bramble-terminal/image/terminal.toml`, `[package.metadata.wasmshim] image` | The files a terminal's programs see: a tar packed by wasmshim's packer from a recipe of pinned, hash-checked downloads and compiled into wasmshim's image provider. Not an **Image** (an app's name for component bytes). |
| **Front** | `bramble-front`; `set-front` | The device on a site's LAN at which visitors reach the mesh's apps: it holds the site's service address, answers the site's LAN names and relays each connection to its own box's layer 7 router. One per site, held by one box at a time: the box with the oldest live front claim among those the deciding box sees `up`, else the first of a ranking (decisions 0030 and 0035: `front_holder`, the facts' front field). |
| **Service address** | `ServiceAddress`, `front/<site>` | A site's front's IPv4 address on the LAN and its MAC, the same whichever box holds the front, so a visitor's cached name and link-layer entry stay right when it moves. |
| **LAN name** | `Deployment::lan_name`, `bramble/lan-name` | The name visitors give an app on a site's LAN, `<name>.local`, answered by Multicast DNS with the site's service address. Stated in the app's desired state (the annotation `bramble/lan-name`); an app that states none is known by its own name (decision 0030). On a conflict the front holds `<name>-2.local` and says so. |
| **Settle time** | `SETTLE_MS` | How long a box that has just become a member waits before it takes its site's front, unless it has heard every other box of its site that may hold it first: gossip's `suspect`, 5 s (decision 0030). |
| **Front claim** | `FrontClaim`, owned key `front` | A box's record in the shared map that it holds its site's front: its incarnation, written when it takes the front and deleted when it lets go. Live while the incarnation is its owner's now; the oldest live claim keeps the front, so a holder keeps it until it fails (decision 0035). |
| **Tier** (of a site's front) | | The candidates a site's holder is chosen from: those `up` and not in reserve if any is, else those `up` and in reserve. A box in reserve that holds the front gives way when a box not in reserve is up (decision 0035). |
| **Claim wait** | `CLAIM_WAIT_MS` | How long a box that does not hold its site's front waits after a candidate of its site comes `up`, before it takes the front: 2 s, for that candidate's claim to arrive by repair (decision 0035). |

## Opening up

Words for the two trees and how one is cut from the other (decision 0036).

| Word | In code | Meaning |
|---|---|---|
| **Development tree** | | The repository Bramble is built in. It holds everything: the simulator, the scenarios and the measures among it, and the plan. |
| **Public tree** | | What a stranger gets: the protocol crates, the components, the apps, `wit/`, the page, the design record and the checks that run on them. Cut from the development tree by the export. |
| **Export** | `cargo run -p xtask --bin dev -- export <dir>` | Writes the public tree from a commit of the development tree: its tracked files but for what stays, the files of `public/` at the root, a manifest and lockfile without the members that stay, and a scan of the result. The same commit gives the same bytes. |
