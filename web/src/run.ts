// The run: the network of world.ts on wasmnet's browser simulator, in a Worker, paced to the
// wall clock, with an owner who types what an owner would and carries out what the person does.
//
// Time advances in steps of STEP_MS of virtual time. Before each step the run waits until the
// wall clock has caught up with it (virtual = anchor + wall elapsed x speed); paused, it waits.
// It never runs more than LAG_MS behind: past that it moves its anchor on, so a slow machine
// runs slower than asked rather than in bursts. The person's actions are queued and carried out
// at the end of the next step, and recorded with that step, so a run is decided by its seed and
// its (step, action) pairs alone; a replay of them (`Init.script`, speed 0) gives the same
// journal. What the run reports is every stdout line of the boxes and the visitors, every event
// the simulator journalled, and the frames on the cables the page draws; the page reads them
// (reader.ts, frames.ts).
//
// The owner, as the front scenarios' harness does, acts on what the devices printed: `claim` on
// box 0 at 100 ms; once box 0 is a member, the other boxes of the start are made (their contact
// names box 0's node id, read from its `booted` line) and box 0 is asked for an `invite` for
// each; each box is given `join <invite>` once it has booted and its invite is there; once every
// box lists every member, box 0 is given the noticeboard's Deployment and each place's service
// address (`front-set`). From then on the visitor at the place the person stands at asks
// `noticeboard.local` for the board, one request at a time, every BOARD_EVERY ms, and sends the
// notes the person adds before its next look. Every 2 s each member that is on is asked `map`
// (the shared map's digest), so the page can say whether the boxes hold one view. A box started
// again is typed nothing until it says `booted` (`booting`, a workaround for wasmnet). Nothing here
// decides what a box does: which box holds a place's front, where the replicas run and what the
// board holds are the boxes' own.

import { serveRun } from './codelib-web/dist/worker/index.js';
import { Network, type JournalEntry, type Outcome } from './network.js';
import { FrameReader, RECORDS, bound } from './frames.js';
import { STEP_MS, readLine, typable, type Action, type Applied, type Done, type FromRun, type Init, type Line, type Memory, type Said, type ToRun } from './protocol.js';
import {
  GW_PORT,
  INTERNET_LATENCY,
  LAN_PORTS,
  LATENCY,
  OBJECTS_QUOTA,
  SEGMENT_PORTS,
  SERVICE,
  STATE_QUOTA,
  SYSTEM_PORTS,
  VISITOR_PORT,
  WAN,
  WORLD,
  boxConfig,
  deployment,
  front,
  homeConfig,
  lanName,
  linkEnds,
  nodePort,
  routerPort,
  router,
  segment,
  systemSegment,
  text,
  visitorConfig,
} from './world.js';

declare const self: DedicatedWorkerGlobalScope;

const MS = 1_000_000n;
/** How far the run may fall behind the wall clock before it moves its anchor on. */
const LAG_MS = 2_000;
/** How often the run reports its memory, in steps (every virtual second). */
const MEMORY_EVERY = 20;
/** How often the owner asks every member for the map's digest, in ms of virtual time. */
const MAP_EVERY = 2_000;
/**
 * How often the visitor looks at the board, in ms of virtual time (every 500 ms until it first
 * sees it). Modest on purpose: every look reads every note (decision 0028), and a replica ran
 * away under two visitors looking every 250 ms (decision 0030, finding 3).
 */
const BOARD_EVERY = 2_000;
/** A visitor's request gives up after this long (the client's `timeout=`), and is sent again on a fresh connection once if its connection could not be made or ended before any answer (`again=1`). */
const REQUEST_TIMEOUT_MS = 10_000;
/** A note whose request ended without an answer from the app (or with a 5xx) is sent again, with the same id, up to this many times in all. */
const NOTE_TRIES = 3;
/** The notes waiting to be sent, at most. */
const NOTE_QUEUE = 8;

const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
const hex = (b: ArrayBuffer) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, '0')).join('');

function entryText(e: JournalEntry): string {
  const what = e.record === 'output' ? `${e.stream} ${e.line}` : e.record === 'event' ? `${e.kind} ${e.fields.map(([k, v]) => `${k}=${v}`).join(' ')}` : `${e.level} ${e.message}`;
  return `${e.at} ${e.device} ${what}`;
}

serveRun<Init, Done>(async (init, ctx) => {
  const post = (m: FromRun) => ctx.post(m);
  const world = WORLD;
  const boxes = world.boxes.length;
  const app = world.app;
  const name = `${lanName(app)}:80`;
  const visitorOf = world.sites.map((_, s) => world.visitors.find((c) => c.site === s)?.device ?? null);
  const isVisitor = (d: string) => visitorOf.includes(d);
  // What the page sends while the network is still being built (whether the tail is on screen)
  // waits here until the run can act on it.
  const inbox: ToRun[] = [];
  let handle: ((m: ToRun) => void) | null = null;
  ctx.onMessage((p) => (handle ? handle(p as ToRun) : inbox.push(p as ToRun)));

  const net = await Network.create(init.simulator, { seed: BigInt(init.seed), components: init.components });
  // What the boxes' fabric may create devices from: their routers, the noticeboard's replicas
  // and each place's front.
  net.setCatalog(['router', 'bramble-app-noticeboard', 'bramble-front']);
  // What the simulator keeps of the frames, set before any link is made (decision 0037): every
  // link a ring of its newest packets' first bytes, for the tail (frames.ts), the links the boxes'
  // fabric wires (a router's uplink, a front's cable) by the network's defaults, and no frame log.
  const records = init.records ?? RECORDS;
  const bounded = bound(net, records);
  const frames = new FrameReader(net, world, bounded ? records.keep : null);
  const drawn = frames.linkOptions;
  const wan = await net.device(WAN, 'switch', { ports: String(Math.max(4, world.sites.length)) });
  const lans: Awaited<ReturnType<Network['device']>>[] = [];
  for (const [s, site] of world.sites.entries()) {
    const lan = await net.device(site.lan, 'switch', { ports: String(LAN_PORTS) });
    lans.push(lan);
    const gw = await net.device(site.gw, 'router', homeConfig(s));
    net.link(gw.port(0), lan.port(GW_PORT), LATENCY, drawn);
    net.link(gw.port(1), wan.port(s), INTERNET_LATENCY, drawn);
  }
  for (const [k, v] of world.visitors.entries()) {
    const dev = await net.device(v.device, 'bramble-client', visitorConfig(k), { journalStdio: true });
    net.link(dev.port(0), lans[v.site]!.port(VISITOR_PORT + k), LATENCY, drawn);
  }
  /** Makes box `i`: its app and system segments, the composed node with its two disks, its cables. */
  const made: boolean[] = Array(boxes).fill(false);
  const make = async (i: number, node0: string | null) => {
    const b = world.boxes[i]!;
    const lan = world.sites[b.site]!.lan;
    // A box of the start takes the harness's ports; one the person adds, the first two its LAN
    // switch has free now (a front may have taken the ones the harness would give it).
    let ports: [number, number] = [nodePort(world, i), routerPort(world, i)];
    if (b.added) {
      const used = new Set([GW_PORT, ...world.visitors.map((_, k) => VISITOR_PORT + k)]);
      for (const l of net.links()) for (const m of l.name.matchAll(new RegExp(`(?:^|-)${lan}\\.(\\d+)`, 'g'))) used.add(Number(m[1]));
      const free = Array.from({ length: LAN_PORTS }, (_, p) => p).filter((p) => !used.has(p));
      ports = [free[0]!, free[1]!];
    }
    await net.device(segment(i), 'switch', { ports: String(SEGMENT_PORTS) });
    const sys = await net.device(systemSegment(i), 'switch', { ports: String(SYSTEM_PORTS) });
    const box = await net.device(b.device, 'bramble-node', boxConfig(world, i, node0, ports), {
      journalStdio: true,
      infra: true,
      'disk.specs': [
        { name: 'state', quota: STATE_QUOTA },
        { name: 'objects', quota: OBJECTS_QUOTA },
      ],
    });
    net.link(box.port(0), lans[b.site]!.port(ports[0]), LATENCY, drawn);
    // The box's system segment is inside the box on the shelf: its cable records nothing.
    net.link(box.port(1), sys.port(0), LATENCY, { capture: { record: false } });
    made[i] = true;
  };
  await make(0, null);
  post({ type: 'started', seed: init.seed, stepMs: STEP_MS, devices: 1 + world.sites.length * 2 + world.visitors.length + 3 });

  // ---- what the owner reads ----
  const ids: (string | null)[] = Array(boxes).fill(null);
  const members: Set<string>[] = Array.from({ length: boxes }, () => new Set());
  /** Box 0's invite texts in the order it gave them, and the boxes waiting for one, in the order they were asked for. */
  const awaiting: number[] = [];
  const inviteFor: (string | null)[] = Array(boxes).fill(null);
  const joinSent: boolean[] = Array(boxes).fill(false);
  /** The replicas each box said are ready and has not said stopped since (their devices are `a<i>-<replica>`), and whether it holds its place's front, by its own lines: what pulling its plug stops, as the harness's `power` does. */
  const replicas: Set<string>[] = Array.from({ length: boxes }, () => new Set());
  const holdsFront: boolean[] = Array(boxes).fill(false);
  const on: boolean[] = Array(boxes).fill(true);
  const cabled: boolean[] = Array(boxes).fill(true);
  /** The links the page took down for each box's pulled cable (or pulled plug), by name. */
  const downed: Set<string>[] = Array.from({ length: boxes }, () => new Set());
  const uplinkUp: boolean[] = world.sites.map(() => true);
  /**
   * A box started again that has not said `booted` since: the lines typed to it meanwhile, typed
   * at the end of the step it says so in.
   *
   * A workaround for wasmnet's page simulator (seen at `29a0b49`; decision 0032, finding 8, and
   * `docs/wasmnet-needs.md`): a stopped instance's pending stdin read stays registered under the
   * device's index, so the first line typed to the device before its new instance first reads
   * stdin wakes the stopped instance instead. That instance takes the line, handles it, and
   * reaches the new instance's disks with its own bucket handles: the device faults (`no bucket
   * 0`), or, once the new instance has opened its disks, the write lands. On wasmtime a stopped
   * instance is gone, and the node answers a line typed in the instant it starts. Remove once
   * wasmnet drops a released instance's stdin read.
   */
  const booting: ({ lines: { line: string; by: 'page' | 'you' }[]; booted: boolean } | null)[] = Array(boxes).fill(null);
  let visitorAt = world.visitorAt;
  let looked = 0;
  /** Each visitor's request in flight, by its id. */
  const outstanding = new Map<string, string>();
  /** The notes the person added, waiting to be sent or sent again; and the ones in flight, by request id. */
  const notes: { id: string; text: string; tries: number }[] = [];
  const sending = new Map<string, { id: string; text: string; tries: number }>();
  let entries = 0;
  let digest = '';
  let batchText = '';
  let lines: Line[] = [];
  /** The boxes' lines as printed and the lines typed to them, this step (the machine room's console). */
  let said: Said[] = [];
  /** A box was made, or the simulator journalled a link added or removed: the page is told the links again. */
  let linksChanged = true;
  const boxOf = (device: string) => world.boxes.findIndex((b) => b.device === device);

  const read = (fresh: JournalEntry[]) => {
    entries += fresh.length;
    for (const e of fresh) {
      batchText += `${entryText(e)}\n`;
      const at = Number(e.at) / 1e6;
      if (e.record === 'event') {
        if (e.kind === 'link-added' || e.kind === 'link-removed') linksChanged = true;
        lines.push({ at, device: e.device, rec: 'event', kind: e.kind, f: Object.fromEntries(e.fields) });
        continue;
      }
      if (e.record === 'output' && boxOf(e.device) >= 0) said.push({ at, box: boxOf(e.device), rec: e.stream === 'stdout' ? 'out' : 'err', text: e.line });
      if (e.record !== 'output' || e.stream !== 'stdout') continue;
      const { kind, f } = readLine(e.line);
      lines.push({ at, device: e.device, rec: 'out', kind, f });
      const box = boxOf(e.device);
      if (box >= 0) {
        if (kind === 'booted' && f.node) ids[box] = f.node;
        if (kind === 'booted') holdsFront[box] = false;
        if (kind === 'booted' && booting[box]) booting[box]!.booted = true;
        if (kind === 'member-added' && f.node) members[box]!.add(f.node);
        if (kind === 'replica-start' && f.address) frames.replica(box, f.address);
        if (kind === 'replica-ready' && f.replica) replicas[box]!.add(f.replica);
        if ((kind === 'replica-stop' || kind === 'replica-failed') && f.replica) replicas[box]!.delete(f.replica);
        if (kind === 'front-take' || kind === 'front-change') holdsFront[box] = true;
        if (kind === 'front-release') holdsFront[box] = false;
        if (box === 0 && kind === 'reply' && f.command === 'invite' && f.invite) {
          const to = awaiting.shift();
          if (to !== undefined) inviteFor[to] = f.invite;
        }
      }
      if (isVisitor(e.device) && kind === 'response' && f.id) {
        if (outstanding.get(e.device) === f.id) outstanding.delete(e.device);
        if (f.id.startsWith('b') && f.status === '200') looked += 1;
        frames.answered(f.id, Number(f.status ?? 0), at);
        // A note the app did not take (no answer, or the store could not take it now) goes
        // again, under the same id: the noticeboard answers a resend with what it stored.
        const note = sending.get(f.id);
        if (note) {
          sending.delete(f.id);
          const status = Number(f.status ?? 0);
          if ((status === 0 || status >= 500) && note.tries < NOTE_TRIES && notes.length < NOTE_QUEUE) notes.push(note);
        }
      }
    }
  };
  /** Types `line` to `device`: by the page playing the owner, or by the person (the machine room's console). The console is told what a box was typed, and when. */
  const stdin = (device: string, line: string, at: bigint, by: 'page' | 'you' = 'page') => {
    const box = boxOf(device);
    const held = booting[box];
    const ms = Number(at) / 1e6;
    if (held) held.lines.push({ line, by });
    else net.op({ kind: 'stdin', device, bytes: `${line}\n`, at });
    if (box >= 0) said.push({ at: ms, box, rec: 'in', text: line, by, ...(held ? { held: true } : {}) });
  };

  // ---- what the person does ----
  const queued: Action[] = [];
  const applied: Applied[] = [];
  let speed = init.speed;
  let paused = false;
  let stopping = false;
  let digestAsked = false;
  const replay = init.script !== undefined;
  const onRun = (m: ToRun) => {
    if (m.type === 'act' && !replay) queued.push(m.action);
    else if (m.type === 'pause') {
      paused = m.paused;
      anchor();
      post({ type: 'pace', speed, paused });
    } else if (m.type === 'speed') {
      speed = Math.max(0.1, Math.min(16, m.speed));
      anchor();
      post({ type: 'pace', speed, paused });
    } else if (m.type === 'digest') digestAsked = true;
    else if (m.type === 'stop') stopping = true;
    else if (m.type === 'tail') frames.want(m.want);
    else if (m.type === 'frames') frames.demand();
    else if (m.type === 'packets') frames.packets(m.want, m.box);
    else if (m.type === 'frame' || m.type === 'pcap') asks.push(m);
  };
  /** What the page asked of the captures, answered between steps: never while the simulator runs. */
  const asks: Extract<ToRun, { type: 'frame' | 'pcap' }>[] = [];
  const answer = () => {
    for (const a of asks.splice(0)) {
      if (a.type === 'frame') post({ type: 'frame', id: a.id, frame: frames.bytes(a.li, a.n) });
      else {
        const c = frames.capture(a.li);
        if (c) ctx.post({ type: 'pcap', id: a.id, link: c.link, bytes: c.bytes } satisfies FromRun, [c.bytes.buffer as ArrayBuffer]);
      }
    }
  };
  /** The links the page was last told of: told again when the network has more. */
  let linksTold = 0;
  const tellLinks = () => {
    const all = net.links();
    if (all.length === linksTold) return;
    linksTold = all.length;
    post({ type: 'links', links: all.map((l) => l.name) });
  };

  /** The links from box `b`'s devices to its place's switch: its own cable, its router's uplink and its front's cable (`ends` narrows the devices). */
  const cables = (b: number, ends = [world.boxes[b]!.device, router(b), front(b)]) => {
    const lan = world.sites[world.boxes[b]!.site]!.lan;
    return net
      .links()
      .filter((l) => {
        const [x, y] = linkEnds(l.name);
        return (ends.includes(x) && y === lan) || (ends.includes(y) && x === lan);
      })
      .map((l) => l.name);
  };
  /** Site `s`'s home router's cable to the Internet. */
  const uplink = (s: number) => {
    const gw = world.sites[s]!.gw;
    return net
      .links()
      .map((l) => l.name)
      .filter((n) => {
        const [x, y] = linkEnds(n);
        return (x === gw && y === WAN) || (x === WAN && y === gw);
      });
  };
  const linkState = (names: string[], up: boolean, at: bigint) => {
    for (const link of names) net.op({ kind: 'link-state', link, up, at });
  };
  /** Takes box `b`'s links in `names` down and remembers them, to put back up. */
  const cut = (b: number, names: string[], at: bigint) => {
    const fresh = names.filter((n) => !downed[b]!.has(n));
    linkState(fresh, false, at);
    for (const n of fresh) downed[b]!.add(n);
  };
  const restore = (b: number, at: bigint) => {
    linkState([...downed[b]!], true, at);
    downed[b]!.clear();
  };
  /** Carries out what the person did; an action that changes nothing is not recorded. */
  const carryOut = async (action: Action, step: number, at: bigint): Promise<void> => {
    const done: Applied = { step, action };
    if (action.kind === 'note') {
      if (notes.length >= NOTE_QUEUE) return;
      notes.push({ id: action.id, text: action.text, tries: 0 });
    } else if (action.kind === 'unplug' && made[action.box] && on[action.box]) {
      // As the harness's `power`: the box's router's cable (and the box's own) down; the box, the
      // replicas it runs and its front stop (wasmnet does not stop the devices a box made with
      // it: decision 0023, gap 42). Its disks keep what they hold.
      const b = action.box;
      if (cabled[b]) cut(b, cables(b, [world.boxes[b]!.device, router(b)]), at);
      for (const r of replicas[b]!) net.op({ kind: 'stop-device', device: `${segment(b)}-${r}`, at });
      if (holdsFront[b]) net.op({ kind: 'stop-device', device: front(b), at });
      net.op({ kind: 'stop-device', device: world.boxes[b]!.device, at });
      on[b] = false;
    } else if (action.kind === 'plug' && made[action.box] && !on[action.box]) {
      if (cabled[action.box]) restore(action.box, at);
      net.op({ kind: 'start-device', device: world.boxes[action.box]!.device, at });
      on[action.box] = true;
      booting[action.box] = { lines: booting[action.box]?.lines ?? [], booted: false };
    } else if (action.kind === 'cable' && made[action.box] && cabled[action.box] !== action.up) {
      // The box's network cable, pulled or put back: every link from it to its place's switch,
      // as one cable on the shelf. A box that is off has its cables down already.
      if (on[action.box]) {
        if (action.up) restore(action.box, at);
        else cut(action.box, cables(action.box), at);
      }
      cabled[action.box] = action.up;
    } else if (action.kind === 'uplink' && uplinkUp[action.site] !== action.up) {
      linkState(uplink(action.site), action.up, at);
      uplinkUp[action.site] = action.up;
    } else if (action.kind === 'add' && !made[action.box] && world.boxes[action.box]?.added && ids[0] !== null) {
      await make(action.box, ids[0]!);
      linksChanged = true;
    } else if (action.kind === 'invite' && made[action.box] && inviteFor[action.box] === null && !awaiting.includes(action.box)) {
      stdin(world.boxes[0]!.device, 'invite', at);
      awaiting.push(action.box);
    } else if (action.kind === 'move' && visitorAt !== action.site && visitorOf[action.site]) {
      visitorAt = action.site;
      nextLook = 0;
    } else if (action.kind === 'type' && made[action.box] && on[action.box]) {
      // A line from the machine room's console, typed to the node as the owner's are; one the
      // page refuses (typable) changes nothing and is not recorded.
      const t = typable(action.line);
      if (!('line' in t)) return;
      stdin(world.boxes[action.box]!.device, t.line, at, 'you');
    } else return;
    applied.push(done);
    // Told to the page after this step's lines, which all happened before it (decision 0032,
    // finding 6): the page reads a step's lines, then what was done at its end.
    appliedNow.push(done);
  };
  const appliedNow: Applied[] = [];

  // ---- pacing ----
  let step = 0;
  let wallAnchor = performance.now();
  let virtualAnchor = 0;
  function anchor() {
    wallAnchor = performance.now();
    virtualAnchor = step * STEP_MS;
  }

  let claimed = false;
  let started = false;
  let applies = false;
  let requests = 0;
  let nextLook = 0;
  let nextMap = MAP_EVERY;
  let outcome: Outcome = { kind: 'deadline', at: 0n, pending: 0n };
  // A step that takes long says so while it runs: the simulator's time and each device's costs.
  let stepStarted: number | null = null;
  const watch = setInterval(() => {
    if (stepStarted === null || performance.now() - stepStarted < 2_000) return;
    post({ type: 'slow', step, virtualMs: Number(net.now() / 1000n) / 1000, wallMs: Math.round(performance.now() - stepStarted), memory: memory() });
  }, 2_000);
  ctx.running();
  handle = onRun;
  for (const m of inbox.splice(0)) onRun(m);
  anchor();
  while (!stopping) {
    answer();
    if (init.untilStep !== undefined && step >= init.untilStep) break;
    if (!replay) {
      if (paused && !digestAsked) {
        await sleep(50);
        continue;
      }
      const due = virtualAnchor + (performance.now() - wallAnchor) * speed;
      const next = (step + 1) * STEP_MS;
      if (paused || next > due) {
        if (digestAsked) {
          post({ type: 'digest', step, digest, entries });
          digestAsked = false;
        }
        await sleep(paused ? 50 : Math.min(50, (next - due) / speed));
        continue;
      }
      if (due - next > LAG_MS) {
        virtualAnchor = next;
        wallAnchor = performance.now();
      }
    }
    step += 1;
    const deadline = BigInt(step * STEP_MS) * MS;
    stepStarted = performance.now();
    outcome = await net.run({ deadline, onJournal: read });
    stepStarted = null;
    if (outcome.kind === 'failed') throw new Error(`the network failed at ${outcome.at} ns: ${outcome.message}`);
    digest = hex(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(`${digest}\n${batchText}`)));
    batchText = '';
    const ms = step * STEP_MS;
    const at = deadline + MS;

    // A box started again that said `booted` in this step is typed what waited for it.
    for (const [i, held] of booting.entries()) {
      if (!held?.booted) continue;
      booting[i] = null;
      for (const l of held.lines) stdin(world.boxes[i]!.device, l.line, at, l.by);
    }

    // What the person did, then what the owner does.
    if (replay) for (const a of init.script!.filter((s) => s.step === step)) await carryOut(a.action, step, at);
    else for (const a of queued.splice(0)) await carryOut(a, step, at);
    // A box whose cable is out has no live link to its place's switch: a front it made while
    // the cable was out is cut off here, at the end of the step it appeared in.
    for (let i = 0; i < boxes; i++) if (made[i] && on[i] && !cabled[i]) cut(i, cables(i, [front(i)]), at);

    const member = (i: number) => ids[i] !== null && members[i]!.has(ids[i]!);
    if (!claimed && ms >= 100) {
      stdin(world.boxes[0]!.device, 'claim', at);
      claimed = true;
    }
    // Box 0 is a member: the other boxes of the start are made, with box 0 as their contact.
    if (!started && member(0)) {
      for (let i = 1; i < boxes; i++) {
        if (world.boxes[i]!.added) continue;
        await make(i, ids[0]!);
        stdin(world.boxes[0]!.device, 'invite', at);
        awaiting.push(i);
      }
      started = true;
      linksChanged = true;
    }
    for (let i = 1; i < boxes; i++) {
      if (!joinSent[i] && made[i] && ids[i] !== null && inviteFor[i] !== null) {
        stdin(world.boxes[i]!.device, `join ${inviteFor[i]}`, at);
        joinSent[i] = true;
      }
    }
    const present = world.boxes.flatMap((b, i) => (b.added ? [] : [i]));
    const all = present.every((i) => ids[i] !== null) && present.every((i) => present.every((j) => members[i]!.has(ids[j]!)));
    // Every box is a member: the app, and each place's service address, as the front scenarios
    // give them through box 0.
    if (all && !applies) {
      stdin(world.boxes[0]!.device, `app-apply ${text(deployment(app))}`, at);
      for (const site of world.sites) stdin(world.boxes[0]!.device, `front-set ${site.label} ${SERVICE}`, at);
      applies = true;
      nextLook = ms + 500;
    }
    // The visitor where the person stands: a note waiting goes first; otherwise a look at the board.
    const visitor = visitorOf[visitorAt];
    if (applies && visitor && !outstanding.has(visitor)) {
      const note = notes.shift();
      if (note) {
        note.tries += 1;
        const id = `n${String(requests).padStart(5, '0')}`;
        sending.set(id, note);
        outstanding.set(visitor, id);
        stdin(visitor, `put ${id} ${name} /notes/${note.id} body=${text(note.text)} type=text/plain cache=60000 again=1 timeout=${REQUEST_TIMEOUT_MS}`, at);
        frames.visit(id, visitorAt, ms);
        requests += 1;
      } else if (ms >= nextLook) {
        const id = `b${String(requests).padStart(5, '0')}`;
        outstanding.set(visitor, id);
        stdin(visitor, `get ${id} ${name} /notes body=65536 cache=60000 again=1 timeout=${REQUEST_TIMEOUT_MS}`, at);
        frames.visit(id, visitorAt, ms);
        requests += 1;
        nextLook = ms + (looked === 0 ? 500 : BOARD_EVERY);
      }
    }
    if (all && ms >= nextMap) {
      for (let i = 0; i < boxes; i++) if (made[i] && on[i] && member(i)) stdin(world.boxes[i]!.device, 'map', at);
      nextMap = ms + MAP_EVERY;
    }

    if (linksChanged) {
      linksChanged = false;
      tellLinks();
    }
    post({ type: 'step', step, ms, lines, said, frames: frames.read(step, ms), sent: performance.timeOrigin + performance.now() });
    lines = [];
    said = [];
    for (const done of appliedNow.splice(0)) post({ type: 'applied', applied: done });
    if (step % MEMORY_EVERY === 0) post({ type: 'memory', step, memory: memory() });
    if (digestAsked && replay) {
      post({ type: 'digest', step, digest, entries });
      digestAsked = false;
    }
  }
  clearInterval(watch);
  return { step, digest, entries, applied, memory: memory() };

  function memory(): Memory {
    const simulator = (net as unknown as { x: { memory: WebAssembly.Memory } }).x.memory.buffer.byteLength;
    const costs = net.costs();
    const devices = costs.reduce((n, c) => n + Number(c.memory), 0);
    const each = costs.map((c) => ({ name: c.name, memory: Number(c.memory), calls: Number(c.calls), polls: Number(c.polls) }));
    return { simulator, devices, each, entries, frames: frames.bytesRead };
  }
});

void self;
