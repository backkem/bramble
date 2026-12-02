// The machine room's records (decision 0038): what the drawer shows of the run, folded from what
// the run already reports, and bounded. Nothing here is decided by the page: a device exists
// because the simulator journalled `device-added` for it (or the run made it), a box links to
// another because it printed `link-up` for that node, a tunnel is a box's because it printed
// `tunnel-add`, a replica's address is the one its box's `replica-start` gave, and the app subnet
// is the box's `appnet-net`. A console line is what the box printed or what was typed to it.

import type { Frame, Line, Said } from './protocol.js';
import { WAN, front, router, segment, systemSegment, type World } from './world.js';

/** What the console keeps of each box, the newest; the frames the Packets list keeps; the devices remembered. */
export const ROOM_KEEP = { said: 400, packets: 200, devices: 64 } as const;

/** A line in a box's console: as `Said`, and `quiet` for the page's own `map` and its answer (shown on asking), or a note from the page itself (`note`). */
export interface Shown {
  at: number;
  rec: Said['rec'] | 'note';
  text: string;
  by?: 'page' | 'you';
  held?: boolean;
  quiet?: boolean;
}

/** One box as its own lines tell it, beyond what the reader keeps. */
export interface BoxRoom {
  /** `appnet-net`: its app subnet and its router's transit address. */
  appnet: { subnet: string; transit: string } | null;
  /** `listening`: the addresses its node listens on. */
  listening: string[];
  /** `link-up` and `link-down`, by the other node's id: its link to that node now. */
  links: Map<string, { up: boolean; dir: string; remote: string; reason: string; at: number }>;
  /** `tunnel-add`, `tunnel`, `tunnel-state`, `tunnel-remove`, by tunnel name: its router's tunnels as it asked for them and heard of them. */
  tunnels: Map<string, { id: string; local: string; peers: string; state: string; peer: string; at: number }>;
  /** `path`, by node id: how its traffic reaches a member at another place. */
  paths: Map<string, { via: string; tunnel: string; relay: string }>;
  /** `replica-start`, `replica-ready`, `replica-stop`, `replica-failed`, by replica: the replicas it runs. */
  replicas: Map<string, { address: string; state: string }>;
  /** `front-take` / `front-change` (its address, MAC, names) until `front-release`. */
  front: { address: string; mac: string; names: string } | null;
}

const emptyBox = (): BoxRoom => ({ appnet: null, listening: [], links: new Map(), tunnels: new Map(), paths: new Map(), replicas: new Map(), front: null });

/** A device the simulator runs, as its events say. */
export interface DeviceRoom {
  /** The component it runs, by the page's key (`bramble-node`, `router`, ...). */
  component: string;
  state: 'on' | 'stopped' | 'removed';
  /** For a device a box made through its fabric: the box. */
  owner: number | null;
}

export class Room {
  readonly boxes: BoxRoom[];
  readonly devices = new Map<string, DeviceRoom>();
  /** Every link of the network by index, as the run last said; whether each is up, by name (`link-changed`). */
  links: string[] = [];
  readonly linkUp = new Map<string, boolean>();
  /** Each box's console, the newest last. */
  readonly said: Shown[][];
  /** The Packets list: the newest frames read, the newest last. */
  readonly packets: Frame[] = [];
  /** The `map` lines typed to each box not yet answered, and who typed each (the node answers in order). */
  private maps: ('page' | 'you')[][];
  version = 0;

  constructor(private readonly world: World) {
    this.boxes = world.boxes.map(emptyBox);
    this.said = world.boxes.map(() => []);
    this.maps = world.boxes.map(() => []);
    // What the run makes itself (run.ts): the switches, the home routers, the visitors, and each
    // box with its segments when it is made.
    this.devices.set(WAN, { component: 'switch', state: 'on', owner: null });
    for (const s of world.sites) {
      this.devices.set(s.lan, { component: 'switch', state: 'on', owner: null });
      this.devices.set(s.gw, { component: 'router', state: 'on', owner: null });
    }
    for (const v of world.visitors) this.devices.set(v.device, { component: 'bramble-client', state: 'on', owner: null });
  }

  private boxOf(device: string): number {
    return this.world.boxes.findIndex((b) => b.device === device);
  }
  /** The box whose fabric made `device` (its router, a replica on its segment, its front), or -1. */
  ownerOf(device: string): number {
    return this.world.boxes.findIndex((_, i) => device === router(i) || device === front(i) || device.startsWith(`${segment(i)}-`) || device === segment(i) || device === systemSegment(i));
  }

  /** The run's lines of one step. */
  lines(ls: Line[]): void {
    for (const l of ls) this.line(l);
  }

  private line(l: Line): void {
    const f = l.f;
    if (l.rec === 'event') {
      if (l.kind === 'device-added') {
        this.devices.set(l.device, { component: f.component ?? '?', state: 'on', owner: this.ownerOf(l.device) >= 0 ? this.ownerOf(l.device) : null });
        this.version += 1;
        this.bound();
      } else if (l.kind === 'device-stopped' || l.kind === 'device-started' || l.kind === 'device-removed') {
        const d = this.devices.get(l.device);
        if (d) d.state = l.kind === 'device-started' ? 'on' : l.kind === 'device-stopped' ? 'stopped' : 'removed';
        // A box that stops runs nothing and links to nobody: what it said goes with it (the run
        // stops its replicas and its front with it), and it says it again when it boots.
        const i = this.boxOf(l.device);
        if (i >= 0 && l.kind === 'device-stopped') Object.assign(this.boxes[i]!, emptyBox());
        this.version += 1;
      } else if (l.kind === 'link-changed' && f.link && f.up !== undefined) {
        this.linkUp.set(f.link, f.up === 'true');
        this.version += 1;
      }
      return;
    }
    const i = this.boxOf(l.device);
    if (i < 0) return;
    const b = this.boxes[i]!;
    switch (l.kind) {
      case 'booted':
        // What it held in memory is gone; it says it again as it boots.
        Object.assign(b, emptyBox());
        this.maps[i] = [];
        break;
      case 'listening':
        if (f.address && !b.listening.includes(f.address + (f.for ? ` ${f.for}` : ''))) b.listening.push(f.address + (f.for ? ` ${f.for}` : ''));
        if (b.listening.length > 8) b.listening.shift();
        break;
      case 'appnet-net':
        b.appnet = { subnet: f.subnet ?? '', transit: f.transit ?? '' };
        break;
      case 'link-up':
        if (f.peer) b.links.set(f.peer, { up: true, dir: f.dir ?? '', remote: f.remote ?? '', reason: '', at: l.at });
        break;
      case 'link-down':
        if (f.peer) b.links.set(f.peer, { up: false, dir: b.links.get(f.peer)?.dir ?? '', remote: b.links.get(f.peer)?.remote ?? '', reason: f.reason ?? '', at: l.at });
        break;
      case 'tunnel-add':
        if (f.name) b.tunnels.set(f.name, { id: f.id ?? '', local: f.local ?? '', peers: f.peers ?? '', state: 'asked for', peer: '', at: l.at });
        break;
      case 'tunnel':
      case 'tunnel-state': {
        const t = f.name ? b.tunnels.get(f.name) : undefined;
        if (t) {
          t.state = f.change ?? f.state ?? t.state;
          if (f.peer) t.peer = f.peer;
          t.at = l.at;
        }
        break;
      }
      case 'tunnel-remove':
        if (f.name) b.tunnels.delete(f.name);
        break;
      case 'path':
        if (f.peer) b.paths.set(f.peer, { via: f.via ?? '', tunnel: f.tunnel ?? '', relay: f.relay ?? '' });
        break;
      case 'replica-start':
        if (f.replica) b.replicas.set(f.replica, { address: f.address ?? '', state: 'starting' });
        break;
      case 'replica-ready': {
        const r = f.replica ? b.replicas.get(f.replica) : undefined;
        if (r) r.state = 'ready';
        else if (f.replica) b.replicas.set(f.replica, { address: f.address ?? '', state: 'ready' });
        break;
      }
      case 'replica-stop':
      case 'replica-failed':
        if (f.replica) b.replicas.delete(f.replica);
        break;
      case 'front-take':
      case 'front-change':
        b.front = { address: f.address ?? b.front?.address ?? '', mac: f.mac ?? b.front?.mac ?? '', names: f.names ?? b.front?.names ?? '' };
        break;
      case 'front-release':
        b.front = null;
        break;
      default:
        return;
    }
    // Bounded by the world: at most one entry per member and per pair tunnel; a box runs a few replicas.
    for (const m of [b.links, b.tunnels, b.paths, b.replicas] as Map<string, unknown>[]) while (m.size > 16) m.delete(m.keys().next().value!);
    this.version += 1;
  }

  /** A device stopped or removed, among the oldest, goes when more are remembered than ROOM_KEEP.devices. */
  private bound(): void {
    if (this.devices.size <= ROOM_KEEP.devices) return;
    for (const [name, d] of this.devices) {
      if (d.state !== 'on') {
        this.devices.delete(name);
        if (this.devices.size <= ROOM_KEEP.devices) return;
      }
    }
  }

  /** A box made by the run: its node and its two segments. */
  made(i: number): void {
    const d = this.world.boxes[i]!.device;
    if (this.devices.get(d)?.state === 'on') return;
    this.devices.set(d, { component: 'bramble-node', state: 'on', owner: null });
    this.devices.set(segment(i), { component: 'switch', state: 'on', owner: i });
    this.devices.set(systemSegment(i), { component: 'switch', state: 'on', owner: i });
  }

  /** The boxes' lines as printed and typed, of one step. */
  heard(said: Said[]): void {
    for (const s of said) {
      const shown: Shown = { at: s.at, rec: s.rec, text: s.text, ...(s.by ? { by: s.by } : {}), ...(s.held ? { held: true } : {}) };
      const maps = this.maps[s.box]!;
      // The page asks every member `map` every 2 s; that and its answer are quiet (shown on asking).
      if (s.rec === 'in' && s.text === 'map' && !s.held) {
        maps.push(s.by ?? 'page');
        if (maps.length > 16) maps.shift();
        if (s.by === 'page') shown.quiet = true;
      } else if (s.rec === 'out' && s.text.startsWith('reply command=map ')) {
        if (maps.shift() === 'page') shown.quiet = true;
      }
      this.push(s.box, shown);
    }
  }

  /** A line in box `box`'s console. */
  push(box: number, shown: Shown): void {
    const c = this.said[box];
    if (!c) return;
    c.push(shown);
    if (c.length > ROOM_KEEP.said) c.splice(0, c.length - ROOM_KEEP.said);
    this.version += 1;
  }

  /** Frames read for the Packets list. */
  frames(packets: Frame[]): void {
    if (!packets.length) return;
    this.packets.push(...packets);
    if (this.packets.length > ROOM_KEEP.packets) this.packets.splice(0, this.packets.length - ROOM_KEEP.packets);
    this.version += 1;
  }
  /** The Packets list starts again (its filter changed). */
  clearPackets(): void {
    this.packets.length = 0;
    this.version += 1;
  }

  /** What the page keeps here, for the rest check. */
  kept(): { said: number; packets: number; devices: number } {
    return { said: this.said.reduce((n, c) => n + c.length, 0), packets: this.packets.length, devices: this.devices.size };
  }
}
