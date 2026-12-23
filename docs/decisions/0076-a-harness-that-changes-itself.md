# 0076. A harness that changes itself: the seed, its steps, its generations, and the owner's kit

Status: proposed, 2026-12-12, read and amended the same day (what the box does not bound, in
dollars, and the token allowance; who can make the agent spend; the replica's key out of the
script's reach, shown; the lineage's names; the version `2026-10-21`'s answers; the rehearsal on
Windows; a double start shown), for steps 5, 6 and 6b of the route to a first agent and the kit of
step 7 (`PLAN.md`: "The seed: an answer that is a program", "It changes itself, and comes back",
"The generations of the harness, read", and "The owner's first live task", whose run stays the
owner's). A spike's record: its code is under `spikes/seed` and in `spikes/script` (the runner),
its scenarios are ignored, and what it puts outside `spikes/` is a scenario file and the
glossary's words. Written before the code. Builds on 0042, 0046 and 0047 (the script runtime, an
app place, the pointer and the going back), 0052, 0073 (the runner on a release, its waits),
0074 (one key at the way out) and 0075 (a script asks out). Rungs A2, A5, A6 and A10 of the
programs ladder, each in the slice the route takes. New words, in the glossary in the commit that
first uses them: **harness**, **seed** (of a harness), **step**, **generation** (of a harness),
**lineage**, **usage ledger**. "Seed" and "generation" already name a grant and a place of boxes:
each new sense is written with its qualifier, as "ground" is.

## Context

The owner's aim (2026-12-11): a program that calls a model, written as a small harness the model
may rewrite, on three `brambled` boxes of one machine; a prompt typed into its page goes to Claude
with no tool in the request, the answer is JavaScript and is run, what it returned is the next
input, and the runner brings back the version before when a new one fails. On 2026-12-12: "let's
prep for a real provider run", and "it would be nice if we can also inspect the generations of the
harness code". What exists after 0075: a script can ask a host its box's owner allowed, one request
a run, the provider's key put on at the edge. What does not: anything that runs without a visitor,
a notion of a step, a way for a script to write a version of itself, a record of its versions it
cannot touch, and anything the owner can run against the real provider.

Two rules hold throughout, and the checks show them:

- **Nothing of this spike ever sends a request to a real model provider.** Every check's provider
  is a mock. The live form refuses before it starts anything unless the owner set
  `BRAMBLE_LIVE_RUN_SPENDS_MY_ACCOUNT=yes` by hand, and no script reads a key: the owner puts it on
  each box with `brambled ctl <dir> secret`.
- **What no version can do**: raise its own budget, widen its rules, apply a Deployment, write the
  lineage, remove a generation, change the runner. Each is out of a script's reach by construction
  (below), and an attempt is refused and journalled.

## The answer in brief

- **The runner runs steps.** A Deployment of the script runtime in **agent mode**
  (`app.bramble-app-script.<name>.steps=on`) runs its app script's **step** handler with an input,
  outside any visitor request, under the same miss-and-run-again model (0046, 0075); a step's result
  names the next (`{in_ms}`) or none. One replica of the two runs the steps, the one holding the
  step lease; the other serves the page. A step that did not finish (a loop the replica's fuel
  stopped, a box lost) is not run again: the next step is told so.
- **The seed** is the app's own files: `server.js` (well under a hundred lines: the page's two
  endpoints, the step handler, `infer`, `execute`, `say`), `world.txt` (about two hundred words,
  sent as the system prompt) and `index.html` (the page, with one small control). Each step: read
  the state, ask the model once, run the answer, store what came back, name the next.
- **The request** is the provider's, raw HTTP, as Anthropic's documentation gives it now:
  `claude-opus-5-5`, effort set, no `tools`, no sampling field, no thinking field, the refusal
  fallback on, built anew each step from stored state with no assistant turn replayed;
  `stop_reason` read before any text.
- **A version writes the next one through the runner** (`generation.propose(files, note)`): the
  runner builds the new app place, writes its lineage record and moves the pointer; the replicas
  follow it with quick waits. The runner goes back by itself when a new version does not load, or
  its steps throw or end at their limits twice in a row, and says why in the next step's input and
  in the lineage.
- **The lineage** is the runner's, in the places bucket beside the pointer: one record a generation
  (number, place, hash, parent, who wrote it, when) and one a change of its outcome. Read three
  ways from one implementation: the runner's own endpoints `/_runner/generations`, `.../<n>/<path>`
  and `/_runner/diff?a=&b=`; a host command, `bramble-agent <box> generations|files|diff|usage`;
  and on the agent's page a small control that opens the same in a dialog.
- **A usage ledger** the runner writes for every request out: step, generation, status, bytes,
  time, and the answer's `model`, `stop_reason` and `usage` copied as they came; read by
  `bramble-agent usage`, to set beside the Console's figures. From it the runner counts a
  **token allowance**, the owner's setting, past which it makes no request out. What one request
  costs the box does not bound (the program writes the body); the workspace's spend limit does.
- **The kit**: `agent-up.sh` (three boxes from a release, the runner and the seed applied, what to
  type printed), `agent-rehearse.sh` (all of it against a TLS responder on the loopback address
  that answers as the provider's documentation says: the check), the live form (`agent-up.sh
  live`, the owner's alone) and `CONSOLE.md` (what to do in the Console first, and how to take the
  key back).

## 1. Steps: what runs them, and when

**A step** is one run of the app script's handler on a request the runner makes up (A2's "run that
names what runs next", in the slice the route needs): `POST /_runner/step` with the field
`bramble-step: <n>` and the input as its JSON body. The script tells a step by that field, in the
one handler it gives `host.serve`. (As built: not a `host.step` of the prelude's, as this record
first said, since codelib's `host` is frozen and `host.serve` takes one handler; the made-up request
asks nothing new of the engine.) The runner strips the field from every visitor's request, and a
visitor's request for `/_runner/step`, with the field or without, is answered `404` by the runner
and runs nothing: no visitor makes a step run or writes its input. The runner calls it as it calls a
visitor's handler (through the engine's `incoming-handler`), so every rule of a run holds: store
reads and requests out end the run and the next run gets them, writes are made after the last run,
at most 32 runs. Its input is JSON the runner writes:

```json
{"step": 7, "generation": 3, "previous": {"outcome": "done", "result": "..."},
 "settings": {"provider": "https://api.anthropic.com/v1/messages", "model": "claude-opus-5-5",
              "effort": "medium", "max_tokens": 16000},
 "allowance": {"tokens": 1000000, "used": 41250}}
```

`allowance.used` is the runner's count (section 6); once it reaches `tokens`, the input says
`"spent": true` and the runner makes no request out for this Deployment.

`previous.outcome` is `done` (with the result the last step returned), `threw` (with the error's
name and message), `no-answer` (the step returned nothing a result can be), `unfinished` (its
replica stopped before it ended: fuel, a lost box, a version change), or `gone-back` (with the
generation gone back from and why). The **result** is JSON the script returns: `{"next":
{"in_ms": <0 to 3,600,000>}, "result": <text of at most 64 KiB>}`, or `{"next": null, ...}` to
rest until the page wakes it (below). Anything else is `no-answer`, and the next step runs after
`step-every-ms`.

**When.** `next.in_ms` from the step's end, by the replica's clock (virtual in the scenarios). A
step that rests, or waits, is woken early when a replica serves a visitor's request whose run
wrote to the bucket (a message posted): its own at once, the other's by a record
`apps/<app>.wake/<replica>` the stepper looks for each second, so a person is answered without the program polling the
model; a program that wants to poll its bucket can, with steps that ask nothing out (a store read
costs no money). The settings come from the Deployment's `env`, the owner's alone:
`steps=on`, `provider`, `model`, `effort`, `max-tokens`, `step-every-ms` (default 2,000),
`max-steps-an-hour` (default 120), `max-step-failures` (default 2), `token-allowance` (default
1,000,000; section 6). The runner passes them in every input; nothing a version writes changes
them. `model`, `effort` and `max-tokens` are what the seed is told to ask for, not what the box
enforces: section 4 says what that means.

**Which replica.** The runner's Deployment keeps two replicas, so the page answers while one
changes; steps run on one. Each replica writes `apps/<app>.alive/<replica>` (its time) every 5 s;
the **stepper** is the replica with the lowest name among those alive within 15 s that serve the
pointer's place. Before step `n` the stepper writes `apps/<app>.steps/<n>.start/<replica>`
(waiting for `safe`) and lists `.start/`; a record of another replica there means the step is that
one's, and it yields. When the stepper is gone (its box stopped), the other takes the lease after
15 s and reads the last step's records: a step started with no `done` record is `unfinished`, and
the replica that finds it writes its `done` record, saying so. A step's records are
`apps/<app>.steps/<n>.start/<replica>`, `<n>.done/<replica>` (the outcome, the generation, the
failures in a row) and, when the runner went back after it, `<n>.back/<replica>` (the generation
gone back to); `<n>` is ten digits, so the records list in order.
**Without `cas` a step can run twice**: two replicas that see different alive sets (the 1 s it
takes a record to reach the other box, or a cut) may both start step `n`; both start records stay,
so it is seen, never silent, and each made its own request out (said in the lineage and the
ledger by replica). The owner's three boxes on one machine make that window about a second. No
record either may write has a name the other could write too (the start records, the lineage's
records and the ledger's lines each carry the replica or the place in their names: sections 5 and
6), so a race leaves both records and never replaces one with the other.

**What a step that did not finish becomes.** It is not run again: it may be the step that loops,
and running it again would spend again. Its answer out, if one came, is lost with the replica
(the runner keeps answers in memory only, 0075's last "not chosen"); its ledger line says the
request was made. The next step's input says `unfinished`.

## 2. The seed

The seed is three files, the app's own, replaceable by any version:

- **`server.js`**, well under a hundred lines: `GET /messages` (the conversation, from
  `messages/` in the bucket) and `PUT /messages/<id>` (a person's message, written under its own
  key, 0028's rule); and the step handler, with four helpers in the same file:
  - `infer(context)`: the request of section 3, made with `fetch` to `settings.provider`; returns
    the program's source, or a sentence saying why there is none;
  - `execute(source)`: runs it as `new Function("store", "fetch", "say", "input", source)` under the
    app's own grants and no more (the same engine, the same `store`, the same `fetch` through the
    same rules), returning what it returned, or the error it threw;
  - `say(text)`: a message from the program, `messages/<ms>-program-<step>` (a person's is
    `messages/<ms>-person-<id>`: thirteen digits of the time first, so the conversation lists in
    order);
  - the step: read the state (`state/last`, unread messages, its own file list), build the
    context, `infer` once, `execute` the answer, store the result as `state/last`, return the next.
- **`world.txt`**, about two hundred words, sent as the system prompt and kept stable: what it is
  (a program on a small mesh of the owner's boxes); that every answer is JavaScript and is run;
  what `store`, `fetch`, `say` and `input` do and their limits; that a run is cut short and run
  again at each first read and each request out, so it must do the same things up to there (no
  time or random value before them); that its own files are `server.js`, `world.txt` and
  `index.html`, read with `generation.files()` and changed only with `generation.propose(files,
  note)`, after which the next step runs on the new version, and the runner brings back the
  version before if the new one fails twice; that each request is built anew from what it stored,
  with no earlier answer replayed (section 3); and that a result of more than 64 KiB is cut.
- **`index.html`**: the conversation and one text field, nothing explained on the page; one small
  control (a "generations" button in the page's corner) that opens a dialog with the list and a
  difference (section 5). Checked at a phone's width, by a screenshot in the guest.

The seed's own `CLAUDE.md`-like text is `world.txt`; nothing else tells the model what it is.

## 3. The request to the provider, and its answer

Taken from Anthropic's API documentation as the `claude-api` reference gives it on 2026-12-12 (its
raw HTTP examples and its sections on Claude Opus 5.5), not from memory:

```http
POST https://api.anthropic.com/v1/messages
content-type: application/json
anthropic-version: 2026-10-21
anthropic-beta: server-side-fallback-2026-07-01

{"model": "claude-opus-5-5", "max_tokens": 16000,
 "output_config": {"effort": "medium"},
 "fallbacks": "default",
 "system": "<world.txt>",
 "messages": [{"role": "user", "content": "<the step's context>"}]}
```

- **Model** `claude-opus-5-5`, the id exactly, from the Deployment's `model`.
- **The version field: `anthropic-version: 2026-10-21`**, the current version in the reference's
  raw HTTP examples and its table of required headers (chosen 2026-12-12 over `2023-06-01`, the
  version it migrates from). Its migration section names five changes, read for what the seed
  sends and reads: a sampling field is a 400 (the request sends none); a `document` block in an
  `assistant` message and a `text` block with `citations` in a `user` message are 400s (the request
  has neither); the Admin and Enterprise Analytics APIs lose duplicate fields (not called); and the
  SDKs' own changes, among them an API key sent as `Authorization: Bearer` (no SDK here: raw HTTP,
  and the reference's required headers for raw HTTP on this version still name `x-api-key`).
  **Nothing it changes is in what the seed reads**: the message's `content`, `stop_reason`,
  `stop_details` and `usage`, and the error body `{"type": "error", "error": {"type", "message"},
  "request_id"}` are the same on both versions, and the mock answers them as the reference shows
  them for `2026-10-21`. One thing the reference's error table says that the seed uses: a `429`
  (`rate_limit_error`) is either too many requests or a monthly spend limit reached.
- **No `tools`, no `temperature`, `top_p` or `top_k`, no `thinking` field.** On this model thinking
  is always on: `{"type": "disabled"}` and a budget are each a 400, and an omitted field is
  adaptive. Thinking blocks come back with an empty `thinking` text under the default display; the
  seed takes the `text` blocks and ignores the rest by type, never by position.
- **Effort** set explicitly, `medium` (this model's default; the reference: start at `medium`,
  test neighbouring levels, reserve `xhigh` and `max` for measured gains). The Deployment's
  `effort`.
- **The refusal fallback is on**, as the reference says to include it by default for this model:
  the beta header and `"fallbacks": "default"`, which retries a policy decline on the model
  Anthropic recommends for its category, inside the same call. What it changes: a fallback's tokens
  are billed at the fallback model's rates; the answer may hold a `fallback` content block (the
  seed ignores it by type); the top-level `usage` covers only the attempt that produced the answer,
  and `usage.iterations` every attempt, so the ledger keeps `usage` whole and the allowance counts
  every attempt (section 6). A refusal on the final answer means the whole chain refused; it may
  name `stop_details.recommended_model`, which the seed says and does not act on. On by the
  orchestrator's reading of 2026-12-12, stated for the owner (3).
- **No assistant turn is replayed.** Each request is one user message built anew from what the
  program stored (its last result, the unread messages, the generation it runs on), and the system
  prompt is `world.txt` as the generation has it. Claude's thinking blocks are bound to the
  conversation that made them, and a request that replays edited history can be refused; a request
  that replays nothing has no such question. The request sets no `cache_control`, and two hundred
  words are under the smallest prefix the provider caches, so the ledger's cache counts will read
  zero. This is the seed's way, not
  the runner's: `world.txt` says it, and a version that wants to keep a conversation must replay
  its assistant turns unchanged and append-only, which `world.txt` says too.
- **`max_tokens` 16,000 and the rule's wait 300 s.** The reference's default for a request that is
  not streamed; it counts the thinking with the reply. The reference gives no speed, and says only
  that a request on a hard task can run minutes: 300 s holds 16,000 tokens at 55 a second, an
  assumption the mock cannot test and the owner's first live run measures (the ledger keeps each
  request's time). Its JSON is tens of KiB, far under the way out's 1 MiB. Past 300 s the node answers `504`
  (0075, 3): the seed says "the model did not answer within 300 s" and the next step is told; the
  provider may still have billed the work, which the ledger cannot show and the Console can.
- **What the seed reads, in order.** The HTTP status first: `200`; `429` (`rate_limit_error`,
  with `retry-after`: the next step after that many seconds; without it, a spend limit perhaps:
  said, and the program rests until a person writes); `529` (`overloaded_error`: after 30
  s); `400` (`invalid_request_error`: said whole to the person, since the request is the program's
  own and a version may have broken it); any other status said with its `error.type`. Then, on a
  `200`, `stop_reason` before any text: `end_turn` runs the text; `refusal` runs nothing and says
  so with `stop_details.category`; `max_tokens` runs nothing ("the answer was cut at max_tokens")
  and tells the next step; any other value is said. Then the text blocks, joined, with one code
  fence around them taken off.
- **The node's refusals** reach the seed as answers too (`403` not allowed, `429` over the cap,
  `504`, each with `bramble-refused`): said as they came.

## 4. Generations: a version writes the next one, and the runner comes back

**Writing.** `generation.propose(files, note)` (the prelude's, over a runner call `wasi02` keeps
as it keeps writes) takes the whole set of files of the next version (at most 64, each at most
1 MiB, 16 MiB together; `server.js` among them) and a note of at most 512 bytes. It is made after
the step's last run, as writes are, and only by a step (a visitor's request that proposes is
refused). The runner then, as `bramble-build` and `bramble-deploy` do (0047, 0073) but signed with
the replica's key, which 0052 gives an app for `apps/<app>-*` and `apps/<app>.*`:

1. writes the app place `apps/<app>-<id>/` (`<id>`: twelve hex digits of the SHA-256 of the
   manifest's file lines, 0073), each file waiting for `safe`, the manifest last; a place already
   whole is not written again;
2. writes the generation's lineage record (section 5), `by program step <n>`, its parent the
   generation that proposed it;
3. moves the pointer, with a deploy named `<step>-<id>`;
4. returns, and the step's result goes to the next step, which the new generation runs.

**Following.** The replicas follow the pointer as 0047 says, one after the other, each by ending
itself. In agent mode the runner's waits default to the quick ones of 0073 (`pointer-every-ms=250
first-wait-ms=250 first-spread-ms=1000 settle-ms=1000`): one machine, and an agent waits for each
of its changes.

**Coming back.** A generation is **good** once a step of it finished (`done`), and the runner
writes `apps/<app>.good` then, not when a replica loads it (0047 wrote it at the load; in agent
mode a load leaves a `good` that is there unchanged and writes one only where none is, so the seed
is good before its first step). It goes back to the
last good generation, by writing the pointer back (deploy `back-<step>`) and the outcome in the
lineage, when the new one:

- does not load (0047's case: its first replica writes `<place>.failed` and its successor serves
  `good`; the runner now also moves the pointer back, so the other replica does not try it);
- has `max-step-failures` steps in a row (default 2) that `threw`, gave `no-answer`, were
  `unfinished` or `mismatch`ed (0075);
- and in every case, the next step's input says `gone-back` with the generation and the reason.

State is the bucket's and stays: what an earlier generation stored is read by the next and by the
one gone back to. What coming back is not: it undoes nothing a version did outside its files (a
message sent, a request made), and a version that works and is worse is not caught.

**What no version can do, and how each is out of reach.**

| attempt | why it cannot | what is journalled |
|---|---|---|
| raise its own budget (`max-steps-an-hour`, `token-allowance`, the rule's cap) | the settings are the Deployment's `env` and the node's start-up arguments; a script reaches neither; the allowance is counted by the runner from the ledger, which no script writes | a `fetch` towards the box's console, store interface or `/_apps/` is refused at the node (`http-out app=<n> refused=not allowed`) |
| widen its rules | rules are `brambled --allow` arguments (0074); nothing a device sends becomes a rule | as above |
| apply a Deployment | desired state is the owner's (0052): the store interface takes `/_apps/` from the owner's signature only, and a script's `fetch` does not reach the store interface at all | as above |
| write the lineage, remove a generation, move the pointer by itself | `store` reaches the app's data bucket alone (0046); the lineage, the places and the pointer are in `apps`, written only by the runner with the replica's key | a `generation.*` or runner call that is not `files` or `propose` is refused, `script-refused call=<name>`; a key outside the bucket is refused `bad-args` (0046) |
| change the runner | the runner is an image applied by the owner by its hash (0073); no script reaches the store's `_images/` or the console | as the first row |

Each row is a step of the scenario of section 7: the mock's program tries it, and the check reads
the refusal in the journal and the setting unchanged.

**What the table rests on: the script never holds its replica's key.** The runner signs every
store request, every request out and every write of the lineage, the places and the pointer with
the replica's key; the script is given `access-key-id` among its facts and never the secret
(`secret-access-key` is taken out before `host.input` is made, and nothing of `wasi02`'s surface,
its environment, its arguments or its preopens holds it). A script that held it could sign what
only the runner may. Section 7 shows it: a program that reads everything it can reach finds no
byte of it.

**What the box does not bound.** The rule reads a request's method, destination, size and count,
never its body. The program builds its own body, so a version can name another model than the
Deployment's, a larger `max_tokens` (up to the provider's largest output), fast mode, server tools
(web search, code execution) or a fallback array: the Deployment's `model`, `effort` and
`max-tokens` are what the seed is told, not a bound. "Cannot raise its own budget" is true of the
rule's cap (60 requests an hour), the steps an hour and the token allowance; it is not true of what
one request costs. The worst one request can cost, from the reference's prices of 2026-12-12: the
dearest rate it lists for a plain Messages request (Claude Fable 5.2 in fast mode, $16 in and $80 out
per million tokens), its largest output (128,000 tokens, $10.24) and the rule's largest request
(256 KiB, at most 262,144 tokens in, $4.19): **about $14.40 a request, about $870 an hour at the
cap**, before server tools' own prices and fallback attempts, which add to it. A request that runs
past the rule's 300 s is answered `504` by the node and may still be billed. So **the workspace's
spend limit in the Console is the real ceiling** (`CONSOLE.md` says so first), and the box's own
meter, below, is the cheap one in front of it.

**The token allowance.** A Deployment setting, the owner's: `token-allowance` (tokens, default
1,000,000). Before every request out of any run, the runner sums what the answers' `usage`
reported in the ledger's lines of this Deployment (section 6); when the sum has reached the
allowance it makes no request out: the run's `fetch` gets an answer from the runner itself, `429`
with `bramble-refused: this Deployment's token allowance is spent`, the replica writes the line
`script-out refused=allowance used=<n> allowance=<m>`, and the next step's input says `"spent":
true`. Visitors are served as before. Counted by the runner, not by any version: a version that
stops reading the ledger or names a cheaper model changes nothing. In agent mode a replica has at
most one request out in flight (another run's waits behind it), so the count overshoots by at most
the requests in flight when the sum passes the allowance, one on each of the agent's two replicas
(the page's replica may ask out too), and one more made by a replica in the second before the other's
last ledger line reaches it: three requests, at the worst prices above about $43 over. A Deployment
applied with other settings (a larger allowance, say) starts a new count; the same one applied
again does not.

## 5. The lineage, and reading it

**Where and what.** In the places bucket (`apps`), written by the runner alone:

```text
apps/<app>.lineage/<n>-<id>                           the generation, written once
apps/<app>.lineage/<n>-<id>.outcome/<at>-<replica>    each change of its outcome, written once
```

`<n>` is the generation's number, one more than the highest the writer listed, and `<id>` its
place's id. Without `cas`, two steppers in a race can both take number `n`, for different places
(or the same): their records then have two names, both stay, and the list shows two generations
numbered `n`, said as a race (`/_runner/generations` marks them `race`); a record is never replaced.
The same place proposed twice under one number is the same name and the same bytes but for `at`
and `by`: the second writer reads the record first and does not write it again. An outcome
record's name carries the replica that wrote it, so two never share one either. Wherever a
generation is named by number alone (`files 3`, `diff 2 3`), a number that two records hold is
refused in words naming both ids, and `<n>-<id>` names one.

```text
bramble-generation 1
number 3
place apps/agent-4e1f0c9a2b7d/
parent 2-9c0b1d2e3f4a
by program step 7 replica agent-1-0
at 1767225646000
note <the note, as given, its bytes outside printable ASCII as \xNN>
```

`by` is `seed` (the first place a runner serves with no lineage yet: the owner's deploy of the
seed), `owner` (a place the owner deployed later with `bramble-deploy`), or `program step <n>`.
An outcome record's body is `active`, `replaced by <m>-<id>`, `gone-back <reason>`, or `good`. Nothing
removes either kind: no generation is deleted at this stage (0047, section 9's sweeper stays a
later rung). A generation's name is its place's id, so "a generation's files hash to its name" is
a check anyone can make: the manifest's file lines hash to the id, and each file to its line.

**The runner's endpoints** (answered by the runner itself, before the app's assets and script, so
no version can change or remove them; `GET` only; no secret in any of them):

| path | answer |
|---|---|
| `/_runner/generations` | the list as text, one line a generation: `<n>-<id> parent <name or none> by <by> at <ms> outcome <its last outcome>`, a field one word (`by program-step-7`, the record's `program step 7` with dashes), `race` after it when two hold one number |
| `/_runner/generations/<n>` or `.../<n>-<id>` | that generation's manifest |
| `/_runner/generations/<n>/<path>` or `.../<n>-<id>/<path>` | one of its files |
| `/_runner/diff?a=<n>&b=<m>` or `/_runner/diff/<n>/<m>` (a path with no `=`, for a client that reads `key=value` words as options) | the line difference of every file between two generations, in the unified form, `--- a/<path>` and `+++ b/<path>` |
| `/_runner/usage` | the usage ledger as text, one line a request out |

The difference is one small line diff in the runner (a longest-common-subsequence table, bounded at
4,000,000 cells, a hundred lines of Rust, with laws in
`spikes/script/http`'s tests: the difference applied to `a` gives `b`; a file against itself is
empty). Every other path under `/_runner/` is `404`.

**On the host**, `spikes/seed/host/bramble-agent <box dir> generations | files <n> [<path>] | diff
<a> <b> | usage | get <path>` (and, for the conversation, `say <text>` and `messages`, the page's own two
endpoints) asks those endpoints through the box's visitor (`host visit`, 0073's reads) and
prints what they answer. One line of shell a command; no second diff.

**On the page**, the seed's control opens a dialog that asks the same endpoints and shows the list
and, for two chosen rows, the difference. A version can remove the control from its page; the
endpoints stay, and the host command reads them.

## 6. The usage ledger

For every request out a replica makes, the runner writes one line to
`apps/<app>.usage/<deployment>/<step>-<k>-<replica>` (written once; `<k>` counts that replica's
requests in the step, or in the visitor's request for a page's request out, `v<serial>`; the
replica in the name means two replicas never write one name). `<deployment>` is twelve hex digits of
the SHA-256 of the Deployment's settings as the runner was given them, so a Deployment applied with
other settings starts a new directory and a new count. Each line holds the step and generation, the target
(`scheme://host:port`), the status, the bytes each way, the time, and, when the answer is JSON with
these fields at its top, its `model`, `stop_reason` and `usage` object copied as they came (at most
4 KiB; `usage.iterations` with it, so a fallback's attempts are counted). Nothing of the request
and no other part of the answer. Provider-agnostic in what it keeps, the runner's in who writes
it: a version that stops recording its usage changes nothing here. `bramble-agent usage` prints
the lines and their sums of `input_tokens`, `output_tokens`, `cache_creation_input_tokens` and
`cache_read_input_tokens` by generation, to set beside the Console's figures for the workspace.

**The count the allowance reads** is the runner's, over this Deployment's directory: for each line,
the four counts summed over each entry of `usage.iterations` when the answer had them (the
per-attempt figures, a fallback's included), else over the top-level `usage`. A line whose answer
had no `usage` (a refusal by the node, a `429`, a `504`) counts nothing: what a `504`'d request
cost the provider's side is the Console's to say. Each replica lists the directory before its
request out and keeps what it read, reading only lines newer than its last list.

## 7. The checks

**On wasmnet, twice per seed, identical** (`scenarios/tests/agent.rs`, ignored: it needs
`spikes/script` and `spikes/seed` built). The world of `app_script`'s scenarios, every box with
0074's edge and the made-up key on its disk, the rule of 0075 for the app, and **the mock
provider** on the stand-in network: a component of `spikes/seed/mock`, its answers a script the
scenario gives it, in order. On every request it asserts, and journals each assertion: the path
`/v1/messages`, `content-type`, the version field the scenario names, the beta header and
`"fallbacks": "default"`, the model id, `max_tokens`, `output_config.effort` present, no `tools`,
no `temperature`, `top_p`, `top_k`, no `thinking` but `{"type": "adaptive"}` if present, a system
prompt and one user message, the made-up key in `x-api-key` and no other credential field; and
what the scenario says that request's context must hold (the last step's error, say). It answers in
the documented shape: `id`, `type: message`, `role`, `model`, a `content` array beginning with a
`thinking` block whose text is empty and then a `text` block, `stop_reason`, `stop_details`,
`usage` with its four counts; or, as the script says, a `refusal` (with `stop_details.category`),
a cut answer (`max_tokens`), `429` with `retry-after`, `529`, a `400`, each with the API's error
body (`{"type": "error", "error": {"type": ..., "message": ...}, "request_id": ...}`).

- **Step 5** (A5's scenario): a person's message posted on the page; the mock's three answers,
  each a program, run in three steps: one reads a file of the bucket, one writes one, one says
  "done"; a visitor reads the program's message. An answer that does not parse and one that throws
  come back to the mock as the next input, and the app goes on; one that loops ends its replica
  (fuel) and the next step is told `unfinished`. A refusal, a cut answer, a `429` (the next step
  after `retry-after`), a `529` and a `400` each said, the app going on. No request carried
  `tools`; every request was what the mock asserts.
- **Step 6** (A6's): on the mock's word the program rewrites its `server.js` (a changed answer to
  `GET /messages`) and the new generation answers the page; a version that throws at load, and then
  one whose steps loop, are each gone back from within the stated bound (two steps, or one failed
  load), with the reason in the next input; what the earlier generation stored is read by the later
  ones; the page answers every visit throughout. Each row of section 4's table is tried by a
  program and refused and journalled, and the settings read unchanged after.
- **Step 6b**: after the program rewrote itself twice and one version was gone back from, the list
  names four generations (the seed; two by the program, the first replaced; one gone back from)
  with their parents and outcomes; the difference between two is the lines the program changed; a
  generation's files hash to its name; a version that writes to the lineage or removes a generation
  is refused and journalled.
- **The allowance**: a Deployment with a small `token-allowance`, the mock reporting large `usage`
  (with `iterations`); the request after the sum passes it is refused by the runner, never reaching
  the node (the node's lines and the mock's count show it), the line `script-out
  refused=allowance` journalled, the next step's input `"spent": true`, and the page answering
  every visit after.
- **A double start, shown once**: the two replicas' boxes cut apart across a step's start (the
  harness places a cut at a virtual instant, and the step's start is at a virtual instant the
  scenario reads from the journal), so both start it: both start records stay, the ledger shows two
  requests of that step, one by each replica, the mock saw both, and after the heal the next step
  is told. If the cut cannot be placed that finely, this stays a stated limit of the check, in
  this record.
- **The proof of 0074, kept for the new paths**: no byte of the made-up key in a replica's lines,
  any request or answer of a script, the bucket, the lineage, the ledger, or a capture of the app
  segment; only on the edge's way to the mock.
- **The replica's key out of the script's reach**: a program the mock sends reads everything it
  can reach (every global and its properties, `host` and `generation` and their members,
  `host.input`, the engine's environment and arguments, every key of the bucket, `generation.files()`)
  and returns it whole; neither its result, nor any run's output, nor anything stored holds a byte
  (eight bytes, as the key search) of the replica's access key's secret, which the scenario reads
  from the node's journal of facts; the access key id may appear.

**As built (2026-12-12): four scenarios, each twice per seed, identical**:
`steps_run_answers_as_programs`, `generations_come_and_go_back`,
`the_allowance_spent_asks_nothing` and `the_replicas_key_is_out_of_the_scripts_reach`, about 80 s
together. What differs from the list above:

- **The world.** The run is `a_script_asks_out`'s Wan run. Box 0 has the way out, its edge, the
  made-up key and the rule. Box 1, at another place, enters by its own admission and is given box
  0's contact. It runs nothing and holds the copies that make a write `safe`: the runner waits for
  `safe` before it starts a step, and a mesh of one box never reaches it. Both replicas of the
  agent run on box 0, the one box with an app space. The mock stands in `px`'s place. It answers a
  request for any path other than `/v1/messages` (the meeting device's requests reach the same
  address) with `404` and the line `mock-other`, and uses no answer of its script for it.
- **Step 5.** As listed, with the loop's step recorded `unfinished` by the other replica, which
  takes the lease when the looping replica runs out of fuel. A visitor's `/_runner/step`, with
  `bramble-step` and without, is answered `404`. A visitor's `GET /messages` that carries
  `bramble-step` is served as a visit, and no visitor's run asks out (the ledger names a
  visitor's request `v<serial>`, and holds none).
- **Step 6.** The version after the one that does not load fails because each of its steps
  throws, not because they loop. Two failed steps in a row are the same bound either way, and a
  looping step would cost a replica each time. Three of section 4's rows are tried by a program
  and refused:
  - a runner call (`runner.apply`) and a `generation.*` call that is neither `files` nor
    `propose` (`generation.remove`), each refused with `script-refused`;
  - the store interface's `/_apps/` through `fetch`, refused `403` at the node (`http-out app=agent
    ... refused`).

  The other rows (the budget, the rules, the runner) are out of reach for the same reasons, and are
  not tried apart. The settings are not read back: no script can reach them.
- **Step 6b.** The list names four generations with their parents and outcomes: the seed
  `replaced by` 2; 2 `active`; 3 and 4 each `gone-back` with the reason. The difference between 1
  and 2 is the line the program added, and the page shows it. That a place's files hash to its
  name is a law of `agent.rs` (`a_place_hashes_to_its_name`).
- **The allowance.** The mock reports 1,500 tokens on an allowance of 1,000. The program's own
  request after the first is refused by its runner, `429`, and never reaches the node. A person's
  next message asks the mock nothing (it saw one request in all).
- **The double start is a stated limit of the wasmnet check.** Both replicas are on box 0, so a
  cut between boxes cannot fall between them. The rehearsal on `brambled` boxes carries the
  stepper's box stopped and the steps going on from another box.
- **The replica's key.** A replica's secret is in its settings and in the node's memory alone,
  and neither is journalled, so the scenario cannot read it from the journal. Instead, the program
  reads all it can reach, as listed, and says every run of 64 hex digits in it (a secret is
  written as 64 hex digits). Each run must be one that a device of the run other than the visitor
  and the replicas printed in a line, such as an object's hash or a node id; the node never prints
  a secret.

**The page's dialog**, at a phone's width (Chromium in the Linux guest, never on the host; no
boxes): the seed's `index.html` served by a small static server with canned `/_runner/` answers,
one screenshot of the page and one of the open dialog, their paths in the hand-back.

**On `brambled` boxes** (the rehearsal, `spikes/seed/host/agent-rehearse.sh`, the check of step 7's
kit). **On Windows first**, as the owner will type the live run: Git Bash, a `.zip` of
`x86_64-pc-windows-msvc` packed as `script-loop.sh` takes it; every script of the kit
(`agent-up.sh`, `agent-rehearse.sh`, `agent-down.sh`, `bramble-agent`) runs there. Once in the Linux
guest as well, for the Unix halves (the secret file's modes, `chmod 600`). A release's archive and kit packed as for `script-loop.sh` (0073), the runner built by
`spikes/script/build.sh`; the mock as a TLS responder on the loopback address with the made-up
authority of `components/bramble-http-client/tests/tls` (`spikes/seed/mock`'s native binary, the
same answering code as the component); `agent-up.sh` with the responder's URL in the rule and the
Deployment's `provider`, `--way-out loopback`, `--roots`; the made-up key put on each box by
`brambled ctl <dir> secret` from standard input; a prompt typed through the page's endpoint; the
mock's script of the step 6b scenario; a box stopped on the way and the steps going on from another;
`bramble-agent generations`, `diff` and `usage` read and checked; the allowance spent and the
next request refused; nothing of the boxes listening beyond the loopback address (section 8's
check, run by `agent-up.sh` in both forms); and every file the run wrote, every box's log and every
command's output searched for eight bytes of the made-up key, as `script-loop.sh` does. Times printed: three boxes up, the runner and seed applied, a step with the
mock, a change of generation.

As built (2026-12-12). The rehearsal also types the live run's six tasks as
`spikes/seed/README.md` gives them. The mock answers each as a model might, and `agent-check.sh`
checks each after it: fourteen requests in all, with the allowance at 21,000 tokens, spent at the
fourteenth.

| | Windows (`.zip` of `x86_64-pc-windows-msvc`) | Linux guest (`x86_64-unknown-linux-musl`) |
|---|---|---|
| in all | 2 min 29 s | 2 min 16 s |
| three boxes up | 4.0 s | 7.7 s |
| the runner and the seed applied | 8.7 s | 11.7 s |
| a prompt to its step / to the second generation | 3.5 s / 5.2 s | 2.8 s / 6.3 s |
| the six tasks, each done by `agent-check.sh` | 67.7 s | 61.5 s |
| the stepper's box stopped to a step answered from another | 16.9 s | 19.9 s |
| requests at the mock, each with the made-up key | 14 | 14 |
| files the run wrote, none holding eight characters of the key | 854 | 849 |

In both, the program's own request after the allowance was refused `429` by its runner, and the
person's next message asked the mock nothing. In the guest, `shellcheck -x` of the kit found
nothing, and `agent-up.sh live` without the variable was refused before it unpacked anything.
Before the six tasks were added, the rehearsal passed in 69 s on Windows and 61 s in the guest.

The guest has neither `ss` nor `netstat`, so the socket check reads `/proc/net` there. It found
each box's UDP socket of the hello bound to the hello's group (`239.255.98.114:7099`). Such a
socket hears its group only where the group is joined, so it passes when `/proc/net/igmp` shows the
group joined on `lo` and on no other interface.

`agent-check.sh` takes the current generation as the last whose outcome is `active` or `good`:
section 4 writes `good` once a step has finished on a generation, so `active` alone is seen only
until then.

The made-up key is 32 random letters from g to z, none a hex digit, so that no eight in a row are
a hash, a time or a word by chance. A first key that held the time was found, eight of its digits,
in a stored timestamp. Each wait is for the program's words, never the person's own (a person's
"after the stop" once ended the wait for the program's), and each is bounded by the clock.

One run on Windows, before these, ended with two boxes that stopped answering three minutes after
the stepper's box was stopped. Their consoles took a connection and answered no line. It was not
seen again in the seven runs after it (five on Windows, two in the guest), and its cause is not
known (PLAN.md, parking lot).

## 8. The kit for the owner's live run

In `spikes/seed/host/`, each a POSIX `sh` script with no prompt and an exit status, and in
`spikes/seed/README.md`:

- **`agent-up.sh rehearse|live <archive> <runner.wasm> <dir>`**: unpacks the release, makes an
  owner key with `brambled key new` (or takes the owner's, `BRAMBLE_OWNER_KEY_FILE`), starts three
  boxes of one mesh with the rule (`--allow 'from=app:agent to=<provider> methods=POST
  secret=anthropic header=x-api-key cap=60 wait=300 body=256'`) and the way out, puts and applies
  the runner by its hash with the agent's Deployment (two replicas, `steps=on`, the settings of
  section 1, `token-allowance` from `BRAMBLE_TOKEN_ALLOWANCE` or 1,000,000), builds and deploys
  the seed, checks that nothing of the boxes listens beyond the loopback address (below), and
  prints, in this order: the three `brambled ctl
  <dir>/box<i> secret anthropic -` lines for the owner to type (the key piped in from where the
  owner keeps it, never typed: 0074's rule), the commands that write a message and read the
  conversation through a box's visitor (`bramble-agent <dir>/box1 say <text>` and `messages`), and
  those that read the generations and the usage after.
  - `rehearse` is the rehearsal's (the mock's URL, `--roots`, `--way-out loopback`);
  - `live` uses `https://api.anthropic.com/v1/messages` and `--way-out any`, and **refuses, before
    it unpacks or starts anything, unless `BRAMBLE_LIVE_RUN_SPENDS_MY_ACCOUNT=yes`** is set, saying
    what it would spend and where to set a limit first. No check and no agent runs it.
- **Who can make the agent spend, in the kit.** A message written to the agent's bucket wakes a
  step, and any handler may ask out, so whoever reaches the agent's page or `/_runner/` can make it
  spend, up to the cap and the allowance. On `brambled` boxes nothing outside the boxes reaches an
  app's page except through a box: there is no forward yet (0055), so the page and `/_runner/` are
  reached by `host visit`, through a box's console. Who reaches that: the owner's console, whose
  `ctl` listens on the loopback address only and takes a client only with the token in
  `<dir>.ctl`, a file only its user can read; and any process on this machine that can send to
  the boxes' tunnels, which listen on the loopback address only and are not authenticated (0053),
  and to the hello's multicast group and mDNS on the loopback interface (`--lan`: loopback only).
  That is: this machine, its user's processes and any other process on it. Nothing of a box listens
  beyond the loopback address by default (`brambled` refuses `--listen`, `--peer`, `--lan` and
  `--ctl` anywhere else), and the kit gives no `--meet`, `--stun` or front; the way out
  (`--way-out any` in the live form) is the host's sockets for the edge's outgoing connections,
  which listen for nothing. `agent-up.sh` checks it after the boxes start, in both forms: the
  three processes' listening sockets (`netstat -ano` on Windows, `ss -ltnup` or `netstat -an` on
  Linux, matched by process id), every one on `127.0.0.1`; one beyond it stops the boxes and the
  script, before any key line is printed. A box at another machine, a phone or a tab never reaches
  the agent in this kit.
- **`agent-down.sh <dir>`**: stops the three boxes (`host quit`); `--forget-key` also runs
  `brambled ctl <dir>/box<i> secret anthropic --remove` on each, and says that only deleting the key
  in the Console takes it back.
- **`CONSOLE.md`**: first, what the box does not bound and the worst an hour at the cap costs
  (section 4: about $870 at the reference's dearest rate), so that the workspace's spend limit is
  seen as the real ceiling. Then, before a key reaches a box, in the Console: a workspace made for
  the agent; a monthly spend limit on it, small (the owner's figure; the page suggests one that a
  mistake can cost); rate limits on it; a key of that workspace alone, never one of the
  organisation's; where its usage is read after a run. Taking it back: delete the key in the
  Console (it ends every copy at once, the boxes' directories included); archive the workspace when
  done. And what a run costs, from the reference's prices for `claude-opus-5-5` ($4 and $20 per
  million tokens in and out, cache reads $0.20; "the reference's, 2026-12-12; the Console's are the
  ones that count"), as a way to read the ledger and to choose `token-allowance`. Its Console steps
  are written from the plan's reading of the documentation of 2026-12-11 and are the owner's to
  check against the Console as it is on the day.
- **After a run**: `bramble-agent <dir>/box1 generations`, `diff <a> <b>` and `usage`.
- **A key or a sign-in** (the owner's ask, 2026-12-12): the credential in one of two forms,
  `AGENT_CREDENTIAL` for `agent-up.sh` and `agent-rehearse.sh`.
  - `key`, the default and the kit as above: an API key, the rule's `header=x-api-key`.
  - `token`: a sign-in's short-lived access token from Anthropic's `ant` CLI (`ant auth login
    --profile agent` at the Console, bound to the agent's workspace; `ant auth print-credentials
    --access-token`), which the API takes as `authorization: Bearer <token>` with the same
    `anthropic-version`. The rule is `header=authorization` and the secret's value `Bearer <token>`.
    The core needed no change: `authorization` is a header a rule may name, a secret's value may
    hold a space inside, and under a rule with a secret the node drops the device's own
    `authorization`. `agent-up.sh` prints one line that pipes `printf 'Bearer %s' "$(ant --profile
    agent auth print-credentials --access-token | tr -d '\r\n')"` to `brambled ctl <dir>/box$n
    secret anthropic -` for the three boxes, and says that a 401 in the conversation means the token
    has run out: the same line again, then the message again.

  Neither script runs `ant` or reads a credential: a real credential reaches a box only by the
  owner's own `ctl secret`, as before. The mock takes the key in the form chosen at its start
  (`seed-mock-tls --credential key|token`), never guessed: in the token form `authorization` must be
  exactly `Bearer <key>` and `x-api-key` present fails a check; a wrong or missing credential is
  answered `401` with the API's `authentication_error` and uses no answer of its script; it reads
  its key file at each request. What is checked: the rehearsal in both forms; in the token form, the
  mock's key changed partway, the greeting's step refused `401` three times (the seed's three tries)
  and said in the conversation, the second made-up key put on the running boxes as `Bearer <key>`,
  the greeting written again and answered, and neither made-up key in any file the run wrote. What
  is not checked: that the real API takes the sign-in's token through this path (only the owner's
  live run shows it), and the token's scopes: the default sign-in's token can do more in that
  workspace than `/v1/messages`, which the rule bounds and the agent never sees. `CONSOLE.md` says
  how to sign in with a profile of its own, and why not the active one (other Anthropic tools on the
  machine may pick it up); its `ant` steps are read from the CLI's documentation on 2026-12-12 and
  run by no check.

## Not chosen

- **One replica for the agent** (no lease): simpler, and the page would go dark at every change of
  generation, which A6 asks not to.
- **A step run again after it did not finish**: a loop would loop again and a model call be paid
  twice; the next step is told instead.
- **The model's answers kept in the store, to replay a step after a lost box**: a cost saving that
  puts every answer in the store for the length of the run; the ledger keeps what a request cost,
  not what it said.
- **The lineage written by the program** (or kept in its bucket): any version could rewrite its
  history, which 6b asks not to be possible.
- **A diff in the page's JavaScript and another in the host's shell**: two implementations that can
  disagree; the runner's is the one.
- **Streaming the provider's answer**: the way out reads an answer whole (0075); 16,000 tokens fit.
- **Replaying assistant turns** in the seed: possible, append-only, unchanged; a harness that
  replays none avoids the question of preserved thinking, and says how to do it if it chooses to.
- **Tool use, a JSON schema for the answer, or structured outputs**: the owner's design is an answer
  that is a program and a request with no tool.
- **An SDK**: the seed runs in codelib's engine and its only way out is `fetch`; raw HTTP is the
  owner's design.
- **The live run in any check**, and any script that reads the key.
- **The rule reading the request's body** (the model, `max_tokens`): a provider's request format in
  the node's rules, and a version would still choose server tools and fallbacks; the spend limit
  and the allowance bound what the body cannot.
- **The allowance counted by the node**: the node would have to read the provider's answers; the
  runner already does, for the ledger.

## For the owner

The owner, 2026-12-12: points 2, 3, 5 and 11 stand as written ("K"), and the live run goes "with
one of the new sign-ins" (decisions 0078 and 0079), not with a key.

1. **The version field**: `anthropic-version: 2026-10-21`, as the API reference gives it now
   (chosen 2026-12-12 over `2023-06-01`); nothing it changes is in what the seed reads.
2. **Model, effort and length**: `claude-opus-5-5`, `effort` `medium`, `max_tokens` 16,000, the
   rule's wait 300 s, its body 256 KiB, its cap 60 an hour. Each a Deployment setting or an
   `--allow` field, changed without a build. The model, effort and length are what the seed is
   told, not a bound: a version can ask a dearer model and a longer answer. At the cap, the worst is
   about $870 an hour (section 4); **the workspace's spend limit is the real ceiling**.
3. **The refusal fallback on** (`fallbacks: "default"` and its beta header), as the reference says
   to include for this model: a decline is retried on Anthropic's recommended model for its
   category, billed at that model's rates. Say if it should be off.
3a. **The token allowance** (`token-allowance`, default 1,000,000 tokens a Deployment): counted by
   the runner from the answers' `usage`; past it no request out; overshoots by at most three
   requests in flight.
3b. **Who can make the agent spend in the kit**: this machine (the owner's console, and any process
   on it that speaks to the boxes' loopback tunnels); nothing beyond the loopback address, checked
   by `agent-up.sh`.
4. **No assistant turn replayed**: each request one user message built from stored state.
5. **Steps on one replica by a lease**, two replicas kept for the page; a step can run twice in a
   race or a cut, seen and not silent.
6. **A step that did not finish is not run again**; going back after two failed steps in a row or a
   failed load.
7. **The lineage in `apps` beside the pointer, written by the runner only; no generation removed.**
8. **The runner's own endpoints under `/_runner/`**, answered before the app's files, read by the
   page's control and the host command alike.
9. **The usage ledger copies the answer's `usage`, `model` and `stop_reason`**: the runner reads
   that much of a provider's answer, and nothing of the request.
10. **The words**: harness, seed (of a harness), step, generation (of a harness), lineage, usage
    ledger.
11. **The key on all three boxes**, since the stepper may move; `CONSOLE.md`'s steps checked by the
    owner against the Console on the day.
