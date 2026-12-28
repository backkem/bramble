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
// The owner, as the front scenarios' harness does, acts on what the devices printed: box 0 is entered
// by the tab's owner key (decision 0064: the run tells the page its node id, the page answers with an
// admission, `enter`, an action of the run), at 100 ms at the earliest;
// once box 0 is a member, the other boxes of the start are made (their contact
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
import { Network, type EdgeFrame, type JournalEntry, type Outcome } from './network.js';
import { FrameReader, RECORDS, bound } from './frames.js';
import { supplier } from './supply.js';
import { APP_NAME, FORM_MAX, OWNER_PUT_MAX, STEP_MS, appsOf, readLine, termLine, typable, type Action, type Applied, type Done, type FromRun, type Init, type Line, type Memory, type Said, type ToRun } from './protocol.js';
import {
  GW_PORT,
  GUARD_BYTES,
  GUARD_MS,
  INTERNET_LATENCY,
  LAN_PORTS,
  LAPTOP_ARGS,
  LAPTOP_MEMORY,
  TERMINAL,
  laptop,
  laptopConfig,
  LATENCY,
  OBJECTS_QUOTA,
  DEVICE_IMPORTS,
  SEGMENT_PORTS,
  SERVICE,
  STATE_QUOTA,
  SYSTEM_PORTS,
  VISITOR_PORT,
  EDGE_IMAGE,
  MEETING_IMAGE,
  WAN,
  WORLD,
  boxConfig,
  contact,
  deployment,
  ingressAddr,
  valueText,
  front,
  homeConfig,
  lanName,
  linkEnds,
  nodePort,
  outerIp,
  routerPort,
  router,
  segment,
  setGround,
  systemSegment,
  text,
  visitorConfig,
} from './world.js';
import { tabBoxName } from './name.js';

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
/** What the node writes when a reader of its console waits for input (wasmshim's `READING_HINT`). */
const READING = '\x1b]5379;reading\x07';

const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
const hex = (b: ArrayBuffer) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, '0')).join('');

function entryText(e: JournalEntry): string {
  const what = e.record === 'output' ? `${e.stream} ${e.line}` : e.record === 'event' ? `${e.kind} ${e.fields.map(([k, v]) => `${k}=${v}`).join(' ')}` : `${e.level} ${e.message}`;
  return `${e.at} ${e.device} ${what}`;
}

serveRun<Init, Done>(async (init, ctx) => {
  const post = (m: FromRun) => ctx.post(m);
  const world = WORLD;
  // A linked tab (decision 0058): its ground first, before anything reads an address; whether it
  // joins the other tab's mesh. Its app, applied by the host, has a replica for every place of
  // both tabs.
  const tabs = init.tabs ?? null;
  if (tabs) setGround(tabs.ground);
  const joining = tabs?.role === 'join';
  const boxes = world.boxes.length;
  const app = tabs ? { ...world.app, replicas: world.sites.length * 2 } : world.app;
  const name = `${lanName(app)}:80`;
  const visitorOf = world.sites.map((_, s) => world.visitors.find((c) => c.site === s)?.device ?? null);
  const isVisitor = (d: string) => visitorOf.includes(d);
  // What the page sends while the network is still being built (whether the tail is on screen)
  // waits here until the run can act on it.
  const inbox: ToRun[] = [];
  let handle: ((m: ToRun) => void) | null = null;
  ctx.onMessage((p) => (handle ? handle(p as ToRun) : inbox.push(p as ToRun)));

  // A tab that meets through its own node (decision 0067, section 13.4): the page serves its edge
  // device's and its meeting device's imports (`meet.ts`), and its Internet is the meeting
  // device's links: no Internet switch, no home router of the page's, no edge.
  const meeting = tabs?.meet ?? null;
  const meetMod = meeting ? await import('./meet.js') : null;
  // The page's clock, not the Worker's own: one clock per tab, as the visitor sees it.
  meetMod?.setWall((init.wall ?? Date.now()) - Date.now());
  // An app's image by its hash (decisions 0070 and 0071): what a box's node supplies is translated
  // here, in a Worker of its own, when a replica is first made from it; the page is told of each.
  const images = supplier((translated) => post({ type: 'translated', translated }));
  const net = await Network.create(init.simulator, {
    seed: BigInt(init.seed),
    components: init.components,
    supply: images.supply,
    ...(meetMod ? { deviceImports: meetMod.meetingImports({ post: (id, op) => post({ type: 'peer', id, op }) }) } : {}),
  });
  // What the boxes' fabric may create devices from: their routers, the noticeboard's replicas
  // and each place's front.
  net.setCatalog(['router', 'bramble-app-noticeboard', 'bramble-front', ...(meeting ? [MEETING_IMAGE, EDGE_IMAGE] : [])]);
  // What a supplied image may import: what an ordinary device does, as on a box (decision 0070,
  // section 4): no `wasmnet:infra`, no host extension.
  net.setSupplyAdmission(DEVICE_IMPORTS);
  // What the simulator keeps of the run's records, set before any device or link is made
  // (decisions 0037 and 0041): every link a ring of its newest packets' first bytes, for the tail
  // (frames.ts), the links the boxes' fabric wires (a router's uplink, a front's cable) by the
  // network's defaults; no frame log; the journal's newest entries, read after every step; the
  // newest op states; no output for the devices whose lines the journal has, and a ring of bytes
  // for a laptop's console.
  const records = init.records ?? RECORDS;
  bound(net, records);
  const frames = new FrameReader(net, world, records.keep);
  const drawn = frames.linkOptions;
  const wan = meeting ? null : await net.device(WAN, 'switch', { ports: String(Math.max(4, world.sites.length)) });
  const lans: Awaited<ReturnType<Network['device']>>[] = [];
  for (const [s, site] of world.sites.entries()) {
    const lan = await net.device(site.lan, 'switch', { ports: String(LAN_PORTS) });
    lans.push(lan);
    // A tab that meets: its box 0's node starts the place's home router itself, on this port.
    if (!wan) continue;
    const gw = await net.device(site.gw, 'router', homeConfig(s));
    net.link(gw.port(0), lan.port(GW_PORT), LATENCY, drawn);
    net.link(gw.port(1), wan.port(s), INTERNET_LATENCY, drawn);
  }
  for (const [k, v] of world.visitors.entries()) {
    const dev = await net.device(v.device, 'bramble-client', visitorConfig(k), { journalStdio: true });
    net.link(dev.port(0), lans[v.site]!.port(VISITOR_PORT + k), LATENCY, drawn);
  }
  // A linked tab's edge: the other tab's Internet attaches at this one's (edge.ts). Its code is
  // fetched only here, in a linked tab.
  const replaying = init.script !== undefined;
  const edge = tabs && wan ? await (await import('./edge.js')).Edge.make(net, wan, world.sites.length, INTERNET_LATENCY, drawn, replaying ? (init.injected ?? []) : null, tabs.keep) : null;
  // The signaller root goes on the meeting device's own disk once its node has made it (decision
  // 0067, 11.6): tried at each step's end until the device is there; the device reads its disk
  // again each second. The root is in this Worker's memory only, and in that disk.
  let rootImage = meeting && meetMod ? meetMod.diskImage(new Map([['signaller-root', new TextEncoder().encode(meeting.root)]])) : null;
  let rootRefused = '';
  const loadRoot = () => {
    if (!rootImage) return;
    // `wn_disk_load`: `device` NUL `disk` NUL, then the image (wasmnet-disk-page).
    const names = new TextEncoder().encode('m0\0meeting\0');
    const input = new Uint8Array(names.length + rootImage.length);
    input.set(names);
    input.set(rootImage, names.length);
    try {
      net.callExport('wn_disk_load', input);
      rootImage = null;
      console.info('the meeting device m0: its root is on its disk');
    } catch (err) {
      // Until the node has made its meeting device: said once for each new reason.
      const why = err instanceof Error ? err.message : String(err);
      if (why !== rootRefused) console.warn(`the meeting device m0: its root not on its disk yet: ${why}`);
      rootRefused = why;
    }
  };
  // What this tab's boxes hold, for the meeting device's disk (decision 0067, section 11.11, a
  // stopgap): written between steps once the root is there, beside it, when the page sent anew.
  let heldText: string | null = null;
  const loadHeld = () => {
    if (!meetMod || rootImage || heldText === null) return;
    const names = new TextEncoder().encode('m0\0meeting');
    const entries = meetMod.diskEntries(net.callExport('wn_disk_export', names));
    entries.set('held', new TextEncoder().encode(heldText));
    const image = meetMod.diskImage(entries);
    const input = new Uint8Array(names.length + 1 + image.length);
    input.set(names);
    input.set(image, names.length + 1);
    net.callExport('wn_disk_load', input);
    heldText = null;
  };
  // The join room (decision 0090): what the dialog asks put on the meeting device's disk between
  // steps, and the room's lines read back from it, told to the page when they changed.
  const joinPut: [string, string][] = [];
  let joinSaid: string | null = null;
  let joinRead = 0;
  const syncJoin = () => {
    if (!meetMod || rootImage) return;
    joinRead += 1;
    if (joinPut.length === 0 && joinRead % 4 !== 0) return;
    const names = new TextEncoder().encode('m0\0meeting');
    let entries: Map<string, Uint8Array>;
    try {
      entries = meetMod.diskEntries(net.callExport('wn_disk_export', names));
    } catch {
      return;
    }
    const said = entries.get('join-said');
    const text = said ? new TextDecoder().decode(said) : '';
    if (text !== joinSaid) {
      joinSaid = text;
      post({ type: 'join-said', text });
    }
    if (joinPut.length === 0) return;
    for (const [k, v] of joinPut.splice(0)) entries.set(k, new TextEncoder().encode(v));
    const image = meetMod.diskImage(entries);
    const input = new Uint8Array(names.length + 1 + image.length);
    input.set(names);
    input.set(image, names.length + 1);
    net.callExport('wn_disk_load', input);
  };
  /** Makes box `i`: its app and system segments, the composed node with its two disks, its cables; `reach`: another tab's mesh's contact (decision 0058). */
  const made: boolean[] = Array(boxes).fill(false);
  const make = async (i: number, node0: string | null, reach?: string) => {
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
    const box = await net.device(b.device, 'bramble-node', boxConfig(world, i, node0, ports, reach, meeting && i === 0 ? { relay: meeting.relay, outer: outerIp(0), mac: tabs!.ground.gwMac[0]! } : undefined, tabBoxName(navigator.userAgent, b.name)), {
      journalStdio: true,
      infra: true,
      // Its node may supply images, so it states that it runs them (decision 0070, section 5).
      infraSupply: true,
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
  // A tab that joins another's mesh makes its boxes once it has that mesh's contact (`mesh`).
  if (!joining) await make(0, null);
  post({ type: 'started', seed: init.seed, stepMs: STEP_MS, devices: 1 + world.sites.length * 2 + world.visitors.length + 3 });

  // ---- what the owner reads ----
  const ids: (string | null)[] = Array(boxes).fill(null);
  const members: Set<string>[] = Array.from({ length: boxes }, () => new Set());
  /** Box 0's invite texts in the order it gave them, and the boxes waiting for one, in the order they were asked for. */
  const awaiting: number[] = [];
  const inviteFor: (string | null)[] = Array(boxes).fill(null);
  const joinSent: boolean[] = Array(boxes).fill(false);
  /**
   * A linked tab (decisions 0058 and 0062). Any tab whose box 0 is a member: what another tab
   * asked for (`invites`), whether box 0 was asked, the invites it gave for it (in `awaiting` as
   * `REMOTE`), and whether they were sent. A joining tab: the contact and invites it was given
   * (`mesh`).
   */
  const REMOTE = -1;
  // Typed by `as`: they are set in `carryOut`, which the loop calls, so a plain `= null` would
  // narrow them to null for the whole loop.
  let remote = null as { boxes: number; asked: boolean; told: boolean; invites: string[] } | null;
  let mesh = null as { contact: string; invites: string[] } | null;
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
  // ---- the laptops (decision 0039) ----
  /**
   * Whether the network has the terminal's component: a live run is given it after it began
   * (`component`, when its tab is first opened) and adds it then (`addComponent`); a replay may
   * be given it at the start (`init.components`).
   */
  let terminal = TERMINAL in init.components;
  /**
   * A laptop: its device; whether it crashed (and why); since when its shell is busy with a typed
   * line (ms of the boxes' clock), and when the guard interrupted that (null: not yet); the
   * output's offset when the line was typed or interrupted; how far the run has read the output
   * (every step, by offset: the simulator keeps only its newest bytes, decision 0041), the end of
   * what it read since the line (to find the node's hint cut between two reads), and a SHA-256
   * chained over everything read.
   */
  type Laptop = { dev: Awaited<ReturnType<Network['device']>> | null; crashed: string | null; busySince: number | null; interrupted: number | null; typedAt: bigint; read: bigint; tail: string; digest: string };
  const laptops: Laptop[] = world.sites.map(() => ({ dev: null, crashed: null, busySince: null, interrupted: null, typedAt: 0n, read: 0n, tail: '', digest: '' }));
  /** Whether the Terminal tab is on screen, whose laptop it shows, and how far the page has read its screen. */
  let screen = { want: false, site: 0, from: 0 };
  /** What the run did about a laptop this step, for the page. */
  let laptopNews: Extract<FromRun, { type: 'laptop' }>[] = [];
  const laptopAt = (device: string) => world.sites.findIndex((_, s) => laptop(s) === device);
  /** Makes the laptop at site `s` on the first free port of its place's switch, with its CPU and memory bounds. */
  const makeLaptop = async (s: number) => {
    const lan = world.sites[s]!.lan;
    const used = new Set([GW_PORT, ...world.visitors.map((_, k) => VISITOR_PORT + k)]);
    for (const l of net.links()) for (const m of l.name.matchAll(new RegExp(`(?:^|-)${lan}\\.(\\d+)`, 'g'))) used.add(Number(m[1]));
    const port = Array.from({ length: LAN_PORTS }, (_, p) => p).find((p) => !used.has(p));
    if (port === undefined) return;
    // Its output is not journalled line by line: the screen reads it by offset, and a printer's
    // 1 MiB of `y` lines journalled took the simulator from about 20 to 570 MiB (wasmnet gap 53).
    // The simulator keeps its newest bytes (`records.laptop`), however long the laptop prints. A
    // replay compares the laptops' output itself (`Done.laptops`).
    const dev = await net.device(laptop(s), TERMINAL, laptopConfig(s), { args: LAPTOP_ARGS, memory: LAPTOP_MEMORY, crashAlone: true, output: records.laptop });
    net.link(dev.port(0), lans[s]!.port(port), LATENCY, drawn);
    laptops[s]!.dev = dev;
  };

  let visitorAt = world.visitorAt;
  let looked = 0;
  /** Each visitor's request in flight, by its id. */
  const outstanding = new Map<string, string>();
  /** The notes the person added, waiting to be sent or sent again; and the ones in flight, by request id. */
  const notes: { id: string; text: string; tries: number }[] = [];
  const sending = new Map<string, { id: string; text: string; tries: number }>();
  let entries = 0;
  let journalLost = 0;
  let digest = '';
  let batchText = '';
  let lines: Line[] = [];
  /** The boxes' lines as printed and the lines typed to them, this step (the machine room's console). */
  let said: Said[] = [];
  /** A box was made, or the simulator journalled a link added or removed: the page is told the links again. */
  let linksChanged = true;
  const boxOf = (device: string) => world.boxes.findIndex((b) => b.device === device);

  /** The boxes that hold each supplied image, by digest, from the journal's `infra-supply` and `component-dropped`. */
  const holders = new Map<string, Set<string>>();
  const read = (fresh: JournalEntry[]) => {
    // The journal is a ring (decision 0041): entries it dropped before the run read them would
    // start this batch past the next index; counted, never expected.
    const first = net.journalFirst();
    if (first > entries) {
      journalLost += first - entries;
      entries = first;
    }
    entries += fresh.length;
    for (const e of fresh) {
      batchText += `${entryText(e)}\n`;
      const at = Number(e.at) / 1e6;
      if (e.record === 'event') {
        if (e.kind === 'link-added' || e.kind === 'link-removed') linksChanged = true;
        // A supplied image is held by the boxes whose nodes supplied it; once none does, the
        // simulator has let it go, and its glue's URL is revoked (decision 0071).
        if (e.kind === 'infra-supply' || e.kind === 'component-dropped') {
          const digest = e.fields.find(([k]) => k === 'digest')?.[1];
          if (digest) {
            const by = holders.get(digest) ?? new Set<string>();
            if (e.kind === 'infra-supply') by.add(e.device);
            else by.delete(e.device);
            if (by.size > 0) holders.set(digest, by);
            else {
              holders.delete(digest);
              images.dropped(digest);
            }
          }
        }
        const ls = laptopAt(e.device);
        if (ls >= 0 && e.kind === 'device-crashed' && laptops[ls]!.crashed === null) {
          // Started again at the step's end (the guard, below).
          laptops[ls]!.crashed = e.fields.map(([k, v]) => `${k}=${v}`).join(' ') || 'crashed';
        }
        lines.push({ at, device: e.device, rec: 'event', kind: e.kind, f: Object.fromEntries(e.fields) });
        continue;
      }
      if (e.record === 'output' && boxOf(e.device) >= 0) said.push({ at, box: boxOf(e.device), rec: e.stream === 'stdout' ? 'out' : 'err', text: e.line });
      if (e.record !== 'output' || e.stream !== 'stdout') continue;
      // A laptop's lines are in the journal, and its screen is read by offset: they are not the page's lines.
      if (laptopAt(e.device) >= 0) continue;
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
        if (kind === 'reply' && f.command === 'overview') others = appsOf(f).map((a) => a.name).filter((n) => n !== world.app.name);
        if (box === 0 && kind === 'reply' && f.command === 'invite' && f.invite) {
          const to = awaiting.shift();
          if (to === REMOTE) remote?.invites.push(f.invite);
          else if (to !== undefined) inviteFor[to] = f.invite;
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
  const stdin = (device: string, line: string, at: bigint, by: 'page' | 'you' = 'page', shown = line) => {
    const box = boxOf(device);
    const held = booting[box];
    const ms = Number(at) / 1e6;
    if (held) held.lines.push({ line, by });
    else net.op({ kind: 'stdin', device, bytes: `${line}\n`, at });
    if (box >= 0) said.push({ at: ms, box, rec: 'in', text: shown, by, ...(held ? { held: true } : {}) });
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
    else if (m.type === 'component' && m.key === TERMINAL && !terminal) {
      net.addComponent(m.key, m.source);
      terminal = true;
    }
    else if (m.type === 'screen') screen = { want: m.want, site: m.site, from: m.from };
    else if (m.type === 'edge' && !replay) edge?.take(m.frames);
    else if (m.type === 'peer') meetMod?.peerHeard(m.id, m.event);
    else if (m.type === 'held') heldText = m.text;
    else if (m.type === 'join') joinPut.push(...Object.entries(m.put));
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
  /** Starts asked of the simulator, their end not seen yet: one it refuses (the tab out of memory, say) is said, its box off again. */
  const starts: { op: number; box: number | null; site: number | null }[] = [];
  const restore = (b: number, at: bigint) => {
    linkState([...downed[b]!], true, at);
    downed[b]!.clear();
  };
  /** The first box of site `s` that is made, on and cabled, or -1. */
  const entry = (s: number) => world.boxes.findIndex((b, i) => b.site === s && made[i] && on[i] && cabled[i]);
  /** Whether box `i` is in the mesh, by its own lines. */
  const member = (i: number) => ids[i] !== null && members[i]!.has(ids[i]!);
  /** The box whose node the owner's commands on objects and apps are typed to: the first that is on and a member, or -1. */
  const through = () => world.boxes.findIndex((_, i) => made[i] && on[i] && member(i));
  /** The mesh's apps but the noticeboard, as the last `overview` names them (decision 0108). */
  let others: string[] = [];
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
      starts.push({ op: net.op({ kind: 'start-device', device: world.boxes[action.box]!.device, at }), box: action.box, site: null });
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
      // In every tab, an added box joins through its tab's box 0, its place's reachable box (decision 0062).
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
    } else if (action.kind === 'terminal' && laptops.every((l) => !l.dev) && terminal) {
      for (const s of world.sites.keys()) await makeLaptop(s);
      linksChanged = true;
    } else if ((action.kind === 'term' || action.kind === 'interrupt') && laptops[action.site]?.dev && laptops[action.site]!.crashed === null) {
      const l = laptops[action.site]!;
      if (action.kind === 'term') {
        const line = termLine(action.line);
        if (line === null) return;
        net.op({ kind: 'stdin', device: laptop(action.site), bytes: `${line}\n`, at });
        // Busy from here until the shell reads its console again (the guard, below); a line typed
        // while it is busy waits in its input, and does not start the guard's count again.
        if (l.busySince === null) {
          // The guard counts what it prints from the end of this step's output on.
          l.tail = '';
          l.typedAt = l.read;
          l.busySince = Number(at / MS);
          l.interrupted = null;
        }
      } else net.op({ kind: 'stdin', device: laptop(action.site), bytes: '\x03', at });
    } else if (action.kind === 'enter' && made[action.box] && on[action.box] && /^BRAMBLE-ADMISSION:[A-Z2-7]{1,4096}$/.test(action.text)) {
      // The page's admission for a box (decision 0064): its owner key's rooted seed and an owner
      // add of the box's node id. No secret: it names its box.
      stdin(world.boxes[action.box]!.device, `enter ${action.text}`, at);
    } else if (action.kind === 'put' && through() >= 0 && action.objects.length > 0 && action.objects.every((o) => /^[\x21-\x7e]{1,1024}$/.test(o.key) && (o.bytes.length <= OWNER_PUT_MAX || /^[0-9a-f]{64}$/.test(o.sha256 ?? '')))) {
      // The owner's objects (an app's image as one object, a site's files: decisions 0070 and
      // 0072), typed to one box's node as the page types the owner's other commands; the console
      // shows each by its key and size. One past a line's room goes in pieces, after a start that
      // names its size and hash (the owner's put in pieces).
      const box = world.boxes[through()]!.device;
      for (const o of action.objects) {
        const type = o.type ? ` ${text(o.type)}` : '';
        if (o.bytes.length <= OWNER_PUT_MAX) {
          stdin(box, `object-put ${text(o.key)} ${valueText(o.bytes)}${type}`, at, 'page', `object-put ${o.key} (${o.bytes.length} bytes)`);
          continue;
        }
        stdin(box, `object-put-start ${text(o.key)} ${o.bytes.length} ${o.sha256}${type}`, at, 'page', `object-put-start ${o.key} (${o.bytes.length} bytes)`);
        for (let from = 0; from < o.bytes.length; from += OWNER_PUT_MAX) {
          stdin(box, `object-put-more ${valueText(o.bytes.subarray(from, from + OWNER_PUT_MAX))}`, at, 'page', `object-put-more (${Math.min(OWNER_PUT_MAX, o.bytes.length - from)} bytes)`);
        }
      }
    } else if (action.kind === 'apply' && through() >= 0) {
      stdin(world.boxes[through()]!.device, `app-apply ${text(action.text)}`, at);
    } else if (action.kind === 'remove' && through() >= 0 && (action.app === undefined || APP_NAME.test(action.app)) && (action.image === undefined || /^sha256:[0-9a-f]{64}$/.test(action.image))) {
      const box = world.boxes[through()]!.device;
      if (action.app !== undefined) stdin(box, `app-delete ${action.app}`, at);
      if (action.image !== undefined) stdin(box, `object-delete _images/${action.image.slice('sha256:'.length)}`, at);
    } else if (action.kind === 'visit' && visitorOf[visitorAt] && entry(visitorAt) >= 0 && /^i[a-z0-9-]{1,31}$/.test(action.id) && APP_NAME.test(action.app) && /^\/[\x21-\x7e]{0,1000}$/.test(action.path) && (action.form?.length ?? 0) <= FORM_MAX) {
      // The visitor where the person stands asks an app by its name (the layer 7 router's `Host`)
      // at the way in of a box of its place that is on, as the images scenario's visitor does.
      const [visitor, to] = [visitorOf[visitorAt]!, ingressAddr(world, entry(visitorAt))];
      if (action.form === undefined) stdin(visitor, `get ${action.id} ${to} ${action.path} host=${action.app} body=${action.whole ? 65536 : 'head'} timeout=${REQUEST_TIMEOUT_MS}`, at);
      else {
        // The client has no command for a form: the request as it is, byte for byte. A word of its line with `=` in it would be an option.
        const length = new TextEncoder().encode(action.form).length;
        const request = `POST ${action.path} HTTP/1.1\r\nHost: ${action.app}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: ${length}\r\nConnection: close\r\n\r\n${action.form}`;
        stdin(visitor, `raw ${action.id} ${to} ${text(request).replaceAll('=', '%3D')} timeout=${REQUEST_TIMEOUT_MS}`, at);
      }
    } else if (action.kind === 'leave') {
      // The word of leaving (decision 0063): each box says it for itself.
      for (let i = 0; i < boxes; i++) if (made[i] && on[i]) stdin(world.boxes[i]!.device, 'leave', at);
    } else if (action.kind === 'invites' && tabs !== null && (remote === null || remote.told) && action.boxes >= 0) {
      // A first ask, or a joining tab that came again (reloaded, or another): new invites.
      remote = { boxes: action.boxes, asked: false, told: false, invites: [] };
    } else if (action.kind === 'mesh' && joining && mesh === null) {
      mesh = { contact: action.contact, invites: action.invites };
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

  let entering = false;
  let started = false;
  let applies = false;
  let requests = 0;
  let nextLook = 0;
  let nextMap = MAP_EVERY;
  let outcome: Outcome = { kind: 'deadline', at: 0n, pending: 0n };
  // A step that takes long says so while it runs: the simulator's time and each device's costs.
  let stepStarted: number | null = null;
  // While the simulator waits on a call that suspended (a supplied image's translation, decision
  // 0071), the network refuses to be called again: the step's start and the last memory read
  // between steps stand in.
  let lastMemory: Memory | null = null;
  const watch = setInterval(() => {
    if (stepStarted === null || performance.now() - stepStarted < 2_000) return;
    let virtualMs = step * STEP_MS;
    let now: Memory | null = lastMemory;
    try {
      virtualMs = Number(net.now() / 1000n) / 1000;
      now = memory();
    } catch {
      // the network is inside a call
    }
    if (now) post({ type: 'slow', step, virtualMs, wallMs: Math.round(performance.now() - stepStarted), memory: now });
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
    // A linked tab hands out what its Internet sent towards the other tab as it is sent (a replay
    // has no edge, and nothing to send).
    outcome = await net.run({ deadline, onJournal: read, ...(edge && !replay ? { onEdge: (fs: EdgeFrame[]) => post({ type: 'edge', frames: edge.handOut(fs) }) } : {}) });
    stepStarted = null;
    if (outcome.kind === 'failed') throw new Error(`the network failed at ${outcome.at} ns: ${outcome.message}`);
    digest = hex(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(`${digest}\n${batchText}`)));
    batchText = '';
    const ms = step * STEP_MS;
    const at = deadline + MS;
    // What the other tab sent during the step goes in now, one nanosecond after its deadline, before
    // anything else this step's end does (a replay: what the live run put in at this step).
    if (edge) await edge.putIn(step, deadline + 1n);
    loadRoot();
    loadHeld();
    syncJoin();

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

    // Box 0 is entered by the tab's owner key (decision 0064): the run tells the page its node id
    // once it booted, and the page answers with an admission (`enter`, an action of the run). Every
    // tab's box 0 alike, but for a tab joining by invites another tab gave (0058's `?tabs=join`).
    if (!entering && made[0] && ids[0] !== null && ms >= 100 && (!joining || (mesh !== null && inviteFor[0] === null))) {
      if (!replay) post({ type: 'node', box: 0, node: ids[0]! });
      entering = true;
    }
    // A linked tab that joins (decisions 0058 and 0062): its box 0 first, with the contact of the
    // tab that gave the invites (any tab whose box 0 is a member) and the first of them. Box 0 is
    // its own place's reachable box as well.
    if (!made[0] && joining && mesh) {
      await make(0, null, mesh.contact);
      inviteFor[0] = mesh.invites[0] ?? null;
      linksChanged = true;
    }
    // Box 0 is a member: the other boxes of the start are made, with box 0 as their contact, in
    // every tab alike. A joining tab gives them the invites it was given; past those, and in the
    // founding tab, box 0 invites them.
    if (!started && member(0)) {
      let k = 1;
      for (let i = 1; i < boxes; i++) {
        if (world.boxes[i]!.added) continue;
        await make(i, ids[0]!);
        const given = joining ? (mesh?.invites[k++] ?? null) : null;
        if (given !== null) inviteFor[i] = given;
        else {
          stdin(world.boxes[0]!.device, 'invite', at);
          awaiting.push(i);
        }
      }
      started = true;
      linksChanged = true;
    }
    // A linked tab whose box 0 is a member, the founding one or one that joined (decision 0062):
    // asked for another tab's invites, box 0 gives them, and they go back over the link with its
    // contact once it gave them all.
    if (remote && !remote.asked && member(0)) {
      for (let k = 0; k < remote.boxes; k++) {
        stdin(world.boxes[0]!.device, 'invite', at);
        awaiting.push(REMOTE);
      }
      remote.asked = true;
    }
    if (remote && remote.asked && !remote.told && remote.invites.length >= remote.boxes) {
      post({ type: 'mesh', contact: contact(ids[0]!), invites: remote.invites });
      remote.told = true;
    }
    for (let i = joining ? 0 : 1; i < boxes; i++) {
      if (!joinSent[i] && made[i] && ids[i] !== null && inviteFor[i] !== null) {
        stdin(world.boxes[i]!.device, `join ${inviteFor[i]}`, at);
        joinSent[i] = true;
      }
    }
    const present = world.boxes.flatMap((b, i) => (b.added ? [] : [i]));
    const all = present.every((i) => ids[i] !== null) && present.every((i) => present.every((j) => members[i]!.has(ids[j]!)));
    // Every box is a member: the app, and each place's service address, as the front scenarios
    // give them through box 0.
    // A linked tab's host waits for the joining tab's boxes too, so that the app's replicas spread
    // over both tabs' places; the joining tab sets its own places' service address, and applies
    // nothing.
    // A tab that founds a mesh behind the door (decision 0064) applies at once: its board must not
    // wait for another tab that may never come; the app's placement moves a replica to a tab that
    // joins later, as it does for any place that comes.
    const linkedReady = !tabs || joining || tabs.alone === true || (remote !== null && remote.told && members[0]!.size >= present.length + remote.boxes);
    if (all && linkedReady && !applies) {
      if (!joining) stdin(world.boxes[0]!.device, `app-apply ${text(deployment(app))}`, at);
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
      // The mesh's apps (decision 0108), of one box: which there are, and of each what is not in that list.
      if (through() >= 0) for (const line of ['overview', ...others.map((a) => `app-status ${a}`)]) stdin(world.boxes[through()]!.device, line, at);
      nextMap = ms + MAP_EVERY;
    }

    // The laptops: the guard, from each busy laptop's output, and the screen on display.
    const screens: Extract<FromRun, { type: 'screen' }>[] = [];
    for (const [s, l] of laptops.entries()) {
      if (!l.dev) continue;
      const restart = (what: 'restarted', why: string, stop: boolean) => {
        // Started again: a fresh boot of the same laptop, on the same cable. Its console output
        // goes on where it was.
        if (stop) net.op({ kind: 'stop-device', device: laptop(s), at });
        starts.push({ op: net.op({ kind: 'start-device', device: laptop(s), at: at + MS }), box: null, site: s });
        laptopNews.push({ type: 'laptop', site: s, at: ms, what, why });
        l.busySince = null;
        l.interrupted = null;
      };
      if (l.crashed !== null) {
        // A laptop that crashed (past its memory, or a fault of its own) is started again.
        laptopNews.push({ type: 'laptop', site: s, at: ms, what: 'crashed', why: l.crashed });
        restart('restarted', 'it crashed', false);
        l.crashed = null;
        continue;
      }
      const shown = screen.want && screen.site === s;
      // What it printed this step, by offset (at most about 13 KB at its line speed): a
      // started-again laptop's output goes on where it was, and the simulator keeps only its
      // newest bytes, so the run reads every step and chains what it read into the digest.
      const out = net.outputFrom(l.dev, l.read);
      l.read = out.from + BigInt(out.bytes.length);
      if (out.bytes.length > 0) l.digest = hex(await crypto.subtle.digest('SHA-256', new Uint8Array([...new TextEncoder().encode(l.digest), ...out.bytes])));
      if (l.busySince !== null) {
        const fresh = l.tail + new TextDecoder('latin1').decode(out.bytes);
        l.tail = fresh.slice(-(READING.length - 1));
        const printed = Number(l.read - l.typedAt);
        if (fresh.includes(READING)) {
          l.busySince = null;
          l.interrupted = null;
        } else if (l.interrupted === null && (ms - l.busySince >= GUARD_MS || printed >= GUARD_BYTES)) {
          // First Ctrl-C, as a person at the keyboard would.
          const why = ms - l.busySince >= GUARD_MS ? `it ran ${GUARD_MS / 1000} s of the boxes’ clock` : `it printed ${GUARD_BYTES >> 20} MiB`;
          net.op({ kind: 'stdin', device: laptop(s), bytes: '\x03', at });
          laptopNews.push({ type: 'laptop', site: s, at: ms, what: 'stopped', why });
          l.interrupted = ms;
          l.typedAt = l.read;
        } else if (l.interrupted !== null && (ms - l.interrupted >= GUARD_MS || printed >= GUARD_BYTES)) {
          // Ctrl-C did not end it (toybox's shell does not leave a loop of its own on SIGINT):
          // the laptop is started again.
          restart('restarted', `Ctrl-C did not stop it in ${GUARD_MS / 1000} s`, true);
        }
      }
      if (shown) {
        // The screen, from where the page has read it: what is new, or from the oldest byte
        // kept when the ring dropped some since (the screen says so).
        const { from, bytes } = net.outputFrom(l.dev, BigInt(screen.from));
        if (bytes.length > 0) {
          const end = Number(from) + bytes.length;
          screens.push({ type: 'screen', site: s, from: Number(from), bytes, total: end });
          screen.from = end;
        }
      }
    }

    if (linksChanged) {
      linksChanged = false;
      tellLinks();
    }
    post({ type: 'step', step, ms, lines, said, frames: frames.read(step, ms), sent: performance.timeOrigin + performance.now() });
    lines = [];
    said = [];
    for (const done of appliedNow.splice(0)) post({ type: 'applied', applied: done });
    for (const n of laptopNews.splice(0)) post(n);
    const states = starts.length ? net.opStates() : [];
    for (const s of starts.splice(0)) {
      const st = states[s.op - net.opStatesFirst()];
      if (st?.state === 'pending') starts.push(s);
      if (st?.state !== 'failed') continue;
      if (s.box !== null) {
        // Off again, as before it was plugged in: plugging it in tries again.
        on[s.box] = false;
        booting[s.box] = null;
        if (cabled[s.box]) cut(s.box, cables(s.box, [world.boxes[s.box]!.device, router(s.box)]), at);
      }
      post({ type: 'start-failed', box: s.box, site: s.site, at: ms, why: st.message ?? '' });
    }
    for (const sc of screens) ctx.post(sc satisfies FromRun, [sc.bytes.buffer as ArrayBuffer]);
    if (step % MEMORY_EVERY === 0) post({ type: 'memory', step, memory: memory() });
    if (digestAsked && replay) {
      post({ type: 'digest', step, digest, entries });
      digestAsked = false;
    }
  }
  clearInterval(watch);
  // Each laptop's console output, for a replay to compare: the newest bytes the simulator keeps,
  // how many it wrote, and the digest of all of it.
  const screensAtEnd = laptops.map((l) => (l.dev ? { kept: new TextDecoder().decode(net.output(l.dev)), total: Number(l.read), digest: l.digest } : null));
  return { step, digest, entries, applied, memory: memory(), laptops: screensAtEnd, edge: edge?.done() ?? null };

  function memory(): Memory {
    const simulator = (net as unknown as { x: { memory: WebAssembly.Memory } }).x.memory.buffer.byteLength;
    const costs = net.costs();
    const devices = costs.reduce((n, c) => n + Number(c.memory), 0);
    const each = costs.map((c) => ({ name: c.name, memory: Number(c.memory), calls: Number(c.calls), polls: Number(c.polls) }));
    lastMemory = { simulator, devices, each, entries, journalLost, frames: frames.bytesRead };
    return lastMemory;
  }
});

void self;
