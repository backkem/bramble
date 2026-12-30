// The machine room (decision 0038): a drawer docked to the bottom of the window, for a visitor
// who wants to see that the page is real. Its tabs draw what the page already has of the run
// (room.ts, the reader), what the run reads on demand (a frame's bytes, a link's capture) and
// what the build staged (the component files, their interfaces and compositions). Nothing in it
// is acted out: what the run cannot tell is left out.

import type { Reader } from './reader.js';
import { hexdump, layers } from './frames.js';
import type { Action, Frame, FrameBytes, Memory } from './protocol.js';
import { OWNER_COMMANDS, READ_COMMANDS, typable } from './protocol.js';
import type { Room, Shown } from './room.js';
import type { Screen } from './term.js';
import {
  GUARD_TEXT,
  LAPTOP_IP,
  LAPTOP_IP6,
  TERMINAL,
  laptop,
  laptopConfig,
  INTERNET_LATENCY,
  LATENCY,
  LINK_PORT,
  SERVICE,
  TUNNEL_PORT,
  WAN,
  atSite,
  boxConfig,
  front,
  homeConfig,
  lanName,
  linkEnds,
  outerIp,
  router,
  segment,
  systemAddress,
  systemSegment,
  visitorConfig,
  visitorIp,
  type World,
} from './world.js';

/**
 * The tabs, in the order of the bar; the drawer opens on the first. The terminal on the LAN
 * (rung O13, decision 0039) is first: opening it the first time fetches its component and makes
 * the laptops, as an action of the run (recorded with its step, as a typed line is).
 */
export const TABS: readonly { id: string; label: string }[] = [
  { id: 'sh', label: 'Terminal' },
  { id: 'map', label: 'Wiring' },
  { id: 'con', label: 'Node console' },
  { id: 'pk', label: 'Packets' },
  { id: 'cmp', label: 'Components' },
  { id: 'log', label: 'What happened' },
];

/**
 * What the build staged for the Components (scripts/build.mjs): the files the tab loads at start,
 * the terminal's (`onDemand`: `xtask web` stages it in `inputs/on-demand/`, and the page fetches
 * it the first time the Terminal tab is opened), and the simulator. The Components list an
 * on-demand file once the page has loaded it.
 */
export interface Machine {
  wasmnet: string;
  /** The wasmshim commit the terminal was built from, when the build has one. */
  wasmshim?: string;
  simulator: { file: string; path: string; bytes: number; sha256: string };
  files: { key: string; file: string; path: string; bytes: number; sha256: string; wit: string; wac: string | null; cores: string[]; patches: { name: string; count: number }[]; onDemand?: boolean }[];
}

/** What the drawer reads from the live run, and how it asks it. */
export interface Source {
  room: Room;
  reader: Reader;
  memory: Memory | null;
  act(a: Action): void;
  frameBytes(li: number, n: number): Promise<FrameBytes | null>;
  capture(li: number): Promise<{ link: string; bytes: Uint8Array } | null>;
  /** Whether the Packets are on screen, and their filter: the run reads the captures while they are. */
  packets(want: boolean, box: number | null): void;
  /** The terminal on the LAN (decision 0039). */
  terminal: TerminalSource;
}

/** The terminal as the drawer reads and drives it (main.ts keeps it). */
export interface TerminalSource {
  /** Its component: not fetched, being fetched (how many bytes), ready, or failed (why). */
  load(): { state: 'none' | 'fetching' | 'ready' | 'failed'; bytes?: number; wire?: number | null; error?: string };
  /** The laptops exist in this run. */
  made(): boolean;
  /** The laptop at site `site`'s screen. */
  screen(site: number): Screen;
  /** What the run did about the laptops (the guard, a crash). */
  news(): { site: number; at: number; what: 'stopped' | 'crashed' | 'restarted'; why: string }[];
  /** The first time: fetch the component and make the laptops. */
  open(): void;
  type(site: number, line: string): void;
  interrupt(site: number): void;
  /** Whether a screen is on display, and whose: the run reads it while it is. */
  want(want: boolean, site: number): void;
}

/** The public tree, for a component's source. */
const REPO = 'https://github.com/backkem/bramble/tree/main';
const WASMNET = 'https://github.com/backkem/wasmnet';
const WASMSHIM = 'https://github.com/backkem/wasmshim';
/** Where each package a composition names lives in the public trees. */
const SOURCES: Record<string, string> = {
  'bramble:node': 'components/bramble-node',
  'bramble:disk': 'components/bramble-disk',
  'bramble:fabric': 'components/bramble-fabric',
  'bramble:client': 'components/bramble-client',
  'bramble:front': 'components/bramble-front',
  'bramble:app-noticeboard': 'apps/noticeboard',
  'bramble:terminal': 'components/bramble-terminal',
};
/** What each staged file is, in a line. */
const WHAT: Record<string, string> = {
  'bramble-node': 'a box: the node, composed with its disks, its fabric and wasmnet’s netstack',
  'bramble-client': 'a visitor’s device: the client, with wasmnet’s netstack',
  'bramble-app-noticeboard': 'a noticeboard replica: a device a box starts on its app segment',
  'bramble-front': 'a place’s way in: a device the box holding it makes on the LAN',
  router: 'wasmnet’s router: each home router, and the router each box makes',
  switch: 'wasmnet’s switch: each LAN, the Internet, each box’s two segments',
  [TERMINAL]: 'a laptop on a LAN: wasmshim’s Linux node with toybox and curl, wasmnet’s netstack, and its files; fetched when the Terminal tab is first opened',
};

const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c] ?? c);
const K = (s: string) => `<span class="k">${esc(s)}</span>`;
const pad = (s: string, n: number) => (s.length >= n ? `${s} ` : s + ' '.repeat(n - s.length));
const mib = (b: number) => `${(b / 2 ** 20).toFixed(1)} MiB`;
const secs = (ms: number) => (ms / 1000).toFixed(3);
const short = (id: string) => (id.length > 12 ? `${id.slice(0, 8)}…` : id);
const $ = (id: string) => document.getElementById(id)!;
const chunks = <T>(xs: T[], n: number): T[][] => Array.from({ length: Math.ceil(xs.length / n) }, (_, k) => xs.slice(k * n, k * n + n));
function setHTML(e: HTMLElement, html: string): boolean {
  if (e.dataset.html === html) return false;
  e.dataset.html = html;
  e.innerHTML = html;
  return true;
}

/** A composition as `wac` takes it: each instance, what it is plugged into, and what the file exports. */
export interface Plugs {
  instances: { name: string; pkg: string; plugs: [string, string][]; host: boolean }[];
  exports: { from: string; name: string; as: string | null }[];
}
/** Reads a `.wac` composition (the subset this tree writes). */
export function readWac(text: string): Plugs {
  const src = text.replace(/\/\/[^\n]*/g, '');
  const instances: Plugs['instances'] = [];
  for (const m of src.matchAll(/let\s+([\w-]+)\s*=\s*new\s+([\w:-]+)\s*\{([^}]*)\}\s*;/g)) {
    const body = m[3]!;
    const plugs: [string, string][] = [...body.matchAll(/"([^"]+)"\s*:\s*([\w-]+)\["([^"]+)"\]/g)].map((p) => [p[1]!, p[2]!]);
    instances.push({ name: m[1]!, pkg: m[2]!, plugs, host: body.includes('...') });
  }
  const exports = [...src.matchAll(/export\s+([\w-]+)\["([^"]+)"\](?:\s+as\s+"([^"]+)")?\s*;/g)].map((e) => ({ from: e[1]!, name: e[2]!, as: e[3] ?? null }));
  return { instances, exports };
}
/** A composition as lines: each instance and what each of its imports is plugged into. */
function plugText(p: Plugs, link: (pkg: string) => string): string {
  const out: string[] = [];
  for (const i of p.instances) {
    out.push(`  ${pad(i.name, 7)}= ${link(i.pkg)}`);
    for (const [imp, from] of i.plugs) out.push(`      ${pad(imp, 34)} <- ${from}`);
    if (i.host) out.push(`      ${pad('every other import', 34)} <- the host (the simulator)`);
  }
  out.push(`  ${K('exports')}`);
  for (const e of p.exports) out.push(`      ${e.from}  ${e.name}${e.as ? ` as ${e.as}` : ''}`);
  return out.join('\n');
}

export class Drawer {
  open = false;
  tab = TABS[0]!.id;
  private sel = 'box0';
  private addr = true;
  private mesh = true;
  /** Console: the box shown, whether the page's own `map` lines are shown, whether it follows the end. */
  private box = 0;
  private quiet = false;
  /** Packets: the box they are filtered to, the frame clicked and its bytes, the link to save. */
  private pkBox: number | null = null;
  private pk: Frame | null = null;
  private pkBytes: FrameBytes | null | 'asking' = null;
  private saveLink = '';
  /** Components: the file clicked; what was fetched of each (interfaces, compositions), once. */
  private cmp = 0;
  private fetched = new Map<string, string>();
  private lastDraw = 0;
  private src: Source | null = null;

  constructor(
    private readonly world: World,
    private readonly machine: Machine | null,
    private readonly simExports: string[],
    private readonly onOpen: (open: boolean) => void,
  ) {
    const bar = $('mrTabs');
    bar.innerHTML = TABS.map((t) => `<button type="button" role="tab" id="mrTab-${t.id}" data-t="${t.id}" aria-controls="mrPane-${t.id}" aria-selected="false" tabindex="-1">${esc(t.label)}</button>`).join('');
    bar.addEventListener('click', (e) => {
      const b = (e.target as HTMLElement).closest('[data-t]') as HTMLElement | null;
      if (b) this.show(b.dataset.t!);
    });
    bar.addEventListener('keydown', (e) => {
      const k = TABS.findIndex((t) => t.id === this.tab);
      const to = e.key === 'ArrowRight' ? k + 1 : e.key === 'ArrowLeft' ? k - 1 : null;
      if (to === null) return;
      e.preventDefault();
      this.show(TABS[(to + TABS.length) % TABS.length]!.id);
      $(`mrTab-${this.tab}`).focus();
    });
    $('mrOpen').addEventListener('click', () => this.toggle(!this.open));
    // The page's other ways in: its packets, and its files.
    $('mrFrom').addEventListener('click', () => this.show('pk'));
    $('mrFiles').addEventListener('click', () => this.show('cmp'));
    $('mrClose').addEventListener('click', () => this.toggle(false));
    $('mr').addEventListener('keydown', (e) => {
      if (e.key === 'Escape') this.toggle(false);
    });
    // Wiring: anything in the picture, the layers, the actions.
    $('mrMap').addEventListener('click', (e) => {
      const t = (e.target as Element).closest('[data-sel]');
      if (t) this.select(t.getAttribute('data-sel')!);
    });
    $('mrMap').addEventListener('keydown', (e) => {
      const t = (e.target as Element).closest('[data-sel]');
      if (t && (e.key === 'Enter' || e.key === ' ')) {
        e.preventDefault();
        this.select(t.getAttribute('data-sel')!);
      }
    });
    $('mapLayers').addEventListener('click', (e) => {
      const b = (e.target as HTMLElement).closest('[data-l]') as HTMLElement | null;
      if (!b) return;
      if (b.dataset.l === 'addr') this.addr = !this.addr;
      else this.mesh = !this.mesh;
      this.draw(true);
    });
    $('mapInfo').addEventListener('click', (e) => this.links(e));
    $('mapCon').addEventListener('click', () => {
      const i = this.selBox();
      if (i !== null) {
        this.box = i;
        this.show('con');
      }
    });
    $('mapPk').addEventListener('click', () => {
      const i = this.selBox();
      if (i !== null) this.filter(i);
      this.show('pk');
    });
    // Console.
    $('mrBoxes').addEventListener('click', (e) => {
      const b = (e.target as HTMLElement).closest('[data-b]') as HTMLElement | null;
      if (b) {
        this.box = Number(b.dataset.b);
        this.draw(true);
      } else if ((e.target as HTMLElement).closest('#mrQuiet')) {
        this.quiet = !this.quiet;
        this.draw(true);
      }
    });
    $('mrForm').addEventListener('submit', (e) => {
      e.preventDefault();
      const input = $('mrIn') as HTMLInputElement;
      this.type(input.value);
      input.value = '';
    });
    // Terminal.
    $('shForm').addEventListener('submit', (e) => {
      e.preventDefault();
      const input = $('shIn') as HTMLInputElement;
      this.termType(input.value);
      input.value = '';
    });
    $('shIn').addEventListener('keydown', (e) => {
      // Ctrl-C at the prompt, as in a terminal (when nothing is selected to copy).
      if (e.key === 'c' && e.ctrlKey && !window.getSelection()?.toString()) {
        e.preventDefault();
        this.termStop();
      }
    });
    $('shSub').addEventListener('click', (e) => {
      const b = (e.target as HTMLElement).closest('button') as HTMLElement | null;
      if (!b) return;
      if (b.dataset.try) this.termType(b.dataset.try);
      else if (b.id === 'shStop') this.termStop();
    });
    $('shState').addEventListener('click', (e) => {
      if ((e.target as HTMLElement).closest('#shRetry')) this.src?.terminal.open();
    });
    $('mapSh').addEventListener('click', () => this.show('sh'));
    // Packets.
    $('mrPkBoxes').addEventListener('click', (e) => {
      const b = (e.target as HTMLElement).closest('[data-b]') as HTMLElement | null;
      if (b) this.filter(b.dataset.b === '' ? null : Number(b.dataset.b));
    });
    $('mrPk').addEventListener('click', (e) => {
      const r = (e.target as HTMLElement).closest('tr[data-k]') as HTMLElement | null;
      if (r) this.frame(Number(r.dataset.k));
    });
    $('mrPk').addEventListener('keydown', (e) => {
      const r = (e.target as HTMLElement).closest('tr[data-k]') as HTMLElement | null;
      if (r && (e.key === 'Enter' || e.key === ' ')) {
        e.preventDefault();
        this.frame(Number(r.dataset.k));
      }
    });
    $('mrLink').addEventListener('change', (e) => (this.saveLink = (e.target as HTMLSelectElement).value));
    $('mrPcap').addEventListener('click', () => void this.save());
    // Components.
    $('mrCmp').addEventListener('click', (e) => {
      const r = (e.target as HTMLElement).closest('tr[data-k]') as HTMLElement | null;
      if (r) {
        this.cmp = Number(r.dataset.k);
        this.draw(true);
      }
    });
    $('mrCmp').addEventListener('keydown', (e) => {
      const r = (e.target as HTMLElement).closest('tr[data-k]') as HTMLElement | null;
      if (r && (e.key === 'Enter' || e.key === ' ')) {
        e.preventDefault();
        this.cmp = Number(r.dataset.k);
        this.draw(true);
      }
    });
    $('mrWit').addEventListener('click', (e) => this.links(e));
  }

  /** The live run the drawer reads (a new one after Start over). */
  attach(src: Source): void {
    this.src = src;
    this.pk = null;
    this.pkBytes = null;
    this.wantPackets();
    this.wantScreen();
    if (this.open && this.tab === 'sh') src.terminal.open();
    this.draw(true);
  }

  toggle(open: boolean): void {
    this.open = open;
    $('mr').hidden = !open;
    $('mrOpen').setAttribute('aria-expanded', String(open));
    document.body.classList.toggle('mropen', open);
    this.wantPackets();
    this.wantScreen();
    if (open && this.tab === 'sh') this.src?.terminal.open();
    this.onOpen(open);
    if (open) {
      this.draw(true);
      $(`mrTab-${this.tab}`).focus();
    } else $('mrOpen').focus();
  }

  show(tab: string): void {
    if (!TABS.some((t) => t.id === tab)) return;
    this.tab = tab;
    if (!this.open) this.toggle(true);
    this.wantPackets();
    this.wantScreen();
    if (tab === 'sh') this.src?.terminal.open();
    this.draw(true);
  }

  private wantPackets(): void {
    this.src?.packets(this.open && this.tab === 'pk', this.pkBox);
  }
  /** The files the Components list: those loaded at start, and an on-demand one once loaded. */
  private files(): Machine['files'] {
    const ready = this.src?.terminal.load().state === 'ready';
    return (this.machine?.files ?? []).filter((f) => !f.onDemand || ready);
  }
  /** The laptop the Terminal shows: the one at the place the visitor stands at ("You are at"). */
  private termSite(): number {
    return this.src?.reader.view.visitorAt ?? 0;
  }
  private wantScreen(): void {
    const t = this.src?.terminal;
    if (t) t.want(this.open && this.tab === 'sh' && t.made(), this.termSite());
  }
  private termType(line: string): void {
    const t = this.src?.terminal;
    if (!t?.made() || !line.trim()) return;
    t.type(this.termSite(), line);
  }
  private termStop(): void {
    const t = this.src?.terminal;
    if (t?.made()) t.interrupt(this.termSite());
  }
  private filter(box: number | null): void {
    this.pkBox = box;
    this.src?.room.clearPackets();
    this.wantPackets();
    this.draw(true);
  }
  private select(sel: string): void {
    this.sel = sel;
    this.draw(true);
  }
  /** A link in a detail: to a component file, or to a box's console. */
  private links(e: Event): void {
    const a = (e.target as HTMLElement).closest('[data-cmp]') as HTMLElement | null;
    if (a) {
      e.preventDefault();
      this.cmp = Number(a.dataset.cmp);
      this.show('cmp');
    }
  }
  private selBox(): number | null {
    const m = /^box(\d+)/.exec(this.sel);
    return m ? Number(m[1]) : null;
  }

  /** Draws the tab on screen, at most four times a second unless asked now. */
  draw(now = false): void {
    if (!this.open) return;
    const t = performance.now();
    if (!now && t - this.lastDraw < 250) return;
    this.lastDraw = t;
    for (const b of Array.from($('mrTabs').querySelectorAll('[data-t]')) as HTMLElement[]) {
      const on = b.dataset.t === this.tab;
      b.setAttribute('aria-selected', String(on));
      b.tabIndex = on ? 0 : -1;
    }
    for (const p of Array.from($('mr').querySelectorAll('.mrpane')) as HTMLElement[]) p.hidden = p.dataset.p !== this.tab;
    const src = this.src;
    if (this.tab === 'cmp') return this.drawComponents();
    if (this.tab === 'log' || !src) return;
    if (this.tab === 'sh') this.drawTerminal(src);
    else if (this.tab === 'map') this.drawWiring(src);
    else if (this.tab === 'con') this.drawConsole(src);
    else if (this.tab === 'pk') this.drawPackets(src);
  }

  // ---- Terminal ----

  /**
   * The laptop at the place the visitor stands at: its screen as its console wrote it (read by
   * offset while this is on screen), the examples, Ctrl-C and the prompt; or, before it exists,
   * what the page is doing to make it.
   */
  private drawTerminal(src: Source): void {
    const t = src.terminal;
    this.wantScreen();
    const s = this.termSite();
    const place = this.world.sites[s]!.place;
    const load = t.load();
    const made = t.made();
    const mb = (b = 0) => `${(b / 1e6).toFixed(1)} MB`;
    // Its size: the files' own (assets.json), and once fetched what the browser says went over the wire.
    const size = load.state === 'ready' ? ` · its code: ${mb(load.bytes)}${load.wire ? `, ${mb(load.wire)} over the wire` : ''}` : '';
    setHTML($('shWhere'), `a laptop on the LAN at ${esc(place)} · ${LAPTOP_IP} and ${LAPTOP_IP6}<span class="why"> · it follows “You are at”${size}</span>`);
    let state = '';
    if (load.state === 'fetching') state = `fetching the terminal: ${mb(load.bytes)} of code, less over the wire where the server compresses it…`;
    else if (load.state === 'failed') state = `the terminal could not be fetched: ${esc(load.error ?? '?')} <button type="button" id="shRetry">Try again</button>`;
    else if (!made) state = load.state === 'ready' ? 'making the laptops…' : '';
    // What the guard last did here: interrupted a program, or started the laptop again.
    const last = [...t.news()].reverse().find((n) => n.site === s && n.what !== 'crashed');
    const did = last ? ` · ${last.what === 'stopped' ? 'interrupted' : 'started again'} at ${secs(last.at)} s: ${esc(last.why)}` : '';
    setHTML(
      $('shState'),
      state ||
        `<span>This run is yours, in this tab: whatever a laptop on the LAN may do, this one may<span class="why"> (read the boxes’ stores, but not write to them or change what runs: the playground’s mesh has no owner key, so nothing on the LAN may)</span>.</span><span class="sp"></span><span class="why">${esc(GUARD_TEXT)}${did}</span>`,
    );
    const log = $('shLog');
    const atEnd = log.scrollTop + log.clientHeight >= log.scrollHeight - 24;
    const screen = t.screen(s);
    const body = made ? screen.text(400) : '';
    if (log.textContent !== body) {
      log.textContent = body;
      if (atEnd) log.scrollTop = log.scrollHeight;
    }
    const ready = made;
    ($('shIn') as HTMLInputElement).disabled = !ready;
    ($('shStop') as HTMLButtonElement).disabled = !ready;
    for (const b of Array.from($('shSub').querySelectorAll('[data-try]')) as HTMLButtonElement[]) b.disabled = !ready;
    $('shPs').textContent = ready ? (screen.reading ? 'laptop:' : 'laptop (busy):') : 'laptop:';
  }

  // ---- Wiring ----

  /** The component key of a device, and its file. */
  private fileOf(device: string, src: Source): { key: string; k: number } | null {
    const key = src.room.devices.get(device)?.component;
    if (!key || !this.machine) return null;
    const k = this.files().findIndex((f) => f.key === key);
    return k < 0 ? null : { key, k };
  }
  private cmpLink(device: string, src: Source): string {
    const f = this.fileOf(device, src);
    return f ? `<a class="cl" href="#" data-cmp="${f.k}">${esc(this.files()[f.k]!.file)}</a>` : '?';
  }
  private memOf(device: string, src: Source): string {
    const m = src.memory?.each.find((d) => d.name === device);
    return m ? mib(m.memory) : '';
  }
  private nodeBox(src: Source, node: string): number {
    return src.reader.view.boxes.findIndex((b) => b.node === node);
  }

  private drawWiring(src: Source): void {
    const w = this.world;
    const v = src.reader.view;
    const room = src.room;
    const o: string[] = [];
    const sel = (id: string) => (this.sel === id ? ' sel' : '');
    const rect = (x: number, y: number, wd: number, h: number, cls: string, id: string, label: string) => `<rect class="${cls}${sel(id)}" x="${x}" y="${y}" width="${wd}" height="${h}" rx="7" data-sel="${id}" tabindex="0" role="button" aria-label="${esc(label)}"/>`;
    const tx = (x: number, y: number, s: string, cls = '', anchor = '') => `<text x="${x}" y="${y}" class="${cls}"${anchor ? ` text-anchor="${anchor}"` : ''}>${esc(s)}</text>`;
    const SITE_W = 330;
    const siteX = (s: number) => 8 + s * 434;
    const COL = 158;
    // Each box's column: its blocks are the node, its router, each replica its node says it runs, and the way in while it holds it.
    const present = v.boxes.filter((b) => b.power !== 'absent');
    const blocks = (i: number) => 2 + room.boxes[i]!.replicas.size + (room.boxes[i]!.front ? 1 : 0);
    const tallest = Math.max(3, ...present.map((b) => blocks(b.index)));
    const boxH = 30 + tallest * 38;
    const lanH = 130 + boxH;
    const colX = new Map<number, number>();
    for (const [s] of w.sites.entries()) atSite(w, s).filter((i) => v.boxes[i]!.power !== 'absent').forEach((i, k) => colX.set(i, siteX(s) + 12 + k * COL));
    // The places: one LAN each, and both use the same range.
    for (const [s, site] of w.sites.entries()) {
      const x = siteX(s);
      const range = homeConfig(s)['port0.ipv4']!.replace(/\.254\/24$/, '.0/24');
      o.push(rect(x, 26, SITE_W, lanH, 'lan', `lan${s}`, `${site.place}: its LAN`), tx(x + 10, 44, site.place, 'h'), tx(x + 10 + site.place.length * 7.2 + 8, 44, `one LAN · ${range}${s > 0 ? ' too' : ''}`, 'ad'));
      o.push(`<path class="wire" d="M${x + 16},122H${x + SITE_W - 8}"/>`);
    }
    // The Internet and the home routers, with their cables (cut: the person's `uplink`).
    const gwX = (s: number) => (s === 0 ? siteX(0) + SITE_W - 134 : siteX(s) + 18);
    for (const [s, site] of w.sites.entries()) {
      const x = gwX(s);
      const up = v.uplinks[s];
      o.push(`<path class="wire${up ? '' : ' cut'}" data-uplink="${s}" d="${s === 0 ? `M${x + 116},84H352` : `M428,84H${x}`}"/>`);
      o.push(`<path class="wire" d="M${x + 58},102V122"/>`);
      o.push(rect(x, 66, 116, 36, 'mdev', site.gw, `${site.place}’s home router`), tx(x + 58, 82, 'home router', 'h', 'middle'), tx(x + 58, 95, `NAT · ${outerIp(s)}`, 'ad', 'middle'));
    }
    o.push(rect(352, 66, 76, 36, 'inet', WAN, 'the Internet'), tx(390, 82, 'internet', 'h', 'middle'), tx(390, 95, 'simulated', 'ad', 'middle'));
    // The visitors' devices, one at each place.
    for (const [k, vis] of w.visitors.entries()) {
      const x = vis.site === 0 ? siteX(0) + 16 : siteX(vis.site) + SITE_W - 112;
      const here = v.visitorAt === vis.site;
      o.push(`<path class="wire" d="M${x + 48},102V122"/>`, rect(x, 66, 96, 36, `mdev${here ? ' you' : ''}`, vis.device, `the visitor’s device at ${w.sites[vis.site]!.place}`), tx(x + 48, 82, here ? 'visitor · you' : 'visitor', 'h', 'middle'), tx(x + 48, 95, visitorIp(k), 'ad', 'middle'));
    }
    // The laptops (decision 0039), once the Terminal tab made them.
    for (const [s, site] of w.sites.entries()) {
      const d = room.devices.get(laptop(s));
      if (!d) continue;
      const x = s === 0 ? siteX(0) + 120 : siteX(s) + SITE_W - 186;
      const here = v.visitorAt === s;
      o.push(
        `<path class="wire" d="M${x + 33},102V122"/>`,
        rect(x, 66, 66, 36, `mdev${here ? ' you' : ''}`, laptop(s), `the laptop at ${site.place}`),
        tx(x + 33, 82, d.state === 'on' ? 'laptop' : 'laptop ✕', 'h', 'middle'),
        tx(x + 33, 95, `….${LAPTOP_IP.split('.')[3]}`, 'ad', 'middle'),
      );
    }
    // The boxes, each opened into the devices it is.
    for (const b of present) {
      const i = b.index;
      const x = colX.get(i)!;
      const y = 140;
      const r = room.boxes[i]!;
      const on = b.power === 'on';
      const cfg = boxConfig(w, i, null);
      o.push(`<path class="wire${b.cable && on ? '' : ' cut'}" data-cable="${i}" d="M${x + 71},122V${y}"/>`);
      const status = src.reader.status(b);
      const word = /^serving/.test(status) ? 'serving' : /^off/.test(status) ? 'off' : /^starting/.test(status) ? 'starting' : /cable out/.test(status) ? 'cable out' : /^not|^joining/.test(status) ? 'not a member' : 'on';
      const g: string[] = [rect(x, y, 142, boxH, 'cmp', `box${i}`, `${b.name}: ${status}`), tx(x + 10, y + 18, b.name, 'h'), tx(x + 134, y + 18, word, 'st', 'end')];
      let by = y + 28;
      const blk = (id: string, cls: string, title: string, sub: string, dim = false) => {
        g.push(`<g class="${dim ? 'off' : ''}">${rect(x + 8, by, 126, 32, `blk${cls ? ` ${cls}` : ''}`, id, `${b.name}: ${title}`)}${tx(x + 14, by + 13, title, 'b')}${tx(x + 14, by + 26, sub, 'ad')}</g>`);
        by += 38;
      };
      blk(`box${i}.node`, '', 'node', `${cfg.ipv4!.replace(/\/24$/, '')} · ${systemAddress(i).replace(/^fd62:7261:6d00::/, 'fd62:…::')}`);
      const rd = room.devices.get(router(i));
      blk(`box${i}.router`, '', rd ? 'its own router' : 'its own router: not made yet', `${cfg['app.bramble-fabric.ipv4']!.replace(/\/24$/, '')} · tunnels`, !rd || rd.state !== 'on');
      for (const [name, rep] of r.replicas) blk(`box${i}.rep:${name}`, 'app', 'noticeboard', `${rep.state === 'ready' ? 'replica' : 'starting'} · …${rep.address.replace(/^\[([^\]]+)\]:\d+$/, '$1').split(':').slice(-3).join(':')}`);
      if (r.front) blk(`box${i}.front`, 'way', lanName(w.app), `way in · ${r.front.address.replace(/\/\d+$/, '')}`);
      o.push(`<g class="${on ? '' : 'off'}">${g.join('')}</g>`);
    }
    // The links between nodes on one LAN (`link-up` from both ends, up), and the pair tunnels
    // between places (a box's `path` to a member: direct, or through a relay).
    const drawn = new Set<string>();
    for (const b of present) {
      const r = room.boxes[b.index]!;
      for (const [peer, l] of r.links) {
        const j = this.nodeBox(src, peer);
        if (j < 0 || !l.up || v.boxes[j]!.site !== b.site || drawn.has(`l${Math.min(b.index, j)}-${Math.max(b.index, j)}`)) continue;
        if (!colX.has(j)) continue;
        drawn.add(`l${Math.min(b.index, j)}-${Math.max(b.index, j)}`);
        const [a, c] = colX.get(b.index)! < colX.get(j)! ? [b.index, j] : [j, b.index];
        o.push(`<path class="mesh lnk" d="M${colX.get(a)! + 134},${157 + 28}H${colX.get(c)! + 8}"/>`);
      }
      for (const [peer, p] of r.paths) {
        if (p.via === 'none') continue;
        const j = this.nodeBox(src, p.via === 'relay' ? p.relay : peer);
        if (j < 0 || !colX.has(j)) continue;
        const id = `tun${Math.min(b.index, j)}-${Math.max(b.index, j)}`;
        if (drawn.has(id)) continue;
        drawn.add(id);
        const x1 = colX.get(Math.min(b.index, j))! + 71;
        const x2 = colX.get(Math.max(b.index, j))! + 71;
        const yb = 26 + lanH;
        o.push(`<path class="mesh tun${sel(id)}" data-sel="${id}" data-via="${p.via}" tabindex="0" role="button" aria-label="a pair tunnel" d="M${x1},${yb - 4} C${x1},${yb + 44} ${x2},${yb + 44} ${x2},${yb - 4}"/>`);
      }
    }
    const h = 26 + lanH + 60;
    setHTML($('mrMap'), `<svg viewBox="0 20 780 ${h - 20}" class="${this.addr ? '' : 'noaddr '}${this.mesh ? '' : 'nomesh'}" role="group" aria-label="How the devices are wired">${o.join('')}</svg>`);
    for (const b of Array.from($('mapLayers').querySelectorAll('[data-l]')) as HTMLElement[]) b.setAttribute('aria-pressed', String(b.dataset.l === 'addr' ? this.addr : this.mesh));
    setHTML($('mapInfo'), this.mapInfo(src));
    const box = this.selBox();
    const isBox = box !== null && v.boxes[box]?.power !== 'absent';
    // The Terminal shows the laptop where the visitor is: the other place's is opened by going there.
    const isLaptop = this.sel === laptop(v.visitorAt) && room.devices.has(this.sel);
    $('mapAct').hidden = !isBox && !isLaptop;
    $('mapCon').hidden = !isBox;
    $('mapPk').hidden = !isBox;
    $('mapSh').hidden = !isLaptop;
  }

  /** What the selected thing is: its addresses, its file, what is plugged into what, and for a box how it reaches the others. */
  private mapInfo(src: Source): string {
    const w = this.world;
    const v = src.reader.view;
    const room = src.room;
    const s = this.sel;
    let m: RegExpExecArray | null;
    const cfgText = (c: Record<string, string>, keys?: string[]) =>
      (keys ?? Object.keys(c))
        .filter((k) => c[k] !== undefined)
        .map((k) => `  ${pad(k, 30)}${esc(c[k]!)}`)
        .join('\n');
    if ((m = /^lan(\d+)$/.exec(s))) {
      const site = Number(m[1]);
      const p = w.sites[site]!;
      const here = atSite(w, site).filter((i) => v.boxes[i]!.power !== 'absent');
      const way = v.way[site];
      const k = w.visitors.findIndex((x) => x.site === site);
      return [
        K(`${p.place} · one LAN, the switch ${p.lan}, ${homeConfig(site)['port0.ipv4']!.replace(/\.254\/24$/, '.0/24')}`),
        '',
        '  both places use the same range, as two homes would: a LAN address',
        '  means nothing at the other place, so nodes link over their system',
        '  addresses, through the tunnels between their routers',
        '',
        K('on it'),
        `  ${pad('10.0.0.254', 14)}the home router, ${p.gw}`,
        ...here.map((i) => `  ${pad(boxConfig(w, i, null).ipv4!.replace(/\/24$/, ''), 14)}${pad(v.boxes[i]!.name, 8)}and its router at ${boxConfig(w, i, null)['app.bramble-fabric.ipv4']!.replace(/\/24$/, '')}`),
        k >= 0 ? `  ${pad(visitorIp(k), 14)}the visitor’s device, ${w.visitors[k]!.device}` : '',
        `  ${pad(SERVICE.replace(/\/24$/, ''), 14)}the way in, held by ${way != null ? v.boxes[way]!.name : 'nobody now'} (the boxes’ front-holder lines)`,
        '',
        K('names'),
        `  ${lanName(w.app)}   multicast DNS (udp 5353), answered by the way in${v.wayName[site] ? ` (${v.wayName[site]})` : ''}`,
        '',
        K('the file it runs'),
        `  ${this.cmpLink(p.lan, src)}`,
      ].join('\n');
    }
    if ((m = /^gw(\d+)$/.exec(s))) {
      const site = Number(m[1]);
      const c = homeConfig(site);
      const fwd = c['nat.forwards'];
      return [
        K(`${w.sites[site]!.place}’s home router · ${w.sites[site]!.gw}`),
        '',
        K('addresses'),
        `  inside   ${c['port0.ipv4']}`,
        `  outside  ${c['port1.ipv4']}`,
        '',
        K('what it does'),
        '  translates addresses (masquerade): nothing behind it can be dialled',
        '  from outside, as in a home',
        fwd ? `  forwards ${esc(fwd)}: box 0’s router, the one box reachable from outside` : '  forwards nothing: this place is reached because its boxes dial out',
        '',
        `${K('uplink')}  ${v.uplinks[site] ? 'up' : 'cut (the person cut it off)'}`,
        '',
        K('its config, as the page gives it'),
        cfgText(c),
        '',
        K('the file it runs'),
        `  ${this.cmpLink(w.sites[site]!.gw, src)}${this.memOf(w.sites[site]!.gw, src) ? `   ${this.memOf(w.sites[site]!.gw, src)}` : ''}`,
      ].join('\n');
    }
    if (s === WAN) {
      return [
        K('the Internet, simulated · the switch wan'),
        '',
        `  one switch, and a cable from each home router, ${Number(INTERNET_LATENCY) / 1e6} ms each way`,
        `  on it only the home routers’ outside addresses: ${w.sites.map((_, k) => outerIp(k)).join(', ')}`,
        '',
        K('what crosses it'),
        `  the tunnels between the boxes’ routers: Geneve in udp ${TUNNEL_PORT}`,
        '  inside them, the links between nodes at different places and',
        '  requests to a replica at the other place',
        '',
        K('the file it runs'),
        `  ${this.cmpLink(WAN, src)}`,
      ].join('\n');
    }
    if ((m = /^t(\d+)$/.exec(s)) && room.devices.has(s)) {
      const site = Number(m[1]);
      const c = laptopConfig(site);
      return [
        K(`the laptop at ${w.sites[site]!.place} · ${s}`),
        v.visitorAt === site ? '  the Terminal shows it: you are here' : `  the Terminal shows it while you are at ${w.sites[site]!.place}`,
        '',
        '  stock arm64 Linux programs (toybox’s shell, ping, curl) with no Linux',
        '  kernel: wasmshim answers their system calls, and its sockets are the',
        '  wasi:sockets of wasmnet’s netstack, as every component’s here',
        '',
        K('addresses'),
        `  ${pad(c.ipv4!, 18)}its own, on this place’s LAN`,
        `  ${pad(c.ipv6!, 18)}a box’s store listens on IPv6 only`,
        `  ${pad('127.0.0.53', 18)}its DNS stub: names by multicast DNS on the LAN`,
        '',
        K('what it can reach'),
        '  whatever is on this LAN: the boxes, their stores on port 8080, the',
        `  way in at ${SERVICE.replace(/\/24$/, '')}, the home router; the same addresses at the other`,
        '  place are other boxes',
        '',
        K('its guard'),
        `  ${GUARD_TEXT}`,
        '',
        K('the file it runs'),
        `  ${this.cmpLink(s, src)}${this.memOf(s, src) ? `   ${this.memOf(s, src)}` : ''}`,
      ].join('\n');
    }
    if ((m = /^v(\d+)$/.exec(s))) {
      const k = Number(m[1]);
      const vis = w.visitors[k]!;
      const last = [...v.visits].reverse().find((q) => q.site === vis.site);
      return [
        K(`the visitor’s device at ${w.sites[vis.site]!.place} · ${vis.device}`),
        '',
        `  configured with an address and nothing else; it asks ${lanName(w.app)}`,
        `  for the board every 2 s while you stand here${v.visitorAt === vis.site ? ' (you do)' : ''}`,
        last ? `  its last request: ${last.id}, ${last.status || last.failed} in ${last.elapsedMs} ms, at ${last.address ?? '?'}` : '',
        '',
        K('its config, as the page gives it'),
        cfgText(visitorConfig(k)),
        '',
        K('the file it runs'),
        `  ${this.cmpLink(vis.device, src)}${this.memOf(vis.device, src) ? `   ${this.memOf(vis.device, src)}` : ''}`,
        this.plugsOf('bramble-client'),
      ].join('\n');
    }
    if ((m = /^tun(\d+)-(\d+)$/.exec(s))) {
      const a = Number(m[1]);
      const c = Number(m[2]);
      const end = (i: number, j: number) => {
        const node = v.boxes[j]!.node ?? '';
        const p = room.boxes[i]!.paths.get(node);
        const t = p ? room.boxes[i]!.tunnels.get(p.tunnel) : undefined;
        return [
          `  ${v.boxes[i]!.name}’s path to ${v.boxes[j]!.name}: ${p ? `${p.via}${p.relay ? ` through ${v.boxes[this.nodeBox(src, p.relay)]?.name ?? short(p.relay)}` : ''}, tunnel ${p.tunnel}` : 'not said'}`,
          t ? `    its router’s tunnel ${p!.tunnel}: id ${t.id}, local ${t.local}${t.peers ? `, peers ${t.peers}` : ''}; ${t.state}${t.peer ? ` at ${t.peer}` : ''}` : '',
        ].join('\n');
      };
      return [
        K(`pair tunnel · ${v.boxes[a]!.name} ⇄ ${v.boxes[c]!.name}`),
        '',
        `  between the two boxes’ routers, through both home routers: Geneve in udp ${TUNNEL_PORT}`,
        '',
        K('as each box says it (its path and tunnel lines)'),
        end(a, c),
        end(c, a),
        '',
        K('carries'),
        `  the link between the two nodes, ${systemAddress(a)} ⇄ ${systemAddress(c)}, tcp ${LINK_PORT}`,
        '  requests to a replica on the other box’s app network',
      ].join('\n');
    }
    if ((m = /^box(\d+)\.(\w+)(?::(.+))?$/.exec(s))) {
      const i = Number(m[1]);
      const b = v.boxes[i];
      if (!b || b.power === 'absent') return K('click anything in the picture');
      const cfg = boxConfig(w, i, null);
      const r = room.boxes[i]!;
      if (m[2] === 'node') {
        return [
          K(`${b.name} / the node · ${b.device}${b.power === 'on' ? '' : ' · off'}`),
          '',
          '  gossip, the shared map, the store, apps and the layer 7 router:',
          '  everything that makes this box a member of the mesh',
          '',
          K('its config, as the page gives it (the addresses)'),
          cfgText(cfg, ['mac', 'ipv4', 'ipv6', 'port1.ipv6', 'app.bramble-node.system', 'app.bramble-node.http', 'app.bramble-node.ingress', 'app.bramble-node.site', 'app.bramble-node.outer', 'app.bramble-node.contact']),
          '',
          K('listening, as it said'),
          `  ${r.listening.join('\n  ') || 'not said yet'}`,
          '',
          K('the file it runs'),
          `  ${this.cmpLink(b.device, src)}${this.memOf(b.device, src) ? `   ${this.memOf(b.device, src)}` : ''}`,
          this.plugsOf('bramble-node'),
        ].join('\n');
      }
      if (m[2] === 'router') {
        return [
          K(`${b.name} / its own router · ${router(i)}`),
          '',
          '  a device the node made through bramble-fabric: its app network hangs',
          '  off it, and its tunnels to the boxes at the other place end here',
          '',
          K('addresses'),
          `  LAN      ${cfg['app.bramble-fabric.ipv4']}   (gateway ${cfg['app.bramble-fabric.ipv4-gateway']})`,
          `  transit  ${cfg['app.bramble-node.net-transit']}`,
          `  app net  ${r.appnet ? `${r.appnet.subnet}   (its appnet-net line)` : 'not said yet'}`,
          '',
          K('its tunnels, as the node asked for them and heard of them'),
          ...(r.tunnels.size ? [...r.tunnels].map(([n, t]) => `  ${pad(n, 18)}id ${pad(t.id, 9)}${pad(t.state, 10)}${t.peers ? ` peers ${t.peers}` : ''}`) : ['  none']),
          '',
          K('the file it runs'),
          `  ${this.cmpLink(router(i), src)}${this.memOf(router(i), src) ? `   ${this.memOf(router(i), src)}` : ''}`,
        ].join('\n');
      }
      if (m[2] === 'rep' && m[3]) {
        const rep = r.replicas.get(m[3]);
        const dev = `${segment(i)}-${m[3]}`;
        return [
          K(`${b.name} / a noticeboard replica · ${dev}`),
          '',
          '  the app, as a device of its own on this box’s app network: started by',
          '  the node because the desired state asks for one here',
          '',
          K('address, as its replica-start line said'),
          `  ${rep?.address ?? '?'}   (${rep?.state ?? 'gone'})`,
          '',
          K('the file it runs'),
          `  ${this.cmpLink(dev, src)}${this.memOf(dev, src) ? `   ${this.memOf(dev, src)}` : ''}`,
          this.plugsOf('bramble-app-noticeboard'),
        ].join('\n');
      }
      if (m[2] === 'front') {
        return [
          K(`${b.name} / the way in · ${front(i)}`),
          '',
          `  answers ${lanName(w.app)} on this LAN (multicast DNS) and relays each visitor`,
          '  to this box’s layer 7 router: one per place, held by one box',
          '',
          K('as its front-take line said'),
          `  address ${r.front?.address ?? '?'}   mac ${r.front?.mac ?? '?'}   names ${r.front?.names ?? '?'}`,
          '',
          K('the file it runs'),
          `  ${this.cmpLink(front(i), src)}${this.memOf(front(i), src) ? `   ${this.memOf(front(i), src)}` : ''}`,
          this.plugsOf('bramble-front'),
        ].join('\n');
      }
    }
    if ((m = /^box(\d+)$/.exec(s))) {
      const i = Number(m[1]);
      const b = v.boxes[i];
      if (!b || b.power === 'absent') return K('click anything in the picture');
      const cfg = boxConfig(w, i, null);
      const r = room.boxes[i]!;
      const devices = [...room.devices].filter(([n, d]) => n === b.device || d.owner === i);
      const others = v.boxes.filter((o) => o !== b && o.power !== 'absent' && o.node);
      const reach = others.map((o) => {
        const l = r.links.get(o.node!);
        const p = r.paths.get(o.node!);
        const health = b.health.get(o.node!);
        const link = l ? (l.up ? `linked (${l.dir === 'out' ? 'it dialled' : 'it was dialled'}, ${l.remote})` : `link down (${l.reason})`) : 'no link said';
        const path = p && (o.site !== b.site || p.via !== 'none') ? ` · path ${p.via}${p.relay ? ` through ${v.boxes[this.nodeBox(src, p.relay)]?.name ?? short(p.relay)}` : ''}${p.tunnel ? `, tunnel ${p.tunnel}` : ''}` : o.site !== b.site ? ' · no path said' : '';
        return `  ${pad(o.name, 8)}${link}${path}${health ? ` · ${health}` : ''}`;
      });
      return [
        K(`${b.name} · ${src.reader.status(b)}${b.node ? ` · node ${short(b.node)}` : ''}`),
        '',
        K('addresses (its config, as the page gives it; its app net, as it said)'),
        `  LAN      ${pad(`${cfg.ipv4}  ${cfg.ipv6}`, 36)}mac ${cfg.mac}`,
        `  system   ${pad(systemAddress(i), 36)}links between nodes, tcp ${LINK_PORT}`,
        `  router   ${pad(cfg['app.bramble-fabric.ipv4']!, 36)}its tunnels end here, udp ${TUNNEL_PORT}`,
        `  app net  ${pad(r.appnet?.subnet ?? 'not said yet', 36)}its replicas live on it`,
        i === 0 ? `  outside  ${cfg['app.bramble-node.outer']}   through ${w.sites[b.site]!.place}’s home router’s forward` : '',
        '',
        K('the devices this box is (memory: the simulator’s count)'),
        ...devices.map(([n, d]) => `  ${pad(n, 14)}${pad(d.state === 'on' ? this.memOf(n, src) || 'on' : d.state, 11)}${this.cmpLink(n, src)}`),
        '',
        K('how it reaches the others (its link-up, link-down, path and health lines)'),
        ...(reach.length ? reach : ['  nobody yet']),
        '',
        K(`each cable is ${Number(LATENCY) / 1e6} ms one way`),
      ].join('\n');
    }
    return K('click anything in the picture');
  }

  /** What is plugged into what inside a composed file, from its composition as built. */
  private plugsOf(key: string): string {
    const f = this.files().find((x) => x.key === key);
    if (!f?.wac) return '';
    const text = this.fetched.get(f.wac);
    if (text === undefined) {
      void this.fetch(f.wac);
      return `\n${K(`what is plugged into what, inside ${f.file}`)}\n  …`;
    }
    const shim = this.machine?.wasmshim ? `${WASMSHIM}/tree/${this.machine.wasmshim}` : WASMSHIM;
    const link = (pkg: string) =>
      SOURCES[pkg]
        ? `<a class="cl" href="${REPO}/${SOURCES[pkg]}" target="_blank" rel="noopener">${esc(pkg)}</a>`
        : pkg.startsWith('wasmshim:')
          ? `<a class="cl" href="${shim}" target="_blank" rel="noopener">${esc(pkg)}</a>`
          : esc(pkg);
    return `\n${K(`what is plugged into what, inside ${f.file} (compositions/${f.file.replace(/^node-|\.wasm$/g, '')}.wac, as built)`)}\n${plugText(readWac(text), link)}`;
  }
  private async fetch(path: string): Promise<void> {
    if (this.fetched.has(path)) return;
    this.fetched.set(path, '');
    try {
      const r = await fetch(path);
      this.fetched.set(path, r.ok ? await r.text() : `(${r.status})`);
    } catch (e) {
      this.fetched.set(path, `(${e instanceof Error ? e.message : String(e)})`);
    }
    this.draw(true);
  }

  // ---- Node console ----

  private drawConsole(src: Source): void {
    const v = src.reader.view;
    const w = this.world;
    if (v.boxes[this.box]?.power === 'absent') this.box = 0;
    const b = v.boxes[this.box]!;
    setHTML(
      $('mrBoxes'),
      `<span>the node on</span>${v.boxes
        .filter((x) => x.power !== 'absent')
        .map((x) => `<button type="button" data-b="${x.index}" aria-pressed="${x.index === this.box}">${esc(x.name)}</button>`)
        .join('')}<span>· its own output and command line, not a shell<span class="why">: the node answers every line itself, and there is no operating system under it</span></span><span class="sp"></span><button type="button" id="mrQuiet" aria-pressed="${this.quiet}" title="The page asks every box map every 2 s, for the shelf: show those lines">the page’s map, every 2 s</button>`,
    );
    const log = $('mrLog');
    const atEnd = log.scrollTop + log.clientHeight >= log.scrollHeight - 24;
    const lines = src.room.said[this.box]!.filter((l) => this.quiet || !l.quiet).slice(-200);
    const html = lines.map((l) => this.consoleLine(l)).join('\n') + (b.power === 'off' ? '\n<span class="lost">           no power: nothing is running, nothing is listening</span>' : '');
    if (setHTML(log, html) && atEnd) log.scrollTop = log.scrollHeight;
    const up = b.power === 'on';
    $('mrPs').textContent = `${w.boxes[this.box]!.name}${up ? (b.booted ? '>' : ' (starting)>') : ' (off)'}`;
    ($('mrIn') as HTMLInputElement).disabled = !up;
  }
  private consoleLine(l: Shown): string {
    const tm = `<span class="tm">${secs(l.at).padStart(9)}</span>  `;
    if (l.rec === 'note') return `${tm}<span class="note">${esc(l.text)}</span>`;
    if (l.rec === 'in') return `${tm}<span class="ci">&gt; ${esc(l.text)}</span><span class="tm">   typed by ${l.by === 'you' ? 'you' : 'the page'}${l.held ? ', held until it says booted' : ''}</span>`;
    return `${tm}<span class="${l.rec === 'err' ? 'lost' : /^(reply|command-error)\b/.test(l.text) ? 'out' : ''}">${esc(l.text)}</span>`;
  }
  /** A line from the prompt: to the run as an action, or refused here with the reason. */
  type(text: string): void {
    const src = this.src;
    if (!src || !text.trim()) return;
    const t = typable(text);
    const b = src.reader.view.boxes[this.box]!;
    if ('refused' in t) {
      src.room.push(this.box, { at: src.reader.view.now, rec: 'note', text: `the page did not type “${text.trim().slice(0, 60)}”: ${t.refused}. These only read: ${READ_COMMANDS.join(', ')}; the owner’s, which the page plays: ${OWNER_COMMANDS.join(', ')}.` });
    } else if (b.power !== 'on') {
      src.room.push(this.box, { at: src.reader.view.now, rec: 'note', text: `${b.name} has no power: nothing reads its input` });
    } else src.act({ kind: 'type', box: this.box, line: t.line });
    this.draw(true);
  }

  // ---- Packets ----

  private drawPackets(src: Source): void {
    const v = src.reader.view;
    const room = src.room;
    setHTML(
      $('mrPkBoxes'),
      `<button type="button" data-b="" aria-pressed="${this.pkBox === null}">every cable</button>${v.boxes
        .filter((b) => b.power !== 'absent')
        .map((b) => `<button type="button" data-b="${b.index}" aria-pressed="${this.pkBox === b.index}">${esc(b.name)}</button>`)
        .join('')}`,
    );
    setHTML($('mrPkWhat'), `${this.pkBox === null ? 'the frames on the shelf’s cables' : `the frames on ${esc(v.boxes[this.pkBox]!.name)}’s cables<span class="why"> (its own, its router’s, its way in’s)</span>`}, newest first<span class="why">, read from the captures while this is on screen</span> · each kept to its first 160 bytes`);
    const rows = room.packets
      .slice()
      .reverse()
      .slice(0, 120)
      .map((f, k) => {
        const key = room.packets.length - 1 - k;
        const on = this.pk && this.pk.li === f.li && this.pk.n === f.n;
        return `<tr data-k="${key}" tabindex="0" class="${f.lost ? 'lost' : ''}${on ? ' sel' : ''}"><td class="num">${secs(f.at)}</td><td>${esc(this.cableName(f.cable))}</td><td>${esc(f.from)}</td><td>${esc(f.to)}</td><td>${esc(f.proto)}</td><td>${esc(f.info)}</td></tr>`;
      });
    setHTML($('mrPk'), `<table><thead><tr><th>time</th><th>cable</th><th>from</th><th>to</th><th>proto</th><th>what</th></tr></thead><tbody>${rows.join('') || '<tr><td colspan="6">reading the captures…</td></tr>'}</tbody></table>`);
    // The links to save: every link the network has, the shelf's names beside them.
    const opts = room.links.map((n, li) => [n, li] as const).filter(([n]) => !/^s\d+\./.test(linkEnds(n)[0]) && !/^s\d+$/.test(linkEnds(n)[1]));
    if (!this.saveLink || !room.links.includes(this.saveLink)) {
      const k = this.world.visitors.findIndex((x) => x.site === v.visitorAt);
      this.saveLink = room.links.find((n) => linkEnds(n).includes(this.world.visitors[k]?.device ?? '')) ?? room.links[0] ?? '';
    }
    setHTML($('mrLink'), opts.map(([n]) => `<option value="${esc(n)}"${n === this.saveLink ? ' selected' : ''}>${esc(n)}${this.linkLabel(n) ? `  (${esc(this.linkLabel(n))})` : ''}</option>`).join(''));
    ($('mrLink') as HTMLSelectElement).value = this.saveLink;
    const hex = $('mrHex');
    if (!this.pk) setHTML(hex, K('click a frame for its layers and bytes'));
    else if (this.pkBytes === 'asking') setHTML(hex, K('reading its bytes from the capture…'));
    else if (this.pkBytes === null) setHTML(hex, `${K(`frame ${this.pk.n} on ${this.pk.link}`)}\n\n  the capture no longer keeps it: each link keeps its newest 4,096 packets`);
    else {
      const f = this.pkBytes;
      const ls = layers(f.bytes, f.orig);
      setHTML(
        hex,
        [
          K(`frame ${f.n} on ${f.link} · ${(Number(BigInt(f.at) / 1000n) / 1e6).toFixed(6)} s`),
          K(`recorded by ${f.iface}${f.dir ? `, ${f.dir === 'out' ? 'sent' : 'received'}` : ''} · ${f.orig} bytes on the wire, the first ${f.bytes.length} kept`),
          '',
          ...ls.map(([k, t]) => (k ? `${K(pad(k, 10))} ${esc(t)}` : `  ${esc(t)}`)),
          '',
          esc(hexdump(f.bytes)),
        ].join('\n'),
      );
    }
    ($('mrPcap') as HTMLButtonElement).textContent = `Save ${this.saveLink || 'a capture'}.pcapng`;
  }
  private cableName(cable: string): string {
    const [kind = '', n = ''] = cable.split(':');
    const k = Number(n);
    const w = this.world;
    if (kind === 'box') return w.boxes[k]?.name ?? cable;
    if (kind === 'visitor') return `visitor@${w.sites[w.visitors[k]?.site ?? 0]!.label}`;
    if (kind === 'router') return `${w.sites[k]?.label ?? '?'} router`;
    if (kind === 'uplink') return `${w.sites[k]?.label ?? '?'} uplink`;
    return cable;
  }
  /** What the shelf calls a link's devices. */
  private linkLabel(name: string): string {
    const w = this.world;
    const who = (d: string): string => {
      const b = w.boxes.findIndex((x) => x.device === d);
      if (b >= 0) return w.boxes[b]!.name;
      const r = w.boxes.findIndex((_, i) => router(i) === d);
      if (r >= 0) return `${w.boxes[r]!.name}’s router`;
      const f = w.boxes.findIndex((_, i) => front(i) === d);
      if (f >= 0) return `${w.boxes[f]!.name}’s way in`;
      const s = w.sites.findIndex((x) => x.gw === d);
      if (s >= 0) return `${w.sites[s]!.place}’s home router`;
      const l = w.sites.findIndex((x) => x.lan === d);
      if (l >= 0) return `${w.sites[l]!.place}’s LAN`;
      const v = w.visitors.findIndex((x) => x.device === d);
      if (v >= 0) return `the visitor at ${w.sites[w.visitors[v]!.site]!.place}`;
      if (d === WAN) return 'the Internet';
      const a = w.boxes.findIndex((_, i) => d === segment(i) || d.startsWith(`${segment(i)}-`));
      if (a >= 0) return d === segment(a) ? `${w.boxes[a]!.name}’s app segment` : `${w.boxes[a]!.name}’s noticeboard`;
      const sy = w.boxes.findIndex((_, i) => d === systemSegment(i));
      if (sy >= 0) return `${w.boxes[sy]!.name}’s system segment`;
      return '';
    };
    const [a, b] = linkEnds(name);
    const x = who(a);
    const y = who(b);
    return x && y ? `${x} – ${y}` : '';
  }
  private async frame(key: number): Promise<void> {
    const src = this.src;
    const f = src?.room.packets[key];
    if (!src || !f) return;
    this.pk = f;
    this.pkBytes = 'asking';
    this.draw(true);
    const got = await src.frameBytes(f.li, f.n);
    if (this.pk === f) {
      this.pkBytes = got;
      this.draw(true);
    }
  }
  private async save(): Promise<void> {
    const src = this.src;
    const li = src?.room.links.indexOf(this.saveLink) ?? -1;
    if (!src || li < 0) return;
    const c = await src.capture(li);
    if (!c) return;
    const a = document.createElement('a');
    a.href = URL.createObjectURL(new Blob([c.bytes as BlobPart], { type: 'application/octet-stream' }));
    a.download = `${c.link}.pcapng`;
    document.body.append(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(a.href), 10_000);
  }

  // ---- Components ----

  private drawComponents(): void {
    const mc = this.machine;
    if (!mc) {
      setHTML($('mrCmp'), '<p>This build lists no files (assets.json has no machine room).</p>');
      return;
    }
    const all = [...this.files().map((f) => ({ file: f.file, bytes: f.bytes, sha256: f.sha256, what: WHAT[f.key] ?? '' })), { file: mc.simulator.file, bytes: mc.simulator.bytes, sha256: mc.simulator.sha256, what: 'wasmnet’s simulator with its disks: the network, the clocks, the disks and the power' }];
    setHTML(
      $('mrCmp'),
      `<table><thead><tr><th>file</th><th>bytes</th><th>sha-256</th><th>what it is</th></tr></thead><tbody>${all
        .map((c, k) => `<tr data-k="${k}" tabindex="0" class="${this.cmp === k ? 'sel' : ''}"><td>${esc(c.file)}</td><td class="num">${c.bytes.toLocaleString('en')}</td><td title="${c.sha256}" data-sha256="${c.sha256}">${c.sha256.slice(0, 16)}…</td><td>${esc(c.what)}</td></tr>`)
        .join('')}</tbody></table>`,
    );
    const f = this.files()[this.cmp];
    const rev = mc.wasmnet ? `${WASMNET}/tree/${mc.wasmnet}` : WASMNET;
    if (!f) {
      setHTML(
        $('mrWit'),
        [
          K(`${mc.simulator.file} · ${mc.simulator.bytes.toLocaleString('en')} bytes`),
          `sha-256  ${mc.simulator.sha256}`,
          `<a class="cl" href="${esc(mc.simulator.path)}" download="${esc(mc.simulator.file)}">download it</a> and check: sha256sum ${esc(mc.simulator.file)}`,
          `source   <a class="cl" href="${rev}" target="_blank" rel="noopener">wasmnet${mc.wasmnet ? ` at ${mc.wasmnet.slice(0, 12)}` : ''}</a> (wasmnet-disk-page)`,
          '',
          '  a core module, not a component: the page instantiates it once and',
          '  every device runs on it',
          '',
          K('what it exports, as this tab compiled it'),
          ...this.simExports.map((e) => `  ${esc(e)}`),
        ].join('\n'),
      );
      return;
    }
    const wit = this.fetched.get(f.wit);
    if (wit === undefined) void this.fetch(f.wit);
    const ours = f.wac !== null;
    setHTML(
      $('mrWit'),
      [
        K(`${f.file} · ${f.bytes.toLocaleString('en')} bytes`),
        `sha-256  ${f.sha256}`,
        `<a class="cl" href="${esc(f.path)}" download="${esc(f.file)}">download it</a> and check: sha256sum ${esc(f.file)}`,
        ours ? `source   <a class="cl" href="${REPO}/compositions/${esc(f.file.replace(/^node-|\.wasm$/g, ''))}.wac" target="_blank" rel="noopener">its composition</a>; the parts below link to theirs` : `source   <a class="cl" href="${rev}" target="_blank" rel="noopener">wasmnet${mc.wasmnet ? ` at ${mc.wasmnet.slice(0, 12)}` : ''}</a>`,
        `  ${esc(WHAT[f.key] ?? '')}`,
        '',
        K('how this tab runs it'),
        `  as ${f.cores.length} core modules, which the page’s build took out of it with the host`,
        '  kit’s transpiler, with the glue that joins them, patched for a tab by the kit:',
        ...(f.patches.length ? chunks(f.patches.map((p) => `${p.name} x${p.count}`), 3).map((c) => `    ${c.join(', ')}`) : ['    no patches']),
        '  the core modules, each named by the start of its own SHA-256:',
        ...chunks(f.cores.map((c) => c.replace(/^cores\/|\.wasm$/g, '').slice(0, 12)), 6).map((c) => `    ${c.join(' ')}`),
        this.plugsOf(f.key),
        '',
        K(`$ wasm-tools component wit ${f.file}`),
        wit ? esc(wit) : '…',
      ].join('\n'),
    );
  }

  /** For tests: what the drawer has on screen now. */
  state(): { open: boolean; tab: string; sel: string; box: number; pkBox: number | null; saveLink: string } {
    return { open: this.open, tab: this.tab, sel: this.sel, box: this.box, pkBox: this.pkBox, saveLink: this.saveLink };
  }
}

