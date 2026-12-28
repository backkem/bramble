// The network the page runs, as data: places, boxes, visitors and the app, with every address
// and config key derived from them here and nowhere else in the page.
//
// It is a copy of what the scenario harness builds for the noticeboard and front scenarios
// (`scenarios/src/sites.rs`, decisions 0026, 0028 and 0030): two places, each a LAN behind a
// home router, the routers joined by a switch that stands for the Internet; box 0 reachable
// through its home router's port forward, every other box joining with box 0 as its contact;
// site labels; the app network, the store over HTTP, the layer 7 router and a front on every
// box; the image `board:1` and the Deployment of `scenarios/tests/front.rs`, with its LAN name.
// Decision 0024 asks that the harness and the page read one description; decision 0029 says what
// that description should be. Until then a change to the harness's network is made here too.
//
// Where the page differs from the harness, it says so: the boxes' keys are their own (the
// harness fixes them; here box 0's node id is read from its `booted` line before the others are
// made, since their contact names it), a box may be added by the person (`WORLD.boxes` with
// `added`), and there is no owner's client: the owner only types on box 0.
//
// What the shelf needs to draw is here as well (a box's name and its drawing), so another place,
// another box or another app is a change to this file, not to the drawing code.

import type { Ground } from './ground.js';

/** A place: one LAN behind one home router, on the Internet. */
export interface Site {
  /** The LAN switch's device name. */
  lan: string;
  /** The home router's device name. */
  gw: string;
  /** The site label every box here states in its facts (decision 0026): a DNS label. */
  label: string;
  /** What the page calls the place. */
  place: string;
}

/** The drawing a box gets on the shelf (the target's kinds, and a plain one). */
export type Drawing = 'mini' | 'board' | 'tower' | 'plain';

/** A box: a composed `bramble-node` device. */
export interface Box {
  /** The device's name, `n<i>`; also the key of its router `r<i>`, app segment `a<i>`, system segment `s<i>` and front `f<i>`. */
  device: string;
  /** What the page calls it. */
  name: string;
  drawing: Drawing;
  /** Index into `WORLD.sites`. */
  site: number;
  /**
   * Made by the person (Add a box), not at the start. Its kind is data: today every added
   * device is a plain box; labels for a phone or a tab are rung O5's.
   */
  added?: { kind: 'box' };
}

/**
 * A visitor's device (`bramble-client`) on a place's LAN, configured with an IPv4 address and
 * nothing else (decision 0030's `v<k>`): it knows the app by its LAN name alone.
 */
export interface Visitor {
  device: string;
  site: number;
}

export interface App {
  /** The Deployment's name, and the bucket the board is kept in. */
  name: string;
  image: string;
  replicas: number;
  /** Its LAN name, `<lanName>.local`: the annotation `bramble/lan-name` (decision 0030). */
  lanName: string;
}

export interface World {
  sites: Site[];
  boxes: Box[];
  visitors: Visitor[];
  app: App;
  /** The place the visitor stands at when the page opens. */
  visitorAt: number;
}

export const WORLD: World = {
  sites: [
    { lan: 'lan0', gw: 'gw0', label: 'home', place: 'home' },
    { lan: 'lan1', gw: 'gw1', label: 'cabin', place: 'the cabin' },
  ],
  boxes: [
    { device: 'n0', name: 'shed', drawing: 'mini', site: 0 },
    { device: 'n1', name: 'barn', drawing: 'board', site: 0 },
    { device: 'n2', name: 'attic', drawing: 'tower', site: 1 },
    { device: 'n3', name: 'porch', drawing: 'plain', site: 1, added: { kind: 'box' } },
  ],
  visitors: [
    { device: 'v0', site: 0 },
    { device: 'v1', site: 1 },
  ],
  app: { name: 'board', image: 'board:1', replicas: 2, lanName: 'noticeboard' },
  visitorAt: 0,
};

/**
 * A linked tab's ground (decision 0058, `ground.ts`): its home routers' outside addresses and MACs,
 * its boxes' system addresses and its places' labels. Null: the page's own, the values below.
 */
let ground: Ground | null = null;
/**
 * Makes `g` this realm's ground, and the places' labels with it: the page and the run each set it
 * once, before anything reads the world. A linked tab is one place (decision 0062): its boxes all
 * at its first place, behind one home router, with one visitor, so that the store, which keeps an
 * object's copies at two places while it can, keeps them in two tabs.
 */
export function setGround(g: Ground): void {
  ground = g;
  WORLD.sites.splice(1);
  for (const b of WORLD.boxes) b.site = 0;
  WORLD.visitors.splice(0, WORLD.visitors.length, ...WORLD.visitors.filter((v) => v.site === 0));
  WORLD.visitorAt = 0;
  for (const [s, site] of WORLD.sites.entries()) site.label = g.labels[s] ?? site.label;
  // The one place is the tab: the page says so wherever it names a place.
  for (const site of WORLD.sites) site.place = 'this tab';
}

/** Whether this realm's world is a linked tab's, one place (decision 0062). */
export const linked = () => ground !== null;

// ---- addresses and config, as the harness derives them ----

/** Every cable at a place, one way (ns): the harness's `LAN_LATENCY` and `LATENCY`. */
export const LATENCY = 500_000n;
/** Each home router's cable to the Internet, one way (ns): `Sites::new`'s. */
export const INTERNET_LATENCY = 10_000_000n;
/** The ports of each place's LAN switch (16 with fronts, as the harness has them), each box's app segment and system segment. */
export const LAN_PORTS = 16;
export const SEGMENT_PORTS = 16;
// A box's system segment: bramble-box's `SYSTEM_PORTS`; a box that meets puts its meeting device and
// its HTTP edge device there (decision 0067, section 12.2).
export const SYSTEM_PORTS = 8;
/** The LAN switch port of a place's home router; a visitor `k` is on port `VISITOR_PORT + k`. The fronts take the first free ports. */
export const GW_PORT = 6;
export const VISITOR_PORT = 8;
/** The Internet switch. */
export const WAN = 'wan';
/** The node's link port, its store interface's, the layer 7 router's and the routers' tunnels'. */
export const LINK_PORT = 7000;
export const HTTP_PORT = 8080;
export const INGRESS_PORT = 80;
export const TUNNEL_PORT = 6081;
/** Each place's service address, which the owner sets (`front-set`): the harness's `SERVICE`. */
export const SERVICE = '10.0.0.250/24';
export const serviceIp = SERVICE.split('/')[0]!;
/** The app's name on a place's LAN, and the address a visitor asks for. */
export const lanName = (app: App) => `${app.lanName}.local`;
/**
 * A note's `at` is ms since the Unix epoch on the boxes' wall clock, which in the simulator is
 * 2026-01-01 at the run's start (decision 0028): `at - WALL_EPOCH_MS` is the run's own time.
 */
export const WALL_EPOCH_MS = Date.UTC(2026, 0, 1);
/**
 * A box's disk quotas in the tab (decision 0024): the disks live in the simulator's wasm32
 * memory, and wasmnet-disk-page keeps a total of 1 GiB over every disk.
 */
export const STATE_QUOTA = 64 << 20;
export const OBJECTS_QUOTA = 256 << 20;
/**
 * What an image a node supplies may import (decision 0070, section 4): what an ordinary device
 * imports, wasmnet's `ImportPolicy::devices()`, which the scenarios and `brambled` give the
 * simulator; the page binding has no name for it, so its patterns are copied here.
 */
export const DEVICE_IMPORTS = ['wasi:clocks/*', 'wasi:random/*', 'wasi:cli/*', 'wasi:io/*', 'wasi:config/store', 'wasmnet:link/*'] as const;

const hex2 = (n: number) => n.toString(16).padStart(2, '0');

/** Box `i`'s host number at its place, from 1 (the harness's `Sites::host_of`). */
export function hostOf(world: World, i: number): number {
  const s = world.boxes[i]!.site;
  return world.boxes.slice(0, i + 1).filter((b) => b.site === s).length;
}
/** The boxes at site `s`, by index. */
export const atSite = (world: World, s: number) => world.boxes.flatMap((b, i) => (b.site === s ? [i] : []));
/** The outer (public) address of site `s`'s home router. */
export const outerIp = (s: number) => ground?.outer[s] ?? `203.0.113.${s + 1}`;
/** The system address the host gives box `i` (decision 0019). */
export const systemAddress = (i: number) => ground?.system[i] ?? `fd62:7261:6d00::${(i + 1).toString(16)}`;
/** Box `i`'s node on its LAN, and its layer 7 router as its front dials it. */
export const ipv4 = (world: World, i: number) => `10.0.0.${hostOf(world, i)}`;
export const ingressAddr = (world: World, i: number) => `${ipv4(world, i)}:${INGRESS_PORT}`;
export const storeAddr = (world: World, i: number) => `[fd00:1a::${hostOf(world, i).toString(16)}]:${HTTP_PORT}`;
/** Visitor `k`'s IPv4 address on its LAN. */
export const visitorIp = (k: number) => `10.0.0.${150 + k}`;
export const segment = (i: number) => `a${i}`;
export const router = (i: number) => `r${i}`;
export const systemSegment = (i: number) => `s${i}`;
/** Box `i`'s front device, which its fabric makes while it holds its place's front. */
export const front = (i: number) => `f${i}`;
/**
 * Box `i`'s node and router ports on its place's LAN switch: `2(h-1)` and `2(h-1)+1`, as the
 * harness has them. A box the person adds comes after the fronts, which take the first free ports
 * of their LAN switch, so the run gives it the first two ports free when it is made instead
 * (`ports` of `boxConfig`).
 */
export const nodePort = (world: World, i: number) => 2 * (hostOf(world, i) - 1);
export const routerPort = (world: World, i: number) => 2 * (hostOf(world, i) - 1) + 1;

/**
 * The two devices a link joins, from its name as the simulator gives it: `<device>.<port>-
 * <device>.<port>`, with `-<n>` after it for the `n`th link between the same two ports (a
 * device's name holds no `.`, but may hold `-`). Decision 0029: O7 read these with `:` and so
 * never matched one.
 */
export function linkEnds(name: string): [string, string] {
  const m = /^([^.]+)\.\d+-([^.]+)\.\d+(?:-\d+)?$/.exec(name);
  return m ? [m[1]!, m[2]!] : ['', ''];
}

/** Box 0's contact, for every other box: its node id, system address and link port, and outer address. */
export const contact = (node0: string) => `${node0}@[${systemAddress(0)}]:${LINK_PORT} via ${outerIp(0)}:${TUNNEL_PORT}`;

/**
 * Box `i`'s config: the harness's `box_config` for the sites scenarios with `fronts` on. Box 0
 * is reachable (`outer`); every other box has box 0 as its contact, so its config needs box 0's
 * node id. In a linked tab that joins a mesh another tab runs (decisions 0058 and 0062), box 0 is
 * given that mesh's contact as well (`reach`): it joins through it and is still its own place's
 * reachable box; the tab's other boxes join through their box 0, as the founding tab's do.
 * `name` is what the box calls itself for people (decision 0093, `name.ts`).
 */
export function boxConfig(world: World, i: number, node0: string | null, ports: [node: number, router: number] = [nodePort(world, i), routerPort(world, i)], reach?: string, meet?: Meet, name?: string): Record<string, string> {
  const h = hostOf(world, i);
  const site = world.sites[world.boxes[i]!.site]!;
  const transit = `fd00:1a::1:${h.toString(16)}`;
  const config: Record<string, string> = {
    mac: `02:00:00:00:00:${hex2(i + 1)}`,
    ipv4: `10.0.0.${h}/24`,
    ipv6: `fd00:1a::${h.toString(16)}/64`,
    'ipv6-gateway': transit,
    'port1.mac': `02:00:00:00:01:${hex2(i + 1)}`,
    'port1.ipv6': `${systemAddress(i)}/128`,
    // The system network and every app network, through the box router's system port.
    routes: 'fd00::/8 via fe80::1 port 1',
    'app.bramble-node.listen': `0.0.0.0:${LINK_PORT}`,
    'app.bramble-node.net-transit': `${transit}/64`,
    'app.bramble-node.system': `[${systemAddress(i)}]:${LINK_PORT}`,
    'app.bramble-node.http': `[::]:${HTTP_PORT}`,
    'app.bramble-node.apps-store': storeAddr(world, i),
    'app.bramble-node.ingress': `0.0.0.0:${INGRESS_PORT}`,
    'app.bramble-node.site': site.label,
    // It may hold its place's front, which relays to its layer 7 router (decision 0030).
    'app.bramble-node.front': ingressAddr(world, i),
    'app.bramble-fabric.router': router(i),
    'app.bramble-fabric.uplink': `${site.lan}:${ports[1]}`,
    'app.bramble-fabric.segment': segment(i),
    'app.bramble-fabric.system': systemSegment(i),
    'app.bramble-fabric.mac': `02:00:00:02:${hex2(i + 1)}:00`,
    'app.bramble-fabric.latency': String(LATENCY),
    'app.bramble-fabric.ipv4': `10.0.0.${200 + h}/24`,
    'app.bramble-fabric.ipv4-gateway': '10.0.0.254',
    'app.bramble-fabric.front': front(i),
    'app.bramble-fabric.front-uplink': site.lan,
    'app.bramble-fabric.image.board:1': 'bramble-app-noticeboard app.bramble-app-noticeboard.listen=[::]:{port} app.bramble-app-noticeboard.instance={replica}',
  };
  // Box 0 is its place's reachable box, in every tab (decision 0062): reachable at its home router's
  // outside address, which forwards the tunnel port to its router.
  if (i === 0) config['app.bramble-node.outer'] = `${outerIp(0)}:${TUNNEL_PORT}`;
  if (reach !== undefined) config['app.bramble-node.contact'] = reach;
  else if (i !== 0 && node0 !== null) config['app.bramble-node.contact'] = contact(node0);
  if (name !== undefined) config['app.bramble-node.name'] = name;
  if (meet) Object.assign(config, meetConfig(i, h, site.lan, meet));
  return config;
}

/**
 * What a tab's node that meets is told (decision 0067, sections 12.2 and 13.4), as `bramble-box`
 * says it for `Parts::meet` with a way out and no uplink (its vector `tab-box-0-meets.txt`): its
 * out side on the system segment, the relay its one rule allows, and the three devices it starts
 * through its fabric at its boot: its HTTP edge device `x<i>` (`EDGE_IMAGE`, whose `fetch` and
 * WebSocket the page serves), its meeting device `m<i>` (`MEETING_IMAGE`, whose peers the page
 * serves; its disk holds the signaller root) and its home router `h<i>` in place of the page's own
 * (on the LAN switch's port `GW_PORT`, its outside cabled to the meeting device's port 1).
 */
export interface Meet {
  /** The relay's base URL. */
  relay: string;
  /** The place's outer address on the key's shared Internet, and its home router's MAC: the tab's ground. */
  outer: string;
  mac: string;
}
/** The images a tab's node that meets starts, as the page names them (`xtask web` stages them on demand). */
export const MEETING_IMAGE = 'bramble-meeting';
export const EDGE_IMAGE = 'bramble-http-edge-page';
/** A box's own devices on its system segment (`bramble-box`'s `NODE_ON_SEGMENT`, ...), and the out side's port. */
const ON_SEGMENT = { node: '169.254.1.1', meeting: '169.254.1.2', edge: '169.254.1.3' };
const OUT_PORT = 3128;
/** A value in a device declaration: `bramble-box`'s `escape` (`%`, spaces and anything not printable ASCII as `%XX`). */
const declared = (v: string) => [...new TextEncoder().encode(v)].map((b) => (b === 0x25 || b <= 0x20 || b >= 0x7f ? `%${b.toString(16).toUpperCase().padStart(2, '0')}` : String.fromCharCode(b))).join('');
/** Box `i`'s own device number `n` on its system segment: its MAC (`bramble-box`'s `device_mac`). */
const deviceMac = (i: number, n: number) => `02:00:00:03:${hex2(i + 1)}:${hex2(n)}`;
/** The devices of a tab's node that meets: the node's keys of `meet` beside the ones `boxConfig` gives every box. */
function meetConfig(i: number, h: number, lan: string, m: Meet): Record<string, string> {
  const node = `${ON_SEGMENT.node}:${OUT_PORT}`;
  const forwards = `udp ${TUNNEL_PORT} to 10.0.0.${200 + h}:${TUNNEL_PORT} port 1`;
  return {
    'port1.ipv4': `${ON_SEGMENT.node}/24`,
    'app.bramble-node.http-out': node,
    'app.bramble-node.meeting': `${ON_SEGMENT.meeting} ${m.relay}`,
    'app.bramble-node.http-edge': `${ON_SEGMENT.edge}:${OUT_PORT}`,
    'app.bramble-node.meet': 'on',
    'app.bramble-node.outer': `${m.outer}:${TUNNEL_PORT}`,
    'app.bramble-fabric.device.edge': `x${i} ${EDGE_IMAGE} mac=${deviceMac(i, 3)} ipv4=${ON_SEGMENT.edge}/24 app.bramble-http-edge.listen=${ON_SEGMENT.edge}:${OUT_PORT}`,
    'app.bramble-fabric.device.meeting': `m${i} ${MEETING_IMAGE} mac=${deviceMac(i, 2)} ipv4=${ON_SEGMENT.meeting}/24 app.bramble-meeting.relay=${declared(m.relay)} app.bramble-meeting.node=http://${node} app.bramble-http-out.proxy=${node} @disk=meeting`,
    'app.bramble-fabric.device.home': `h${i} router ports=2 mac=${m.mac} port0.ipv4=10.0.0.254/24 port1.ipv4=${m.outer}/15 port1.nat=masquerade nat.forwards=${declared(forwards)} @0=${declared(lan)}:${GW_PORT} @1=m${i}:1`,
  };
}

/** Site `s`'s home router: the LAN on port 0, the Internet on port 1, translating; site 0 forwards the tunnel port to box 0's router. */
export function homeConfig(s: number): Record<string, string> {
  const config: Record<string, string> = {
    ports: '2',
    mac: ground?.gwMac[s] ?? `02:00:00:04:${hex2(s + 1)}:00`,
    'port0.ipv4': '10.0.0.254/24',
    'port1.ipv4': `${outerIp(s)}/${ground?.prefix ?? 24}`,
    'port1.nat': 'masquerade',
  };
  if (s === 0) config['nat.forwards'] = `udp ${TUNNEL_PORT} to 10.0.0.201:${TUNNEL_PORT} port 1`;
  return config;
}

/** Visitor `k`'s config: an address of its own and nothing else (the harness's `v<k>`). */
export function visitorConfig(k: number): Record<string, string> {
  return { mac: `02:00:00:00:03:${hex2(k + 1)}`, ipv4: `${visitorIp(k)}/24` };
}

// ---- the terminal (decision 0039) ----

/** The terminal's component key: `bramble-terminal`, fetched when its tab is first opened. */
export const TERMINAL = 'bramble-terminal';
/** The laptop at site `s`: its device (`t<s>`), and its addresses (the same at every place, as in a home). */
export const laptop = (s: number) => `t${s}`;
export const LAPTOP_IP = '10.0.0.160';
export const LAPTOP_IP6 = 'fd00:1a::a0';
/** The laptop's config: the netstack's addresses and its gateway (`scenarios/tests/terminal.rs`'s laptop). */
export function laptopConfig(s: number): Record<string, string> {
  return { mac: `02:00:00:00:05:${hex2(s + 1)}`, ipv4: `${LAPTOP_IP}/24`, 'ipv4-gateway': '10.0.0.254', ipv6: `${LAPTOP_IP6}/64` };
}
/** The screen's size, columns and rows, as the laptop's console reports it to its programs. */
export const SCREEN = { cols: 96, rows: 30 };
/**
 * The laptop's console line speed, in bytes a second of the boxes' clock (wasmshim's
 * `--console-rate`, decision 0039, "The tab"). Without one a console takes any write whole at
 * once: toybox's `yes`, which writes with large `writev`s, put gigabytes through in one step and
 * the run stopped. At 256 KiB a second a step of 50 ms carries at most about 13 KB of a laptop's
 * output (to the journal, a line an entry, and to the screen), `yes` reaches the guard's 1 MiB in
 * about four seconds of the boxes' clock, and what people type answers at once (a store listing
 * is a few hundred bytes; `seq 1 20000`, 109 KB, takes under half a second). Still twenty times a
 * 115200-baud serial line. The native check types `yes` at this rate too
 * (`scenarios/tests/terminal.rs`, `CONSOLE_RATE`).
 */
export const CONSOLE_RATE = 256 * 1024;
/**
 * The laptop's node arguments: a console (its shell reads raw keystrokes) at `CONSOLE_RATE`, the
 * host name, the DNS stub its `/etc/resolv.conf` names, the in-band hint that the shell waits for
 * input (the run's guard reads it), and toybox's shell. Its CPU is the terminal's own default
 * (80 ns an instruction, `bramble_terminal::NS_PER_INSN`).
 */
export const LAPTOP_ARGS = ['--console', '--console-size', `${SCREEN.cols}x${SCREEN.rows}`, '--console-rate', String(CONSOLE_RATE), '--console-hints', '--hostname', 'laptop', '--dns-stub', '127.0.0.53', '/bin/sh'];
/** The most linear memory a laptop may use: past it, it crashes alone (decision 0039, "The tab"). */
export const LAPTOP_MEMORY = 192 * 2 ** 20;
/**
 * The laptops' guard (decision 0039, "The tab"): after a line is typed, the shell is busy until it
 * reads its console again (the node's in-band hint, `--console-hints`). Busy this long, in ms of
 * the boxes' clock, or having printed this many bytes since the line, its program is interrupted
 * (Ctrl-C); still busy as long again after that, the laptop is started again. A laptop that
 * crashes (past `LAPTOP_MEMORY`) is started again too. The run decides it from the device's
 * output at each step's end, so a replay does the same.
 */
export const GUARD_MS = 30_000;
export const GUARD_BYTES = 1 << 20;
/** The guard, in words, for the tab. */
export const GUARD_TEXT = `a program busy ${GUARD_MS / 1000} s of the boxes’ clock, or that prints ${GUARD_BYTES >> 20} MiB, is interrupted (Ctrl-C); if that does not end it, the laptop is started again, as it is if it crashes; it has ${LAPTOP_MEMORY >> 20} MiB`;

/** A Deployment of `replicas` of one container that serves HTTP at 8080. */
const deploymentOf = (name: string, replicas: number, container: Record<string, unknown>, metadata: Record<string, unknown> = {}): string =>
  JSON.stringify({
    apiVersion: 'apps/v1',
    kind: 'Deployment',
    metadata: { name, labels: { app: name }, ...metadata },
    spec: {
      replicas,
      selector: { matchLabels: { app: name } },
      template: { metadata: { labels: { app: name } }, spec: { containers: [{ ...container, ports: [{ containerPort: 8080 }] }] } },
    },
  });
/** The noticeboard's Deployment, keeping the board in the bucket of the app's name, known on the LAN by its LAN name. */
export const deployment = (app: App): string =>
  deploymentOf(app.name, app.replicas, { name: 'board', image: app.image, env: [{ name: 'app.bramble-app-noticeboard.bucket', value: app.name }] }, { annotations: { 'bramble/lan-name': app.lanName } });
/** An app somebody added (decision 0108): two replicas of the image, told nothing: a box gives each app its bucket, by its name. */
export const addedDeployment = (name: string, image: string): string => deploymentOf(name, 2, { name: 'app', image });

/** Bytes in the node's text form: printable ASCII but `%`, `"`, `\` and `@` as they are, every other byte `%XX`. */
export function valueText(bytes: Uint8Array): string {
  if (bytes.length === 0) return '""';
  let out = '';
  for (const b of bytes) {
    const graphic = b > 0x20 && b < 0x7f;
    if (graphic && b !== 0x25 && b !== 0x22 && b !== 0x5c && b !== 0x40) out += String.fromCharCode(b);
    else out += `%${b.toString(16).toUpperCase().padStart(2, '0')}`;
  }
  return out;
}
export const text = (s: string) => valueText(new TextEncoder().encode(s));

/** A note id as the noticeboard takes it (decision 0028): 32 lower-case hex digits, chosen by the page, so a resend names the same note. */
export const NOTE_ID = /^[a-z0-9-]{8,64}$/;
/** The longest note the form takes (the app takes 500 bytes; the target's form 48 characters). */
export const NOTE_MAX = 120;
