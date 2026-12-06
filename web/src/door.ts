// The door (decisions 0061 and 0064): tabs that hold one owner key find each other through the
// signaller, with nothing passed between them. Loaded only once a tab expands (`passkey.ts`).
//
// - **Rooms from the passkey.** Every room is derived from the passkey's root by the signaller's
//   own derivation (siggy's `PasskeyRoot.room`, specs/passkey-keys.md), under the application
//   `bramble-tabs`: the door is its home room `bramble-tabs/home/door`, the same for every tab of
//   the passkey; a pair of tabs meets in the pair room of their two names,
//   `bramble-tabs/pair/<a>/<b>`. A tab's name is 8 random hex digits drawn at its login.
// - **One tab keeps the door**, as the door's responder, waiting on the relay's doorbell; a tab
//   that logs in calls in as the initiator and rings. Heard by nobody within `FIND_MS`, it keeps
//   the door itself. Its first link decides its run: the tab that keeps the door first runs the
//   mesh, every tab that called in joins it (its run waits for the keeper's contact).
// - **Pair rooms after.** The keeper keeps the roster (its own name first, then each tab in the
//   order it came in) and sends it over every link; each tab meets every other in their pair room,
//   so every two tabs are linked directly and none carries another's frames.
// - **The door moves** when its keeper's link closes: the first tab of the roster still here (this
//   one, or one it is linked to) takes it, at once; the others are linked to it already. A tab
//   that comes in after the tab running the mesh closed is linked with the others, and its boxes
//   join through the new keeper's box 0: every tab's box 0 is its place's reachable box (decision 0062).
// - **Two at once.** Two tabs that log in within `FIND_MS` of each other with no keeper both keep a
//   door, alone. A tab keeping the door alone checks it, `CHECKS` times at random moments in its
//   first seconds, by calling in for `CHECK_MS`; heard by another keeper, it is that keeper's
//   caller, and its run, alone so far, starts again to join that keeper's mesh.
// - **Frames.** Each tab's run has one edge at its Internet (0058); the page sends each frame it
//   hands out over the link that leads to its destination MAC (learnt from the frames each link
//   brings), and broadcasts and unknown destinations over every link. A frame that came in over a
//   link goes to the run only, never to another link.
// - **How a tab's boxes get into the mesh** (decision 0064): every tab's box 0 is entered by the
//   tab's owner key, and its other boxes by box 0's invites, so a tab needs nothing of another but
//   a box to reach. The joining tab asks the keeper over `owner` for none of its invites
//   (`boxes: 0`), and the keeper's run answers with its box 0's contact alone, whether its tab
//   founded the mesh or joined it (decision 0062).
// - **The rooms come from the key, whatever its source** (decision 0064): `root` is made from the
//   owner key's signaller root (`passkey.ts`), so the door is one per key, not per passkey.

import { Binding, Role, homeLabel, pairRoom, type CredentialBundle, type PasskeyRoot } from '@siggy/client';

import type { Action, FromRun, ToRun } from './protocol.js';
import { SignallerMeeting, type SignallerSettings, type SignallerState } from './signaller.js';
import { linkChannels } from './tabs.js';

/** The application the passkey's rooms are derived under (specs/passkey-keys.md §4). */
export const APP = 'bramble-tabs';
/** The door: the application's home room, one per passkey. */
export const DOOR = homeLabel(APP, 'door');
/** How long a tab that logs in calls at the door before it takes nobody to keep it. */
export const FIND_MS = 5_000;
/** A tab keeping the door alone checks it this many times, at random moments in this span after it took it, each a call this long. */
const CHECKS = 2;
const CHECK_SPAN_MS: [number, number] = [2_000, 16_000];
const CHECK_MS = 4_000;
/** A call that was answered but did not become a link within this is made again. */
const ANSWERED_MS = 75_000;
/** A pair meeting that did not become a link within this is given up, until the next roster. */
const PAIR_MS = 90_000;
/** How long a capability minted for a meeting is valid (specs/passkey-keys.md §3: an hour to a day). */
const CAPABILITY_S = 3_600;
/** Bytes waiting in a channel past which a frame is dropped (as tabs.ts). */
const BUFFERED_MAX = 1 << 20;
const KEEP_EVENTS = 100;
/** How often a tab tells the tabs it is linked to which objects its boxes hold (decision 0062), in ms; and the most hashes it tells. */
const HELD_EVERY_MS = 2_000;
const HELD_MAX = 1_000;
/** How old the last word of a linked tab on what it holds may be and still count: two of its tellings and a second. */
const HELD_FRESH_MS = 2 * HELD_EVERY_MS + 1_000;
/**
 * How long after a tab that held copies closed the copies are said to wait for its share (decision
 * 0063): its boxes' share moves once the others see them `down`, at once if the tab said it was
 * leaving, 15 s after their last beat if it vanished; then a few seconds for the copies to arrive.
 */
const CLOSED_SHARE_MS = 20_000;
const now = () => Math.round(performance.now());

/** What the tab's page gives the door: its run, started when the door decides, and what goes to it. */
export interface DoorHooks {
  /** Starts this tab's linked run: its own mesh (`host`) or to join the keeper's (`join`); again on a demotion. */
  run(role: 'host' | 'join'): void;
  toRun(m: ToRun): void;
  act(a: Action): void;
  /** The boxes of a run's start: how many invites a joining tab asks for. */
  boxes: number;
  /** The objects this tab's boxes that are on and members hold a copy of, by hash (decision 0062). */
  held(): string[];
  changed(): void;
}

/** One link to another tab, as the checks and the line read it. */
export interface LinkState {
  /** The other tab's name, once its first line came. */
  other: string | null;
  /** How it was met: this tab called at the door, kept the door, or met in a pair room. */
  via: 'called' | 'kept' | 'pair';
  state: 'meeting' | 'open' | 'closed';
  opened: number | null;
  sent: number;
  received: number;
  dropped: number;
}

/** The door as this tab stands at it. */
export interface DoorState {
  /** This tab's name, and the passkey's fingerprint for the application (the same in every tab of the passkey). */
  tab: string;
  fingerprint: string;
  /** What this tab does at the door now. */
  phase: 'calling' | 'keeping' | 'checking' | 'in';
  /** Who keeps the door, as this tab knows; the roster the keeper sent (or keeps). */
  keeper: string | null;
  roster: string[];
  /** This tab's run: the mesh's first (`founder`), or joined to the keeper's; null before the door decided. */
  mesh: 'founder' | 'joined' | null;
  links: LinkState[];
  /** The meeting at the door, calling or keeping; pair meetings under way. */
  door: SignallerState | null;
  pairs: string[];
  /** Wall ms of this page: the login began, the door decided this tab's run, the first link, this tab took the door. */
  times: { login: number; decided: number | null; firstLink: number | null; kept: number | null };
  /** Checks made while keeping the door alone; whether a check found another keeper. */
  checks: number;
  demoted: boolean;
  /** A tab that joined: given the keeper's contact and invites. */
  entry: 'given' | null;
  /**
   * The replication indicator (decision 0062): every object this tab's boxes hold has a copy at
   * another place that is up, an open tab (`replicated`), or some are only here (`starved`: `only`
   * of `mine`, because no other tab is open, a tab that held copies closed in the last
   * `CLOSED_SHARE_MS`, or the copies are still on their way). Null when there is nothing to say: no
   * run yet, or nothing held.
   */
  replication: { state: 'replicated' | 'starved'; mine: number; only: number; why: 'alone' | 'closed' | 'moving' | null } | null;
  events: string[];
}

type Line = { tab: { id: string; keeper: boolean } } | { roster: string[] } | { want: 'invites'; boxes: number } | { mesh: { contact: string; invites: string[] } } | { held: string[] };

class Link {
  readonly s: LinkState = { other: null, via: 'pair', state: 'meeting', opened: null, sent: 0, received: 0, dropped: 0 };
  private readonly frames: RTCDataChannel;
  private readonly owner: RTCDataChannel;

  constructor(
    readonly pc: RTCPeerConnection,
    via: LinkState['via'],
    private readonly door: Door,
  ) {
    this.s.via = via;
    const { frames, owner } = linkChannels(pc);
    this.frames = frames;
    this.owner = owner;
    frames.onmessage = (e) => {
      this.s.received += 1;
      door.frameIn(this, new Uint8Array(e.data as ArrayBuffer));
    };
    const opened = () => {
      if (frames.readyState !== 'open' || owner.readyState !== 'open' || this.s.state !== 'meeting') return;
      this.s.state = 'open';
      this.s.opened = now();
      door.opened(this);
    };
    frames.onopen = opened;
    owner.onopen = opened;
    owner.onmessage = (e) => door.line(this, String(e.data));
    const closed = () => {
      if (this.s.state === 'closed') return;
      const was = this.s.state;
      this.s.state = 'closed';
      pc.close();
      door.closed(this, was === 'open');
    };
    frames.onclose = closed;
    owner.onclose = closed;
    // A listener: the signaller's SDK sets the handler properties of a connection it makes.
    pc.addEventListener('connectionstatechange', () => {
      if (pc.connectionState === 'failed' || pc.connectionState === 'closed') closed();
    });
  }

  get open(): boolean {
    return this.s.state === 'open';
  }

  say(line: Line): void {
    if (this.owner.readyState === 'open') this.owner.send(JSON.stringify(line));
  }

  send(f: Uint8Array): void {
    if (this.frames.readyState !== 'open' || this.frames.bufferedAmount > BUFFERED_MAX) {
      this.s.dropped += 1;
      return;
    }
    this.frames.send(f as Uint8Array<ArrayBuffer>);
    this.s.sent += 1;
  }

  close(): void {
    this.pc.close();
  }
}

const macOf = (f: Uint8Array, at: number) => (f.length >= at + 6 ? Array.from(f.subarray(at, at + 6), (b) => b.toString(16).padStart(2, '0')).join(':') : null);

export class Door {
  readonly state: DoorState;
  private links: Link[] = [];
  /** The meeting at the door (calling, checking or keeping), and the pair meetings by the other tab's name. */
  private doorMeeting: SignallerMeeting | null = null;
  private pairs = new Map<string, { meeting: SignallerMeeting; timer: ReturnType<typeof setTimeout> }>();
  private timer: ReturnType<typeof setTimeout> | null = null;
  private checkTimers: ReturnType<typeof setTimeout>[] = [];
  /** Which link leads to a MAC, learnt from the frames each link brings. */
  private macs = new Map<string, Link>();
  private inbound: Uint8Array[] = [];
  private flushing = false;
  /** The keeper: the asks for invites waiting, and the one its run is answering. A joining tab: whether it was given its invites. */
  private asks: Link[] = [];
  private asking: Link | null = null;
  private given = false;
  private asked = false;
  /** What each linked tab said its boxes hold (decision 0062), and the timer that says this tab's. */
  private heldBy = new Map<Link, { held: Set<string>; at: number }>();
  private heldTimer: ReturnType<typeof setInterval>;
  /** When an open tab that had said its boxes held copies last closed, wall ms of this page. */
  private closedAt: number | null = null;

  constructor(
    /** The passkey's root: in this page's memory only (decision 0061), never stored. */
    private readonly root: PasskeyRoot,
    fingerprint: string,
    private readonly settings: SignallerSettings,
    private readonly hooks: DoorHooks,
    login: number,
  ) {
    const tab = Array.from(crypto.getRandomValues(new Uint8Array(4)), (b) => b.toString(16).padStart(2, '0')).join('');
    this.state = { tab, fingerprint, phase: 'calling', keeper: null, roster: [], mesh: null, links: [], door: null, pairs: [], times: { login, decided: null, firstLink: null, kept: null }, checks: 0, demoted: false, entry: null, replication: null, events: [] };
    this.heldTimer = setInterval(() => this.tellHeld(), HELD_EVERY_MS);
  }

  /** The relay the tabs meet through. */
  get relay(): string {
    return this.settings.relay ?? '';
  }

  /** Begins at the door: a call, then the door kept if nobody answers. */
  start(): void {
    this.call('find');
  }

  close(): void {
    if (this.timer) clearTimeout(this.timer);
    clearInterval(this.heldTimer);
    for (const t of this.checkTimers) clearTimeout(t);
    this.doorMeeting?.stop();
    for (const p of this.pairs.values()) {
      clearTimeout(p.timer);
      p.meeting.stop();
    }
    for (const l of this.links) l.close();
    this.root.destroy();
  }

  private event(text: string): void {
    this.state.events.push(`${now()} ${text}`);
    if (this.state.events.length > KEEP_EVENTS) this.state.events.splice(0, this.state.events.length - KEEP_EVENTS);
  }

  private changed(): void {
    this.state.links = this.links.map((l) => l.s);
    this.state.door = this.doorMeeting?.state ?? null;
    this.state.pairs = [...this.pairs.keys()];
    this.hooks.changed();
  }

  private openLinks(): Link[] {
    return this.links.filter((l) => l.open);
  }

  /** This tab's credentials for one role of the room labelled `label`: minted from the root for each driver, its room's keys wiped after. */
  private mint(label: string, role: Role): () => CredentialBundle {
    return () => {
      const room = this.root.room(label);
      try {
        return room.bundle(role, Math.floor(Date.now() / 1000) + CAPABILITY_S, { relays: [{ binding: Binding.HttpsWs, baseUrl: this.settings.relay! }] });
      } finally {
        room.destroy();
      }
    };
  }

  private meeting(label: string, role: Role, via: LinkState['via'], rings: number): SignallerMeeting {
    return new SignallerMeeting(
      this.mint(label, role),
      this.settings,
      (pc) => {
        this.links.push(new Link(pc, via, this));
        this.changed();
      },
      () => this.changed(),
      rings,
    );
  }

  // ---- at the door ----

  /** Calls at the door: to find a keeper after the login, or to check that no other tab keeps one too. */
  private call(why: 'find' | 'check'): void {
    if (this.timer) clearTimeout(this.timer);
    this.doorMeeting?.stop();
    this.state.phase = why === 'find' ? 'calling' : 'checking';
    const m = this.meeting(DOOR, Role.Initiator, 'called', why === 'find' ? 2 : 1);
    this.doorMeeting = m;
    m.start();
    this.event(why === 'find' ? 'calling at the door' : `checking the door (${this.state.checks})`);
    this.timer = setTimeout(
      () => {
        if (this.doorMeeting !== m) return;
        if (m.state.contact !== null) {
          // Someone keeps the door and answered: the link follows, or the call is made again.
          this.event('answered at the door');
          this.timer = setTimeout(() => this.doorMeeting === m && this.state.phase !== 'in' && this.call('find'), ANSWERED_MS);
          return;
        }
        m.stop();
        this.keep();
      },
      why === 'find' ? FIND_MS : CHECK_MS,
    );
    this.changed();
  }

  /** Keeps the door: the door's responder, waiting on the doorbell for the next tab. */
  private keep(): void {
    if (this.timer) clearTimeout(this.timer);
    this.doorMeeting?.stop();
    const first = this.state.times.kept === null;
    this.state.phase = 'keeping';
    this.state.keeper = this.state.tab;
    this.state.times.kept ??= now();
    if (this.state.mesh === null) this.decide('founder');
    // The roster: this tab first, then the tabs it is linked to, in the order they were in.
    const here = new Set(this.openLinks().map((l) => l.s.other));
    this.state.roster = [this.state.tab, ...this.state.roster.filter((t) => here.has(t)), ...[...here].filter((t): t is string => t !== null && !this.state.roster.includes(t))];
    const m = this.meeting(DOOR, Role.Responder, 'kept', 0);
    this.doorMeeting = m;
    m.start();
    this.event('keeping the door');
    this.tellRoster();
    // Alone at the door: another tab may have taken it at the same moment. Checked a few times.
    if (first && this.openLinks().length === 0) {
      for (let k = 0; k < CHECKS; k++) {
        const [a, b] = CHECK_SPAN_MS;
        this.checkTimers.push(setTimeout(() => this.check(), a + Math.random() * (b - a)));
      }
    }
    this.changed();
  }

  private check(): void {
    // Only alone, keeping, with nobody calling at this moment.
    if (this.state.phase !== 'keeping' || this.openLinks().length > 0 || this.doorMeeting?.state.contact !== null) return;
    this.state.checks += 1;
    this.call('check');
  }

  private decide(mesh: 'founder' | 'joined'): void {
    this.state.mesh = mesh;
    this.state.times.decided ??= now();
    this.event(mesh === 'founder' ? 'this tab runs the mesh' : 'this tab joins the keeper’s mesh');
    this.hooks.run(mesh === 'founder' ? 'host' : 'join');
  }

  // ---- links ----

  opened(link: Link): void {
    this.state.times.firstLink ??= now();
    const keeping = this.state.phase === 'keeping';
    link.say({ tab: { id: this.state.tab, keeper: keeping } });
    // The roster to every new link, whose first line may have come before both its channels opened.
    if (keeping) link.say({ roster: this.state.roster });
    if (link.s.via === 'kept') {
      // A tab came in: the door is kept for the next one, with a new driver (the SDK's session ended at the handover).
      this.doorMeeting?.start();
    } else if (link.s.via === 'called') {
      if (this.timer) clearTimeout(this.timer);
      this.doorMeeting?.stop();
      this.doorMeeting = null;
      this.state.phase = 'in';
      for (const t of this.checkTimers) clearTimeout(t);
      // A tab that ran its mesh alone, and found another keeper by checking, joins that one's instead.
      if (this.state.mesh === 'founder' && this.openLinks().length === 1) {
        this.state.demoted = true;
        this.state.mesh = null;
        this.event('another tab keeps the door: this one joins its mesh');
      }
      if (this.state.mesh === null) this.decide('joined');
      if (link.s.other) this.enter(link);
    }
    this.changed();
  }

  closed(link: Link, wasOpen: boolean): void {
    this.links = this.links.filter((l) => l !== link);
    if (wasOpen && this.heldBy.get(link)?.held.size) this.closedAt = now();
    this.heldBy.delete(link);
    for (const [mac, l] of this.macs) if (l === link) this.macs.delete(mac);
    if (this.asking === link) {
      this.asking = null;
      this.pump();
    }
    this.asks = this.asks.filter((l) => l !== link);
    const gone = link.s.other;
    if (wasOpen && gone) {
      this.event(`tab ${gone} is gone`);
      if (this.state.phase === 'keeping') {
        this.state.roster = this.state.roster.filter((t) => t !== gone);
        this.tellRoster();
      } else if (gone === this.state.keeper) {
        // The keeper is gone: the first tab of the roster still here keeps the door.
        const here = new Set([this.state.tab, ...this.openLinks().map((l) => l.s.other)]);
        const roster = this.state.roster.filter((t) => t !== gone);
        if (!roster.includes(this.state.tab)) roster.push(this.state.tab);
        this.state.roster = roster;
        const next = roster.find((t) => here.has(t)) ?? this.state.tab;
        this.state.keeper = next;
        this.event(`the door moves to ${next === this.state.tab ? 'this tab' : `tab ${next}`}`);
        if (next === this.state.tab) this.keep();
        else if (this.state.mesh === 'joined' && !this.given) {
          // Still waiting for invites: asked of the new keeper.
          this.asked = false;
          const to = this.openLinks().find((l) => l.s.other === next);
          if (to) this.enter(to);
        }
      }
    }
    this.changed();
  }

  line(link: Link, text: string): void {
    let l: Line;
    try {
      l = JSON.parse(text) as Line;
    } catch {
      return;
    }
    if ('tab' in l && typeof l.tab?.id === 'string' && /^[0-9a-f]{8}$/.test(l.tab.id)) {
      link.s.other = l.tab.id;
      const p = this.pairs.get(l.tab.id);
      if (p) {
        clearTimeout(p.timer);
        p.meeting.stop();
        this.pairs.delete(l.tab.id);
      }
      if (l.tab.keeper && this.state.phase !== 'keeping') this.state.keeper = l.tab.id;
      if (this.state.phase === 'keeping' && !this.state.roster.includes(l.tab.id)) {
        this.state.roster.push(l.tab.id);
        this.tellRoster();
      }
      if (link.s.via === 'called') this.enter(link);
    } else if ('roster' in l && Array.isArray(l.roster) && this.state.phase !== 'keeping') {
      this.heardRoster(l.roster.filter((t): t is string => typeof t === 'string' && /^[0-9a-f]{8}$/.test(t)).slice(0, 16));
    } else if ('want' in l && l.want === 'invites' && this.state.phase === 'keeping') {
      // Every tab's box 0 is its place's reachable box (decision 0062): the keeper's run answers, the
      // founding tab's or one that joined, once its box 0 is a member.
      this.asks.push(link);
      this.pump();
    } else if ('held' in l && Array.isArray(l.held)) {
      this.heldBy.set(link, { held: new Set(l.held.filter((h): h is string => typeof h === 'string' && /^[0-9a-f]{64}$/.test(h)).slice(0, HELD_MAX)), at: now() });
      this.weighReplication();
    } else if ('mesh' in l && typeof l.mesh?.contact === 'string' && Array.isArray(l.mesh.invites) && this.state.mesh === 'joined' && !this.given) {
      this.given = true;
      this.state.entry = 'given';
      this.hooks.act({ kind: 'mesh', contact: l.mesh.contact, invites: l.mesh.invites.filter((x): x is string => typeof x === 'string').slice(0, 8) });
      this.event('given the keeper’s contact and invites');
    }
    this.changed();
  }

  /** Tells every linked tab which objects this tab's boxes hold, and weighs its replication. */
  private tellHeld(): void {
    if (this.state.mesh === null) return;
    const held = this.hooks.held().slice(0, HELD_MAX);
    for (const l of this.openLinks()) l.say({ held });
    this.weighReplication();
    this.changed();
  }

  /**
   * Whether every object this tab's boxes hold has a copy at another place that is up, an open
   * tab (decision 0062): the store's rule, two copies at two places, met from this tab's side. From
   * what the boxes printed (`stored`, `replicated`, `dropped`) and what the open tabs said theirs
   * hold; weighed again whenever the state is read, with what this tab's boxes hold then. It comes
   * true some seconds after a copy is put or a tab joins, and after a tab that held copies closed,
   * some seconds after it if it said it was leaving and about 15 s more if it vanished (decision
   * 0063: its share moves once its boxes are seen `down`).
   */
  weighReplication(): void {
    if (this.state.mesh === null) return;
    const mine = this.hooks.held();
    if (mine.length === 0) {
      this.state.replication = null;
      return;
    }
    const open = this.openLinks();
    const there = new Set<string>();
    // Only what an open tab said lately: a tab that has just closed may still look open for a while.
    for (const l of open) {
      const said = this.heldBy.get(l);
      if (said && now() - said.at <= HELD_FRESH_MS) for (const h of said.held) there.add(h);
    }
    const only = mine.filter((h) => !there.has(h)).length;
    const closedLately = this.closedAt !== null && now() - this.closedAt < CLOSED_SHARE_MS;
    const why = only === 0 ? null : open.length === 0 ? 'alone' : closedLately ? 'closed' : 'moving';
    this.state.replication = { state: only === 0 ? 'replicated' : 'starved', mine: mine.length, only, why };
  }

  private tellRoster(): void {
    for (const l of this.openLinks()) l.say({ roster: this.state.roster });
  }

  /** The keeper's roster: every tab in it that this one is not linked to is met in their pair room. */
  private heardRoster(roster: string[]): void {
    this.state.roster = roster;
    const linked = new Set(this.openLinks().map((l) => l.s.other));
    for (const t of roster) {
      if (t === this.state.tab || linked.has(t) || this.pairs.has(t)) continue;
      const { label, role } = pairRoom(APP, this.state.tab, t);
      const meeting = this.meeting(label, role, 'pair', 1);
      const timer = setTimeout(() => {
        meeting.stop();
        this.pairs.delete(t);
        this.event(`no link with tab ${t} in their pair room`);
        this.changed();
      }, PAIR_MS);
      this.pairs.set(t, { meeting, timer });
      meeting.start();
      this.event(`meeting tab ${t} in its pair room`);
    }
  }

  // ---- how a tab's boxes get into the mesh (T5's seam) ----
  //
  // The tab that joined asks the keeper over `owner` once, and the keeper's run answers with its
  // box 0's contact, one asking tab at a time, whether its tab founded the mesh or joined it
  // (decision 0062: every tab's box 0 is a way in). The tab's boxes are entered by its own owner
  // key (decision 0064), so it asks for no invites (`boxes: 0`); 0058's `?tabs=` link still does.

  /** A tab that joins asks the keeper it called for invites, once. */
  private enter(link: Link): void {
    if (this.state.mesh !== 'joined' || this.given || this.asked) return;
    this.asked = true;
    link.say({ want: 'invites', boxes: this.hooks.boxes });
  }

  /** The keeper: the next tab's ask goes to its run when the last one was answered. */
  private pump(): void {
    if (this.asking || this.asks.length === 0) return;
    this.asking = this.asks.shift()!;
    this.hooks.act({ kind: 'invites', boxes: this.hooks.boxes });
  }

  // ---- frames ----

  /** What the run sent: frames handed out at its edge, or its box 0's invites for the tab asking. */
  fromRun(m: FromRun): void {
    if (m.type === 'mesh') {
      this.asking?.say({ mesh: { contact: m.contact, invites: m.invites } });
      this.asking = null;
      this.pump();
      return;
    }
    if (m.type !== 'edge') return;
    const open = this.openLinks();
    for (const f of m.frames) {
      const dst = f.length >= 6 && (f[0]! & 1) === 0 ? macOf(f, 0) : null;
      const to = dst ? this.macs.get(dst) : undefined;
      if (to?.open) to.send(f);
      else for (const l of open) l.send(f);
    }
  }

  frameIn(link: Link, f: Uint8Array): void {
    const src = macOf(f, 6);
    if (src) this.macs.set(src, link);
    // Before the door decided this tab's run, there is no linked run to take them.
    if (this.state.mesh === null) return;
    this.inbound.push(f);
    if (!this.flushing) {
      this.flushing = true;
      queueMicrotask(() => {
        this.flushing = false;
        this.hooks.toRun({ type: 'edge', frames: this.inbound.splice(0) });
      });
    }
  }
}
