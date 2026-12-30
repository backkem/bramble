// Reads the run: folds the lines the run reports (the boxes' and visitors' stdout, the
// simulator's journal events), the actions it carried out and the frames it read into what the
// page shows. Every field of the view, and every line of the story, comes from a line of the run
// or an action the run carried out; each story line names the one it was written from (`cause`).
// Nothing here decides what a box does, and nothing models it: a box is off because the
// simulator journalled `device-stopped`, suspected because a box printed `health ...
// state=suspect`, holds a note because it printed `stored` or `replicated` for that note's hash
// and has not printed `dropped` since, holds its place's way in because a box there printed
// `front-holder` naming it, cannot reach another place because it printed `path ... via=none`.
// The board is what the noticeboard served the visitor (the JSON in the visitor's `body=`), and
// nothing else: a note is "not yet copied" because the app said `copied: false`.
//
// Everything the reader keeps grows with the run only up to a bound (the owner's decision 9:
// history is pruned, not paused): the visits, the story, the frames and the trips are tails of
// fixed length, and what it keeps per box or per note is bounded by the world and the board.

import type { Applied, Frame, Line, Trip } from './protocol.js';
import { readName } from './name.js';
import { WALL_EPOCH_MS, lanName, serviceIp, type World } from './world.js';

/** How one box sees itself, from its own lines and the simulator's events about it. */
export interface BoxView {
  index: number;
  device: string;
  name: string;
  site: number;
  /** `absent` until the person adds it (a box of the world's `added`); `off` after `device-stopped`, until `device-started`. */
  power: 'on' | 'off' | 'absent';
  /** Its network cable is in (the person's `cable` action). */
  cable: boolean;
  /** Printed `booted` since it last started. */
  booted: boolean;
  /** Why its last start was refused (`could not start: …`), until it starts. */
  refused: string | null;
  /** Times it booted. */
  boots: number;
  node: string | null;
  member: boolean;
  /** The members it lists, by node id (`member-added`). */
  members: Set<string>;
  /** `booted`'s `objects`: what its object disk held when it last booted. */
  objectsAtBoot: number | null;
  /** Its replica of the app: `starting` after `replica-start`, `ready` after `replica-ready`. */
  replica: 'none' | 'starting' | 'ready';
  /** It started its replica while it stood in for another box (`app-stand-in`). */
  standIn: boolean;
  /** The notes' object hashes it holds: `stored`, `replicated`, less `dropped`. */
  holds: Set<string>;
  /**
   * Every object's hash it holds, a note or not, whichever box wrote it: `stored`, `replicated`,
   * less `dropped`. What a linked tab tells the others it holds (decision 0062: whether it may close);
   * `holds` knows only the notes this tab saw stored.
   */
  objects: Set<string>;
  /** Its view of each other member's health, by node id: its last `health` line. */
  health: Map<string, string>;
  /** Its path to each member at another place, by node id: its last `path` line's `via`. */
  paths: Map<string, string>;
  /** Its last `digest` (membership) and `map` (shared map) digests. */
  gossipDigest: string | null;
  mapDigest: string | null;
}

/** A note as the noticeboard served it. */
export interface Note {
  id: string;
  text: string;
  /** The site label of the box that took it, or null. */
  site: string | null;
  /** When the box took it, ms of the run's time (`at` less the boxes' wall clock at the start). */
  at: number;
  /** The app's word: the store has said `safe` for it. */
  copied: boolean;
}

/** The board as the noticeboard served it to the visitor at a place, last time it was asked. */
export interface Board {
  /** When the answer came, and when the request for it was begun, ms of the run. */
  at: number;
  begun: number;
  notes: Note[];
  /** Notes the index names that no box this one reaches can give (`unavailable`), that came late (`unread`); the bucket holds more than one listing's worth (`more`). */
  unavailable: number;
  unread: number;
  more: boolean;
  /** The box whose replica answered (`instance`, `a<i>-…`). */
  by: number | null;
}

/** A visitor's request, as its device and the box asked reported it. */
export interface Visit {
  id: string;
  at: number;
  /** `board`: a look at the board (`GET /notes`); `note`: a note sent (`PUT /notes/<id>`). */
  kind: 'board' | 'note';
  /** The place the visitor stood at. */
  site: number;
  /** The box holding the place's way in when the answer came (`front-holder`), or null. */
  entry: number | null;
  status: number;
  /** `failed=` of the visitor's device (`timeout`, `connect-…`, `resolve-…`), when there was no answer. */
  failed: string | null;
  /** The box whose replica answered (its `instance`, `a<i>-…`). */
  by: number | null;
  /** The boxes whose replicas failed it first (`ingress-retry` on the box asked). */
  retried: number[];
  elapsedMs: number;
  /** What the name resolved to, whether from the device's cache, and how many tries the request took (`again=`). */
  address: string | null;
  cached: boolean;
  tries: number;
}

/** A note the person added, as far as the run has carried it. */
export interface Sent {
  id: string;
  text: string;
  /** The step the person was at when the run sent it. */
  step: number;
  /** Where the person stood when the run sent it. */
  site: number;
  /** `sending` until an answer; then the app's: `safe` (copied), `stored` (saved, not yet copied); or `failed` (no answer, sent again by the run while it may). */
  state: 'sending' | 'safe' | 'stored' | 'failed' | 'refused';
  /** The box whose store took it (its `stored` line). */
  storedOn: number | null;
}

export interface Story {
  at: number;
  head: string;
  detail: string;
  /** The line it was written from: `<device> <kind>`, or `action <kind>`. */
  cause: string;
}

/** Something the person did that takes boxes out of reach, until the boxes agree again. */
export interface Incident {
  /** `power`: a box's plug pulled; `cable`: its network cable; `place`: a place's uplink. */
  what: 'power' | 'cable' | 'place';
  /** The box (power, cable) or the place (place). */
  box: number | null;
  site: number | null;
  at: number;
  /** Requests answered and requests made since. */
  ok: number;
  total: number;
  noticed: { linkDown: boolean; suspect: boolean; down: boolean; retried: boolean; noPath: boolean; standIn: number | null; restoring: boolean; restored: boolean; back: boolean; waited: boolean };
}

export interface View {
  now: number;
  boxes: BoxView[];
  /** The box holding each place's way in (its front), as the boxes there last said (`front-holder`); null: none. */
  way: (number | null)[];
  /** The name the way in holds at each place (`front-named`), when known. */
  wayName: (string | null)[];
  /** The board at each place, as last served there. */
  boards: (Board | null)[];
  /** The notes the person added, the newest last. */
  sent: Sent[];
  /** When the places were apart: from a cut to its join (the person's `uplink` actions), the newest last. */
  apart: { from: number; to: number | null }[];
  /** The board at a place listed every note seen on either side since the places were last joined again: where, and when. */
  caught: { site: number; at: number } | null;
  visits: Visit[];
  lastVisit: Visit | null;
  story: Story[];
  incident: Incident | null;
  /** Since the last action: its label and the requests begun after it and answered. */
  since: { label: string; ok: number; total: number; /** When the action was carried out: only requests begun after it count. */ at: number };
  /** 1: add a note; 2: pull a plug; 3: see; 4: add another, that box still off or not; 5: done. */
  step: number;
  stepFailed: boolean;
  /** The longest wait of a request answered in step 3, in ms. */
  stepWaited: number;
  stepBox: number | null;
  /** Every box there is on, a member, holds every member up, and all report the same membership and map digests. */
  oneView: boolean;
  /** Each place's cable to the Internet is in (the person's `uplink` action). */
  uplinks: boolean[];
  /** Where the visitor stands. */
  visitorAt: number;
  /** The last frames read from the cables, newest last, and the last visits' trips. */
  tail: Frame[];
  trips: Trip[];
  /** The boxes' `incarnation-raised` lines, the last 16: not told, kept for whoever looks into a run. */
  incarnations: { at: number; box: number; from: string; to: string }[];
  /**
   * The peers a box heard speak the older membership, version 2 (`gossip-older`, decision 0081,
   * "Two versions"): a box or a tab not updated, which is no member of this mesh until it is. By
   * node id, at most 16.
   */
  older: string[];
  /** What each box of the mesh calls itself, by node id, for those that do (`named`, decision 0093): text nobody checked. */
  names: Map<string, string>;
  /** The view's last change by a line, for redraws. */
  version: number;
}

export function emptyView(world: World): View {
  return {
    now: 0,
    boxes: world.boxes.map((b, index) => ({
      index,
      device: b.device,
      name: b.name,
      site: b.site,
      power: b.added ? 'absent' : 'on',
      cable: true,
      booted: false,
      boots: 0,
      refused: null,
      node: null,
      member: false,
      members: new Set(),
      objectsAtBoot: null,
      replica: 'none',
      standIn: false,
      holds: new Set(),
      objects: new Set(),
      health: new Map(),
      paths: new Map(),
      gossipDigest: null,
      mapDigest: null,
    })),
    way: world.sites.map(() => null),
    wayName: world.sites.map(() => null),
    boards: world.sites.map(() => null),
    sent: [],
    apart: [],
    caught: null,
    visits: [],
    lastVisit: null,
    story: [],
    incident: null,
    since: { label: '', ok: 0, total: 0, at: 0 },
    step: 1,
    stepFailed: false,
    stepWaited: 0,
    stepBox: null,
    oneView: false,
    uplinks: world.sites.map(() => true),
    visitorAt: world.visitorAt,
    tail: [],
    trips: [],
    version: 0,
    incarnations: [],
    older: [],
    names: new Map(),
  };
}

export const T = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/**
 * What the dialog says of the peers this tab's boxes heard speak the older membership (the view's
 * `older`, decision 0081, "Two versions"): a box or a tab of this key not yet updated, which met
 * this one and is no member of its mesh until it is. Nothing when there is none.
 */
export function olderWords(n: number): string {
  if (n === 0) return '';
  return n === 1
    ? ' A box or tab of this key runs an older release (membership version 2): it cannot join this mesh until it is updated.'
    : ` ${n} boxes or tabs of this key run an older release (membership version 2): they cannot join this mesh until they are updated.`;
}
const list = (names: string[]) => (names.length <= 1 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`);
const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
const NUMBERS = ['no', 'one', 'two', 'three', 'four', 'five', 'six'];
const count = (n: number) => NUMBERS[n] ?? String(n);
const secs = (ms: number) => `${(ms / 1000).toFixed(1)} s`;
const short = (t: string) => (t.length > 40 ? `${t.slice(0, 39)}…` : t);
/** The bounds of what the reader keeps (decisions 0029 and 0032). */
export const KEEP = { visits: 60, story: 200, tail: 60, trips: 20, notable: 6, sent: 8, apart: 16, notes: 400, objects: 1_000 } as const;

/** The board's JSON as the noticeboard serves it (decision 0028), or null if it is not that. */
function readBoard(body: string, at: number, begun: number, by: number | null): Board | null {
  let j: unknown;
  try {
    j = JSON.parse(body);
  } catch {
    return null;
  }
  if (!j || typeof j !== 'object') return null;
  const o = j as Record<string, unknown>;
  if (o.board !== 1 || !Array.isArray(o.notes)) return null;
  const notes: Note[] = [];
  for (const n of o.notes.slice(0, KEEP.notes)) {
    if (!n || typeof n !== 'object') continue;
    const x = n as Record<string, unknown>;
    if (typeof x.id !== 'string' || typeof x.text !== 'string' || typeof x.at !== 'number') continue;
    notes.push({ id: x.id, text: x.text, site: typeof x.site === 'string' ? x.site : null, at: x.at - WALL_EPOCH_MS, copied: x.copied === true });
  }
  const num = (v: unknown) => (typeof v === 'number' ? v : 0);
  return { at, begun, notes, unavailable: num(o.unavailable), unread: num(o.unread), more: o.more === true, by };
}

/** The reader: the world, the view, and what it remembers between lines to write the story. */
export class Reader {
  readonly view: View;
  /** `ingress-retry` lines since each box's last answered request, by the box that printed them. */
  private retries = new Map<number, number[]>();
  private said = new Set<string>();
  private formed = false;
  private serving = false;
  private firstServed = false;
  private originalReplicas: number[] = [];
  /** The box entered by the tab's owner key (decision 0064), which invites the others. */
  private first = -1;
  /** The boxes the person asked an invite for, in order, until each joins. */
  private inviting: number[] = [];
  /** Note ids by the hash of their bytes, from the boxes' `stored` lines; bounded. */
  private noteOf = new Map<string, string>();
  /** When each place's way in last moved (a `front-take` at a place that had a holder before). */
  private moved: { site: number; at: number; from: number | null; to: number }[] = [];
  /** Every note id seen on a board since the places were last apart, and whether that set came through a cut. */
  private seen = new Set<string>();
  /** Since when every box at a place has been off (the simulator's `device-stopped` of the last), by place. */
  private offSince = new Map<number, number>();

  constructor(private readonly world: World) {
    this.view = emptyView(world);
  }

  private box(device: string): number {
    return this.world.boxes.findIndex((b) => b.device === device);
  }
  private byNode(node: string | undefined): number {
    return node === undefined ? -1 : this.view.boxes.findIndex((b) => b.node === node);
  }
  private name(i: number): string {
    return T(this.world.boxes[i]?.name ?? '?');
  }
  private place(s: number): string {
    return this.world.sites[s]?.place ?? '?';
  }
  /** What the page calls the place of a site label. */
  placeOf(label: string | null): string {
    return this.world.sites.find((s) => s.label === label)?.place ?? label ?? 'somewhere';
  }
  private say(at: number, head: string, detail: string, cause: string): void {
    const s = this.view.story;
    s.push({ at, head, detail, cause });
    if (s.length > KEEP.story) s.splice(0, s.length - KEEP.story);
  }
  /** Says it once per key (per incident, where the key carries it). */
  private once(key: string, at: number, head: string, detail: string, cause: string): void {
    if (this.said.has(key)) return;
    this.said.add(key);
    this.say(at, head, detail, cause);
  }
  private present(): BoxView[] {
    return this.view.boxes.filter((b) => b.power !== 'absent');
  }
  private on(): BoxView[] {
    return this.view.boxes.filter((b) => b.power === 'on');
  }
  /** The boxes the incident took out of reach: the box, or every box at the place cut off. */
  private gone(inc: Incident): number[] {
    if (inc.what === 'place') return this.view.boxes.filter((b) => b.site === inc.site && b.power !== 'absent').map((b) => b.index);
    return inc.box === null ? [] : [inc.box];
  }
  /** The notes' hashes the boxes have said they store. */
  private noteHashes(): string[] {
    return [...this.noteOf.keys()];
  }
  /** The boxes that hold `hash`, are on and have their cable in. */
  private liveHolders(hash: string): BoxView[] {
    return this.view.boxes.filter((b) => b.power === 'on' && b.cable && b.holds.has(hash));
  }
  /** Every note has two copies on boxes that are on. */
  private twoCopies(): boolean {
    return this.noteHashes().every((h) => this.liveHolders(h).length >= 2);
  }
  /** How many notes box `b` holds a copy of. */
  notesOn(b: BoxView): number {
    let n = 0;
    for (const h of b.holds) if (this.noteOf.has(h)) n += 1;
    return n;
  }
  /** The ids of the notes each box holds, by box (for tests and the curious). */
  notesHeld(): string[][] {
    return this.view.boxes.map((b) => [...b.holds].flatMap((h) => (this.noteOf.has(h) ? [this.noteOf.get(h)!] : [])));
  }
  /** The places were apart at `at` (ms of the run): a cut the person made and had not yet put back. */
  apartAt(at: number): boolean {
    return this.view.apart.some((p) => at >= p.from && (p.to === null || at < p.to));
  }
  /** Every box at place `s` there is, is off. */
  allOff(s: number): boolean {
    const here = this.view.boxes.filter((b) => b.site === s && b.power !== 'absent');
    return here.length > 0 && here.every((b) => b.power === 'off');
  }
  /** Request `q` went unanswered at a place whose every box was off, and was begun after they all were. */
  unreachable(q: Visit): boolean {
    const ok = q.status >= 200 && q.status < 300;
    return !ok && this.allOff(q.site) && q.at - q.elapsedMs >= (this.offSince.get(q.site) ?? Infinity);
  }
  private newIncident(what: Incident['what'], box: number | null, site: number | null, at: number): Incident {
    for (const k of [...this.said]) if (k.startsWith('incident:')) this.said.delete(k);
    return { what, box, site, at, ok: 0, total: 0, noticed: { linkDown: false, suspect: false, down: false, retried: false, noPath: false, standIn: null, restoring: false, restored: false, back: false, waited: false } };
  }
  private sentNote(id: string | undefined): Sent | undefined {
    return id === undefined ? undefined : this.view.sent.find((s) => s.id === id);
  }

  /** An action the run carried out. */
  applied(a: Applied, at: number): void {
    const v = this.view;
    v.version += 1;
    const act = a.action;
    const cause = `action ${act.kind}`;
    if (act.kind === 'note') {
      v.sent.push({ id: act.id, text: act.text, site: v.visitorAt, step: v.step, state: 'sending', storedOn: null });
      if (v.sent.length > KEEP.sent) v.sent.splice(0, v.sent.length - KEEP.sent);
      v.since = { label: 'since you added a note', ok: 0, total: 0, at };
      this.say(at, 'Adding your note.', `Sent from ${this.place(v.visitorAt)} to ${lanName(this.world.app)}, under an id the page chose, so sending it again is safe.`, cause);
    } else if (act.kind === 'unplug') {
      v.since = { label: `since ${this.name(act.box)} lost power`, ok: 0, total: 0, at };
    } else if (act.kind === 'plug') {
      v.since = { label: `since ${this.name(act.box)} was plugged back in`, ok: 0, total: 0, at };
    } else if (act.kind === 'cable') {
      const b = v.boxes[act.box]!;
      b.cable = act.up;
      if (!act.up) {
        v.since = { label: `since ${this.name(act.box)}’s cable was pulled`, ok: 0, total: 0, at };
        if (b.member && b.power === 'on') v.incident = this.newIncident('cable', act.box, null, at);
        this.say(at, `${this.name(act.box)}’s network cable is out.`, 'It still has power and keeps running, on its own. The others find out by not hearing from it.', cause);
      } else {
        v.since = { label: `since ${this.name(act.box)}’s cable went back in`, ok: 0, total: 0, at };
        this.say(at, `${this.name(act.box)}’s network cable is back in.`, 'It and the others catch up with each other.', cause);
      }
    } else if (act.kind === 'uplink') {
      v.uplinks[act.site] = act.up;
      const other = this.world.sites.map((_, s) => s).filter((s) => s !== act.site).map((s) => this.place(s));
      if (!act.up) {
        v.since = { label: `since ${this.place(act.site)} was cut off`, ok: 0, total: 0, at };
        v.incident = this.newIncident('place', null, act.site, at);
        if (v.apart.every((p) => p.to !== null)) {
          v.apart.push({ from: at, to: null });
          this.seen.clear();
        }
        if (v.apart.length > KEEP.apart) v.apart.splice(0, v.apart.length - KEEP.apart);
        v.caught = null;
        this.say(at, `${T(this.place(act.site))} is cut off from the internet.`, `The places are apart. Each keeps running on its own and keeps its own board. The visitor is at ${this.place(v.visitorAt)}.`, cause);
      } else {
        v.since = { label: `since ${this.place(act.site)} was joined again`, ok: 0, total: 0, at };
        if (v.uplinks.every((u) => u)) {
          const open = v.apart.find((p) => p.to === null);
          if (open) open.to = at;
        }
        this.say(at, `${T(this.place(act.site))} is back on the internet.`, `It and ${list(other)} catch up with each other.`, cause);
      }
    } else if (act.kind === 'add') {
      const b = v.boxes[act.box]!;
      b.power = 'on';
      this.say(at, `A new box, ${this.name(act.box)}, is plugged in at ${this.place(b.site)}.`, 'It starts up with empty disks. It is not in the mesh until a member invites it.', cause);
    } else if (act.kind === 'invite') {
      this.inviting.push(act.box);
      this.say(at, `Inviting ${this.name(act.box)}.`, `${this.name(0)} is asked for an invite, and ${this.name(act.box)} is given it.`, cause);
    } else if (act.kind === 'move') {
      v.visitorAt = act.site;
      v.since = { label: `since you moved to ${this.place(act.site)}`, ok: 0, total: 0, at };
      this.say(at, `You are at ${this.place(act.site)} now.`, `Your laptop is on that network and asks for ${lanName(this.world.app)} there. You see the board as the boxes here know it.`, cause);
    }
  }

  /** Frames and trips the run read from the cables. */
  frames(fr: { tail: Frame[]; trips: Trip[] }): void {
    const v = this.view;
    if (fr.tail.length) {
      v.tail.push(...fr.tail);
      if (v.tail.length > KEEP.tail) v.tail.splice(0, v.tail.length - KEEP.tail);
      v.version += 1;
    }
    if (fr.trips.length) {
      v.trips.push(...fr.trips);
      // The last KEEP.trips visits, and besides them the last KEEP.notable that were retried or
      // failed: those are the ones worth following, and they are rare.
      const notable = (t: Trip) => t.unanswered.length > 0 || t.status < 200 || t.status >= 300;
      const keepNotable = new Set(v.trips.filter(notable).slice(-KEEP.notable));
      const recent = new Set(v.trips.slice(-KEEP.trips));
      v.trips = v.trips.filter((t) => recent.has(t) || keepNotable.has(t));
      v.version += 1;
    }
  }

  /** One line of the run. */
  line(l: Line): void {
    const v = this.view;
    v.now = Math.max(v.now, l.at);
    v.version += 1;
    const i = this.box(l.device);
    if (l.rec === 'event') {
      // A box's front device journals when it holds a name (`f<i>`, box `i`'s).
      const fr = /^f(\d+)$/.exec(l.device);
      // It answers a one-shot query for its name as soon as it is made, before its probes are done
      // (`front-answered`), and says when it holds the name (`front-named`): either is the name
      // answering at its place.
      if (fr && (l.kind === 'front-named' || l.kind === 'front-answered') && v.boxes[Number(fr[1])]) this.named(v.boxes[Number(fr[1])]!, l.f.name, l.at, `${l.device} ${l.kind}`);
      if (i < 0) return;
      const b = v.boxes[i]!;
      if (l.kind === 'device-stopped') this.stopped(b, l);
      else if (l.kind === 'device-started') {
        b.power = 'on';
        b.refused = null;
        this.offSince.delete(b.site);
        b.booted = false;
        // What it reported before it stopped is gone with its memory; it reports again as it boots.
        b.health.clear();
        b.paths.clear();
        b.gossipDigest = null;
        b.mapDigest = null;
        this.say(l.at, `${this.name(i)} has power again.`, 'It is starting up, on the disks it had.', `${l.device} device-started`);
      }
      return;
    }
    if (i >= 0) this.boxLine(v.boxes[i]!, l);
    else if (this.world.visitors.some((c) => c.device === l.device)) this.visitorLine(l);
    this.check(l);
  }

  private stopped(b: BoxView, l: Line): void {
    const v = this.view;
    // Whether it served the visitor's place, as it was before it stopped.
    const serving = this.originalReplicas.includes(b.index) || this.serves(b.index);
    b.power = 'off';
    b.booted = false;
    b.replica = 'none';
    b.standIn = false;
    if (v.way[b.site] === b.index) v.way[b.site] = null;
    if (this.allOff(b.site)) this.offSince.set(b.site, l.at);
    if (!b.member) return;
    v.incident = this.newIncident('power', b.index, null, l.at);
    if (v.step === 2 && serving) {
      v.step = 3;
      v.stepBox = b.index;
    }
    this.say(l.at, `${this.name(b.index)} lost power.`, 'A box that loses power cannot say so. The others find out by not hearing from it.', `${l.device} device-stopped`);
    const hashes = this.noteHashes();
    const single = hashes.filter((h) => b.holds.has(h) && this.liveHolders(h).length < 2);
    if (hashes.length > 0 && single.length === 0 && this.twoCopies()) {
      v.incident.noticed.restored = true;
      this.say(l.at, 'Every note still has two copies.', `${this.name(b.index)} held ${b.holds.size ? 'no note that the others do not have twice' : 'no copy of a note'}.`, `${l.device} device-stopped`);
    } else if (single.length > 0) {
      this.say(l.at, `${single.length === 1 ? 'A note is' : `${T(count(single.length))} notes are`} down to one copy.`, `${this.name(b.index)} held the other copy.`, `${l.device} device-stopped`);
    }
  }

  /** Box `i` serves the visitor's place: it runs a replica, or holds the place's way in. */
  private serves(i: number): boolean {
    const b = this.view.boxes[i]!;
    return b.replica === 'ready' || this.view.way[b.site] === i;
  }

  private boxLine(b: BoxView, l: Line): void {
    const v = this.view;
    const f = l.f;
    const cause = `${l.device} ${l.kind}`;
    const inc = v.incident;
    const gone = inc ? this.gone(inc) : [];
    // A replica of another app (an image the images check applies, decision 0071) is not the board's.
    if (l.kind.startsWith('replica-') && f.app !== undefined && f.app !== this.world.app.name) return;
    switch (l.kind) {
      case 'booted': {
        b.booted = true;
        b.boots += 1;
        b.node = f.node ?? b.node;
        b.objectsAtBoot = f.objects !== undefined ? Number(f.objects) : null;
        if (b.boots > 1) {
          const objects = b.objectsAtBoot ?? 0;
          this.say(l.at, `${this.name(b.index)} is back.`, `Its disk kept its key, its place in the mesh and ${plural(objects, 'stored object', 'stored objects')}.`, cause);
        }
        break;
      }
      case 'member-added':
        if (f.node) b.members.add(f.node);
        if (f.node && f.node === b.node) b.member = true;
        break;
      case 'member-removed':
        if (f.node) b.members.delete(f.node);
        break;
      case 'named': {
        // Every box says it of every other: the last word of any is the map's.
        const name = readName(f.name);
        if (f.node && name !== null) v.names.set(f.node, name);
        else if (f.node) v.names.delete(f.node);
        break;
      }
      case 'joined':
        b.member = true;
        if (this.inviting.includes(b.index)) {
          this.inviting = this.inviting.filter((x) => x !== b.index);
          this.say(l.at, `${this.name(b.index)} joined the mesh.`, `With the invite ${this.name(0)} gave. The others learn of it by gossip.`, cause);
        }
        break;
      case 'digest':
        b.gossipDigest = f.value ?? null;
        break;
      case 'reply':
        if (f.command === 'map') b.mapDigest = f.digest ?? null;
        // Entered by the tab's owner key (decision 0064): the box the others are invited by.
        if (f.command === 'enter' && f.mesh && this.first < 0) this.first = b.index;
        break;
      case 'path': {
        const who = this.byNode(f.peer);
        if (!f.peer || !f.via) break;
        b.paths.set(f.peer, f.via);
        if (inc && inc.what === 'place' && f.via === 'none' && who >= 0 && gone.includes(who) !== gone.includes(b.index) && !inc.noticed.noPath) {
          inc.noticed.noPath = true;
          this.say(l.at, `${this.name(b.index)} has no way to ${this.name(who)} any more.`, `Its tunnel across the internet went quiet; it noticed after ${plural(Math.round((l.at - inc.at) / 1000), 'second', 'seconds')}.`, cause);
        } else if (inc && inc.what === 'place' && f.via !== 'none' && !inc.noticed.back && v.uplinks.every((u) => u)) {
          inc.noticed.back = true;
          this.say(l.at, `${this.name(b.index)} reaches ${this.name(who)} again, ${f.via === 'direct' ? 'directly' : 'through a relay'}.`, 'The places are joined again.', cause);
        }
        break;
      }
      case 'health': {
        if (!f.node || !f.state) break;
        b.health.set(f.node, f.state);
        const who = this.byNode(f.node);
        if (!inc || !gone.includes(who) || gone.includes(b.index)) break;
        const s = Math.round((l.at - inc.at) / 1000);
        if (f.state === 'suspect' && !inc.noticed.suspect) {
          inc.noticed.suspect = true;
          this.say(l.at, `No word from ${this.name(who)} for ${plural(s, 'second', 'seconds')}.`, `${this.name(b.index)} suspects it is gone. The boxes wait a little before acting.`, cause);
        } else if (f.state === 'down' && !inc.noticed.down) {
          inc.noticed.down = true;
          this.say(l.at, `${this.name(who)} is marked down.`, `${this.name(b.index)} stops counting on it, ${plural(s, 'second', 'seconds')} after ${inc.what === 'place' ? `${this.place(inc.site!)} was cut off` : inc.what === 'cable' ? 'its cable was pulled' : 'it lost power'}.`, cause);
        } else if (f.state === 'up' && v.boxes[who]!.power === 'on') {
          this.once(`incident:up:${b.index}`, l.at, `${this.name(b.index)} hears from ${this.name(who)} again.`, 'It counts on it again.', cause);
        }
        break;
      }
      case 'link-down': {
        const who = this.byNode(f.peer);
        if (inc && inc.what !== 'place' && gone.includes(who) && !inc.noticed.linkDown) {
          inc.noticed.linkDown = true;
          this.say(l.at, `${this.name(b.index)} lost its link to ${this.name(who)}.`, `Its pings went unanswered; it gave up after ${plural(Math.round((l.at - inc.at) / 1000), 'second', 'seconds')}.`, cause);
        }
        break;
      }
      case 'front-holder': {
        // Who holds this box's place's way in, as this box sees it; a box with its cable out sees only itself.
        if (b.power !== 'on' || !b.cable) break;
        const who = f.node === 'none' ? null : this.byNode(f.node);
        v.way[b.site] = who !== null && who >= 0 ? who : null;
        // A box that came back finds another holding its place's way in: it stays there (a box
        // that returns does not take it back), and the story says so once for that return.
        if (b.boots > 1 && who !== null && who >= 0 && who !== b.index && v.boxes[who]!.power === 'on') {
          this.once(`keeps:${b.index}:${b.boots}`, l.at, `${this.name(who)} keeps the way in.`, `${this.name(b.index)} is back and finds ${this.name(who)} holding ${this.place(b.site)}’s way in. It leaves it there: nothing moves for the visitors.`, cause);
        }
        break;
      }
      case 'front-take':
      case 'front-change': {
        const s = b.site;
        if (!b.cable) {
          this.once(`incident:alone:${b.index}`, l.at, `${this.name(b.index)}, with its cable out, takes ${this.place(s)}’s way in for itself.`, 'It hears no other box there, so by its own view it is first. Its front is behind the pulled cable: no visitor reaches it.', cause);
          break;
        }
        const before = this.moved.filter((m) => m.site === s).at(-1)?.to ?? null;
        const had = this.said.has(`way:${s}`);
        v.way[s] = b.index;
        this.moved.push({ site: s, at: l.at, from: before, to: b.index });
        if (this.moved.length > 16) this.moved.shift();
        if (!had) break;
        const from = before !== null && before !== b.index ? before : null;
        if (from === null) {
          this.say(l.at, `${this.name(b.index)} holds ${this.place(s)}’s way in again.`, `No box held it while ${this.place(s)}’s boxes were off. ${lanName(this.world.app)} answers there again.`, cause);
          break;
        }
        const after = inc && from !== null && gone.includes(from) ? `, ${secs(l.at - inc.at)} after ${inc.what === 'power' ? `${this.name(from)} lost power` : inc.what === 'cable' ? `${this.name(from)}’s cable was pulled` : 'the places were cut apart'}` : '';
        this.say(l.at, `The way in moved to ${this.name(b.index)}.`, `${from !== null ? `${this.name(from)} was answering for ${this.place(s)}. ` : ''}${this.name(b.index)} took over the same name and address${after}. A browser that already knew the address only has to wait.`, cause);
        break;
      }
      case 'front-named':
        this.named(b, f.name, l.at, cause);
        break;
      case 'app-stand-in':
        b.standIn = true;
        break;
      case 'gossip-older':
        if (f.peer && !v.older.includes(f.peer) && v.older.length < 16) v.older.push(f.peer);
        break;
      case 'incarnation-raised':
        // Not for the story (a box saw an older life of itself still talked of, and moved past it),
        // but kept for whoever looks into a run (decision 0029, finding 7).
        v.incarnations.push({ at: l.at, box: b.index, from: f.from ?? '', to: f.to ?? '' });
        if (v.incarnations.length > 16) v.incarnations.shift();
        break;
      case 'replica-start':
        b.replica = 'starting';
        if (inc && !gone.includes(b.index) && !this.originalReplicas.includes(b.index)) {
          b.standIn = true;
          inc.noticed.standIn = b.index;
          const instead = inc.what === 'place' ? `the place cut off, ${this.place(inc.site!)}` : this.name(inc.box!);
          this.say(l.at, `${this.name(b.index)} starts running the noticeboard.`, `It stands in for ${instead}, so that two boxes run it again.`, cause);
        }
        break;
      case 'replica-ready': {
        b.replica = 'ready';
        const ready = v.boxes.filter((x) => x.replica === 'ready');
        if (!this.serving && ready.length >= this.world.app.replicas) {
          this.serving = true;
          this.originalReplicas = ready.map((x) => x.index);
          const others = this.present().filter((x) => x.replica !== 'ready').map((x) => this.name(x.index));
          const where = new Set(ready.map((x) => x.site)).size > 1 ? ', one at each place' : '';
          this.say(l.at, `${list(ready.map((x) => this.name(x.index)))} started the noticeboard${where}.`, others.length ? `${list(others)} ${others.length > 1 ? 'do' : 'does'} not run it. ${others.length > 1 ? 'They' : 'It'} still take${others.length > 1 ? '' : 's'} visitors in and pass${others.length > 1 ? '' : 'es'} them on.` : '', cause);
        } else if (b.standIn) {
          this.say(l.at, `${this.name(b.index)} now runs the noticeboard.`, `${list(ready.map((x) => this.name(x.index)))} run it.`, cause);
        } else if (this.serving && inc && inc.box === b.index) {
          this.say(l.at, `${this.name(b.index)} runs the noticeboard again.`, 'It started again on its own segment.', cause);
        }
        break;
      }
      case 'replica-stop':
      case 'replica-failed':
        if (b.standIn && b.power === 'on') this.say(l.at, `${this.name(b.index)} stops running the noticeboard.`, 'It was only standing in.', cause);
        b.replica = 'none';
        b.standIn = false;
        break;
      case 'stored': {
        const id = this.noteKey(f.key);
        if (f.hash && b.objects.size < KEEP.objects) b.objects.add(f.hash);
        if (!f.hash || id === null) break;
        b.holds.add(f.hash);
        if (!this.noteOf.has(f.hash)) {
          this.noteOf.set(f.hash, id);
          if (this.noteOf.size > KEEP.notes) this.noteOf.delete(this.noteOf.keys().next().value!);
        }
        const sent = this.sentNote(id);
        if (sent && sent.storedOn === null) {
          sent.storedOn = b.index;
          this.say(l.at, `Saved on ${this.name(b.index)}.`, `Its noticeboard wrote it to ${this.name(b.index)}’s store, and waits for a second box to have it.`, cause);
        }
        break;
      }
      case 'replicated': {
        if (f.hash && b.objects.size < KEEP.objects) b.objects.add(f.hash);
        if (!f.hash || !this.noteOf.has(f.hash)) break;
        b.holds.add(f.hash);
        const away = gone.find((g) => v.boxes[g]!.holds.has(f.hash!));
        if (inc && inc.what !== 'place' && away !== undefined && !gone.includes(b.index) && !inc.noticed.restoring) {
          inc.noticed.restoring = true;
          this.say(l.at, 'Restoring the second copy of a note.', `${this.name(b.index)} took a copy; ${this.name(away)}’s is out of reach.`, cause);
        }
        break;
      }
      case 'dropped':
        if (f.hash) b.objects.delete(f.hash);
        if (f.hash && this.noteOf.has(f.hash)) {
          b.holds.delete(f.hash);
          this.once(`dropped:${b.index}:${Math.floor(l.at / 1000)}`, l.at, `${this.name(b.index)} let go of its copies of some notes.`, 'They had more copies than the mesh keeps, on other boxes.', cause);
        }
        break;
      case 'safe': {
        const id = this.noteKey(f.key);
        const sent = this.sentNote(id ?? undefined);
        if (sent && f.hash) {
          // The store has said safe for it: what the app marks copied (decision 0028).
          if (sent.state === 'stored' || sent.state === 'sending') sent.state = 'safe';
          const holders = v.boxes.filter((x) => x.holds.has(f.hash!)).map((x) => this.name(x.index));
          this.once(`safe:${sent.id}`, l.at, 'Your note is copied.', `“${short(sent.text)}” is on ${list(holders)}${holders.length > 1 ? '. Either one can be lost' : ''}.`, cause);
        }
        break;
      }
      case 'ingress-retry': {
        const who = this.byNode(f.owner);
        if (who >= 0) {
          const r = this.retries.get(b.index) ?? [];
          if (r.length < 8) r.push(who);
          this.retries.set(b.index, r);
        }
        break;
      }
    }
  }

  /**
   * Box `b`'s way in holds a name: from the front device's own `front-named` event, or from the
   * node's line saying so, whichever the run reports first (the node hears of it after the device).
   */
  private named(b: BoxView, name: string | undefined, at: number, cause: string): void {
    const s = b.site;
    this.view.wayName[s] = name ?? null;
    const wanted = lanName(this.world.app);
    if (name && name !== wanted) this.once(`renamed:${s}:${name}`, at, `${wanted} is taken at ${this.place(s)}.`, `Another device there answers that name, so ${this.name(b.index)}’s way in answers as ${name}.`, cause);
    else this.once(`way:${s}`, at, `${wanted} answers at ${this.place(s)}, through ${this.name(b.index)}.`, `${this.name(b.index)} holds ${this.place(s)}’s way in: the name and the place’s address for it, ${serviceIp}. It passes visitors to a box that runs the noticeboard, at this place while one runs here.`, cause);
  }

  /** The note id of a key in the board's bucket (`<bucket>/notes/<id>`), or null. */
  private noteKey(key: string | undefined): string | null {
    const prefix = `${this.world.app.name}/notes/`;
    return key?.startsWith(prefix) ? key.slice(prefix.length) : null;
  }

  private visitorLine(l: Line): void {
    const v = this.view;
    const f = l.f;
    // An app's page asked by `visit` (ids `i…`, decision 0071) is not a visit to the board.
    if (l.kind !== 'response' || !f.id || f.id.startsWith('i')) return;
    const site = this.world.visitors.find((c) => c.device === l.device)!.site;
    const entry = v.way[site] ?? null;
    const seg = /^a(\d+)-/.exec(f.instance ?? '');
    const kind = f.id.startsWith('n') ? 'note' : 'board';
    const status = f.status ? Number(f.status) : 0;
    const visit: Visit = {
      id: f.id,
      at: l.at,
      kind,
      site,
      entry,
      status,
      failed: f.failed ?? null,
      by: seg ? Number(seg[1]) : null,
      retried: entry !== null ? (this.retries.get(entry) ?? []) : [],
      elapsedMs: Math.round(Number(f['elapsed-us'] ?? 0) / 1000),
      address: f.address ?? null,
      cached: f.cached === 'yes',
      tries: Number(f.tries ?? 1),
    };
    if (entry !== null) this.retries.delete(entry);
    v.visits.push(visit);
    if (v.visits.length > KEEP.visits) v.visits.splice(0, v.visits.length - KEEP.visits);
    // The request before it at the same place: the visitor's device there.
    const prev = v.visits.slice(0, -1).findLast((q) => q.site === site) ?? null;
    v.lastVisit = visit;
    const ok = status >= 200 && status < 300;
    // A request counts for what was done since only if it was begun after the run carried it out:
    // one begun before says nothing about it (decision 0032, finding 6). The same holds for an
    // incident: every line below that speaks of one needs a request begun after it.
    const begun = l.at - visit.elapsedMs;
    if (begun >= v.since.at) {
      v.since.total += 1;
      if (ok) v.since.ok += 1;
    }
    const inc = v.incident && begun >= v.incident.at ? v.incident : null;
    if (inc) {
      inc.total += 1;
      if (ok) inc.ok += 1;
    }
    const cause = `${l.device} response`;
    const by = visit.by !== null ? this.name(visit.by) : '';
    const through = entry !== null ? this.name(entry) : '';
    const at = this.place(site);
    if (kind === 'note') this.noteAnswer(visit, l, f.path ?? '');
    else if (ok) {
      const board = f.body !== undefined ? readBoard(f.body, l.at, begun, visit.by) : null;
      if (board) this.board(site, board, l);
    }
    if (ok && !this.firstServed) {
      this.firstServed = true;
      this.say(l.at, 'The noticeboard is up.', `A visitor at ${at} asked for ${lanName(this.world.app)}; ${through ? `${through}’s way in passed it on, and ` : ''}${by}’s noticeboard answered.`, cause);
    }
    if (ok && visit.retried.length && inc && !inc.noticed.retried) {
      inc.noticed.retried = true;
      const dead = list([...new Set(visit.retried)].map((x) => this.name(x)));
      this.say(l.at, `${through} asked ${dead}’s noticeboard first and got no answer.`, `It asked ${by}’s instead. The visitor waited ${visit.elapsedMs} ms.`, cause);
    }
    // A request that began before its place's way in moved and was answered after it: the browser's
    // own wait (the move, not the incident, is what it spans).
    const move = this.moved.find((m) => m.site === site && m.at > begun && m.at <= l.at && m.from !== null);
    if (ok && move && v.incident && !v.incident.noticed.waited) {
      v.incident.noticed.waited = true;
      this.say(l.at, `The visitor’s browser waited ${secs(visit.elapsedMs)}, and got its answer through ${this.name(move.to)}.`, `It asked ${serviceIp} as before${visit.cached ? ', the address it already knew' : ''}; nothing changed on the visitor’s side.`, cause);
    }
    if (ok && inc && inc.what === 'place' && visit.by !== null && v.boxes[visit.by]!.site === site) {
      this.once(`incident:own:${site}`, l.at, `A visitor at ${at} is served by ${at}.`, `${by}’s noticeboard answered, while the places are apart.`, cause);
    }
    if (this.unreachable(visit)) {
      const others = this.world.sites.map((_, s) => s).filter((s) => s !== site);
      const fine = others.filter((s) => v.way[s] !== null && v.boxes[v.way[s]!]!.power === 'on');
      this.once(`incident:unreachable:${site}`, l.at, `The noticeboard cannot be reached from ${at}.`, `Every box here is off, so no box answers ${lanName(this.world.app)}.${fine.length ? ` ${T(list(fine.map((s) => this.place(s))))} ${fine.length > 1 ? 'are' : 'is'} not affected.` : ''}`, cause);
    } else if (!ok && prev && prev.status >= 200 && prev.status < 300) {
      this.say(l.at, 'The noticeboard did not answer.', visit.failed ? `The visitor’s request ended: ${visit.failed}.` : `${through || 'The box'} answered ${status}.`, cause);
    } else if (ok && prev && !(prev.status >= 200 && prev.status < 300) && this.firstServed) {
      this.say(l.at, 'The noticeboard answers again.', `Answered by ${by}’s noticeboard${through ? `, through ${through}` : ''}, after ${visit.elapsedMs} ms.`, cause);
    }
    if (v.step === 3 && inc) {
      if (!ok) v.stepFailed = true;
      else {
        v.stepWaited = Math.max(v.stepWaited, visit.elapsedMs);
        if (inc && inc.ok >= 3) v.step = 4;
      }
    }
  }

  /** The app's answer to a note the run sent: `201` (or `200` for a resend) with `ack=safe` or `ack=stored`. */
  private noteAnswer(visit: Visit, l: Line, path: string): void {
    const id = path.split('/').pop();
    const sent = this.sentNote(id);
    if (!sent) return;
    const cause = `${l.device} response`;
    const ack = l.f.ack;
    if (visit.status === 201 || visit.status === 200) {
      if (sent.state !== 'safe') sent.state = ack === 'safe' ? 'safe' : 'stored';
      if (ack === 'stored') this.once(`stored:${sent.id}`, l.at, 'Saved here, not yet copied to a second box.', `${sent.storedOn !== null ? `${this.name(sent.storedOn)}’s store` : 'The store'} did not confirm a second copy within the noticeboard’s wait. The noticeboard marks the note copied once the store says it is.`, cause);
    } else if (visit.status === 409 || visit.status === 400 || visit.status === 413) {
      sent.state = 'refused';
      this.say(l.at, 'The noticeboard refused the note.', `It answered ${visit.status}.`, cause);
    } else {
      sent.state = 'failed';
      this.say(l.at, 'Your note got no answer.', `${visit.failed ? `The request ended: ${visit.failed}` : `The noticeboard answered ${visit.status}`}. The page sends it again under the same id.`, cause);
    }
  }

  /** The board served at place `s`. */
  private board(s: number, board: Board, l: Line): void {
    const v = this.view;
    const cause = `${l.device} response`;
    const other = v.boards.map((b, k) => (k !== s ? b : null)).find((b) => b !== null) ?? null;
    v.boards[s] = board;
    const ids = new Set(board.notes.map((n) => n.id));
    for (const sent of v.sent) {
      if (!ids.has(sent.id)) continue;
      if (board.notes.some((n) => n.id === sent.id && n.copied)) sent.state = 'safe';
      this.once(`shown:${sent.id}`, l.at, 'Your note is on the board.', `${T(this.place(s))}’s board shows it, served by ${board.by !== null ? `${this.name(board.by)}’s noticeboard` : 'the noticeboard'}.`, cause);
      if (v.step === 1) v.step = 2;
      else if (v.step === 4 && sent.step >= 3) v.step = 5;
    }
    const apart = v.apart.find((p) => p.to === null);
    if (apart && board.begun >= apart.from) {
      // While apart: a note the other place's board showed, added while apart, that is not here.
      const missing = (other?.notes ?? []).filter((n) => !ids.has(n.id) && this.apartAt(n.at));
      if (missing.length) {
        const from = list([...new Set(missing.map((n) => this.placeOf(n.site)))]);
        this.once(`apart:${apart.from}:${s}`, l.at, `${T(this.place(s))}’s board has ${plural(board.notes.length, 'note', 'notes')}, not the one${missing.length > 1 ? 's' : ''} added at ${from}.`, `The places are apart: the boxes here cannot reach the box${missing.length > 1 ? 'es' : ''} that hold${missing.length > 1 ? '' : 's'} ${missing.length > 1 ? 'them' : 'it'}.`, cause);
      }
    }
    // Every note seen on either side since the places were last cut apart; after the join, a board
    // that lists all of them, among them a note added at the other place while apart, has caught up.
    const last = v.apart.at(-1);
    if (last && board.begun >= last.from) for (const n of board.notes) if (this.seen.size < KEEP.notes) this.seen.add(n.id);
    const label = this.world.sites[s]!.label;
    if (last && last.to !== null && board.begun >= last.to && [...this.seen].every((id) => ids.has(id))) {
      const fromThere = board.notes.filter((n) => this.apartAt(n.at) && n.site !== label);
      if (fromThere.length && !this.said.has(`caught:${last.from}:${s}`)) {
        v.caught = { site: s, at: l.at };
        const places = new Set(board.notes.filter((n) => this.apartAt(n.at)).map((n) => n.site)).size;
        this.once(`caught:${last.from}:${s}`, l.at, 'The notes caught up.', `${T(this.place(s))}’s board lists all ${plural(board.notes.length, 'note', 'notes')}${places > 1 ? ', with those added at both places while they were apart' : `, with the one${fromThere.length > 1 ? 's' : ''} added at ${this.placeOf(fromThere[0]!.site)} while they were apart`}.`, cause);
      }
    }
  }

  /** What follows from the state after any line: the mesh formed, the copies restored, one view. */
  private check(l: Line): void {
    const v = this.view;
    const cause = `${l.device} ${l.kind}`;
    const here = this.present();
    const n = here.length;
    if (!this.formed && this.world.boxes.every((b, i) => b.added || (v.boxes[i]!.member && v.boxes[i]!.node !== null))) {
      this.formed = true;
      const joined = list(here.filter((b) => b.index !== this.first).map((b) => this.name(b.index)));
      const places = new Set(here.map((b) => b.site)).size;
      const how = this.first >= 0 ? `The page entered ${this.name(this.first)} with this tab’s owner key, which no box holds, and ${this.name(this.first)} invited ${joined}.` : `${T(joined)} joined by invites.`;
      this.say(l.at, `${T(count(n))} boxes ${places > 1 ? `at ${count(places)} places ` : ''}formed one mesh.`, `${how} No box is in charge.`, cause);
    }
    // A box the person added is listed by every box there is.
    for (const b of v.boxes) {
      if (!this.world.boxes[b.index]!.added || !b.node || b.power === 'absent') continue;
      if (here.every((o) => o.members.has(b.node!))) this.once(`listed:${b.node}`, l.at, `Every box lists ${this.name(b.index)} as a member.`, `${T(count(n))} boxes now.`, cause);
    }
    const inc = v.incident;
    if (inc && inc.what === 'power' && inc.noticed.restoring && !inc.noticed.restored && v.boxes[inc.box!]!.power === 'off' && this.twoCopies()) {
      inc.noticed.restored = true;
      this.say(l.at, 'Every note has two copies again.', 'The mesh repaired itself. Nobody had to do anything.', cause);
    }
    const one = this.oneView();
    const healed = inc && (inc.what === 'place' ? v.uplinks[inc.site!] : inc.what === 'cable' ? v.boxes[inc.box!]!.cable : v.boxes[inc.box!]!.power === 'on');
    if (one && !v.oneView && inc && healed) {
      this.say(l.at, `All ${count(n)} boxes agree again.`, 'Every box reports the same members, all of them up, and the same shared map.', cause);
      v.incident = null;
    }
    v.oneView = one;
  }

  private oneView(): boolean {
    const b = this.present();
    if (!b.every((x) => x.power === 'on' && x.booted && x.member && x.node && x.mapDigest && x.gossipDigest)) return false;
    if (new Set(b.map((x) => x.mapDigest)).size !== 1 || new Set(b.map((x) => x.gossipDigest)).size !== 1) return false;
    return b.every((x) => b.every((o) => o === x || (x.health.get(o.node!) ?? 'up') === 'up'));
  }

  /** A start of box `i` that the simulator refused: it stays off, and its card says `words`. */
  refused(i: number, words: string): void {
    this.view.boxes[i]!.refused = words;
    this.view.version += 1;
  }

  /** The status line a box's card shows. */
  status(b: BoxView): string {
    if (b.power === 'absent') return 'not plugged in';
    if (b.power === 'off') {
      if (b.refused) return `off · ${b.refused}`;
      if (!b.member && b.boots === 0) return 'off';
      const seen = this.on().map((o) => (b.node ? o.health.get(b.node) : undefined));
      return seen.includes('down') ? 'off · marked down' : seen.includes('suspect') ? 'off · suspected' : 'off · not noticed yet';
    }
    if (!b.booted) return 'starting up';
    if (!b.member) return this.inviting.includes(b.index) ? 'joining' : 'not in the mesh yet';
    const doubted = b.node !== null && this.on().some((o) => o !== b && o.member && (o.health.get(b.node!) ?? 'up') !== 'up');
    if (!b.cable) return 'on · cable out';
    if (b.replica === 'ready') return 'serving visitors';
    if (b.replica === 'starting') return 'on · starting the noticeboard';
    if (doubted) return 'on · out of reach';
    return 'on';
  }
}
