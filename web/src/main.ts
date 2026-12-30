// The playground (decisions 0022, 0027 and 0029): downloads and compiles the simulator and the
// components once, starts a run in a Worker (run.ts) on load, reads what it reports (reader.ts)
// and draws it (shelf.ts, the visitor's pane and the packet tail below). What the person does
// goes to the run as an action. The page decides nothing a box does.
//
// `window.bramble` is for tests and the curious: the view, the story, the actions the run
// carried out, a digest of its journal, and a replay of a seed and its actions in a Worker of
// its own.

import { hasJspi, JSPI_MISSING } from './codelib-web/dist/jspi.js';
import { runInWorker, type WorkerRun } from './codelib-web/dist/worker/index.js';
import type { ComponentSource } from './network.js';
import type { Translated } from './supply.js';
import type { TranslateAnswer } from './translator.js';
import { Drawer, type Machine, type Source, type TerminalSource } from './drawer.js';
import { Screen } from './term.js';
import { type Other, drawOthers } from './name.js';
import { STEP_MS, type Action, type Applied, type Done, type Frame, type FrameBytes, type FromRun, type Init, type Line, type Memory, type Said, type ToRun, type Trip } from './protocol.js';
import { Reader, T, olderWords, type View, type Visit } from './reader.js';
import { Room } from './room.js';
import { Shelf, clearShelf, drawBranding } from './shelf.js';
import { EDGE_IMAGE, MEETING_IMAGE, NOTE_MAX, TERMINAL, WORLD, lanName, laptop, linked, setGround } from './world.js';
import type { Injected } from './edge.js';
import type { TabsInit, TabsLink } from './tabs.js';
import type { Login } from './passkey.js';
import { Owner, admissionComponent, useAdmission } from './owner.js';
import { Expand } from './expand.js';
import { type QrEncode, qrComponent } from './qr.js';
import { MeetingMark, heldText, replicationWords, starvedWords, type MeetingDoor } from './mark.js';
import { takeItHome } from './home.js';
import { Apps } from './apps.js';
import { films } from './film.js';
import { firefliesPlace, gameTab } from './game.js';
import { againInPlayground, playground, showPlayground } from './play.js';
import { WinTabs } from './wintabs.js';

type AssetComponent = { module: string; moduleBytes: number; componentBytes: number; coreModules: { file: string; path: string; bytes: number }[]; imports: string[]; digest: string };
interface Assets {
  simulator: { file: string; bytes: number };
  components: Record<string, AssetComponent>;
  /** The components the page fetches only when asked (the terminal's: decision 0039), by key. */
  onDemand?: Record<string, AssetComponent>;
  /** What the machine room's Components list (scripts/build.mjs); absent from an older build. */
  machine?: Machine;
  /**
   * The admission component (decision 0081, "The page"): instantiated on this thread beside the
   * owner key, never handed to the run.
   */
  admission: AssetComponent;
  /** A join code's QR code (decision 0090): likewise on this thread; absent from an older build. */
  qr?: AssetComponent;
}
type Loaded = {
  simulator: WebAssembly.Module;
  components: Record<string, ComponentSource>;
  bytes: number;
  machine: Machine | null;
  /** The on-demand components, not fetched yet. */
  onDemand: Record<string, AssetComponent>;
  /** Compiles a core module once (shared with the components loaded at start). */
  compile: (path: string) => Promise<WebAssembly.Module>;
  /** Whether a core module is one of the components loaded at start. */
  atStart: (path: string) => boolean;
};

const $ = (id: string) => document.getElementById(id)!;
const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c] ?? c);
const params = new URLSearchParams(location.search);
/** The speed a run starts at: virtual seconds per wall second (`?speed=`). Four to one by the owner's decision 8. */
const SPEED = Number(params.get('speed') ?? 4) || 4;
let SEED = params.get('seed') ?? '1';
/**
 * Two tabs linked (decision 0058): only with `?tabs=host` or `?tabs=join`, whose code is fetched
 * then (`main`); a page without it never fetches or makes any of it.
 */
const TABS = params.get('tabs') === 'host' || params.get('tabs') === 'join';
let tabsInit: TabsInit | null = null;
let tabsLink: TabsLink | null = null;
/**
 * "Expand mesh" (decision 0064): offered only on a page built with a relay and without `?tabs=`;
 * the door's code (the signaller's with it) is fetched when the tab expands, and a page that never
 * does is the page as before. `login` is the door the tab's key opened.
 */
const RELAY = document.querySelector<HTMLMetaElement>('meta[name="bramble-relay"]')?.content.trim() || null;
/**
 * The build's switch (`BRAMBLE_MEETING=device`, decision 0067, section 13.4): a tab that expands
 * meets through its own node, its meeting device and HTTP edge device started through its fabric
 * as a `brambled` box's are, the page serving their imports (`meet.ts`, `peers.ts`), in place of
 * the door the page runs itself (`passkey.ts`, `door.ts`). Off by default until it carries every
 * check of the page.
 */
const MEETING = document.querySelector<HTMLMetaElement>('meta[name="bramble-meeting"]')?.content.trim() === 'device';
/** The meeting device's peer connections, while a run that meets is live. */
let peers: import('./peers.js').Peers | null = null;
let login: Login | null = null;
/** The apps somebody added (decision 0108); none before the page's boxes run. */
let apps: Apps | null = null;
let expand: Expand | null = null;
/** The QR encoder, once its component is ready. */
let qrEncode: QrEncode | null = null;
/**
 * The tab's owner key (decision 0064), from the moment it loads: random by default, then
 * imported or a passkey's. Its secret is never in `window.bramble`, the run, the DOM or storage.
 */
let owner: Owner | null = null;
/** A step's wall time past which the page takes the simulator to have stopped keeping time. */
const STALL_MS = 6_000;
/** What the page keeps of the run for tests and the curious: the last lines, the memory reports, the slow steps. */
const KEEP_LINES = 3_000;
const KEEP_MEMORY = 600;
/** The frames the tail shows. */
const TAIL_LINES = 14;
/** The notes the visitor's pane lists, the newest first (the target shows four). */
const SHOWN_NOTES = 5;

function setState(state: string): void {
  document.body.dataset.state = state;
}

/** Fetches and compiles everything; each distinct core module once (every box embeds a netstack). */
async function load(): Promise<Loaded> {
  const assets = (await (await fetch('assets.json')).json()) as Assets;
  const cores = new Map<string, { bytes: number; module?: Promise<WebAssembly.Module> }>();
  const atStart = [...Object.values(assets.components), assets.admission, ...(assets.qr ? [assets.qr] : [])];
  for (const c of atStart) for (const f of c.coreModules) cores.set(f.path, { bytes: f.bytes });
  const startCores = new Set(cores.keys());
  const glue = atStart.reduce((n, c) => n + c.moduleBytes, 0);
  const bytes = assets.simulator.bytes + glue + [...cores.values()].reduce((n, c) => n + c.bytes, 0);
  const simulator = WebAssembly.compileStreaming(fetch(assets.simulator.file));
  const compile = (path: string) => {
    const core = cores.get(path)!;
    // A fetch that fails is not kept: asked again (the terminal's "Try again"), it is fetched again.
    core.module ??= WebAssembly.compileStreaming(fetch(path)).catch((err: unknown) => {
      core.module = undefined;
      throw err;
    });
    return core.module;
  };
  // The owner key's admission component first: the tab's key needs it before its run starts.
  useAdmission(
    Promise.all(assets.admission.coreModules.map(async (f) => [f.file, await compile(f.path)] as const)).then((compiled) =>
      admissionComponent(new URL(assets.admission.module, document.baseURI).href, Object.fromEntries(compiled)),
    ),
  );
  // The QR component, for the "Add a device" dialog: small, and ready before anyone asks.
  const qrAsset = assets.qr;
  if (qrAsset)
    void Promise.all(qrAsset.coreModules.map(async (f) => [f.file, await compile(f.path)] as const))
      .then((compiled) => qrComponent(new URL(qrAsset.module, document.baseURI).href, Object.fromEntries(compiled)))
      .then(
        (e) => (qrEncode = e),
        (err: unknown) => console.error(`the QR component: ${err instanceof Error ? err.message : String(err)}`),
      );
  const entries = await Promise.all(
    Object.entries(assets.components).map(async ([key, c]) => {
      const compiled = await Promise.all(c.coreModules.map(async (f) => [f.file, await compile(f.path)] as const));
      return [key, { url: new URL(c.module, document.baseURI).href, modules: Object.fromEntries(compiled), imports: c.imports, digest: c.digest }] as const;
    }),
  );
  return {
    simulator: await simulator,
    components: Object.fromEntries(entries),
    bytes,
    machine: assets.machine ?? null,
    onDemand: assets.onDemand ?? {},
    compile: (path) => {
      if (!cores.has(path)) cores.set(path, { bytes: 0 });
      return compile(path);
    },
    atStart: (path) => startCores.has(path),
  };
}

/**
 * The terminal's component, fetched and compiled the first time its tab is opened (decision 0039,
 * "The tab"); shared by every run of the page after that. Nothing of it is fetched before.
 */
/**
 * `bytes`: the files' own sizes (assets.json); `wire`: what the browser says it transferred for
 * them (Resource Timing's `encodedBodySize`: less where the server compresses them), once known.
 */
type TerminalLoad = { state: 'none' } | { state: 'fetching'; bytes: number } | { state: 'ready'; bytes: number; wire: number | null; source: ComponentSource } | { state: 'failed'; bytes: number; error: string };
let terminalLoad: TerminalLoad = { state: 'none' };
/** The terminal's own files, in bytes: its glue and the core modules no component loaded at start shares. */
function terminalBytes(loaded: Loaded): number {
  const c = loaded.onDemand[TERMINAL];
  if (!c) return 0;
  return c.moduleBytes + c.coreModules.filter((f) => !loaded.atStart(f.path)).reduce((n, f) => n + f.bytes, 0);
}
async function loadTerminal(loaded: Loaded, changed: () => void): Promise<ComponentSource | null> {
  if (terminalLoad.state === 'ready') return terminalLoad.source;
  if (terminalLoad.state === 'fetching') return null;
  const c = loaded.onDemand[TERMINAL];
  const bytes = terminalBytes(loaded);
  if (!c) {
    terminalLoad = { state: 'failed', bytes, error: 'this build of the page has no terminal' };
    changed();
    return null;
  }
  terminalLoad = { state: 'fetching', bytes };
  changed();
  try {
    const compiled = await Promise.all(c.coreModules.map(async (f) => [f.file, await loaded.compile(f.path)] as const));
    const url = new URL(c.module, document.baseURI).href;
    // The glue too, now: a Worker imports it from there, and a fetch that fails should say so here.
    const glue = await fetch(url);
    if (!glue.ok) throw new Error(`${c.module}: ${glue.status}`);
    const source: ComponentSource = { url, modules: Object.fromEntries(compiled), imports: c.imports, digest: c.digest };
    // What went over the wire for its own files, as the browser measured it (a cross-origin or
    // cached file says 0 and is left out).
    const paths = [c.module, ...c.coreModules.map((f) => f.path).filter((p) => !loaded.atStart(p))].map((p) => new URL(p, document.baseURI).href);
    const timed = new Map<string, number>();
    for (const e of performance.getEntriesByType('resource') as PerformanceResourceTiming[]) if (paths.includes(e.name) && e.encodedBodySize > 0) timed.set(e.name, e.encodedBodySize);
    const wire = timed.size > 0 ? [...timed.values()].reduce((n, b) => n + b, 0) : null;
    terminalLoad = { state: 'ready', bytes, wire, source };
    loaded.components[TERMINAL] = source;
  } catch (err) {
    terminalLoad = { state: 'failed', bytes, error: err instanceof Error ? err.message : String(err) };
  }
  changed();
  return terminalLoad.state === 'ready' ? terminalLoad.source : null;
}

/**
 * An on-demand component other than the terminal: the two images a tab's node that meets starts
 * (decision 0067, section 13.4), fetched and compiled when the tab expands, and kept for the page.
 */
async function loadDemand(loaded: Loaded, key: string): Promise<ComponentSource> {
  const known = loaded.components[key];
  if (known) return known;
  const c = loaded.onDemand[key];
  if (!c) throw new Error(`this build of the page has no ${key}`);
  const compiled = await Promise.all(c.coreModules.map(async (f) => [f.file, await loaded.compile(f.path)] as const));
  const source: ComponentSource = { url: new URL(c.module, document.baseURI).href, modules: Object.fromEntries(compiled), imports: c.imports, digest: c.digest };
  loaded.components[key] = source;
  return source;
}

/** The signaller root's text for a run that meets (decision 0067): in this page's memory and the run's only, never in `window.bramble`. */
let meetingRoot: string | null = null;
/** The replication mark of a tab that meets through its own node, from its meeting device's lines (`mark.ts`). */
let meetMark: MeetingMark | null = null;
/** The `held` text last sent to the run, so that only a change is sent. */
let heldSent: string | null = null;
/** The new path's door and mark as last drawn, with the tab's mesh mark (`fingerprint`, as the page's own door says it). */
let meetDoor: (MeetingDoor & { fingerprint: string | null }) | null = null;

/** The objects this tab's boxes that are on and members hold (decision 0062: whether it may close), ascending. */
function heldNow(): string[] {
  const v = live?.reader.view;
  return v ? [...new Set(v.boxes.filter((b) => b.power === 'on' && b.member).flatMap((b) => [...b.objects]))].sort() : [];
}

const unloadGuard = (e: BeforeUnloadEvent): void => {
  e.preventDefault();
  e.returnValue = '';
};
let guarded = false;

/**
 * Each second while a tab meets through its own node: what its boxes hold to the meeting's disk
 * when it changed; the mark beside the control and its words; closing asks first while objects
 * are only here (decision 0064), as `passkey.ts` does for the page's own door.
 */
function drawMeeting(mark: HTMLElement, line: HTMLElement, boxes: HTMLElement): void {
  if (!meetMark || !live) return;
  const mine = heldNow();
  const text = heldText(mine);
  if (text !== null && text !== heldSent) {
    heldSent = text;
    live.send({ type: 'held', text });
  }
  const d = meetMark.state(mine);
  // What `window.bramble.door()` gives: the state as drawn, not fresher than the mark on screen.
  meetDoor = { ...d, fingerprint: owner?.mark ?? null };
  const starved = d.replication?.state === 'starved';
  if (starved !== guarded) {
    if (starved) addEventListener('beforeunload', unloadGuard);
    else removeEventListener('beforeunload', unloadGuard);
    guarded = starved;
  }
  const w = replicationWords(d);
  mark.style.display = w === null ? 'none' : 'inline-block';
  if (w && d.replication) {
    mark.textContent = w.mark;
    mark.title = w.detail;
    mark.dataset.state = d.replication.state;
    mark.dataset.short = d.replication.state === 'replicated' ? 'replicated' : `starved: ${d.replication.only}`;
  }
  // The dialog's line, in a visitor's words: how many other devices are linked, and what stands in
  // the way in the meeting's own words (where the door is stays in `window.bramble.door()`).
  const others = d.links.length === 0 ? 'No other device yet.' : d.links.length === 1 ? '1 other device linked.' : `${d.links.length} other devices linked.`;
  line.textContent = `${others}${d.problem ? ` ${d.problem}` : ''}${olderWords(live.reader.view.older.length)}`;
  drawOthers(boxes, othersUp(live.reader.view));
  // The control from the same state, in the same turn.
  expand?.draw();
}

/**
 * The boxes of other devices and tabs the first member of this tab hears, by what they call themselves
 * (decision 0093). Not those that are down: a tab that closed leaves its boxes members.
 */
function othersUp(v: View): Other[] {
  const me = v.boxes.find((b) => b.member && b.power === 'on');
  if (!me) return [];
  const own = new Set(v.boxes.map((b) => b.node));
  return [...me.members].flatMap((node) => {
    const health = me.health.get(node);
    return own.has(node) || (health !== 'up' && health !== 'suspect') ? [] : [{ node, name: v.names.get(node) ?? null, quiet: health === 'suspect' }];
  });
}

/** Where the page itself ends a run that meets: its own question while objects are only here; true to go on. */
function confirmMeetingEnd(what: string): boolean {
  const r = meetMark?.state(heldNow()).replication;
  if (r?.state !== 'starved') return true;
  const ok = confirm(`${starvedWords(r.only)}. ${what} ends this tab’s boxes as closing it would. Go on?`);
  if (ok && guarded) {
    removeEventListener('beforeunload', unloadGuard);
    guarded = false;
  }
  return ok;
}

// Bytes (the owner's objects in a `put`, decision 0071) as their size: JSON would make each byte a
// key of an object, megabytes of text on every read of the view.
const plain = <V>(v: V): V => JSON.parse(JSON.stringify(v, (_k, x: unknown) => (typeof x === 'bigint' ? String(x) : x instanceof Uint8Array ? { bytes: x.length } : x instanceof Set ? [...x] : x instanceof Map ? Object.fromEntries(x) : x)));

/** One live run: its Worker, its reader, and what the page draws from it. */
class Live implements Source {
  readonly reader = new Reader(WORLD);
  /** What the machine room shows of the run (room.ts). */
  readonly room = new Room(WORLD);
  /** What the drawer asked the run, waiting for its answer, by id. */
  private asked = new Map<number, (m: FromRun) => void>();
  private nextAsk = 0;
  readonly applied: Applied[] = [];
  /** The run's last lines, as it reported them (for tests and the curious); bounded. */
  readonly lines: Line[] = [];
  readonly timings: Record<string, { virtualMs: number; wallMs: number }> = {};
  memory: Memory | null = null;
  memoryLog: { step: number; wallMs: number; memory: Memory }[] = [];
  step = 0;
  speed = SPEED;
  paused = false;
  errors: string[] = [];
  /** How long the last step's report waited for the page to read it, in ms. */
  lag = 0;
  /** Steps that took the run more than two seconds (`slow`). */
  readonly slow: Extract<FromRun, { type: 'slow' }>[] = [];
  /** The trip the person follows, and whether it is lit on the shelf. */
  pinned: Trip | null = null;
  watching = false;
  private run: WorkerRun<Done>;
  private digestWaiters: ((d: { step: number; digest: string; entries: number }) => void)[] = [];
  private seenVisit: Visit | null = null;
  private t0 = performance.now();
  private dirty = true;
  outcome: Promise<unknown>;

  // ---- the terminal (decision 0039) ----
  /** Each place's laptop's screen. */
  readonly screens: Screen[] = WORLD.sites.map(() => new Screen());
  /** The laptops were made in this run (the `terminal` action was carried out). */
  laptops = false;
  /** The page asked for them (its component fetched, then the action sent). */
  private laptopsAsked = false;
  /** What the run did about the laptops (the guard, a crash), the newest last; bounded. */
  readonly laptopNews: Extract<FromRun, { type: 'laptop' }>[] = [];
  /** The images the boxes' nodes supplied and the run translated (decision 0071), the newest last; bounded. */
  readonly translated: Translated[] = [];
  private screenWant = { want: false, site: -1 };

  constructor(
    private readonly loaded: Loaded,
    readonly seed: string,
    private readonly onChange: (live: Live) => void,
    /** The tab's owner key when this run began: its box 0 is entered by it (decision 0064). */
    readonly owner: Owner,
    /**
     * Notes carried from the run this one replaces, in the same mesh (decision 0064: a tab that
     * shares its key starts again as its mesh's first place, and keeps its notes): put again
     * through the visitor once this run's board is up, as typed notes are, a few at a time.
     */
    private readonly carried: { id: string; text: string }[] = [],
  ) {
    this.run = runInWorker<Init, Done>(new URL('run.js', import.meta.url), {
      init: { seed, simulator: loaded.simulator, components: loaded.components, speed: SPEED, wall: Date.now(), ...(tabsInit ? { tabs: meetingRoot && RELAY ? { ...tabsInit, meet: { relay: RELAY, root: meetingRoot } } : tabsInit } : {}) },
      onMessage: (p) => this.message(p as FromRun),
    });
    this.outcome = this.run.outcome.then((o) => {
      if (o.status === 'error') this.errors.push(o.error.message);
      this.onChange(this);
      return o;
    });
    const frame = () => {
      if (this.dirty) {
        this.dirty = false;
        this.onChange(this);
      }
      if (!this.stopped) requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  }
  stopped = false;

  private mark(name: string, at: number): void {
    this.timings[name] ??= { virtualMs: Math.round(at), wallMs: Math.round(performance.now() - this.t0) };
  }

  private message(m: FromRun): void {
    const v = this.reader.view;
    if (m.type === 'step') {
      this.step = m.step;
      this.lag = Math.round(performance.timeOrigin + performance.now() - m.sent);
      for (const l of m.lines) this.reader.line(l);
      apps?.lines(m.lines);
      meetMark?.read(m.lines);
      this.reader.frames(m.frames);
      this.room.lines(m.lines);
      this.room.heard(m.said);
      this.room.frames(m.frames.packets);
      for (const b of v.boxes) if (b.power !== 'absent') this.room.made(b.index);
      this.lines.push(...m.lines);
      if (this.lines.length > KEEP_LINES) this.lines.splice(0, this.lines.length - KEEP_LINES);
      v.now = m.ms;
      if (WORLD.boxes.every((b, i) => b.added || v.boxes[i]!.member)) this.mark('three-members', m.ms);
      if (v.boards.some((b) => b !== null)) this.mark('first-board', v.lastVisit?.at ?? m.ms);
      this.release();
      if (v.lastVisit && v.lastVisit !== this.seenVisit) {
        this.seenVisit = v.lastVisit;
        shelf?.request(v.lastVisit);
        reload(v.lastVisit);
      }
      this.dirty = true;
    } else if (m.type === 'screen') {
      this.screens[m.site]?.write(m.from, m.bytes);
      this.dirty = true;
    } else if (m.type === 'laptop') {
      this.laptopNews.push(m);
      if (this.laptopNews.length > 20) this.laptopNews.shift();
      // Said on the screen too, where the visitor is looking.
      const at = `${(m.at / 1000).toFixed(1)} s`;
      this.screens[m.site]?.note(m.what === 'stopped' ? `at ${at} the run interrupted this (Ctrl-C): ${m.why}` : m.what === 'restarted' ? `at ${at} the run started the laptop again: ${m.why}` : `at ${at} the laptop crashed: ${m.why}`);
      this.room.devices.set(laptop(m.site), { component: TERMINAL, state: m.what === 'crashed' ? 'stopped' : 'on', owner: null });
      this.dirty = true;
    } else if (m.type === 'start-failed') {
      // The simulator's words in the console; short ones on the box's card or the laptop's screen.
      const words = /out of memory/i.test(m.why) ? 'could not start: this tab is out of memory' : 'could not start';
      console.warn(`${m.box !== null ? WORLD.boxes[m.box]!.name : `the laptop at ${WORLD.sites[m.site!]!.place}`} ${words}: ${m.why}`);
      if (m.box !== null) this.reader.refused(m.box, words);
      else {
        this.screens[m.site!]?.note(`at ${(m.at / 1000).toFixed(1)} s the laptop ${words}`);
        this.room.devices.set(laptop(m.site!), { component: TERMINAL, state: 'stopped', owner: null });
      }
      this.dirty = true;
    } else if (m.type === 'translated') {
      this.translated.push(m.translated);
      if (this.translated.length > 20) this.translated.shift();
    } else if (m.type === 'applied') {
      if (m.applied.action.kind === 'terminal') {
        this.laptops = true;
        for (const s of WORLD.sites.keys()) this.room.devices.set(laptop(s), { component: TERMINAL, state: 'on', owner: null });
      }
      this.applied.push(m.applied);
      // The run carried it out at the end of its step, one millisecond after the step's deadline.
      this.reader.applied(m.applied, m.applied.step * STEP_MS + 1);
      this.dirty = true;
    } else if (m.type === 'memory') {
      this.memory = m.memory;
      this.memoryLog.push({ step: m.step, wallMs: Math.round(performance.now() - this.t0), memory: m.memory });
      if (this.memoryLog.length > KEEP_MEMORY) this.memoryLog.splice(0, this.memoryLog.length - KEEP_MEMORY);
      this.dirty = true;
    } else if (m.type === 'links') {
      this.room.links = m.links;
      this.dirty = true;
    } else if (m.type === 'frame' || m.type === 'pcap') {
      this.asked.get(m.id)?.(m);
      this.asked.delete(m.id);
    } else if (m.type === 'digest') {
      for (const w of this.digestWaiters.splice(0)) w(m);
    } else if (m.type === 'join-said') {
      expand?.joinSaid(m.text);
    } else if (m.type === 'pace') {
      this.speed = m.speed;
      this.paused = m.paused;
      this.dirty = true;
    } else if (m.type === 'slow') {
      this.slow.push(m);
      if (this.slow.length > 20) this.slow.shift();
      // One step of 50 ms has taken the simulator this long: it has stopped keeping time (decision
      // 0027, finding 3). Say so, and stop the run rather than let it spin.
      if (m.wallMs >= STALL_MS && !this.stopped) {
        const at = `${Math.floor(m.virtualMs / 60_000)}:${String(Math.floor((m.virtualMs / 1000) % 60)).padStart(2, '0')}`;
        this.errors.push(`the simulator stopped advancing at ${at}`);
        v.story.push({ at: v.now, head: 'The boxes’ clock has stopped.', detail: `The simulator in this tab stopped advancing at ${at} of the boxes’ time, a fault of the tab and not of the boxes. Start over to begin a fresh run.`, cause: 'run slow' });
        this.stop();
        this.onChange(this);
      }
    } else if (m.type === 'started') {
      this.mark('devices', 0);
    } else if (m.type === 'edge' || m.type === 'mesh') (tabsLink ?? login?.door)?.fromRun(m);
    else if (m.type === 'peer') peers?.serve(m.id, m.op);
    else if (m.type === 'node') {
      // A box to enter (decision 0064): the page makes its admission with the owner key and the
      // run types `enter` with it. The owner secret itself never goes to the run.
      void this.owner.admission(m.node).then(
        (text) => !this.stopped && this.act({ kind: 'enter', box: m.box, text }),
        (err: unknown) => this.errors.push(`the box’s admission: ${err instanceof Error ? err.message : String(err)}`),
      );
    }
  }

  send(m: ToRun): void {
    this.run.post(m);
  }

  /** Notes carried and not yet put again, and those put and not yet in the view's `sent`. */
  private released = new Set<string>();
  /** Puts carried notes again once the board is up: at most four on their way at once (the run queues eight). */
  private release(): void {
    if (this.carried.length === 0 || this.stopped) return;
    const v = this.reader.view;
    if (!v.boards.some((b) => b !== null)) return;
    for (const s of v.sent) this.released.delete(s.id);
    const going = v.sent.filter((s) => s.state === 'sending').length + this.released.size;
    for (let k = going; k < 4 && this.carried.length > 0; k++) {
      const n = this.carried.shift()!;
      this.released.add(n.id);
      this.act({ kind: 'note', id: n.id, text: n.text });
    }
  }

  /**
   * Every note this run knows: the board's, as each place last showed it (oldest first), then
   * those the person added that no board showed yet (one still being sent among them). Once each,
   * by its id; the notes still to put again from the run before it, too.
   */
  notes(): { id: string; text: string }[] {
    const v = this.reader.view;
    const out = new Map<string, string>();
    const shown = v.boards.flatMap((b) => b?.notes ?? []).sort((a, b) => a.at - b.at);
    const asked = [...this.askedNotes].map(([id, text]) => ({ id, text }));
    for (const n of [...shown, ...v.sent, ...asked, ...this.carried]) if (!out.has(n.id)) out.set(n.id, n.text);
    return [...out].map(([id, text]) => ({ id, text }));
  }

  /** The terminal as the drawer reads and drives it. */
  readonly terminal: TerminalSource = {
    load: () => terminalLoad,
    made: () => this.laptops,
    screen: (site) => this.screens[site]!,
    news: () => this.laptopNews,
    open: () => this.openTerminal(),
    type: (site, line) => this.act({ kind: 'term', site, line }),
    interrupt: (site) => this.act({ kind: 'interrupt', site }),
    want: (want, site) => {
      if (this.screenWant.want === want && this.screenWant.site === site) return;
      this.screenWant = { want, site };
      this.send({ type: 'screen', want, site, from: this.screens[site]!.offset });
    },
  };
  /** The first time the tab is opened: the terminal's component fetched (once per page), handed to the run, and the laptops made, as an action of the run. */
  private openTerminal(): void {
    if (this.laptops || this.laptopsAsked) return;
    this.laptopsAsked = true;
    void loadTerminal(this.loaded, () => {
      this.dirty = true;
    }).then((source) => {
      if (!source) {
        this.laptopsAsked = false;
        return;
      }
      if (this.stopped) return;
      this.send({ type: 'component', key: TERMINAL, source });
      this.act({ kind: 'terminal' });
    });
  }
  act(a: Action): void {
    // A note asked for is known before the run has carried it out (a share in the same instant keeps it).
    if (a.kind === 'note') {
      this.askedNotes.set(a.id, a.text);
      if (this.askedNotes.size > 64) this.askedNotes.delete(this.askedNotes.keys().next().value!);
    }
    this.send({ type: 'act', action: a });
  }
  /** The notes asked of this run, newest last, bounded. */
  private readonly askedNotes = new Map<string, string>();
  /** Asks the run, which answers between steps; null if it does not within 30 s (it has stopped). */
  private ask(m: { type: 'frame'; li: number; n: number } | { type: 'pcap'; li: number }): Promise<FromRun | null> {
    const id = this.nextAsk++;
    return new Promise((r) => {
      const t = setTimeout(() => {
        this.asked.delete(id);
        r(null);
      }, 30_000);
      this.asked.set(id, (x) => {
        clearTimeout(t);
        r(x);
      });
      this.send({ ...m, id });
    });
  }
  async frameBytes(li: number, n: number): Promise<FrameBytes | null> {
    const m = await this.ask({ type: 'frame', li, n });
    return m?.type === 'frame' ? m.frame : null;
  }
  async capture(li: number): Promise<{ link: string; bytes: Uint8Array } | null> {
    const m = await this.ask({ type: 'pcap', li });
    return m?.type === 'pcap' ? { link: m.link, bytes: m.bytes } : null;
  }
  packets(want: boolean, box: number | null): void {
    this.send({ type: 'packets', want, box });
  }
  pause(p: boolean): void {
    this.paused = p;
    this.send({ type: 'pause', paused: p });
    this.dirty = true;
  }
  pin(id: string | null): void {
    this.pinned = id === null ? null : (this.reader.view.trips.find((t) => t.id === id) ?? null);
    this.watching = false;
    shelf?.light([]);
    this.dirty = true;
  }
  digest(): Promise<{ step: number; digest: string; entries: number }> {
    return new Promise((r) => {
      this.digestWaiters.push(r);
      this.send({ type: 'digest' });
    });
  }
  stop(): void {
    this.stopped = true;
    this.run.stop();
  }
  /** Asks the run to end after its step, and answers what it ended with (its digest, its actions, the laptops' output). */
  async finish(): Promise<Done | null> {
    this.send({ type: 'stop' });
    const o = await this.run.outcome;
    this.stopped = true;
    return o.status === 'ok' ? o.value : null;
  }
}

let shelf: Shelf | null = null;
let live: Live | null = null;
let drawer: Drawer | null = null;

/** The visitor's reload icon flashes once per request it answered: amber, and longer, for one answered after a retry. */
function reload(v: Visit): void {
  const lb = $('reload');
  lb.className = 'reload';
  void lb.offsetWidth;
  lb.className = `reload go${v.status === 200 && v.retried.length ? ' retry' : ''}`;
}

function sec(ms: number): string {
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

const pad = (s: string, n: number) => (s.length >= n ? `${s.slice(0, n - 1)} ` : s + ' '.repeat(n - s.length));
/** The shelf's name for a drawn cable, short: the same frame is seen on each cable it crosses. */
function cableName(cable: string): string {
  const [kind = '', n = ''] = cable.split(':');
  const k = Number(n);
  if (kind === 'box') return WORLD.boxes[k]?.name ?? cable;
  if (kind === 'visitor') return `visitor@${WORLD.sites[WORLD.visitors[k]?.site ?? 0]!.label}`;
  if (kind === 'router') return `${WORLD.sites[k]?.label ?? '?'} router`;
  if (kind === 'uplink') return `${WORLD.sites[k]?.label ?? '?'} uplink`;
  return cable;
}
function frameLine(f: Frame, pinnable: boolean): string {
  const cls = [f.lost ? 'lost' : '', f.visit ? 'vis' : '', f.visit && pinnable ? 'pl' : ''].filter(Boolean).join(' ');
  const at = (f.at / 1000).toFixed(3).padStart(8);
  return `<span class="${cls}"${f.visit ? ` data-r="${esc(f.visit)}"` : ''}><span class="tm">${at} ${esc(pad(cableName(f.cable), 13))}</span> ${esc(pad(`${f.from} → ${f.to}`, 30))}${esc(pad(f.proto, 7))}${esc(f.info)}</span>`;
}
/**
 * A trip as a chain of who handed it to whom, from the frames that open a connection or carry
 * an HTTP line: visitor → barn → shed’s web server ✕ → barn → attic’s web server → barn → visitor.
 */
function tripLine(t: Trip): string {
  const hops: [string, string][] = [];
  for (const f of t.frames) {
    const opens = /\bSYN\b/.test(f.info) && !/SYN, ACK/.test(f.info);
    if (!opens && f.proto !== 'HTTP' && !/: HTTP /.test(f.info)) continue;
    const hop: [string, string] = [f.from, f.to + (f.lost ? ' ✕' : '')];
    const prev = hops[hops.length - 1];
    if (!prev || prev[0] !== hop[0] || prev[1] !== hop[1]) hops.push(hop);
  }
  const c: string[] = [];
  for (const [from, to] of hops) {
    if (c[c.length - 1]?.replace(' ✕', '') !== from) c.push(from);
    if (c[c.length - 1] !== to) c.push(to);
  }
  return `${t.id}: ${c.join(' → ')}${t.status ? ` · ${t.status}` : ''}`;
}

/** The packet tail: the latest frames on the cables, or the trip the person follows. */
function drawTail(l: Live): void {
  const v = l.reader.view;
  const done = new Set(v.trips.map((t) => t.id));
  const pn = l.pinned;
  const rows = pn ? pn.frames : v.tail.slice(-TAIL_LINES);
  // Rebuilt only when it changed, so a click lands on what was drawn.
  const set = (id: string, html: string) => {
    const e = $(id);
    if (e.dataset.html !== html) {
      e.dataset.html = html;
      e.innerHTML = html;
    }
  };
  set('pcap', rows.map((f) => frameLine(f, !pn && !!f.visit && done.has(f.visit))).join('\n'));
  $('tailcap').textContent = pn ? `one visit, cable by cable · ${pn.frames.length} frames` : 'tail of every cable · live';
  $('pinbtn').textContent = pn ? 'Back to live' : 'Follow the latest request';
  const tr = $('trip');
  tr.textContent = pn ? tripLine(pn) : 'Click a visit to follow its journey.';
  tr.className = `trip${pn ? '' : ' hint'}`;
  $('tripact').hidden = !pn;
  // The last visits, and those among the kept ones that were retried or failed, which are worth following.
  const answered = (t: Trip) => t.status >= 200 && t.status < 300;
  const odd = v.trips.filter((t) => t.unanswered.length > 0 || !answered(t)).slice(-4);
  const chips = v.trips.filter((t) => odd.includes(t) || v.trips.indexOf(t) >= v.trips.length - 6);
  // A request with no answer is "failed" (its unanswered request is marked); one answered after an unanswered attempt, "retried".
  const kind = (t: Trip) => (!answered(t) ? 'failed' : t.unanswered.length ? 'retried' : '');
  set('trips', chips.length
    ? `last visits ${chips.map((t) => `<button type="button" data-r="${esc(t.id)}" class="${kind(t)}">${esc(t.id)}${!answered(t) ? ` · ${t.status || 'no answer'}` : t.unanswered.length ? ' · retried' : ''}</button>`).join('')}`
    : '');
}

/** The visitor's pane, the story, the steps, the verdict and the tail, from the view. */
function draw(l: Live): void {
  const v: View = l.reader.view;
  shelf?.render(v, l.reader);
  // The story: the latest line, and the two before it.
  const story = v.story;
  const last = story[story.length - 1];
  if (last) {
    $('nowh').textContent = last.head;
    $('nowd').textContent = last.detail;
    $('prev').textContent = story.length > 1 ? `Before that: ${story.slice(-3, -1).reverse().map((s) => s.head).join(' ')}` : '';
  }
  const hist = $('history');
  const lastAt = story.length ? `${story.length}:${story[story.length - 1]!.at}` : '';
  if (hist.dataset.last !== lastAt) {
    hist.dataset.last = lastAt;
    hist.innerHTML = story.map((s) => `<li value="${Math.round(s.at / 1000)}"><span>${esc(s.head)}</span> ${esc(s.detail)}</li>`).join('');
  }
  // The steps above.
  for (const li of Array.from($('steps').children) as HTMLElement[]) {
    const n = Number(li.dataset.n);
    const done = v.step > n;
    li.className = done ? 'done' : v.step === n ? 'cur' : '';
    li.firstElementChild!.textContent = done ? '✓' : String(n);
  }
  const box = v.stepBox !== null ? T(WORLD.boxes[v.stepBox]!.name) : '';
  $('step3').textContent = v.step < 4 ? 'See who answers.' : v.stepFailed ? 'It was gone for a moment, and it is back.' : v.stepWaited > 2_000 ? `Still there, without ${box}. The browser waited ${Math.round(v.stepWaited / 1000)} s while the way in moved.` : `Still there, without ${box}.`;
  // What the headline promises: the second note, with that box off unless the person has plugged it in again.
  $('step4').textContent = v.step < 4 ? 'Keep writing.' : v.step === 4 ? 'Keep writing: add another note.' : `Your second note is up${v.boxes[v.stepBox!]!.power === 'off' ? `, and ${box} is still off` : ''}.`;
  $('more').hidden = v.step < 5;
  $('owner').className = `owner${v.step === 1 || v.step === 4 ? ' cur' : ''}`;
  ($('note-text') as HTMLInputElement).placeholder = v.step < 4 ? 'Pancakes at eight' : 'Bring the syrup';
  ($('add') as HTMLButtonElement).disabled = !v.lastVisit;
  for (const b of Array.from($('where').querySelectorAll('button')) as HTMLButtonElement[]) b.setAttribute('aria-pressed', String(Number(b.dataset.s) === v.visitorAt));
  // The visitor's browser: what the noticeboard served at the place the visitor stands, and nothing else.
  const site = v.visitorAt;
  const place = WORLD.sites[site]!.place;
  const way = v.way[site] ?? null;
  $('addr').textContent = `http://${lanName(WORLD.app)}/`;
  $('addr').title = way !== null ? `The way in at ${place} is ${T(WORLD.boxes[way]!.name)}` : `No box holds the way in at ${place}`;
  const lv = [...v.visits].reverse().find((q) => q.site === site) ?? null;
  const board = v.boards[site];
  const page = $('page');
  const liveEl = $('live');
  const by = $('by');
  const ok = (q: Visit | null) => !!q && q.status >= 200 && q.status < 300;
  const name = (i: number | null) => (i !== null ? T(WORLD.boxes[i]?.name ?? '?') : '?');
  let html: string;
  if (lv && !ok(lv)) {
    const off = l.reader.unreachable(lv);
    const others = WORLD.sites.map((_, s) => s).filter((s) => s !== site && v.way[s] !== null);
    const why = off
      ? `The noticeboard cannot be reached from ${place}: every box here is off.${others.length ? ` ${T(others.map((s) => WORLD.sites[s]!.place).join(' and '))} ${others.length > 1 ? 'are' : 'is'} not affected.` : ''}`
      : lv.failed
        ? `The request ended: ${lv.failed}.`
        : 'No box could answer it.';
    html = `<h2>${lv.status ? `${lv.status} ${lv.status === 503 ? 'Service Unavailable' : lv.status === 504 ? 'Gateway Timeout' : lv.status === 502 ? 'Bad Gateway' : lv.status === 404 ? 'Not Found' : ''}` : 'This site can’t be reached'}</h2><p>${esc(why)}</p><span class="pfoot">${lv.entry !== null ? `asked through ${esc(name(lv.entry))}` : `asked ${esc(lanName(WORLD.app))}`}</span>`;
    page.className = 'page err';
    liveEl.className = 'live bad';
    $('livet').textContent = 'Offline';
    by.textContent = '';
  } else if (board) {
    const notes = [...board.notes].sort((a, b) => b.at - a.at || (a.id < b.id ? 1 : -1));
    const age = (at: number) => {
      const s = Math.max(0, (v.now - at) / 1000);
      return s < 6 ? 'just now' : s < 120 ? `${Math.floor(s / 5) * 5} s ago` : `${Math.floor(s / 60)} min ago`;
    };
    const items = notes.slice(0, SHOWN_NOTES).map((n) => {
      const apart = l.reader.apartAt(n.at);
      const from = T(WORLD.sites.find((x) => x.label === n.site)?.label ?? n.site ?? '?');
      return `<li data-id="${esc(n.id)}" data-copied="${n.copied}" data-apart="${apart}"><span class="np${n.site === WORLD.sites[1]?.label ? ' cabin' : ''}">${esc(from)}</span><span class="nt">${esc(n.text)}${apart ? '<small>added while the places were apart</small>' : ''}${n.copied ? '' : '<small>saved here, not yet copied to a second box</small>'}</span><span class="nw">${age(n.at)}</span></li>`;
    });
    const caught = v.caught && v.caught.site === site && v.now - v.caught.at < 60_000;
    const foot = [`${notes.length === 1 ? '1 note' : `${notes.length} notes`} here${notes.length > SHOWN_NOTES ? `, the newest ${SHOWN_NOTES} shown` : ''}`];
    if (caught) foot.push('caught up after the places were joined again');
    if (board.unavailable) foot.push(`${board.unavailable} more that no box here can give now`);
    html = `${items.length ? `<ol class="notes">${items.join('')}</ol>` : '<p class="empty">No notes yet. Write the first one.</p>'}<span class="pfoot">${esc(foot.join(' · '))}</span>`;
    page.className = 'page';
    liveEl.className = 'live';
    $('livet').textContent = 'Online';
    const retried = !!lv && lv.retried.length > 0;
    by.textContent = retried ? `${[...new Set(lv!.retried)].map((i) => name(i)).join(', ')} did not answer → ${name(lv!.by)}` : `${way !== null ? `in through ${name(way)} · ` : ''}answered by ${name(board.by)}`;
    by.classList.toggle('retry', retried);
  } else {
    html = `<p>${!v.boxes.every((b) => b.member || b.power === 'absent') ? 'Waiting for the boxes…' : lv ? 'Asking for the board…' : `Waiting for ${esc(lanName(WORLD.app))}…`}</p>`;
    page.className = 'page wait';
  }
  if (page.dataset.html !== html) {
    page.dataset.html = html;
    page.innerHTML = html;
  }
  // The person's last note, as the app answered it.
  const sent = v.sent.at(-1);
  const st = $('sent');
  const said = !sent
    ? ''
    : sent.state === 'sending'
      ? 'Sending your note…'
      : sent.state === 'safe'
        ? 'Added, and copied to a second box.'
        : sent.state === 'stored'
          ? 'Added. Saved here, not yet copied to a second box.'
          : sent.state === 'failed'
            ? 'No answer yet. Sending it again, under the same id.'
            : 'The noticeboard refused it.';
  if (st.textContent !== said) st.textContent = said;
  // The verdict, and the requests since the last thing done.
  const inc = v.incident;
  let vt = '';
  let vc = '';
  if (inc) {
    const who = inc.what === 'place' ? WORLD.sites[inc.site!]!.place : T(WORLD.boxes[inc.box!]!.name);
    const what = inc.what === 'place' ? `${T(who)} is cut off` : inc.what === 'cable' ? `${who}’s cable is out` : `${who} lost power`;
    if (!inc.total) [vt, vc] = [`${what}. Is the noticeboard still up?`, 'ask'];
    else if (inc.ok === inc.total) [vt, vc] = [inc.what === 'place' ? `Still online at ${place}.` : `Still online without ${who}.${v.step === 4 ? ' Keep writing.' : ''}`, 'ok'];
    else if (lv && !ok(lv)) [vt, vc] = [`The noticeboard is down at ${place}.`, 'bad'];
    else [vt, vc] = ['Back online. Some requests went unanswered.', 'warn'];
  }
  const ve = $('verdict');
  if (ve.textContent !== vt) {
    ve.textContent = vt;
    ve.className = `verdict ${vc}`;
  }
  $('since').textContent = v.since.total || v.since.label ? `${v.since.ok} of ${v.since.total} requests answered${v.since.label ? ` ${v.since.label}` : ''}.` : '';
  const tape = (n: number) => v.visits.slice(-n).map((q) => `<span class="tick${ok(q) ? (q.retried.length ? ' retried' : '') : ' fail'}"></span>`).join('');
  $('tape').innerHTML = tape(44);
  $('tape2').innerHTML = tape(26);
  const atPlace = `${linked() ? 'in' : 'at'} ${place}`;
  $('barstat').textContent = lv && ok(lv) ? `Online ${atPlace} · ${name(lv.by)}` : lv ? `Offline ${atPlace}` : '';
  drawTail(l);
  // The machine room, when it is open.
  drawer?.draw();
  // The run's own line.
  $('pause').textContent = l.paused ? 'Resume' : 'Pause';
  ($('speed') as HTMLSelectElement).value = String(l.speed);
  const mem = l.memory ? ` · memory ${Math.round(l.memory.simulator / 2 ** 20)} MiB` : '';
  $('runline').textContent = `the boxes’ clock ${sec(v.now)}${l.paused ? ', paused' : ` · ${l.speed}× real time`}${mem}${l.errors.length ? ` · stopped: ${l.errors[0]}` : ''}`;
}

/**
 * A linked tab is one place (decision 0062): the visitor's choice of place and anything that
 * names home against the cabin has nothing to act on, and the page says why in one line.
 */
function onePlace(): void {
  showPlayground();
  for (const b of Array.from($('where').querySelectorAll('button')) as HTMLButtonElement[]) b.hidden = Number(b.dataset.s) >= WORLD.sites.length;
  const head = document.querySelector('.nbhead p');
  if (head) head.textContent = 'Notes kept in every tab of this mesh. In a linked mesh the places are the tabs: this tab is one place, and each other tab is another.';
  // The header's words, for a tab that is one place (decision 0064): no cabin, nothing to cut apart.
  const sub = document.querySelector('#hero .sub span');
  if (sub) sub.textContent = 'One noticeboard on three boxes in this tab, one place of the mesh; each other tab or box with its key is another. Pull a plug, or close a tab, and it keeps working.';
  const more = document.getElementById('more');
  if (more) more.textContent = 'Now open the key in another tab, and close this one once its mark says replicated.';
  const at = document.querySelector('#where span');
  if (at) at.textContent = 'You are in';
  const here = document.querySelector('#where button[data-s="0"]');
  if (here) here.textContent = WORLD.sites[0]!.place;
}

/**
 * The tab is going (decision 0063, "The page's seam"): a tab that expanded has every box of its
 * run say `leave`, each for itself, so that the other places cover for them at once rather than
 * 15 s later. On `pagehide` the run may never take another step (the page is frozen or gone): a
 * tab that does not get its word out is a place that vanished, which the mesh covers 15 s later.
 * Back from the browser's cache (`pageshow` with `persisted`) nothing is typed: the boxes are quiet
 * for 15 s of their clock and then beat again; the replication mark says what the others see.
 */
function leaving(): void {
  if ((login || meetMark) && live && !live.stopped) live.act({ kind: 'leave' });
}

/** Where the page itself ends a linked run: the word of leaving first, and a short wait for it to go out. */
async function leaveThen(then: () => void): Promise<void> {
  leaving();
  if (login || meetMark) await new Promise((r) => setTimeout(r, 600));
  then();
}

async function main(): Promise<void> {
  drawBranding();
  // Take it home (decision 0066): wired before anything that needs JSPI; it fetches nothing.
  takeItHome(RELAY);
  // The visitor's window's tabs: likewise, so that the game's says for itself what a browser lacks.
  const tabs = new WinTabs($('winTabs'));
  tabs.has({ button: $('tabBoard'), panel: $('board') });
  const game = gameTab(tabs);
  const fireflies = firefliesPlace();
  films();
  playground();
  if (!hasJspi()) {
    setState('unsupported');
    $('nowh').textContent = 'This browser cannot run the boxes.';
    $('nowd').textContent = `${JSPI_MISSING} The playground runs in Chromium-based browsers for now.`;
    return;
  }
  const t0 = performance.now();
  // A linked tab: its seed drawn (or given), its ground from it, before anything draws the world.
  const tabsModule = TABS ? await import('./tabs.js') : null;
  const asked = tabsModule?.tabsFromQuery(params) ?? null;
  if (asked) {
    const { drawGround, drawSeed } = await import('./ground.js');
    SEED = params.get('seed') ?? drawSeed();
    const ground = drawGround(SEED, WORLD.sites.length, WORLD.boxes.length, WORLD.sites.map((s) => s.label));
    setGround(ground);
    tabsInit = { role: asked.role, ground, keep: asked.keep };
  }
  let loaded: Loaded;
  try {
    loaded = await load();
  } catch (err) {
    setState('error');
    $('nowh').textContent = 'Loading failed.';
    $('nowd').textContent = err instanceof Error ? err.message : String(err);
    return;
  }
  const loadMs = Math.round(performance.now() - t0);
  const box = (i: number) => live?.reader.view.boxes[i];
  const shelfActions: ConstructorParameters<typeof Shelf>[1] = {
    plug: (i) => live && box(i)?.power !== 'absent' && live.act(box(i)!.power === 'off' ? { kind: 'plug', box: i } : { kind: 'unplug', box: i }),
    cable: (i) => live && box(i) && live.act({ kind: 'cable', box: i, up: !box(i)!.cable }),
    uplink: (s) => live && live.act({ kind: 'uplink', site: s, up: !live.reader.view.uplinks[s] }),
    add: (i) => live?.act({ kind: 'add', box: i }),
    invite: (i) => live?.act({ kind: 'invite', box: i }),
  };
  shelf = new Shelf(WORLD, shelfActions);
  if (linked()) onePlace();
  drawer = new Drawer(
    WORLD,
    loaded.machine,
    WebAssembly.Module.exports(loaded.simulator).map((e) => `${e.kind} ${e.name}`),
    () => live && draw(live),
  );
  // The run reads the cables' captures only while the tail is on screen (frames.ts says why).
  let tailSeen = false;
  try {
    owner = await Owner.random();
  } catch (err) {
    setState('error');
    $('nowh').textContent = 'This browser cannot sign as the mesh’s owner.';
    $('nowd').textContent = `Its WebCrypto offers no Ed25519 (${err instanceof Error ? err.message : String(err)}), which the page needs to bring its boxes in.`;
    return;
  }
  /** A new run, by the tab's key now; `carry`: the notes it puts again (a tab that shared its key, decision 0064). */
  const start = (carry?: { id: string; text: string }[]) => {
    const same = carry !== undefined && live?.owner === owner;
    live?.stop();
    live = new Live(loaded, SEED, draw, owner!, carry ?? []);
    void apps!.fresh(same);
    live.send({ type: 'tail', want: tailSeen });
    drawer?.attach(live);
    setState('running');
    draw(live);
  };
  apps = new Apps(tabs, { board: WORLD.app.name, act: (a) => live?.act(a), member: () => !!live?.reader.view.boxes.some((b) => b.member && b.power === 'on') });
  start();
  /** The other tabs' boxes, as the first member of this tab sees them (its `health` lines). */
  const othersSeen = (which: string) => {
    const v = live?.reader.view;
    const me = v?.boxes.find((b) => b.member && b.power === 'on');
    if (!v || !me) return '';
    const own = new Set(v.boxes.map((b) => b.node));
    const theirs = [...me.members].filter((n) => !own.has(n));
    if (theirs.length === 0) return '';
    // A box holds a member down, silently, until it first hears its heartbeat: no line yet is "not heard from".
    const count = (s: string) => theirs.filter((n) => (me.health.get(n) ?? 'unheard') === s).length;
    return `${which} ${theirs.length} boxes as ${me.name} sees them: ${count('up')} up, ${count('suspect')} suspected, ${count('down')} down, ${count('unheard')} not heard from yet`;
  };
  const boxesAtStart = WORLD.boxes.filter((b) => !b.added).length;
  // The link, once (decision 0058): it sends to whichever run is live.
  if (tabsModule && asked) {
    tabsLink = new tabsModule.TabsLink(
      asked,
      SEED,
      boxesAtStart,
      (m) => live?.send(m),
      (a) => live?.act(a),
      () => othersSeen('the other tab’s'),
    );
  }
  // "Expand mesh" (decision 0064): on a page built with a relay, not linked by the switch.
  if (!asked && RELAY) {
    // The tab's ground is drawn once, at its first linked run; a demotion keeps it (door.ts).
    let ground: TabsInit['ground'] | null = null;
    expand = new Expand({
      owner: () => owner!,
      linked: () => {
        if (!login && !meetMark) return null;
        // The run is in when every box of its start is a member (a run starting again is not).
        const v = live?.reader.view;
        const ready = !!v && tabsInit !== null && WORLD.boxes.every((b, i) => b.added || v.boxes[i]!.member);
        if (meetMark) {
          // A tab that meets through its own node: its door and links as last drawn (`drawMeeting`), so that
          // the control, the mark and `window.bramble.door()` never disagree.
          const d = meetDoor ?? meetMark.state([]);
          return { open: d.links.length, problem: d.problem !== null, kept: d.phase === 'keeping' || d.phase === 'checking', ready, atDoor: meetMark.atDoor() };
        }
        return { ...login!.linked(), ready };
      },
      confirmEnd: (what) => (meetMark ? confirmMeetingEnd(what) : (login?.confirmEnd(what) ?? true)),
      // The join room (decision 0090): only in a tab that meets through its own node, once it expanded.
      // Only once its meeting device is at the door: before, it holds no root and refuses a room.
      canJoin: () => MEETING && meetMark !== null && meetMark.atDoor() && live !== null && !live.stopped,
      join: (put) => live?.send({ type: 'join', put }),
      offersJoin: MEETING,
      qr: () => qrEncode,
      // The tab expands with a key (its own, imported, or a passkey's): to that key's door, whose
      // first decision starts the run again as a linked tab's, entered by that key.
      expand: async (o) => {
        if (MEETING) {
          // Through the tab's own node (the build's switch): the two images its node starts, fetched
          // now; the root's text for its meeting device's disk; the run again as one place that meets.
          const [{ drawGround, drawSeed }, { Peers }, { rootText }] = await Promise.all([import('./ground.js'), import('./peers.js'), import('./owner.js')]);
          await Promise.all([MEETING_IMAGE, EDGE_IMAGE].map((key) => loadDemand(loaded, key)));
          owner = o;
          const root = await o.signallerRoot();
          meetingRoot = await rootText(root);
          root.fill(0);
          if (!ground) {
            SEED = drawSeed();
            ground = drawGround(SEED, WORLD.sites.length, WORLD.boxes.length, WORLD.sites.map((s) => s.label));
            setGround(ground);
            clearShelf();
            shelf = new Shelf(WORLD, shelfActions);
            onePlace();
          }
          peers?.closeAll();
          const stun = (document.querySelector<HTMLMetaElement>('meta[name="bramble-stun"]')?.content ?? '').split(',').filter(Boolean);
          peers = new Peers((id, event) => live?.send({ type: 'peer', id, event }), stun.length ? [{ urls: stun }] : []);
          tabsInit = { role: 'host', ground, keep: false, alone: true };
          // Its mark from its meeting device's lines, drawn each second (`mark.ts`).
          if (!meetMark) setInterval(() => drawMeeting(expand!.mark, expand!.line, expand!.boxes), 1_000);
          meetMark = new MeetingMark();
          meetDoor = null;
          heldSent = null;
          start(live && live.owner === owner ? live.notes() : []);
          return;
        }
        const [mod, { drawGround, drawSeed }] = await Promise.all([import('./passkey.js'), import('./ground.js')]);
        owner = o;
        // Another key: this tab's boxes say they leave first (decision 0063), then its door closes.
        if (login) await leaveThen(() => login?.close());
        login = await mod.Login.open(o, { line: expand!.line, note: expand!.note, mark: expand!.mark }, {
        // A rooted mesh: a tab's boxes are entered by its key, and ask another tab for its contact only.
        boxes: 0,
        run: (role) => {
          if (!ground) {
            SEED = drawSeed();
            ground = drawGround(SEED, WORLD.sites.length, WORLD.boxes.length, WORLD.sites.map((s) => s.label));
            setGround(ground);
            // The tab is one place now (decision 0062): its shelf is drawn again for it.
            clearShelf();
            shelf = new Shelf(WORLD, shelfActions);
            onePlace();
          }
          tabsInit = { role, ground, keep: false, alone: true };
          // The same key as the run it replaces (the tab shared its key, or the door moved it):
          // the same mesh, so its notes come along. Another key is another mesh: nothing does.
          start(live && live.owner === owner ? live.notes() : []);
        },
        toRun: (m) => live?.send(m),
        act: (a) => live?.act(a),
        // The objects this tab's boxes that are on and members hold (decision 0062: whether it may close).
        held: () => {
          const v = live?.reader.view;
          return v ? [...new Set(v.boxes.filter((b) => b.power === 'on' && b.member).flatMap((b) => [...b.objects]))].sort() : [];
        },
        changed: () => {},
        others: () => othersSeen('the other tabs’'),
        older: () => olderWords(live?.reader.view.older.length ?? 0),
      }, expand!.state.started);
      },
    });
  }
  // A tab that closes says so first (decision 0063's `leave`, from another rung): the place for it.
  addEventListener('pagehide', () => leaving());
  new IntersectionObserver((seen) => {
    tailSeen = seen.some((e) => e.isIntersecting);
    live?.send({ type: 'tail', want: tailSeen });
  }).observe($('trail'));
  $('owner').addEventListener('submit', (ev) => {
    ev.preventDefault();
    const input = $('note-text') as HTMLInputElement;
    const t = input.value.trim().slice(0, NOTE_MAX);
    if (!t || !live) return input.focus();
    // The note's id is the page's: 32 lower-case hex digits, so sending it again names the same note.
    const id = crypto.randomUUID().replace(/-/g, '');
    live.act({ kind: 'note', id, text: t });
    input.value = '';
  });
  $('where').addEventListener('click', (ev) => {
    const b = (ev.target as HTMLElement).closest('button[data-s]') as HTMLElement | null;
    if (b && live) live.act({ kind: 'move', site: Number(b.dataset.s) });
  });
  const follow = (ev: Event) => {
    const b = (ev.target as HTMLElement).closest('[data-r]') as HTMLElement | null;
    if (b && live && !live.pinned && live.reader.view.trips.some((t) => t.id === b.dataset.r)) live.pin(b.dataset.r!);
  };
  $('pcap').addEventListener('click', follow);
  $('trips').addEventListener('click', follow);
  $('pinbtn').addEventListener('click', () => {
    if (!live) return;
    if (live.pinned) live.pin(null);
    else if (live.reader.view.trips.length) live.pin(live.reader.view.trips.at(-1)!.id);
    else live.send({ type: 'frames' });
  });
  $('watch').addEventListener('click', () => {
    const t = live?.pinned;
    if (!t || !live || !shelf) return;
    live.watching = true;
    shelf.light(t.cables);
    showPlayground();
    document.querySelector('.room')?.scrollIntoView({ behavior: 'auto', block: 'center' });
    shelf.watch(t.cables, [...new Set(t.frames.filter((f) => f.lost).map((f) => f.cable))]);
    draw(live);
  });
  $('pause').addEventListener('click', () => live?.pause(!live.paused));
  $('speed').addEventListener('change', (e) => live?.send({ type: 'speed', speed: Number((e.target as HTMLSelectElement).value) }));
  // A linked tab starts over by loading again: a new run would be a new mesh, or new boxes, under a link made for the old (decision 0058).
  // A logged-in tab starts over by loading again, which logs it out (decision 0061).
  $('reset').addEventListener('click', () => {
    // A tab that expanded starts over by loading again; while objects are only here, it asks first (decision 0064).
    if (login && !login.confirmEnd('Starting over')) return;
    void leaveThen(() => (asked ? (tabsLink ? tabsLink.again() : againInPlayground()) : login ? againInPlayground() : start()));
  });

  (window as unknown as { bramble: unknown }).bramble = {
    loadMs,
    world: WORLD,
    bytes: loaded.bytes,
    seed: () => live?.seed,
    /** The game's tab: its view once opened, and what a check asks of it (game.ts). */
    game,
    /** Fireflies, in its own place: the same. */
    fireflies,
    /** The view as plain data. */
    view: () => {
      if (!live) return null;
      const v = live.reader.view;
      const r = live.reader;
      const held = r.notesHeld();
      return plain({ ...v, boxes: v.boxes.map((b, i) => ({ ...b, status: r.status(b), notes: held[i] })), step: v.step, applied: live.applied, timings: live.timings, memory: live.memory, runStep: live.step, errors: live.errors, pinned: live.pinned?.id ?? null });
    },
    /** The page's own bookkeeping: how much of each kept history it holds now (decisions 0029 and 0032). */
    kept: () => {
      if (!live) return null;
      const v = live.reader.view;
      return { story: v.story.length, visits: v.visits.length, tail: v.tail.length, trips: v.trips.length, lines: live.lines.length, memoryLog: live.memoryLog.length, applied: live.applied.length, history: $('history').childElementCount, sent: v.sent.length, apart: v.apart.length, room: live.room.kept(), screens: live.screens.map((s) => s.lines.length), laptopNews: live.laptopNews.length };
    },
    /** The machine room: what the drawer has on screen, and what it holds of the run (decision 0038). */
    drawer: () => drawer?.state() ?? null,
    /** Opens the machine room on `tab`, as its tab buttons do (a test that must not open the Terminal, the first tab, uses it). */
    show: (tab: string) => drawer?.show(tab),
    room: () => {
      if (!live) return null;
      const r = live.room;
      return plain({ boxes: r.boxes, devices: r.devices, links: r.links, linkUp: r.linkUp, said: r.said, packets: r.packets.length });
    },
    machine: () => loaded.machine,
    /** The terminal (decision 0039): its component's load, whether the laptops exist, what the run did about them, and each place's screen as text. */
    terminal: () => ({
      load: terminalLoad.state,
      bytes: 'bytes' in terminalLoad ? terminalLoad.bytes : terminalBytes(loaded),
      error: terminalLoad.state === 'failed' ? terminalLoad.error : null,
      wire: terminalLoad.state === 'ready' ? terminalLoad.wire : null,
      made: live?.laptops ?? false,
      news: live?.laptopNews ?? [],
      screens: live?.screens.map((s) => ({ text: s.text(400), offset: s.offset, reading: s.reading, dropped: s.dropped })) ?? [],
    }),
    /** A linked tab's link (decision 0058): its role, state and counts; null without `?tabs=`. */
    tabs: () => (tabsLink ? plain(tabsLink.state) : null),
    /** A linked tab's role and ground, as its run was given them (a replay of it needs them). */
    tabsInit: () => tabsInit,
    /** A linked tab's link as the browser counted it: the `frames` channel's messages, the chosen pair's datagrams. */
    tabsStats: () => tabsLink?.stats() ?? null,
    /** "Expand mesh" and the door (decisions 0061 and 0064): null on a page that offers neither. Holds no secret. */
    login: () => (expand ? plain({ ...expand.state, door: login ? login.state : null }) : null),
    /** The tab's mesh mark (decision 0064): the same in every tab of its key. Never the key. */
    mark: () => owner?.mark ?? null,
    door: () => (meetMark ? (meetDoor ? plain(meetDoor) : null) : login?.door ? (login.door.weighReplication(), plain(login.door.state)) : null),
    memoryLog: () => live?.memoryLog ?? [],
    lines: () => live?.lines ?? [],
    slow: () => ({ lag: live?.lag, slow: live?.slow ?? [] }),
    /** The images the boxes' nodes supplied and the run translated, with the times (decision 0071). */
    images: () => live?.translated ?? [],
    /**
     * The translator asked to translate the file at `path` as `name`, as the run's is: answers the
     * SHA-256 of the glue and of each core module, or why not (the images check compares them
     * with the build's own translation, decision 0071).
     */
    translate: async (path: string, name: string) => {
      const bytes = await (await fetch(new URL(path, location.href))).arrayBuffer();
      const sha = async (b: BufferSource) => [...new Uint8Array(await crypto.subtle.digest('SHA-256', b))].map((x) => x.toString(16).padStart(2, '0')).join('');
      const digest = `sha256:${await sha(bytes)}`;
      const worker = new Worker(new URL('translator.js', import.meta.url), { type: 'module' });
      try {
        const answer = await new Promise<TranslateAnswer>((resolve) => {
          worker.onmessage = ({ data }: MessageEvent<TranslateAnswer>) => resolve(data);
          worker.onerror = (e) => resolve({ error: e.message || 'the translator did not start' });
          worker.postMessage({ name, digest, bytes }, [bytes]);
        });
        if ('error' in answer) return { error: answer.error };
        const cores: Record<string, string> = {};
        for (const [f, b] of Object.entries(answer.cores)) cores[f] = await sha(b);
        return { glue: await sha(new TextEncoder().encode(answer.glue)), glueBytes: answer.glue.length, cores, ms: answer.ms };
      } finally {
        worker.terminate();
      }
    },
    act: (a: Action) => live?.act(a),
    pause: (p: boolean) => live?.pause(p),
    /** Ends the live run and frees its Worker (a replay beside a live run needs room for both). */
    stop: () => live?.stop(),
    /** Ends the live run after its step and answers what it ended with (a test compares a replay with it). */
    finish: () => live?.finish() ?? null,
    speed: (s: number) => live?.send({ type: 'speed', speed: s }),
    digest: () => live?.digest(),
    /**
     * Runs `seed` with `script` in a Worker of its own, as fast as it can, to `untilStep`; answers its digest, when each box said `booted`, and each start the simulator refused.
     * `records`: what the simulator keeps of the run's records, if not the page's own (decisions 0037 and 0041).
     */
    replay: async (seed: string, script: Applied[], untilStep: number, timeoutMs = 600_000, records?: Init['records'], grep?: string, linked?: { tabs: TabsInit; injected: Injected[] }) => {
      // `grep`: the boxes' lines (printed or typed) that match it, as the machine room's console has them.
      const seen: { slow: FromRun[]; step: number; booted: { at: number; device: string }[]; said: Said[]; refused: FromRun[] } = { slow: [], step: 0, booted: [], said: [], refused: [] };
      const pick = grep ? new RegExp(grep) : null;
      const run = runInWorker<Init, Done>(new URL('run.js', import.meta.url), {
        init: { seed, simulator: loaded.simulator, components: loaded.components, speed: 0, script, untilStep, ...(records ? { records } : {}), ...(linked ?? {}) },
        timeoutMs,
        onMessage: (p) => {
          const m = p as FromRun;
          if (m.type === 'step') {
            seen.step = m.step;
            for (const l of m.lines) if (l.rec === 'out' && l.kind === 'booted') seen.booted.push({ at: l.at, device: l.device });
            if (pick) for (const s of m.said) if (pick.test(s.text) && seen.said.length < 200) seen.said.push(s);
          }
          if (m.type === 'slow') seen.slow.push(m);
          if (m.type === 'start-failed') seen.refused.push(m);
        },
      });
      const o = await run.outcome;
      return o.status === 'ok' ? { ...o.value, slow: seen.slow, booted: seen.booted, said: seen.said, refused: seen.refused } : { error: o.status === 'error' ? o.error.message : o.status, step: seen.step, slow: seen.slow, booted: seen.booted, said: seen.said, refused: seen.refused };
    },
  };
}

void main();
