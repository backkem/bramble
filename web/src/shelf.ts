// The shelf: the target's drawing (docs/target/playground.html), laid out from world.ts and
// drawn from the reader's view. The drawing code (devices, cables, cords, plugs, cards, the
// berries of the header and footer) is the target's; its model of the boxes is not here.

import type { Reader, View, Visit } from './reader.js';
import type { Drawing, World } from './world.js';

const NS = 'http://www.w3.org/2000/svg';
const SHELF = 270;
const $ = (id: string) => document.getElementById(id)!;
const noMotion = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;

type Attrs = Record<string, string | number>;
function el(tag: string, attrs: Attrs, parent?: Element): SVGElement {
  const e = document.createElementNS(NS, tag) as SVGElement;
  for (const k in attrs) e.setAttribute(k, String(attrs[k]));
  if (parent) parent.appendChild(e);
  return e;
}
function button(g: Element, fn: () => void): void {
  g.setAttribute('role', 'button');
  g.setAttribute('tabindex', '0');
  g.addEventListener('click', fn);
  g.addEventListener('keydown', (e) => {
    const k = (e as KeyboardEvent).key;
    if (k === 'Enter' || k === ' ') {
      e.preventDefault();
      fn();
    }
  });
}
function rng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** A device's drawing at the origin, standing on y = 0; answers its LED. */
export function device(g: Element, kind: Drawing | 'laptop' | 'phone' | 'tab'): SVGElement {
  el('ellipse', { class: 'shade', cx: 0, cy: 2, rx: ({ tower: 56, phone: 38 } as Record<string, number>)[kind] ?? 78, ry: 5 }, g);
  if (kind === 'phone') {
    el('rect', { class: 'foot', x: -30, y: -6, width: 60, height: 6, rx: 3 }, g);
    el('rect', { class: 'case', x: -24, y: -94, width: 48, height: 90, rx: 9 }, g);
    el('rect', { class: 'screen', x: -20, y: -86, width: 40, height: 68, rx: 4 }, g);
    el('rect', { class: 'port', x: -7, y: -91, width: 14, height: 2.6, rx: 1.3 }, g);
    return el('circle', { class: 'led', cx: 0, cy: -11, r: 3.2 }, g);
  }
  if (kind === 'tab') {
    el('rect', { class: 'case', x: -64, y: -94, width: 128, height: 88, rx: 8 }, g);
    el('rect', { class: 'screen', x: -58, y: -74, width: 116, height: 62, rx: 3 }, g);
    el('rect', { class: 'case2', x: -30, y: -90, width: 56, height: 14, rx: 4 }, g);
    el('circle', { class: 'port', cx: -53, cy: -83, r: 2.6 }, g);
    el('circle', { class: 'port', cx: -45, cy: -83, r: 2.6 }, g);
    el('rect', { class: 'case2', x: -50, y: -66, width: 60, height: 5, rx: 2.5 }, g);
    el('rect', { class: 'case2', x: -50, y: -55, width: 84, height: 4, rx: 2 }, g);
    el('rect', { class: 'case2', x: -50, y: -46, width: 70, height: 4, rx: 2 }, g);
    return el('circle', { class: 'led', cx: -37, cy: -83, r: 3 }, g);
  }
  if (kind === 'mini') {
    el('rect', { class: 'foot', x: -54, y: -5, width: 18, height: 5, rx: 2 }, g);
    el('rect', { class: 'foot', x: 36, y: -5, width: 18, height: 5, rx: 2 }, g);
    el('rect', { class: 'case', x: -70, y: -64, width: 140, height: 60, rx: 11 }, g);
    el('rect', { class: 'gloss', x: -63, y: -60, width: 126, height: 8, rx: 4 }, g);
    el('circle', { class: 'case2', cx: -46, cy: -31, r: 10 }, g);
    el('rect', { class: 'port', x: -18, y: -35, width: 18, height: 7, rx: 2 }, g);
    el('rect', { class: 'port', x: 6, y: -35, width: 18, height: 7, rx: 2 }, g);
    for (let k = 0; k < 5; k++) el('rect', { class: 'port', x: 36 + k * 6, y: -39, width: 2.4, height: 14, rx: 1.2 }, g);
    return el('circle', { class: 'led', cx: -46, cy: -31, r: 4 }, g);
  }
  if (kind === 'board') {
    el('rect', { class: 'foot', x: -50, y: -5, width: 14, height: 5, rx: 2 }, g);
    el('rect', { class: 'foot', x: 36, y: -5, width: 14, height: 5, rx: 2 }, g);
    el('rect', { class: 'case', x: -62, y: -56, width: 124, height: 52, rx: 7 }, g);
    for (let j = 0; j < 11; j++) el('circle', { class: 'port', cx: -50 + j * 7, cy: -47, r: 1.7 }, g);
    el('rect', { class: 'case2', x: -22, y: -37, width: 34, height: 25, rx: 3 }, g);
    el('rect', { class: 'port', x: -14, y: -30, width: 18, height: 11, rx: 1.5 }, g);
    el('rect', { class: 'port', x: 36, y: -40, width: 26, height: 14, rx: 2 }, g);
    el('rect', { class: 'port', x: 36, y: -22, width: 26, height: 9, rx: 2 }, g);
    return el('circle', { class: 'led', cx: -48, cy: -17, r: 4 }, g);
  }
  if (kind === 'tower') {
    el('rect', { class: 'foot', x: -40, y: -5, width: 16, height: 5, rx: 2 }, g);
    el('rect', { class: 'foot', x: 24, y: -5, width: 16, height: 5, rx: 2 }, g);
    el('rect', { class: 'case', x: -48, y: -116, width: 96, height: 112, rx: 9 }, g);
    el('rect', { class: 'gloss', x: -42, y: -112, width: 84, height: 7, rx: 3.5 }, g);
    for (let b = 0; b < 3; b++) {
      el('rect', { class: 'case2', x: -36, y: -100 + b * 22, width: 72, height: 15, rx: 3 }, g);
      el('rect', { class: 'port', x: 16, y: -95 + b * 22, width: 13, height: 4, rx: 2 }, g);
    }
    el('circle', { class: 'case2', cx: 28, cy: -19, r: 7 }, g);
    return el('circle', { class: 'led', cx: -30, cy: -19, r: 4 }, g);
  }
  if (kind === 'plain') {
    // A box with no particular shape: what any added device is drawn as until its kind is known.
    el('rect', { class: 'foot', x: -46, y: -5, width: 14, height: 5, rx: 2 }, g);
    el('rect', { class: 'foot', x: 32, y: -5, width: 14, height: 5, rx: 2 }, g);
    el('rect', { class: 'case', x: -58, y: -70, width: 116, height: 66, rx: 8 }, g);
    el('rect', { class: 'gloss', x: -52, y: -66, width: 104, height: 6, rx: 3 }, g);
    el('rect', { class: 'port', x: 20, y: -34, width: 18, height: 7, rx: 2 }, g);
    return el('circle', { class: 'led', cx: -38, cy: -30, r: 4 }, g);
  }
  el('rect', { class: 'case', x: -58, y: -94, width: 116, height: 82, rx: 7 }, g);
  el('rect', { class: 'screen', x: -51, y: -87, width: 102, height: 64, rx: 3 }, g);
  el('rect', { class: 'case', x: -74, y: -15, width: 148, height: 11, rx: 5 }, g);
  el('rect', { class: 'case2', x: -18, y: -12, width: 36, height: 3, rx: 1.5 }, g);
  return el('circle', { class: 'led', cx: -62, cy: -9.5, r: 3 }, g);
}
const TOP: Record<Drawing, number> = { mini: -64, board: -56, tower: -116, plain: -70 };

// ---- branding: the berry, in the header and the footer only ----

function berry(parent: Element, scale: number, cls: string): SVGElement {
  const b = el('g', { class: `berry ${cls}` }, parent);
  const inner = el('g', { transform: `scale(${scale})` }, b);
  const pts: [number, number][] = [];
  [3, 4, 3, 2, 1].forEach((n, r) => {
    for (let j = 0; j < n; j++) pts.push([(j - (n - 1) / 2) * 13.3, 9.5 + r * 11.5]);
  });
  for (const p of pts) el('circle', { class: 'sh', cx: p[0], cy: p[1] + 1.2, r: 8.6 }, inner);
  // The gradient is an attribute, so its `url(#…)` is looked up in the page (see style.css).
  const fill = `url(#${cls === 'turn' ? 'gTurn' : cls === 'green' ? 'gGreen' : 'gRipe'})`;
  for (const p of pts) el('circle', { class: 'dr', fill, cx: p[0], cy: p[1], r: 8.4 }, inner);
  for (const p of pts) el('circle', { class: 'hi', cx: p[0] - 2.6, cy: p[1] - 2.9, r: 2.1 }, inner);
  for (const a of [168, 212, 270, 328, 12]) el('path', { class: 'sepal', d: 'M0,0Q5,-3.4 11,0Q5,3.4 0,0Z', transform: `translate(0,3.5) rotate(${a})` }, inner);
  return b;
}

function footer(): void {
  const s = $('fsvg') as unknown as SVGSVGElement;
  const W = Math.max(320, Math.round(s.getBoundingClientRect().width || window.innerWidth));
  const H = 110;
  const R = rng(23);
  s.textContent = '';
  s.setAttribute('viewBox', `0 0 ${W} ${H}`);
  let x = -30;
  let d = 'M-30,44';
  while (x < W + 40) {
    const st = 130 + R() * 210;
    const ny = 20 + R() * 38;
    x += st;
    d += ` S${(x - st * (0.35 + R() * 0.2)).toFixed(0)},${ny.toFixed(0)} ${x.toFixed(0)},${ny.toFixed(0)}`;
  }
  const cane = el('path', { class: 'fcane', d }, s) as SVGPathElement;
  const L = cane.getTotalLength();
  for (let dd = 30 + R() * 60; dd < L - 20; dd += 70 + R() * 170) {
    const p = cane.getPointAtLength(dd);
    const q = cane.getPointAtLength(dd + 2);
    const a = (Math.atan2(q.y - p.y, q.x - p.x) * 180) / Math.PI;
    const n = 0.5 + R() * 0.35;
    el('path', { class: 'fthorn', d: 'M-4.2,-1Q-3.6,4.6 -6.4,9.6Q1,6.4 4.6,-1Z', transform: `translate(${p.x.toFixed(1)},${p.y.toFixed(1)}) rotate(${a.toFixed(1)}) scale(${n.toFixed(2)},${(R() < 0.5 ? n : -n).toFixed(2)})` }, s);
  }
  for (let dd = 60 + R() * 120; dd < L - 20; dd += 120 + R() * 330) {
    const p = cane.getPointAtLength(dd);
    const g = el('g', { class: 'fleaf', transform: `translate(${p.x.toFixed(1)},${p.y.toFixed(1)}) rotate(${(-45 - R() * 95).toFixed(0)}) scale(${(0.42 + R() * 0.34).toFixed(2)})` }, s);
    el('path', { class: 'a', d: 'M0,0L5.1,-9.6L6.5,-8.3L11.6,-13L13,-10.4L18.1,-13.1L19.5,-10L24.6,-10.9L26,-7.9L31.1,-7.1L32.5,-4.6L37.6,-2L39,0Z' }, g);
    el('path', { class: 'b', d: 'M0,0L5.1,9.6L6.5,8.3L11.6,13L13,10.4L18.1,13.1L19.5,10L24.6,10.9L26,7.9L31.1,7.1L32.5,4.6L37.6,2L39,0Z' }, g);
  }
  for (let dd = 140 + R() * 260; dd < L - 30; dd += 240 + R() * 520) {
    const p = cane.getPointAtLength(dd);
    const n = R();
    const g = el('g', { transform: `translate(${p.x.toFixed(1)},${(p.y + 2).toFixed(1)}) rotate(${(R() * 16 - 8).toFixed(0)})` }, s);
    berry(g, 0.4 + R() * 0.2, n < 0.72 ? '' : n < 0.88 ? 'turn' : 'green');
    if (R() < 0.35) {
      const q = cane.getPointAtLength(dd + 15 + R() * 8);
      const g2 = el('g', { transform: `translate(${q.x.toFixed(1)},${(q.y + 2).toFixed(1)}) rotate(${(R() * 20 - 10).toFixed(0)})` }, s);
      berry(g2, 0.3 + R() * 0.12, R() < 0.6 ? 'green' : '');
    }
  }
}

function idea(): void {
  const s = $('idea');
  const P: [Parameters<typeof device>[1], string, number, number][] = [
    ['mini', 'home server', 130, 140],
    ['laptop', 'laptop', 430, 140],
    ['phone', 'phone', 130, 266],
    ['tab', 'browser tab', 430, 266],
  ];
  el('rect', { class: 'meshring', x: 12, y: 16, width: 536, height: 288, rx: 28 }, s);
  for (const [x, label] of [[130, 'at home'], [430, 'somewhere else']] as const) {
    el('rect', { class: 'placebox', x: x - 82, y: 46, width: 164, height: 246, rx: 18 }, s);
    el('text', { x, y: 66, 'text-anchor': 'middle' }, s).textContent = label;
  }
  for (let i = 0; i < 4; i++) for (let j = i + 1; j < 4; j++) el('path', { class: 'fab', d: `M${P[i]![2]},${P[i]![3] - 24}L${P[j]![2]},${P[j]![3] - 24}` }, s);
  el('text', { class: 'big ko', x: 280, y: 23, 'text-anchor': 'middle' }, s).textContent = 'one mesh';
  el('text', { class: 'ko', x: 280, y: 120, 'text-anchor': 'middle' }, s).textContent = 'wasmnet, the fabric';
  el('rect', { class: 'pill', x: 186, y: 160, width: 188, height: 30, rx: 15 }, s);
  el('text', { x: 280, y: 179, 'text-anchor': 'middle' }, s).textContent = 'your apps and your data';
  for (const d of P) {
    const g = el('g', { transform: `translate(${d[2]},${d[3]}) scale(0.6)` }, s);
    device(g, d[0]).setAttribute('class', 'led on');
    el('text', { class: 'ko', x: d[2], y: d[3] + 20, 'text-anchor': 'middle' }, s).textContent = d[1];
  }
}

/** The header's mark, the footer's canes and the bigger idea's picture: branding, not the run. */
export function drawBranding(): void {
  berry($('mark'), 1, '');
  footer();
  let t: ReturnType<typeof setTimeout> | undefined;
  window.addEventListener('resize', () => {
    clearTimeout(t);
    t = setTimeout(footer, 150);
  });
  idea();
}

// ---- the shelf ----

interface Slot {
  cx: number;
  top: number;
  /** The box's port on its place's switch. */
  px: number;
  /** Its socket on the power strip. */
  sx: number;
}
interface Ui {
  dev: SVGElement;
  led: SVGElement;
  pled: SVGElement;
  net: { g: SVGElement; main: SVGPathElement };
  cord: SVGElement;
  plug: SVGElement;
  sock: SVGElement;
  card: SVGElement;
  nm: SVGElement;
  id: SVGElement;
  stt: SVGElement;
  sdot: SVGElement;
  halo: SVGElement;
  chips: SVGElement[];
  /** An added box's empty place, with its Add button; and its card's Invite button. */
  place: SVGElement | null;
  invite: SVGElement | null;
  /** When each chip last gained its copy (ms of wall time), for the pop. */
  pop: number[];
  had: boolean[];
  /** The notes count its chip shows (-1 before the first). */
  count: number;
}
interface Place {
  sw: SVGElement;
  /** The middle of the place's switch, and its edge toward the Internet. */
  mid: number;
  edge: number;
  wan: { g: SVGElement; main: SVGPathElement } | null;
}

/** What the person can do on the shelf. */
export interface ShelfActions {
  plug: (box: number) => void;
  cable: (box: number) => void;
  uplink: (site: number) => void;
  add: (box: number) => void;
  invite: (box: number) => void;
}

const netPath = (s: Slot, inn: boolean) => {
  const x = inn ? s.px : s.px - 18;
  const y = inn ? 72 : 106;
  const ty = SHELF + s.top;
  return `M${x},${y} C${x},${y + 52} ${s.cx},${ty - 58} ${s.cx},${ty}`;
};
const cordPath = (s: Slot, inn: boolean) => {
  const gx = s.cx - 104;
  const ex = inn ? s.sx : s.sx - 18.1;
  const ey = inn ? 448 : 409;
  return `M${s.cx - 50},${SHELF - 4} C${s.cx - 50},296 ${gx},280 ${gx},322 L${gx},398 C${gx},452 ${ex},${ey - (inn ? 46 : 20)} ${ex},${ey}`;
};
const SW = 210;

/**
 * Takes away everything a `Shelf` drew, so that another can be drawn for a world that changed:
 * a tab that logs in becomes one place (decision 0062) after its shelf was drawn for two.
 */
export function clearShelf(): void {
  for (const id of ['shelves', 'switches', 'wans', 'ports', 'nets', 'cords', 'devs', 'cards', 'sockets', 'plugs']) $(id).replaceChildren();
}

export class Shelf {
  private slots: Slot[] = [];
  private ui: Ui[] = [];
  private places: Place[] = [];
  private vcable: SVGPathElement;
  private hinted = false;
  private visitorAt = -1;
  /** The cables lit by "watch it on the shelf", until cleared. */
  private lit: string[] = [];

  constructor(
    private readonly world: World,
    on: ShelfActions,
  ) {
    const W = 900;
    const sites = world.sites.length;
    const band = W / sites;
    const pill = sites > 1 ? { x: W / 2 - 36, w: 72 } : null;
    for (let s = 0; s < sites; s++) {
      const here = world.boxes.map((b, i) => [b, i] as const).filter(([b]) => b.site === s);
      const x0 = s * band;
      // Each place's switch sits toward the Internet between them, as in the target.
      const mid = x0 + band / 2 + (sites > 1 ? (s === 0 ? 10 : -10) : 0);
      el('rect', { class: 'shelf', x: x0 + 20, y: SHELF, width: band - 30, height: 7, rx: 3 }, $('shelves'));
      const sw = el('rect', { class: 'sw', x: mid - SW / 2, y: 34, width: SW, height: 40, rx: 9 }, $('switches'));
      el('text', { class: 'swl', x: mid - SW / 2 + 12, y: 50 }, $('switches')).textContent = world.sites[s]!.place;
      const edge = s === 0 ? mid + SW / 2 : mid - SW / 2;
      this.places.push({ sw, mid, edge, wan: null });
      here.forEach(([b, i], k) => {
        const m = here.length;
        this.slots[i] = {
          cx: x0 + ((k + 0.5) * band) / m,
          top: TOP[b.drawing],
          px: mid + (k - (m - 1) / 2) * 75,
          sx: W / 2 + (i - (world.boxes.length - 1) / 2) * 90,
        };
      });
    }
    // The Internet between the places, and each place's cable to it, which the person can cut.
    if (pill) {
      el('rect', { class: 'sw', x: pill.x, y: 40, width: pill.w, height: 32, rx: 16 }, $('switches'));
      el('text', { class: 'swl', x: W / 2, y: 60, 'text-anchor': 'middle' }, $('switches')).textContent = 'internet';
      el('text', { class: 'swl', x: W / 2, y: 90, 'text-anchor': 'middle' }, $('switches')).textContent = 'click a link to cut a place off';
      this.places.forEach((p, s) => {
        const from = s === 0 ? pill.x : pill.x + pill.w;
        const d = `M${from},56H${p.edge}`;
        const g = el('g', { class: 'net wan' }, $('wans'));
        el('path', { class: 'back', d }, g);
        const main = el('path', { class: 'main', d }, g) as SVGPathElement;
        const c = (from + p.edge) / 2;
        el('path', { class: 'cut', d: `M${c - 7},49l14,14m0,-14l-14,14` }, g);
        el('path', { class: 'hit', d }, g);
        g.dataset.site = String(s);
        button(g, () => on.uplink(s));
        p.wan = { g, main };
      });
    }
    this.vcable = $('vcable') as unknown as SVGPathElement;
    // The power strip, under the sockets.
    const sxs = this.slots.map((s) => s.sx);
    const left = Math.min(...sxs) - 70;
    const right = Math.max(...sxs) + 70;
    $('strip').setAttribute('x', String(left));
    $('strip').setAttribute('width', String(right - left));
    $('rocker').setAttribute('x', String(left + 14));
    $('handt').setAttribute('x', String(right + 22));
    $('handa').setAttribute('d', `M${right + 16},497 C${right + 10},497 ${right + 6},495 ${right + 2},491 M${right + 2},491 l8,0 M${right + 2},491 l3,7`);

    world.boxes.forEach((b, i) => {
      const s = this.slots[i]!;
      el('rect', { class: 'port', x: s.px - 9, y: 58, width: 18, height: 12, rx: 2 }, $('ports'));
      const pled = el('circle', { class: 'led', cx: s.px, cy: 46, r: 3 }, $('ports'));
      const n = el('g', { class: 'net' }, $('nets'));
      const d = netPath(s, true);
      el('path', { class: 'back', d }, n);
      const main = el('path', { class: 'main', d }, n) as SVGPathElement;
      el('path', { class: 'hit', d }, n);
      el('rect', { class: 'conn', width: 10, height: 13, rx: 2, x: s.px - 5, y: 60 }, n);
      n.dataset.box = String(i);
      button(n, () => on.cable(i));
      const cord = el('path', { class: 'cord', d: cordPath(s, true) }, $('cords'));
      const dev = el('g', { class: 'dev', transform: `translate(${s.cx},${SHELF})` }, $('devs'));
      const hw = ({ mini: 79, board: 71, tower: 57, plain: 67 } as const)[b.drawing];
      const halo = el('rect', { class: 'halo', x: -hw, y: s.top - 9, width: hw * 2, height: 12 - s.top, rx: 15 }, dev);
      const led = device(dev, b.drawing);
      const c = el('g', { class: 'card', transform: `translate(${s.cx - 90},288)` }, $('cards'));
      el('rect', { class: 'cardbg', width: 180, height: 104, rx: 9 }, c);
      const nm = el('text', { class: 'nm', x: 12, y: 23 }, c);
      nm.textContent = b.name;
      const id = el('tspan', { class: 'arch' }, nm);
      const stt = el('text', { class: 'stt', x: 12, y: 41 }, c);
      const sdot = el('circle', { class: 'sdot', cx: 17, cy: 36.5, r: 4.2 }, c);
      // Two chips: the notes it holds a copy of (from its `stored`, `replicated` and `dropped`
      // lines), and whether it holds its place's way in (`front-holder`).
      const chips = ['notes', 'way in'].map((label, k) => {
        const g = el('g', { class: 'chip none', transform: `translate(${8 + k * 84},51)` }, c);
        el('rect', { width: 80, height: 20, rx: 5 }, g);
        el('text', { x: 40, y: 14, 'text-anchor': 'middle' }, g).textContent = label;
        g.dataset.kind = k === 0 ? 'notes' : 'way';
        return g;
      });
      el('rect', { class: 'socket', x: s.sx - 15, y: 480, width: 30, height: 15, rx: 4 }, $('sockets'));
      const sock = el('text', { class: 'sock', x: s.sx, y: 536, 'text-anchor': 'middle' }, $('sockets'));
      sock.textContent = b.name;
      const plug = el('g', { class: 'plug', transform: `translate(${s.sx},470)` }, $('plugs'));
      const mv = el('g', { class: 'mv' }, plug);
      el('rect', { class: 'prong', x: -8, y: 6, width: 4, height: 11 }, mv);
      el('rect', { class: 'prong', x: 4, y: 6, width: 4, height: 11 }, mv);
      el('rect', { class: 'body', x: -13, y: -22, width: 26, height: 30, rx: 6 }, mv);
      el('rect', { class: 'hit', x: -44, y: -70, width: 88, height: 150 }, plug);
      plug.dataset.box = String(i);
      button(plug, () => on.plug(i));
      // A box the person adds: an empty place with an Add button until then, and an Invite
      // button on its card until it is asked for.
      let place: SVGElement | null = null;
      let invite: SVGElement | null = null;
      if (b.added) {
        place = el('g', { class: 'ph', transform: `translate(${s.cx},${SHELF})` }, $('nets'));
        el('rect', { class: 'frame', x: -78, y: -106, width: 156, height: 100, rx: 11 }, place);
        el('text', { class: 'why', x: 0, y: -85, 'text-anchor': 'middle' }, place).textContent = `room for a box at ${world.sites[b.site]!.place}`;
        const add = el('g', { class: 'invite add' }, place);
        el('rect', { x: -68, y: -58, width: 136, height: 26, rx: 7 }, add);
        el('text', { x: 0, y: -40.5, 'text-anchor': 'middle' }, add).textContent = '+ add a box';
        add.dataset.box = String(i);
        button(add, () => on.add(i));
        invite = el('g', { class: 'invite inv' }, c);
        el('rect', { x: 8, y: 54, width: 164, height: 26, rx: 7 }, invite);
        el('text', { x: 90, y: 71.5, 'text-anchor': 'middle' }, invite).textContent = `invite ${b.name} to the mesh`;
        invite.dataset.box = String(i);
        button(invite, () => on.invite(i));
      }
      this.ui[i] = { dev, led, pled, net: { g: n, main }, cord, plug, sock, card: c, nm, id, stt, sdot, halo, chips, place, invite, pop: chips.map(() => 0), had: chips.map(() => false), count: -1 };
    });
  }

  /** Draws the view: power, cables, uplinks, LEDs, the visitor's place, each card's status line, its notes and the way in. */
  render(view: View, reader: Reader): void {
    const now = performance.now();
    if (this.visitorAt !== view.visitorAt) {
      this.visitorAt = view.visitorAt;
      const vx = this.places[view.visitorAt]!.mid;
      this.vcable.setAttribute('d', `M${vx},-8V34`);
      $('visg').setAttribute('transform', `translate(${vx},0)`);
      $('vlab').textContent = `visitor, at ${this.world.sites[view.visitorAt]!.place}`;
    }
    this.places.forEach((p, s) => {
      const up = view.uplinks[s] !== false;
      p.wan?.g.setAttribute('class', `net wan${up ? '' : ' out'}${this.lit.includes(`uplink:${s}`) ? ' trace' : ''}`);
      p.wan?.g.setAttribute('aria-label', `${up ? 'Cut' : 'Reconnect'} ${this.world.sites[s]!.place} ${up ? 'off from' : 'to'} the internet`);
      p.sw.setAttribute('class', `sw${this.lit.includes(`router:${s}`) ? ' trace' : ''}`);
    });
    this.vcable.setAttribute('class', `vcable${this.lit.some((c) => c.startsWith('visitor:')) ? ' trace' : ''}`);
    let hint = false;
    view.boxes.forEach((b, i) => {
      const u = this.ui[i]!;
      const s = this.slots[i]!;
      const absent = b.power === 'absent';
      const off = b.power !== 'on';
      const warn = !off && (!b.booted || !b.member);
      const hide = (e: SVGElement, h: boolean) => ((e as SVGElement & { style: CSSStyleDeclaration }).style.display = h ? 'none' : '');
      hide(u.dev, absent);
      hide(u.net.g, absent);
      hide(u.cord, absent);
      hide(u.plug, absent);
      hide(u.card, absent);
      if (u.place) hide(u.place, !absent);
      if (u.invite) hide(u.invite, absent || !b.booted || b.member || reader.status(b) === 'joining');
      u.sock.textContent = absent ? 'empty' : b.name;
      u.dev.setAttribute('class', `dev${off ? ' off' : ''}`);
      u.led.setAttribute('class', `led ${off ? 'off' : warn ? 'warn' : 'on'}`);
      u.pled.setAttribute('class', `led ${off || !b.booted || !b.cable ? 'off' : 'on'}`);
      const dead = off || !b.cable;
      u.net.g.setAttribute('class', `net${dead ? ' dead' : ''}${!b.cable ? ' out' : ''}${this.lit.includes(`box:${i}`) ? ' trace' : ''}`);
      u.net.g.setAttribute('aria-label', `${b.cable ? 'Pull' : 'Plug back in'} ${b.name}’s network cable`);
      u.net.main.setAttribute('d', netPath(s, b.cable));
      u.cord.setAttribute('d', cordPath(s, !off));
      // The plug to pull: a box that serves the visitor's place, by holding its way in or running the noticeboard.
      const serving = !off && (view.way[view.visitorAt] === i || (b.replica === 'ready' && view.way[view.visitorAt] === null));
      const hintHere = view.step === 2 && serving && !this.hinted;
      hint ||= hintHere;
      u.plug.setAttribute('class', `plug${off ? ' out' : ''}${hintHere ? ' hint' : ''}`);
      u.plug.setAttribute('aria-label', `${off ? 'Plug in' : 'Pull the plug on'} ${b.name}`);
      u.card.setAttribute('class', `card${off ? ' off' : ''}`);
      u.id.textContent = b.node ? ` · ${b.node.slice(0, 6)}` : '';
      const sl = reader.status(b);
      const srv = sl === 'serving visitors';
      u.stt.textContent = sl;
      u.stt.setAttribute('x', srv ? '27' : '12');
      u.stt.setAttribute('class', `stt${srv ? ' srv' : ''}${off || !b.cable ? ' bad' : ''}`);
      (u.sdot as SVGElement & { style: CSSStyleDeclaration }).style.display = srv ? '' : 'none';
      const showChips = !u.invite || b.member;
      const notes = reader.notesOn(b);
      const way = view.way[b.site] === i && !off;
      [notes > 0, way].forEach((has, k) => {
        if (has && !u.had[k]) u.pop[k] = now + 900;
        if (k === 0 && notes !== u.count) {
          if (notes > u.count && u.count >= 0) u.pop[0] = now + 900;
          u.count = notes;
          u.chips[0]!.querySelector('text')!.textContent = notes === 0 ? 'no notes' : notes === 1 ? '1 note' : `${notes} notes`;
        }
        u.had[k] = has;
        const g = u.chips[k]!;
        g.setAttribute('class', `chip ${has ? (k === 0 ? 'cur' : 'held') : k === 0 ? 'zero' : 'none'}${u.pop[k]! > now ? ' pop' : ''}`);
        g.dataset.state = has ? 'held' : 'none';
        hide(g, !showChips || (k === 1 && !has));
      });
      u.chips[0]!.dataset.count = String(notes);
      u.card.dataset.status = sl;
    });
    $('note').setAttribute('class', view.step > 2 || view.boxes.some((b) => b.power === 'off') ? 'done' : '');
    if (view.step > 2) this.hinted = true;
    void hint;
  }

  /** The cables lit (the trip's), or none; drawn at the next render. */
  light(cables: string[]): void {
    this.lit = [...cables];
    $('g').dataset.lit = this.lit.join(' ');
  }

  /** The path a pulse takes along one of the shelf's cables, and whether it runs toward the switch. */
  private cablePath(cable: string): SVGPathElement | null {
    const [kind, n] = cable.split(':');
    const k = Number(n);
    if (kind === 'box') return this.ui[k]?.net.main ?? null;
    if (kind === 'uplink') return this.places[k]?.wan?.main ?? null;
    if (kind === 'visitor') return this.world.visitors[k]?.site === this.visitorAt ? this.vcable : null;
    return null;
  }

  /** A trip's cables in order, as pulses: out along each cable it crossed, the unanswered ones in red. */
  watch(cables: string[], lost: string[]): void {
    if (noMotion || document.hidden) return;
    const seq: (() => Promise<void>)[] = [];
    for (const c of cables) {
      const p = this.cablePath(c);
      if (!p) continue;
      seq.push(() => this.fly(p, false, 260, lost.includes(c) ? 'req lost' : 'req'));
    }
    void seq.reduce((p, s) => p.then(s), Promise.resolve());
  }

  /**
   * A visit along the cables it crossed: in through the box holding the place's way in, across
   * the Internet where the replica is at another place, after any that did not answer. A visit
   * that found no way in goes no further than the visitor's cable.
   */
  request(v: Visit): void {
    if (noMotion || document.hidden) return;
    const seq: (() => Promise<void>)[] = [];
    if (v.entry === null) {
      seq.push(() => this.fly(this.vcable, false, 90, 'req lost'));
      void seq.reduce((p, s) => p.then(s), Promise.resolve());
      return;
    }
    const cab = (i: number) => this.ui[i]!.net.main;
    const go = (p: SVGPathElement, rev: boolean, ms: number, cls: string) => seq.push(() => this.fly(p, rev, ms, cls));
    const site = (i: number) => this.world.boxes[i]!.site;
    const across = (from: number, to: number, cls: string, back: boolean) => {
      const a = this.places[from]?.wan?.main;
      const b = this.places[to]?.wan?.main;
      if (!a || !b) return;
      go(a, back, 120, cls);
      go(b, !back, 120, cls);
    };
    const entry = v.entry;
    go(this.vcable, false, 90, 'req');
    go(cab(entry), false, 120, 'req');
    const to = (d: number, cls: string, out: boolean) => {
      if (d === entry) return;
      go(cab(entry), true, 100, 'req');
      if (site(d) !== site(entry)) across(site(entry), site(d), cls, false);
      if (out) go(cab(d), false, 120, cls);
    };
    for (const d of new Set(v.retried)) to(d, 'req lost', true);
    const ok = v.status >= 200 && v.status < 300 && v.by !== null;
    if (ok && v.by !== entry) {
      to(v.by!, 'req', true);
      seq.push(async () => this.halo(v.by!));
      go(cab(v.by!), true, 110, 'req');
      if (site(v.by!) !== site(entry)) across(site(v.by!), site(entry), 'req', false);
      go(cab(entry), false, 120, 'req');
    } else if (ok) seq.push(async () => this.halo(entry));
    if (ok) {
      go(cab(entry), true, 110, 'req');
      go(this.vcable, true, 90, 'req');
    }
    void seq.reduce((p, s) => p.then(s), Promise.resolve());
  }

  private halo(i: number): void {
    const h = this.ui[i]!.halo;
    h.setAttribute('class', 'halo');
    h.getBoundingClientRect();
    h.setAttribute('class', 'halo on');
  }

  private fly(path: SVGPathElement, rev: boolean, ms: number, cls: string): Promise<void> {
    return new Promise((res) => {
      const L = path.getTotalLength();
      if (!L) return res();
      const p0 = path.getPointAtLength(rev ? L : 0);
      const c = el('circle', { r: 4.4, class: `pulse ${cls}`, cx: p0.x, cy: p0.y }, $('pulses'));
      const t0 = performance.now();
      const f = (t: number) => {
        const u = Math.max(0, Math.min(1, (t - t0) / ms));
        const p = path.getPointAtLength((rev ? 1 - u : u) * L);
        c.setAttribute('cx', String(p.x));
        c.setAttribute('cy', String(p.y));
        if (u < 1) requestAnimationFrame(f);
        else {
          c.remove();
          res();
        }
      };
      requestAnimationFrame(f);
    });
  }
}
