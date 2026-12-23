# Four boxes of membership version 2

The crossing's fixture (decision 0081, section 4; `tests/cross.rs`): the directories of four boxes
as `brambled` of membership version 2 wrote them, made once by `brambled` and its components built
from `main` at commit `570819b05e12c9f4746bfcdb2f849546d476e400`, with `cross.rs`'s ignored
`make_v2_fixtures`:

```sh
# in a tree of that commit: cargo run -p xtask -- build --without-image && cargo build -p brambled
BRAMBLED_V2=<that tree>/target/debug/brambled BRAMBLE_COMPONENTS_V2=<that tree>/target/components \
  cargo test -p brambled --test cross -- --ignored make_v2_fixtures
```

What they hold, all made up:

- one mesh rooted at the crossing's made-up owner key (`tests/crossing`, `OWNER`: `0e`×32,
  `bramble-owner`'s vectors' published one, not the other checks' `tests/common` key): boxes 1 and
  2 entered by `ctl enter`, each holding the signaller root it wrote from that key
  (`meeting/signaller-root`), boxes 3 and 4 joined by box 1's invites;
- two values in the shared map (`cross/one`, `cross/two`) and two objects in the bucket `web`
  (`object-make`, 1,000 and 70,000 bytes);
- Pages applied as the app `web`, two replicas;
- on box 1, a secret `provider` (`ctl secret`) and a lease `anthropic` of kind federation (`ctl
  lease`), with no real provider's key in either.

`before.txt` is what each box said of itself before it was stopped: its id and mesh, its app
network, its map, whether it ran a replica, the objects' hashes, and the components' manifest.
