# Decisions

Short records of decisions a reader would otherwise have to rediscover: the context, the
decision, and what was not chosen. They are numbered in the order they were taken, and a later
record that changes an earlier one says so. A record is corrected in place only where a later
rung made a line of it wrong, and says so there, naming the later decision or the date (0052, 0058,
0059 and 0061 among them). Many also record measures and findings, with the machine they were taken
on.

The records were written in the development tree, which holds more than the public tree does
(decision 0036). Where a record names one of these, it is there and not published yet:

- the seeded simulator, `crates/bramble-sim`, and its scenarios and invariants (decision 0007);
- the scenario tests on wasmnet, `scenarios/`, with their harness, journals, captures and measures;
- the karyon spike, `components/karyon-probe` (decision 0005);
- the terminal spike's code, `spikes/terminal` (decision 0039), removed when the terminal was
  built (`components/bramble-terminal`); it is in this tree's history;
- the script spike, `spikes/script` (decisions 0042 and 0046); what became of it is `devenvs/javascript` (0117);
- the Git spike, `spikes/git` (decision 0043), and the build-and-deploy spike, `spikes/deploy`
  (decision 0047);
- the laptop and Claude Code spike, `spikes/agent` (decisions 0044 and 0045);
- the prompt-to-app spike, `spikes/prompt` (decision 0048): the laptop on the mesh, the edge and
  the mock provider;
- the host spike, `spikes/host` (decision 0051): the node in a native process, paced, a frame
  tunnel between two;
- the WebRTC spike, `spikes/webrtc` (decision 0056): str0m as a WASI component, a data channel
  to a page and between two boxes, carrying the fabric's frames;
- the first screen spike's code, `spikes/screen` (decisions 0094 and 0098), removed when the game came to the page
  (`apps/thicket`, `components/wgpu-wasi`); it is in this tree's history;
- the view's host outside a browser, `spikes/screen` (decision 0102), under the same name since, with a window on the PC and its
  remote control (0113);
- the terminal's bench, `spikes/terminal` (decision 0116), under the name of the spike above: recorded sessions, xterm.js to compare with, a
  player behind the view;
- the app for a phone and a computer, `app/` (decisions 0114, 0115, 0120, 0123, 0124 and 0125);
- the page's mock-up, `docs/target/`, which the page in `web/` has replaced (decision 0022);
- the working plan, `PLAN.md`, with its ladders and their rungs (O1, O2, ...: opening up; S1 to
  S13: the mesh building its own apps; R1 to R11: real boxes; T1 to T6, with T4b, T4c and T5p:
  tabs as one mesh; B1 to B5: the data ladder, data that outlives its apps; H1 to H6 and P1, ...:
  two further ladders, households and devices; G0 to G8: the screen ladder, apps that draw),
  milestones (M0 to M6), design defaults (D1 to D14), its parking lot and the questions it keeps
  for the owner. In the public tree, `docs/roadmap.md` says where things stand in plain words;
- the development tree's own tasks and rules (`xtask/src/bin/dev.rs`, the export and its list of
  what stays; its `AGENTS.md`, of which the public one is the part that applies here);
- commits cited by hash from 0053 on, and branch names (`r6-on-main`, `t5p-expand-mesh` and the
  like), which are the development tree's.

Some numbers are missing. 0040, 0049 and 0050 were never taken. These records are written and
not published yet: 0045 and 0048 (Claude Code on the laptop, and from a prompt to a running app),
which their author reads once more first; and 0055 (living on it), a plan of which nothing is
built; and 0095, 0099, 0100, 0103 and 0105 (a compiler on the emulated Linux, its modules as apps, tools
for an agent elsewhere, and its modules as views and the page around one, with their spike and the crate
`bramble-mcp`), 0111 (such an app carries its source), and 0118, 0121 and 0122 (that compiler as one module, its own writer
of WebAssembly, and its environment without a Linux), at work; and 0106 (a box as an app for the iPhone), at work, with nothing of it on a phone yet; and 0083 and 0084 (a voice in a component, a call and its operator), the calling work,
parked for a later release with its crate; and 0079 (a sign-in device), which built the one
device that runs a provider's own command-line tool and is kept with it, apart from this tree:
0091 states its general parts under its section numbers; and 0097 (one program on the workbench of
0096), kept with that program's recipe likewise. Records and glossary rows that cite them
say what is proposed or kept there, not what this tree does. 0059 (a mesh rooted in an owner key) is
accepted and built: the bytes it defines with 0052 (who may write), its simulator half after it,
and the page's half in 0064.

Who speaks in the records: "the owner" is the project's author. The work is done by pairs of
agents, a builder that designs and writes and a tester that runs builds and checks, and an
orchestrator that verifies what a pair hands back and merges it; "the brief" is what a pair was
asked, "the checkpoint" where it stopped for the owner's answers, and "the owner's questions" at
a record's end are those answers, or say that they are still open. "The guest" is a Linux
sandbox, a virtual machine on the development machine, where the page's checks run in headless
Chromium; "the hand-back" is the last run of a pair's checks before it reports.
