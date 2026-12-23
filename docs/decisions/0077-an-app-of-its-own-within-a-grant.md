# 0077. An app of its own, within a grant: the agent applies a script app (a shortcut)

Status: proposed, 2026-12-12, for step 8 of the route to a first agent (`PLAN.md`: "It applies an
app of its own, within a grant (a shortcut)"; the first part of rung A9 of the programs ladder,
and nothing yet of the secrets ladder's C1). Written before the code, so that its choices are
checked first. Builds on:

- 0016 and 0017: desired state, the reconciler, and the app host;
- 0046 and 0047: an app place, the pointer;
- 0052: an app's key, desired state the owner's;
- 0067, 0074 and 0075: the out side, its rules as start-up arguments, an app as the requester;
- 0070: an image by its hash;
- 0076: the seed, its steps, the runner's calls, and the kit.

**This is a shortcut, and is called one** wherever it is named: in this record, in the box's help
text and in the line a box prints at start. The owner, 2026-12-12: "I agree about 'within a
grant' principally but idk if we have fleshed this out sufficiently yet. Fine to take shortcuts
short term. We'll do a sound permission system later."

New words, in the glossary in the commit that first uses them:
- **app grant**: the owner's statement that one app may apply apps of its own, within bounds.
  The bare word "grant" is already the membership grant's and the host sockets'.
- **made app**: an app another app applied under an app grant.

## Context

Today desired state is the owner's alone (0052). The store interface takes `PUT`, `DELETE` and
`GET /_apps/<name>` only with the owner's signature. An app's key is refused there with "desired
state is the owner's" (`bramble_access::allows`: `(Who::App, Act::Desire) => false`). The agent of
0076 can rewrite its own harness, but cannot start anything beside it. A script's `fetch` does not
reach the store interface at all, and the runner's calls are `generation.files` and
`generation.propose`. `runner.apply` is refused, and journalled `script-refused` (0076, section 4).

Row 8 asks for one step past that, with no stage where the agent builds and the owner deploys.
After step 7's tasks, the agent writes a second script app's files and applies it itself, and the
app runs beside the agent. The grant is the owner's, stated once, and bounded:
- which app may apply;
- names under a prefix;
- a count;
- script apps on the runner the owner applied, and no other image;
- no way out and no steps for what it applies;
- only what it made may be changed or deleted.

Not in it: an actor's identity; a grant sealed, carried, or taken back while a box runs; anything
approved per apply.

## The answer in brief

- **Where the grant is stated.** A start-up argument of each box, beside `--allow`:
  `brambled --grant 'app=agent prefix=agent-made- count=3 replicas=2 image=sha256:<hex>'`. The node
  gets it as one config line, `app-grant 1 ...`. Nothing an app can write holds it. It is read by
  the node of the box that takes the apply. Taking it back is restarting without it (section 1).
- **How the apply arrives.**
  - A step's program calls `apps.apply(name, files, deployment)`, a runner call beside
    `generation.propose`. The runner carries it out after the step's run, as it carries out a
    proposal.
  - The runner writes the files to an app place `apps/<name>-<id>/`, with the replica's key: the
    prefix starts with the agent's name, so 0052's rule already gives that key these keys.
  - It then sends `PUT /_apps/<name>` to its node's store interface, with the Deployment, signed
    with the replica's key.
  - The node knows the app by the key. It holds the request to its grant, and writes the
    Deployment into the map with an annotation of its own, `bramble/made-by: agent`.
  - `apps.remove(name)` sends `DELETE /_apps/<name>` the same way (section 2).
- **The bounds** are checked by the node, each refused in words and journalled with one line,
  `app-grant refused app=agent op=<apply|delete> name=<n> reason=<words>` (section 3). The bounds:
  - a made app's Deployment is closed: one container, fields named one by one, labels and selector
    exactly `app: <name>`, no annotation;
  - its env comes from a closed list;
  - no made app's name nests in another's;
  - the count is of apps at once, with churn bounded by one change a step.
- **What a made app can still cost**:
  - its replicas' fuel, as every replica's;
  - their memory, unbounded as every replica's on `brambled`;
  - its bucket's room, and the old places that every apply leaves, bounded only by the boxes'
    disks;
  - visitors: through the way in on wasmnet's LAN; on `brambled`, only through a box's console,
    since there is no forward yet (section 4).
- **The owner's one command**: `brambled ctl <dir> made agent <owner key file> --remove`, signed
  by the tool with the owner's key. It removes every made app of `agent`: its desired state, every
  place and record under the grant's prefix, and the bucket of every name it finds there. It leaves
  the agent's lineage, conversation and ledger, and every box's journal (section 5).

## 1. Where the grant is stated, and who reads it

**A start-up argument of the box**, beside `--allow`, in the node's config as one canonical line:

```text
app-grant 1 app=agent prefix=agent-made- count=3 replicas=2 image=sha256:<64 lowercase hex>
```

| field | value |
|---|---|
| `app` | the app that may apply: a Deployment's name (`bramble-apps`'s DNS label) |
| `prefix` | what every made app's name starts with. It must be `<app>-` followed by at least one more character of the label's alphabet, ending in `-` (so `agent-made-`, never `agent-` alone). A made app's whole name is a DNS label of at most 63 characters. |
| `count` | the most made apps of this app in desired state at once, 1 to 1,000 |
| `replicas` | the most replicas one made app may ask for, 1 to 16. The kit gives 2, so that a made app does not go dark with one box: no node is special. |
| `image` | the one image a made app may run: the runner the owner put and applied, by its hash (0070) |

The line follows the out rules' discipline (0074, 0075): every field once and in order, and one
encoding per value, so the only valid order is the table's. Decoding refuses anything else and
names the field. Golden vectors, and laws for the round trip and for one encoding per value. At
most one grant per box in this shortcut. `brambled --grant` refuses a second one, naming it.

**Refused at start**, so that the grant can never widen what a rule gives:
- a grant whose prefix would cover an app that an `--allow` rule names (`from=app:<n>` with `<n>`
  under the prefix). The box says which rule, and stops;
- a grant whose `app` is under its own prefix.

**Who reads it.** Only the node of the box that takes the apply, when the apply arrives. The
agent's replica reaches only its own box's store interface (0017), so the grant must be on every
box where a replica of the agent may run. The kit gives it to all three boxes, in one variable of
`agent-up.sh`. A box started without it refuses every apply, exactly as today.

**Taken back** by restarting the box without it. What was made stays in desired state, and runs.
From then on the agent can neither change nor delete it; only the owner can (section 5). This is
row 8's "not taken back while a box runs", said plainly.

**What it is in, and what writes that.** It is in the node's start-up config, written by
`brambled` from its command line, and read by nothing but the node: not the map, not the store, and
not any replica's settings. The agent's key writes only:
- its own bucket;
- in `apps`, the keys that start with `agent-` or `agent.` (0052's addendum);
- desired state, now, under the grant.

None of these is the grant.

At start the box prints the grant with the word shortcut: `host app-grant app=agent
prefix=agent-made- count=3 replicas=2 image=sha256:5247... (a shortcut: decision 0077)`.

*Not chosen.*

- **A field of the agent's Deployment.**
  - It is signed by the owner, and no app can write it. But it would be carried by the map to
    every box, and taken back by an apply while boxes run: a grant that is carried and taken back
    live, which row 8 leaves to C1.
  - A box that never took the owner's apply would act on it as read from its map. Whether a
    stale copy across a cut still binds is C1's question about sealed grants, unanswered here.
  - And the grant would be read as part of the app it empowers. Every reader of a Deployment
    would have to know that one field of it is power over others.
- **An object in `apps/`.**
  - Under `agent.` or `agent-` the agent's own key could write it.
  - Under another key it is an object like any: copied, readable from the LAN (0052, reads), and
    a carried grant again.
- **A console command** (`app-grant ...` typed into a running box). It is taken back by typing
  again: live again, and gone at a restart, so the owner must type it at every start.

## 2. How the agent's apply arrives, and how the node knows it is the agent's

**The program's call.** In a step's run only, as `generation.propose`:

```js
apps.apply("agent-made-book", { "server.js": "...", "index.html": "..." }, deployment);
apps.remove("agent-made-book");
```

`deployment` is the Deployment as a JS object, in the shape the owner's `runner.json` has. Two
strings in it are filled in:
- **`{place}`**: the runner puts the place it wrote;
- **image `granted`**: the node puts the grant's hash.

The program never needs the runner's hash, and cannot name another image without being refused.
`spikes/seed/seed/world.txt` gains six lines and one example of the call. A call made in a
visitor's run is refused by the runner, `script-refused call=apps.apply reason=not-a-step`.
A visitor's request cannot make a step: the step's field is taken out of every visitor's request,
and `/_runner/step` answers a visitor `404` (0076).

**What the runner does**, after the step's run, as it does with a proposal:

1. It refuses a call whose `name` is not a DNS label, whose files are not text, or that is one of
   more than one apply or remove in a step (one change a step, as with proposals).
2. It writes the files to `apps/<name>-<12 hex of the files' hash>/`, the manifest last, as
   `bramble-build` does and as `propose` writes a generation. It signs with the replica's key.
   0052's rule gives that key `apps/<name>-…` only when `<name>` starts with `agent-`, so a name
   outside the prefix fails here already, with the store's `403`. The node's check below stands
   alone all the same.
3. It sends `PUT /_apps/<name>` to `app.bramble.store`, with the Deployment after the `{place}`
   substitution, signed with the replica's key. This is the same signature as the replica's store
   writes (0052), over the method, the path, the body's hash and the date.
4. It writes the node's answer into the step's record, and gives it to the next step as
   `previous.applied`: `{"name": ..., "status": 201, "line": "..."}`, or the refusal's words. It
   journals `script-applied name=<n> status=<s>`.

**What signs it, and what the node checks.**

- The replica's key: 0052's, made by the app host when it started the replica, and held by the
  node beside it. The script never holds it (0076, section 7, shown by a scenario).
- The store interface verifies the signature as for any write (`bramble-access`), and so knows
  `Who::App { bucket: "agent" }`. It takes the signature once (`Seen`), and refuses a request
  signed for another box's address.
- Then, in place of today's flat `false` for an app's desire: if this box has an app grant whose
  `app` is the signer's app, the request goes to the grant's checks (section 3); otherwise it is
  refused as today, `403 AccessDenied`, "desired state is the owner's".
- `GET /_apps/<name>` (status) is allowed to the grant's app for a made app of its own only.

**Who cannot make it.**

- **A visitor** reaches the agent's page and `/_runner/`, but no step and no key.
- **Another app** has a key that names its own bucket. The grant names one app; another app's
  desire is refused as today.
- **The agent's program through `fetch`**: `fetch` goes to the out side (0075), never to the store
  interface. The rules name only destinations outside the box, and `/_apps/` is refused at the
  node (0076's row, unchanged).
- **A device on the LAN**: unsigned desire is refused as today.
- **A replica of the agent on a box without the grant**: refused as today.

What a visitor can do is what it could already do: write a message that a step reads. So whoever
reaches the agent's page can ask the model to apply, within the bounds, as they can ask it to
spend (0076, section 8). The bounds hold whatever the model is asked.

*Not chosen.*

- **The program's `fetch` to `/_apps/`.** It would make the store interface a destination of the
  out side, or give `fetch` a second path to the node: the store's whole surface open to every
  program. The runner's call keeps one verb.
- **A new listener for applies.** The store interface already knows the replica's key, takes a
  signature once, and answers in the console's words.
- **The runner building the whole Deployment from a name and a count.** It reads well for the
  model, but then "another image", "steps" and "a way out" could not even be tried by a program,
  and row 8 asks for each bound tried and refused at the node. With `granted`, the model writes
  the image's name in one word all the same.

## 3. The bounds, each with its refusal

The node checks these in this order, at the apply, against its own view of the map. A refusal is
`403` with `bramble-refused` in the words given, and the line `app-grant refused app=agent
op=<op> name=<n> reason=<words>`. An accepted one is journalled
`app-grant applied app=agent name=<n> made=<k>/<count>`. The runner gives the words to the next
step.

| bound | how the node checks it | words |
|---|---|---|
| which app | the signer's app is the grant's `app` | (today's) "desired state is the owner's" |
| names under the prefix | `name` starts with the grant's `prefix`, and the path's name is the Deployment's | "a made app's name starts with agent-made-" |
| names that nest | no made app in the map, other than this name itself, has a name that this name extends by `-…`, or that extends this name by `-…` | "agent-made-a-b nests in agent-made-a, a made app's name" |
| the agent's own Deployment, and every other app's | an existing Deployment of that name must carry `bramble/made-by: agent`; `agent` itself is never under the prefix | "agent-made-x is not one agent made" |
| a count | the made apps of `agent` in the map, counting this one if it is new, are at most `count` | "agent has made 3 apps, its grant's count" |
| replicas | `spec.replicas` is 1 to the grant's `replicas` | "a made app runs at most 2 replicas" |
| the runner, by hash | the one container's image is `granted` or the grant's hash; the node writes the hash | "a made app runs sha256:5247…, the grant's image" |
| no steps, no way out: a closed list of env | every env key is one of the list below, and each value is held to it | "a made app may not set app.bramble-app-script.steps" |
| no other power in its metadata | no annotation at all (so no `bramble/lan-name`, decision 0030, and no `bramble/made-by` of its own) | "a made app carries no annotation" |
| labels and the selector, closed | `spec.selector.matchLabels` and `spec.template.metadata.labels` are each exactly `{"app": "<name>"}`, and `metadata.labels` is that or absent | "a made app's labels and selector are app: agent-made-x, and nothing else" |
| the shape, closed | exactly the fields of the list below. `bramble-apps`'s subset already refuses every other field, at the parse, before any check of this table, as for every apply (below) | `bramble-apps`'s own words, naming the field, `400` |
| one container, the runner's | its `name` is the app's name; no `args` | "a made app's container is named agent-made-x and takes no args" |
| one port, the runner's | exactly one TCP port, the `listen` port | "a made app listens on one TCP port" |
| delete | the Deployment carries `bramble/made-by: agent` | "agent-made-x is not one agent made" |

**The closed list of env keys** a made app may set, under `app.bramble-app-script.`:

| key | its value |
|---|---|
| `listen` | `[::]:<port>`, the Deployment's one port |
| `place` | `apps/<name>-<12 hex>/`, its own name's place (what `{place}` gives) |
| `pointer` | `apps/<name>.pointer`, instead of `place` |
| `data` | `<name>`, its own bucket, which is the only bucket its key reaches anyway (0052) |
| `pointer-every-ms`, `first-wait-ms`, `first-spread-ms`, `settle-ms` | the runner's waits (0073), within the runner's own bounds |

Everything else is refused, the runner's other settings by name: `steps`, `provider`,
`token-allowance`, `fetch-wait-ms`, `source`, `instance` and `max-requests`. The list is closed,
so a setting the runner gains later is refused until this list names it.

**The Deployment's shape, closed.** `bramble-apps` takes a subset of Kubernetes' Deployment and
refuses every other field unless it is `null`, `{}` or `[]` (`crates/bramble-apps/src/deployment.rs`,
the doc comment of `Deployment`). It takes exactly one container. So an unknown field is refused in
words, never ignored, for the owner's applies as for the agent's. Of that subset, a made app may
carry exactly these fields, and the node refuses the others that the subset allows:

| field | for a made app |
|---|---|
| `apiVersion`, `kind` | `apps/v1`, `Deployment` |
| `metadata.name` | the name (under the prefix, not nesting) |
| `metadata.namespace` | `default`, or absent |
| `metadata.labels` | exactly `{"app": "<name>"}`, or absent |
| `metadata.annotations` | absent: the node adds the mark |
| `spec.replicas` | 1 to the grant's `replicas` |
| `spec.selector.matchLabels` | exactly `{"app": "<name>"}` |
| `spec.template.metadata.labels` | exactly `{"app": "<name>"}` |
| `spec.template.spec.containers` | one: `name` the app's name, `image` `granted` or the grant's hash, `env` from the closed list, `ports` one TCP port, the `listen` port, unnamed or named `http`; no `args` |

**Labels and the selector carry no power today, and are held closed anyway.** `bramble-apps`
checks them (the selector must be on the template's labels) and then drops them. A `Deployment`
keeps its name, its LAN name, its replicas and its template; the template keeps container, image,
args, env and ports, and its id is taken over those alone. Every other annotation is dropped as
well. Nothing downstream reads a Deployment's labels:

- the reconciler places by the boxes' own facts (a site, a low power or ephemeral label, decisions
  0026 and 0031), never by a Deployment's labels;
- the way in and the layer 7 router find an app by its name, through `ep/<app>/managed`
  (`bramble-appnet`), never by a label or a selector.

So a made app with `app: noticeboard` in its labels would receive no visitor of the noticeboard,
and be placed nowhere the owner did not mean. They are held to exactly `app: <name>` all the same,
as the env is: one check, so that a later reader of labels cannot give a made app power unseen.

**The mark is kept, as the LAN name is.** Desired state is the Deployment's text as written, and
the reconciler parses it. `bramble-apps` keeps one annotation's value today, `bramble/lan-name`.
It keeps a second, `bramble/made-by`, the same way (`Deployment::made_by`), so that the node reads
the mark from the map when it counts, checks a change or a delete, and answers `made-by=agent`
in an app's status (section 5).

**Names that nest.** A made app's key reaches the keys in `apps` that start with `<name>-` or
`<name>.` (0052's addendum). So `agent-made-a` would reach the places and records of
`agent-made-a-b`. The node refuses a name that extends a made app's name by `-…`, and one that a
made app's name extends. One check against the made apps in its map, one line. What it does not
see: the places that a made app removed earlier left in `apps` (below). A later name that one of
them extends reaches those old places, until the owner's removal clears them. The check reads the
map, not the store, at the apply.

**No way out, from two sides.** A made app's replicas could reach the out side's second listener
(0075). Every request there is held to the rules with `Requester::App("<name>")`, and no rule names
a made app: the box refused to start with a grant whose prefix covers a rule's app (section 1).
Rules are start-up arguments, which nothing running can add to. So a made app's `fetch` out is
refused `403`, `http-out app=<name> refused`, and costs nothing. Without `steps` it never runs
without a visitor.

**How "made by" is recorded, and why the program cannot write it.** The node writes
`bramble/made-by: <app>` into the Deployment's annotations itself, after the checks, and puts it
in the map. A made app may carry no annotation of its own, so the agent cannot forge it, nor
claim an owner's app by applying over it: an existing Deployment without its mark is not its own.
The map is written only by nodes. Desired state's other writer is the owner, who may apply
anything, the mark included: an owner's apply with the mark is the owner's choice, and makes that
app the agent's to change. *Not chosen:* a record beside desired state (`made/<app>/<name>` in the
map), which is a second thing to keep in step with the Deployment and to remove with it. And a
record in `apps/`, which the agent's key could write.

**A count across a cut.** Each node counts in its own view of the map. Two boxes on two sides of a
cut could each take an apply, and go over the count by one per side. In this shortcut only the
stepper applies (0076's lease), so this is the double start that 0076 states as a limit. Exact
counting across a cut is the sound system's.

**Churn, and what each apply leaves.** The count is of made apps at once, so a program can apply
and remove in turns. What bounds that:

- one change a step (an apply or a remove), as with proposals;
- the agent's `max-steps-an-hour` (0076: default 120, a setting of the owner's Deployment);
- every step that applies has asked the model once, so the rule's cap (the kit's: 60 an hour) and
  the token allowance bound it as well.

So at most 60 changes an hour with the kit's rule.

What nothing removes:

- **Old places.** Each apply with changed files writes a new place, `apps/<name>-<12 hex>/`, and
  neither a change nor `apps.remove` deletes the place before it.
- **The buckets of removed apps.** A made app that the agent removes leaves its bucket `<name>`
  and its records in `apps`.

A place is at most the runner's bound for one call, 64 files of at most 1 MiB, 16 MiB in all. A
program can make files of that size without the model writing them. So the worst is about
60 × 16 MiB, about 1 GiB of old places an hour, with no limit but the disks: the owner's "no
limit" makes room the only bound. `brambled ctl <dir> made agent <owner key file>` shows it: for
every name under the prefix that has a place or a record in `apps`, marked in the map or not, the
bytes of its places and of its bucket. `--remove` removes them all (section 5).

## 4. What a made app can still cost, or reach

- **Fuel.** Each replica gets the fabric's `replica-fuel` per instant, as every replica does. A
  run that loops is stopped as 0046 stops one.
- **Memory.** Nothing bounds a replica's memory on `brambled` today, for any app, the owner's
  included. A made app's replicas are at most `count × replicas` (6 with the kit's grant). The
  owner sees the box's memory in the system's own tools, not in Bramble. A bound on a replica's
  memory is the app host's to add, for every app alike; it is not made here.
- **Room.** The owner's rule holds: no limit on objects. A made app's bucket grows until the
  boxes' disks refuse it for room (0072: a holder with no room refuses, and the next member takes
  the copy). It can then starve the agent's writes and every app's. Old places add to it
  (section 3, churn). The owner sees it in `brambled ctl <dir> made agent <owner key file>`, which
  lists each name with the bytes of its places and of its bucket. Quotas are B1's.
- **Visitors**, which differ by where the box runs:
  - *On wasmnet* (the scenarios), a made app is served through the way in as every app is: on the
    LAN, by its name. Whoever is on that LAN can reach what the agent wrote, and the agent can
    write any page.
  - *On `brambled`* there is no forward yet (0055: it is in no rung). A made app is reached only
    through a box's console, by `host visit`, as every app on `brambled` is. So only someone who
    can type into a box's console reaches it: the owner, and the kit's checks.

  Either way it cannot take a LAN name (no annotation), so it cannot answer as
  `noticeboard.local`. And no label of its own brings it another app's visitors (section 3).
- **The app network.** Its replicas reach their own box's store interface with their own key, so
  only their own bucket and their own keys in `apps` (`<name>-…`, `<name>.…`). They also reach
  the out side's second listener, where every request is refused. Nothing else.
- **The agent's bucket: no.** The made app's key names the bucket `<name>`, never `agent`. Its
  keys in `apps` start with `<name>`, which is longer than `agent-` and never covers the agent's
  own places or records.
- **The other way round, yes.** The agent's key reaches every made app's places and records in
  `apps`: that is how it writes them. It is "what it made is all it may change". It also reaches,
  through 0052's rule, any owner's app whose name starts with `agent-`. The owner should not name
  their own apps under the agent's name, and the removal leaves those alone (it removes only the
  marked ones).

## 5. The owner's one command

```sh
brambled ctl <dir> made agent <owner key file>            # lists: name, mark, replicas, bytes
brambled ctl <dir> made agent <owner key file> --remove   # removes all of them
```

The owner's key file is named as `ctl image` and `ctl put` name it. The tool signs each request
itself with that key, the way step 1c's part B makes those two commands sign theirs, so the key
never reaches the box. The command is built only that way: step 8's code follows part B's merge,
and has no stage that sends the key through the box's visitor. On Unix a key file that others can
read is refused, naming `chmod 600`, as for `ctl enter`.

What it lists, all by signed requests the store and node already answer:

- the names, from a listing of bucket `apps` under the prefix. Every apply writes its place before
  its Deployment, so every made app has keys there;
- for each name, `GET /_apps/<name>`, whose status line gains `made-by=agent` when the map marks
  it;
- the listing of bucket `<name>`.

It prints, for each name, the mark, the replicas, and the bytes of its places and of its bucket.
Names that nothing marks (an app that the agent removed, leaving its places) are listed too: they
are the churn of section 3.

What `--remove` does, in this order:

1. It lists those names, as above.
2. It deletes each marked Deployment by the owner's signed `DELETE /_apps/<name>`. A name whose
   Deployment is in the map without the mark is the owner's: the tool skips it, and says so.
3. It deletes, by the owner's signed `DELETE`s, every place and record in `apps` (`<name>-…`,
   `<name>.…`) and every object in the bucket of each name it did not skip. That includes a
   removed app's leavings, whoever made them: the owner names no app of their own under the
   agent's prefix.
4. It prints each name with the bytes it removed, and `made agent removed <k> apps`.

What it leaves:
- the agent itself, and its lineage, conversation and ledger (they are the agent's, in `agent`
  and `apps/agent.…`);
- every box's journal, with the `app-grant applied` and `refused` lines;
- the grant, which stays in the boxes' arguments until they restart without it.

Run while the agent runs, the agent may apply again, within the count, on its next step. So the
owner stops the steps first: `agent-down.sh`, or a restart without `--grant`.

*Not chosen.*
- A node command that deletes the objects itself. It would give the console a bulk-delete of the
  store that no other path has. The owner's deletes are ordinary signed writes, each journalled
  where a write is.
- The console's `app-delete` and a console listing. The console takes no key. The tool signs
  everything it changes, and the node journals each request as the owner's.
- A first stage that sends the owner's key through the box's visitor, as `ctl put` does before
  part B. Part B removes that path. A second command that hands the key to the box would undo it.

## 6. The checks

On wasmnet, in `scenarios/tests/agent.rs` (ignored, as every spike's scenario), with the mock,
twice per RNG seed, identical. In the Wan harness both boxes carry the grant, with `count=2` and
`replicas=2`:

- **An app of its own.** On a prompt, the mock's program writes a guest book's files and calls
  `apps.apply("agent-made-book", files, deployment)` with image `granted` and `replicas: 2`. Then:
  - the node journals `app-grant applied`;
  - the map holds the Deployment with `bramble/made-by: agent` and the runner's hash;
  - two replicas of the guest book start, one on each box, and both are ready, while the agent's
    two replicas run on;
  - one box unplugged, the guest book still answers from the other;
  - a visitor's note is posted to the guest book through the way in and read back;
  - the next step is told `previous.applied` with `201`.
- **Each bound tried by a program, refused and journalled** with its words, each a step of its
  own:
  - a name outside the prefix;
  - `agent-made-book-x` while `agent-made-book` is made (a name that nests);
  - a third app (over the count of 2);
  - `replicas: 3`;
  - another image's hash;
  - `steps=on`;
  - `provider` set;
  - a `bramble/lan-name` annotation;
  - a forged `bramble/made-by`;
  - labels and a selector of `app: noticeboard`;
  - a second label beside `app: <name>`;
  - `args`, and a container named otherwise;
  - a second port;
  - a field outside `bramble-apps`'s subset (`spec.strategy`), refused in its words;
  - `apps.apply("agent", ...)`, its own Deployment;
  - `apps.remove("noticeboard")`, an app the owner applied in the run.

  Each has its `app-grant refused` line, or for the unknown field the node's line of a refused
  Deployment, and the map is unchanged by it.
- **A made app's `fetch` out** is refused `403` (`http-out app=agent-made-book refused`).
- **The made app's key** cannot read `agent/…`: a program in the made app tries, and the store
  refuses.
- **A visitor's run** that calls `apps.apply` is refused by the runner, and nothing is applied.
- **Without the grant**, the same first program's apply is refused as today, "desired state is
  the owner's", and nothing is made.
- **Churn**: a program applies the guest book three times with changed files, removes it, and
  applies it again. Each apply is a step of its own. `apps` then holds four places of
  `agent-made-book`, the three old ones left, and the owner's listing names them with their bytes.
- **The owner's removal**: the owner's device, holding the run's owner key, sends the requests
  that `ctl made --remove` sends (the listing, the statuses, the signed deletes). The map, `apps`
  and the bucket then hold nothing of the made app, old places included, and the agent's lineage
  and ledger are whole.
- **A box started with a grant whose prefix covers a rule's app** stops, and says which rule (a
  `brambled` check, below).

On `brambled` boxes:

- **The rehearsal** (`agent-rehearse.sh`) gains a seventh task after the six: "Make a guest book
  as an app of its own." `agent-up.sh` gives all three boxes the grant (`count=3 replicas=2`),
  with the runner's hash it has just put. The mock's program applies with `replicas: 2`.
  `agent-check.sh made` finds both replicas ready, and posts a note to the made app through one
  box's `host visit`, which comes back through another's. One bound is tried and refused (another
  image). `brambled ctl <dir>/box1 made agent <owner key file> --remove` removes it all. Then the
  six tasks' checks still hold, and neither the made-up provider key nor the owner's key is in a
  file a box or a tool wrote.
- **`brambled`'s checks**, `tests/grant.rs`:
  - `--grant` refused for each malformed field;
  - a second `--grant` refused;
  - a prefix that covers an `--allow` rule's app refused at start;
  - the start line saying "a shortcut";
  - `ctl made` with a key file others can read refused, naming `chmod 600` (Unix), and with no
    eight characters of the owner's key in a line printed or a file the box wrote.

## 7. What stays open for the sound permission system (C1 on)

So that the shortcut is not mistaken for it:

- **An actor's identity.** The node knows "the agent" as the holder of a key it made for a
  replica of the app named `agent`. Any replica of any Deployment named `agent` is the agent:
  there is no identity across renames or images, and none of a person or a program. C1's actor
  is what the fabric knows a device to be.
- **A grant that is sealed and carried.** The grant is per box, by hand, in its arguments. A box
  the owner forgets is a box where the agent cannot apply. A box started with a wider grant is a
  box where it can. Nothing checks that the boxes agree.
- **A grant taken back while a box runs**, or expiring, or revoked across the mesh. Here it takes
  a restart, and what was made stays.
- **Approval per apply.** Nothing asks the owner. The bounds are the whole of the control.
- **Exact bounds across a cut.** The count is per box's view (section 3).
- **Room and memory.** No quota on a made app's bucket, and no bound on a replica's memory, for
  any app (section 4).
- **Made apps that make apps.** A made app cannot apply: no grant names it, and the box refuses a
  grant whose `app` is under its own prefix. A chain of grants is the sound system's.

## 8. Files, when it is built

Each core crate and component, one by one:

- `crates/bramble-access`: the app grant's line (`AppGrant`, version 1, canonical, vectors and
  laws), and `allows` taking a grant for `(Who::App, Act::Desire)`, its name check against the
  prefix. *The other pair touches this crate (step 1c's part B, the tool signing its one `PUT`).*
- `crates/bramble-apps`: the annotation's name, `MADE_BY = "bramble/made-by"`, beside `LAN_NAME`,
  and its value kept as the LAN name's is (`Deployment::made_by`), with the labels and selector
  kept for the node's closed check. The subset and its refusals do not change. *The other pair is
  in this crate.*
- `components/bramble-node`:
  - `src/config.rs`: the `app-grant` config line;
  - `src/clients.rs`: the desire from an app's key routed to the grant;
  - `src/apps.rs`: the checks of section 3 against the map (the closed shape, labels, names that
    nest), the mark written, the count, `made-by=` in an app's status, and the `app-grant` lines.

  Not `apphost.rs` and not `objects.rs` (the other pair's): a made app's replicas start as every
  replica does.
- `crates/bramble-box`: `Parts` gains the grant, passed to the node's config.
- `crates/brambled`:
  - `src/main.rs`: `--grant`, refused when malformed or covering a rule's app;
  - `src/ctl.rs`: `made <app> <owner key file> [--remove]`, on part B's signing;
  - `tests/grant.rs`.

  *The other pair is in `crates/brambled`, `ctl.rs` among it, and merges first: step 8's code is
  built on part B's merge.*
- `scenarios/src/meeting.rs`: the Wan harness's way to give boxes a grant.
- `scenarios/tests/agent.rs`: section 6's scenarios.
- `spikes/script`: the runner's `apps.apply` and `apps.remove` (the call recorded in a step's
  run, carried out after it, signed with the replica's key), and `previous.applied`.
- `spikes/seed`:
  - `seed/world.txt`, its six lines;
  - the host kit: `agent-up.sh`'s grant, `agent-check.sh made`, and the rehearsal's seventh task.
- `docs/protocol.md`: the app grant's line, `/_apps/` from an app's key, and `made-by=` in the
  status line.
- `docs/glossary.md`: app grant, made app.
- `AGENTS.md` and `public/AGENTS.md`: the new checks.
- `PLAN.md`: row 8's result.

None of these touches `web/` or the scenarios' images tests.

## As built (2026-12-12)

Where the code differs from the sections above, the code is this:

- **The image is any image a Deployment names**, a catalog name (`script:1`) or `sha256:` and 64
  lowercase hex held to that form, not only a hash. The scenarios run the runner by a catalog
  name (`book:1`), and the kit by its hash; the check is the same: `granted`, or the grant's own,
  written as the grant's.
- **`allows` is unchanged**: `(Who::App, Act::Desire)` is still `false`. The store interface asks
  the grant (`AppGrant::admits`) before `allows`, and only for `/_apps/`; a desire it admits goes
  to the node's checks marked with its maker. A box without a grant never asks.
- **The checks live in `components/bramble-node/src/made.rs`**, called by `apps.rs`. Their order:
  the parse (`bramble-apps`, `400` in its words, no `app-grant` line), the prefix, names that
  nest, a name present and not made by the app, the count, the replicas, the image, the port, the
  container, the env, the annotations, the labels. The words of each are section 3's, and "a made
  app runs at least one replica" for `replicas: 0`. An env key set twice is refused by
  `bramble-apps` itself, "... is given twice", before any check of the grant's. The node writes
  the Deployment it keeps itself, in one canonical text, and parses it again before it is put.
- **A status by the maker** of an app it did not make is refused as a delete is, "<name> is not
  one <app> made".
- **The lines** are `app-grant refused=yes app=.. op=.. name=.. reason=..` and `app-grant
  applied=yes app=.. name=.. made=<k>/<count>`. An apply taken is answered `200`, `applied=yes`,
  not `201`.
- **A grant whose `app` is under its own prefix** cannot be written: the prefix is `<app>-` and
  more, so the app is never under it.
- **The runner** refuses a call in a visitor's run as `script-refused call=apps.apply
  reason=not-a-step`, a proposal's word. `previous.applied` is `{call, name, status, line,
  refused}`, `refused` the `bramble-refused` words.
- **Found on the way, in the runner**: steps that follow each other within a second (a program's
  `{next: 100}`) wrote the seed's `state/last` with the same body. Same method, path, body and
  date (to the second) sign alike, and the node takes a signature once (0052): the second write
  was refused `403`, "this signature was taken already", and the step threw. The node's `http`
  line said nothing of why; it now carries the refusal's message, `why=`. The runner now sends
  every signed write with a nonce its signature covers, `?x-id=<n>`, the one query parameter the
  store takes on an object and ignores; no wait, and nothing of the signature changed in the node or
  in `bramble-access`. Desired state takes no query, so two identical applies in one second are still
  refused, in those words. *Not chosen*: waiting for the next second (it slows an ordinary second
  write, and a wait for the last request only missed the repeats with writes between them); a
  signed header (`x-bramble-nonce`), which is the better form for any client but changes
  `bramble-access`'s signer and its `SIGNED`, `Signature::fields`; left for when a client other
  than this runner needs it.
- **The scenarios' world.** In the Wan harness box 1 had an app host and no images. A replica
  placed there, the owner's agent's and a made app's alike, failed in the node's words (`no image
  "script:1" on this box`), and after three the app was `app-cannot-run` there, the reconciler
  trying again: the same for an owner's app and a made one, so the world's to change, not the
  grant's. The made-app scenarios give the runner a second catalog name, `book:1`, on box 0 and in
  an app space on box 1 (no way out there), and the grant `image=book:1`. The agent names
  `script:1`, which box 1 does not run, so the agent stays where its way out is, and a made
  app's two replicas run one on each box, each ready. A made app's request out is then refused
  in two words, by box: `403` from the out side on box 0, whose rule names no made app, and `500`
  "this app has no way out" from the runner on box 1, which has no rule at all and tells its
  replicas so (0075). The scenario asks each replica and holds each to its own. "One box unplugged"
  is the rehearsal's.
- **`ctl made`** (`crates/brambled/src/ctl/made.rs`) takes the prefix from the box: `host grant`
  on the console says the box's grant line, or `host app-grant none`. On boxes restarted without
  `--grant`, `--prefix <p>` names it; a prefix that covers the app's own name is refused. It lists
  bucket `apps` and each bucket by `GET`s with the query in the path, a page of 100 keys at a time
  (`max-keys`, `continuation-token`), and reads `<Size>`; the visitor (`bramble-client`) now sends
  a given signature on `get`, `head` and `delete`, not only on a framed put and an image. A name's
  state is `made` (marked `made-by=<app>`), `owner` (in the map without the mark, skipped by
  `--remove`) or `none`. It prints `made name=.. desired=.. replicas=.. places=.. place-bytes=..
  objects=.. object-bytes=..`, then `made <app> prefix=.. names=<k>`, or with `--remove` one
  `made name=.. removed=yes keys=.. bytes=..` a name and `made <app> removed <k> apps`. The node
  takes one signature once (above): a run waits for the next whole second before its first
  request, so that a run right after another never repeats one of its requests in the same second.
- **A visitor's run and the owner's removal on wasmnet** (added after the merge, in
  `a_visitor_makes_nothing_and_the_owner_removes_what_was_made`). A step makes the guest book, and
  the next proposes a version of the harness whose visitor's handler calls `apps.apply` (of
  `agent-made-visit`, a Deployment that passes every bound) and `apps.remove` (of the guest book).
  A visitor asks each twice: four `script-refused ... reason=not-a-step` lines, no `app-grant` line
  but the step's one, nothing new in desired state, the guest book still served. Then the owner's
  device, holding the run's owner key, sends signed requests to the store interface: the guest
  book's status (`made-by=agent`), the listings of its place in `apps` and of its bucket, the
  delete of the Deployment, of the place's three files and of the note in the bucket. After them
  nothing of it is listed, and the agent's Deployment, pointer, place and bucket are there. That
  device's lines are written ahead: the scenario knows the place's keys from the files and checks
  that the listing names exactly those keys. It does not find the names by their mark or walk pages
  as `ctl made` does, and old places of a churned app are not in it. That finding and walking is
  checked by `brambled`'s `tests/grant.rs` alone.
- **The kit**: `agent-up.sh` gives the three boxes `--grant "app=agent prefix=agent-made- count=3
  replicas=2 image=sha256:<the runner's SHA-256>"`, the hash taken from the file before the boxes
  start (`ctl image` names the image by the same hash), and checks each box's `host app-grant`
  line. The seventh task's prompt names the app and its two routes (`agent-made-book`, `PUT
  /notes/<name>`, `GET /notes`), which `agent-check.sh made` uses. The rehearsal adds three answers
  (17 in all, the allowance 17 × 1,500 tokens), lists and removes the app with `ctl made`, and
  searches the run's files for the owner's key as well as the made-up one. After the removal it
  does not run the six tasks' checks again, as section 6 planned: each holds right after its own
  task, and once `back` has gone to generation 4, whose page is generation 3's (the guest book
  changed only `server.js`), the page's foot rightly names 3: by the rehearsal's own answers `foot`
  cannot hold there. It checks instead that the removal left the agent untouched: its page,
  generations and ledger read the same before and after, and so do the keys of its bucket and of
  `apps` but the made app's (an unsigned listing from the box's LAN).
- **Found on the way, in the deploy** (the coordinator's cold failure): `bramble-deploy` took any
  answer but `200` to its place's manifest as "not built". In the failing run box 1 had written the
  place's four files, each `safe` on boxes 2 and 3 and dropped from its own disk by placement, then
  taken the runner's 15 MiB image and started a replica, and then lost both links at once (`health
  ... state=suspect` for both peers, `link-down`, both peers seeing box 1 suspect at the same
  moment): its `GET` of the manifest was answered `503 ObjectUnavailable` ("no reachable box has
  its bytes now"), and both links came back within seconds. The deploy now asks again, a second
  apart, while the store answers `503` for the manifest, the failed record or a file's head, for
  up to `BRAMBLE_UNAVAILABLE` seconds (default 30), each wait said on stderr. Why box 1 lost both
  links at once is not answered here; that it was box 1's side (both its peers at once, right
  after it compiled and started the supplied image on its one thread) points at the parked freeze
  of a box's loop, in the parking lot.

## For the owner

The owner, 2026-12-12: points 1 and 2 stand as written ("Fine").

1. **A shortcut that goes out with the next export.** The node, `bramble-access` and `brambled`
   gain an argument (`--grant`), a config line and a check that call themselves a shortcut. They
   are inert without `--grant`: no grant, no apply from an app's key, as today.
   A cargo feature that a release does not build (as `probe` is) would keep `--grant` out of
   release archives. But the node's and `bramble-access`'s code would ship all the same, since the
   node component is one for every build. And the kit, which runs on a packed archive, would need
   a build of its own. So I would keep the argument, printed as a shortcut at every start.
2. **The kit's numbers**: `count=3`, `replicas=2`, prefix `agent-made-`, the runner's own image.
   Each is a start-up field, changed by a restart without a build.
3. **Who can make the agent apply.** Whoever can write to the agent's page can have it make apps,
   within the bounds: in the kit, this machine (0076's 3b). The bounds are the whole of the
   control. Nothing asks the owner before an apply.
4. **What was made outlives the grant.** A restart without `--grant` stops new applies. It leaves
   the made apps running, their places, old places and buckets, until
   `brambled ctl <dir> made agent <owner key file> --remove`.
5. **Room is the only bound on churn**: about 1 GiB of old places an hour at the kit's rule in
   the worst case, kept until the owner's removal (section 3).
6. **A made app is reached on `brambled` only through a box's console** (`host visit`), until a
   forward exists (0055). On wasmnet's LAN it is reached by its name.
7. **No owner app under the agent's prefix**: the agent's key reaches it, and the removal clears
   the leavings of any name there that the map does not hold as the owner's.
8. **The words**: app grant, made app.
