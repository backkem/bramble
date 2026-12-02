// The packet tail: the frames on the cables the page draws, read from the captures the simulator
// records, decoded as far as is honest, and a visit's frames gathered into its trip.
//
// The simulator records each link's frames as pcap-ng (`Network.pcap`): one interface per end,
// named after the device and port, every frame outbound on the sender's interface and inbound
// on the receiver's, timestamps in virtual ns. The browser binding hands out a link's whole
// capture so far and nothing smaller (decision 0029: a wasmnet need), so reading costs what the
// captures have grown to. The reader therefore reads only when asked: while the tail is on the
// person's screen, at most once per second of virtual time and once per wall second, and once
// when a visit is followed. Each read walks the blocks it has not walked before and decodes only
// the packets of the last TAIL_WINDOW_MS and of the visits it still remembers; it keeps the
// outbound records (each frame once, as its sender sent it). Every link records only the first
// SNAP_LEN bytes of a frame, and keeps only its newest CAPTURE_KEEP packets: the cables the page
// wires itself by their options, and the links the boxes' fabric wires (a router's uplink, a
// front's cable, a replica's) by the network's defaults, which the run sets before any link is
// made (decision 0037). The simulator keeps no frame log: the page does not read it.
//
// What it decodes: Ethernet; ARP; IPv4 and IPv6 (no extension headers but hop-by-hop); ICMPv6's
// neighbour discovery and echo; TCP's ports, flags and, when the payload begins with one, an
// HTTP request or status line; UDP's ports; on the tunnel port, STUN (the routers') or Geneve,
// and the packet inside it in turn. TCP to a node's link port is a link between nodes (karyon); its payload is not
// decoded. Anything else is named by its protocol number and length, and no more.
//
// Names: an address is named by what the world says is at it, on the cable's place (both
// places use the same LAN ranges): a box, its router, a home router, a visitor, the place's
// service address (`the way in`, whichever box's front holds it); a system address by its box;
// an app address by the box whose replica printed it (`replica-start`). A front's cable is drawn
// as part of its box's (decision 0032).
//
// A visit's frames: from the step the run sends a visit until its answer, every TCP segment to
// or from the visitor on its place's cables (to the way in), every TCP segment between the way
// in and a box's layer 7 router on the place's cables (the front's relay; its SYN names the box
// it relays to, the visit's entry), every TCP segment between that box's system address and an
// app address (its layer 7 router and a replica), and every TCP segment between such a replica
// and a store's port. Once its answer is in and read past, they make the visit's trip: its
// frames in time order, the drawn cables they crossed, and who did not answer: an app address
// the box sent to that never sent anything back, and a SYN sent again on the same connection
// before any answer (the way in while no box held it). Those frames are marked.

import type { Keep, Network } from './network.js';
import type { Frame, FrameBytes, Trip } from './protocol.js';
import { HTTP_PORT, INGRESS_PORT, LINK_PORT, TUNNEL_PORT, WAN, atSite, front, hostOf, linkEnds, outerIp, router, serviceIp, systemAddress, visitorIp, type World } from './world.js';

/** How many bytes of each frame the page's own cables keep: room for Geneve, the inner IPv6 and TCP headers and an HTTP request line. */
export const SNAP_LEN = 160;
/**
 * How many packets each link's capture keeps, the newest (decision 0037). A read walks what came
 * since the last one, a wall second apart while the tail is on screen (four seconds of the boxes'
 * clock at the default pace), and a visit is waited for VISIT_MS at most. The drawn cables carry
 * about 33 packets a second each on average (three boxes at rest), so a ring holds two minutes of
 * an average cable, and over thirty seconds of one three times as busy.
 */
export const CAPTURE_KEEP = 4_096;
/**
 * The journal's newest entries the simulator keeps (decision 0041). The run takes the journal's
 * new entries after every step (`onJournal`, 50 ms of the boxes' clock), a few dozen, so a ring
 * of this many never drops one the run has not read (the run counts any it would have missed:
 * `Memory.journalLost`).
 */
export const JOURNAL_KEEP = 4_096;
/** The operator events whose states the simulator keeps (decision 0041): the page reads none of them back. */
export const OP_STATES_KEEP = 64;
/**
 * The newest bytes of a laptop's console output the simulator keeps (decision 0041). The screen
 * reads them by offset while the Terminal tab is on screen, and keeps 1,000 lines of 96 columns
 * itself; the guard reads them by offset at each step's end while the shell is busy (at most
 * about 13 KB a step at `CONSOLE_RATE`).
 */
export const LAPTOP_OUTPUT = 256 * 1024;
/**
 * What the simulator keeps of the run's records (wasmnet's `Keep`: 'all', 'nothing' or the newest
 * that many; decisions 0037 and 0041): each capture's packets, the frame log's records, the
 * journal's entries, the operator events' states, and the output bytes of every device but the
 * laptops (`output`) and of the laptops (`laptop`).
 */
export interface Records {
  keep: Keep;
  frameLog: Keep;
  journal: Keep;
  opStates: Keep;
  output: Keep;
  laptop: Keep;
}
/**
 * The page's: rings of CAPTURE_KEEP packets; no frame log, which the page does not read; the
 * journal's newest JOURNAL_KEEP entries, read as they come; the newest OP_STATES_KEEP op states;
 * no output for the boxes, the fronts, the visitors and the routers, whose lines the page reads
 * from the journal; and LAPTOP_OUTPUT bytes of a laptop's console, which its screen reads.
 */
export const RECORDS: Records = { keep: CAPTURE_KEEP, frameLog: 'nothing', journal: JOURNAL_KEEP, opStates: OP_STATES_KEEP, output: 'nothing', laptop: LAPTOP_OUTPUT };
/** Every record kept: what a replay compares the page's run with. */
export const EVERYTHING: Records = { keep: 'all', frameLog: 'all', journal: 'all', opStates: 'all', output: 'all', laptop: 'all' };

/**
 * Sets what the simulator keeps, before any device or link is made: every link takes SNAP_LEN
 * and `keep` from the network's defaults, those the boxes' fabric wires included, and every
 * device its output's (`output`; a laptop's is its own device option, `laptop`).
 */
export function bound(net: Network, records: Records): void {
  net.setCaptureDefaults({ snapLen: SNAP_LEN, keep: records.keep });
  net.setFrameLog(records.frameLog);
  net.setJournal(records.journal);
  net.setOpStates(records.opStates);
  net.setOutputDefaults(records.output);
}
/** While the tail is wanted: read every this many steps (a second of virtual time), and no more often than this in wall time. */
const READ_EVERY = 20;
const READ_WALL_MS = 1_000;
/** The frames a read decodes for the tail: those of the last TAIL_WINDOW_MS of virtual time. */
const TAIL_WINDOW_MS = 3_000;
/** The frames one read reports for the tail at most (the newest), and for the machine room's Packets. */
const TAIL = 40;
const PACKETS = 120;
/** A visit's frames at most; the visits remembered until read; how long a visit with no answer is waited for. */
const TRIP_FRAMES = 160;
const OPEN_VISITS = 40;
const VISIT_MS = 12_000;
/** The names the reader remembers by address, at most. */
const NAMES = 512;

/** A link the reader knows: `seen` counts the packets of its capture already walked, from its first, those the capture has since dropped included. */
type LinkInfo = { index: number; name: string; cable: string | null; site: number; seen: number; ends: [string, string] };

const LE = true;

/** IPv6 text, compressed as RFC 5952 says. */
function ipv6(b: Uint8Array, at: number): string {
  const g: number[] = [];
  for (let k = 0; k < 8; k++) g.push(((b[at + 2 * k] ?? 0) << 8) | (b[at + 2 * k + 1] ?? 0));
  let best = -1;
  let len = 0;
  for (let k = 0; k < 8; ) {
    if (g[k] !== 0) {
      k++;
      continue;
    }
    let e = k;
    while (e < 8 && g[e] === 0) e++;
    if (e - k > len && e - k > 1) [best, len] = [k, e - k];
    k = e;
  }
  const part = (from: number, to: number) => g.slice(from, to).map((x) => x.toString(16)).join(':');
  return best < 0 ? part(0, 8) : `${part(0, best)}::${part(best + len, 8)}`;
}
const ipv4 = (b: Uint8Array, at: number) => `${b[at]}.${b[at + 1]}.${b[at + 2]}.${b[at + 3]}`;
/** A STUN message at `at` (its magic cookie, RFC 5389): what it is, or null. */
function stun(b: Uint8Array, at: number): string | null {
  if (b.length < at + 8 || b[at + 4] !== 0x21 || b[at + 5] !== 0x12 || b[at + 6] !== 0xa4 || b[at + 7] !== 0x42 || ((b[at] ?? 0) & 0xc0) !== 0) return null;
  const type = ((b[at] ?? 0) << 8) | (b[at + 1] ?? 0);
  const len = ((b[at + 2] ?? 0) << 8) | (b[at + 3] ?? 0);
  const what = type === 0x0001 ? 'binding request' : type === 0x0101 ? 'binding response' : type === 0x0111 ? 'binding error' : `message 0x${type.toString(16).padStart(4, '0')}`;
  return `${what}, ${len} bytes of attributes`;
}

/** What a frame's layers say: addresses, the protocol name and the summary, and a TCP segment's facts. */
export interface Decoded {
  src: string;
  dst: string;
  proto: string;
  info: string;
  tcp?: { sport: number; dport: number; syn: boolean; ack: boolean; payload: number };
  /** The packet inside a tunnel. */
  inner?: Decoded;
}

const TCP_FLAGS: [number, string][] = [
  [0x02, 'SYN'],
  [0x10, 'ACK'],
  [0x01, 'FIN'],
  [0x04, 'RST'],
  [0x08, 'PSH'],
];

/** Decodes an Ethernet frame of `len` bytes, of which `b` holds the first. Never throws. */
export function decode(b: Uint8Array, len: number): Decoded {
  if (b.length < 14) return { src: '', dst: '', proto: 'frame', info: `${len} bytes` };
  const type = (b[12]! << 8) | b[13]!;
  if (type === 0x0806 && b.length >= 14 + 28) {
    const op = (b[20]! << 8) | b[21]!;
    const spa = ipv4(b, 28);
    const tpa = ipv4(b, 38);
    return { src: spa, dst: tpa, proto: 'ARP', info: op === 1 ? `who has ${tpa}?` : op === 2 ? `${spa} is here` : `op ${op}` };
  }
  return ip(b, 14, type, len - 14);
}

/** Decodes the IP packet at `at` (`type`: its ethertype), `len` bytes long on the wire. */
function ip(b: Uint8Array, at: number, type: number, len: number): Decoded {
  if (type === 0x0800 && b.length >= at + 20) {
    const ihl = (b[at]! & 0x0f) * 4;
    const total = (b[at + 2]! << 8) | b[at + 3]!;
    return transport(b, at + ihl, b[at + 9]!, ipv4(b, at + 12), ipv4(b, at + 16), Math.max(0, total - ihl), false);
  }
  if (type === 0x86dd && b.length >= at + 40) {
    let next = b[at + 6]!;
    let off = at + 40;
    let rest = (b[at + 4]! << 8) | b[at + 5]!;
    if (next === 0 && b.length >= off + 8) {
      const hl = (b[off + 1]! + 1) * 8;
      next = b[off]!;
      off += hl;
      rest -= hl;
    }
    return transport(b, off, next, ipv6(b, at + 8), ipv6(b, at + 24), Math.max(0, rest), true);
  }
  return { src: '', dst: '', proto: 'frame', info: `ethertype 0x${type.toString(16).padStart(4, '0')}, ${len} bytes` };
}

function transport(b: Uint8Array, at: number, proto: number, src: string, dst: string, plen: number, v6: boolean): Decoded {
  const base = { src, dst };
  if (proto === 6 && b.length >= at + 20) {
    const sport = (b[at]! << 8) | b[at + 1]!;
    const dport = (b[at + 2]! << 8) | b[at + 3]!;
    const doff = (b[at + 12]! >> 4) * 4;
    const fl = b[at + 13]!;
    const flags = TCP_FLAGS.filter(([m]) => fl & m).map(([, n]) => n);
    const payload = Math.max(0, plen - doff);
    const tcp = { sport, dport, syn: !!(fl & 0x02), ack: !!(fl & 0x10), payload };
    const line = httpLine(b.subarray(at + doff));
    if (line) return { ...base, proto: 'HTTP', info: line, tcp };
    const what = `${flags.join(', ') || 'no flags'}${payload ? `, ${payload} bytes` : ''}`;
    if (sport === LINK_PORT || dport === LINK_PORT) return { ...base, proto: 'link', info: `${what}${payload ? ' between nodes' : ''}`, tcp };
    return { ...base, proto: 'TCP', info: `${sport} → ${dport} ${what}`, tcp };
  }
  if (proto === 17 && b.length >= at + 8) {
    const sport = (b[at]! << 8) | b[at + 1]!;
    const dport = (b[at + 2]! << 8) | b[at + 3]!;
    const ulen = (b[at + 4]! << 8) | b[at + 5]!;
    const g = at + 8;
    // The routers also speak STUN on the tunnel port (decision 0038: until then it was read as
    // Geneve, with the STUN header's bytes taken for a tunnel id).
    const stunType = stun(b, g);
    if ((sport === TUNNEL_PORT || dport === TUNNEL_PORT) && stunType) return { ...base, proto: 'STUN', info: stunType };
    if ((sport === TUNNEL_PORT || dport === TUNNEL_PORT) && b.length >= g + 8) {
      const opt = (b[g]! & 0x3f) * 4;
      const ptype = (b[g + 2]! << 8) | b[g + 3]!;
      const vni = (b[g + 4]! << 16) | (b[g + 5]! << 8) | b[g + 6]!;
      const innerLen = Math.max(0, ulen - 16 - opt);
      const inner = ptype === 0x6558 ? decode(b.subarray(g + 8 + opt), innerLen) : ptype === 0x0800 || ptype === 0x86dd ? ip(b, g + 8 + opt, ptype, innerLen) : null;
      if (inner && inner.src) return { ...base, proto: 'tunnel', info: `${vni}: ${inner.proto} ${inner.info}`, inner };
      return { ...base, proto: 'tunnel', info: `${vni}, ${innerLen} bytes` };
    }
    return { ...base, proto: 'UDP', info: `${sport} → ${dport}, ${Math.max(0, ulen - 8)} bytes` };
  }
  if (proto === 58 && v6 && b.length >= at + 4) {
    const t = b[at]!;
    const nd: Record<number, string> = { 133: 'router solicitation', 134: 'router advertisement', 135: 'neighbour solicitation', 136: 'neighbour advertisement' };
    if (nd[t]) return { ...base, proto: 'ND', info: t === 135 && b.length >= at + 24 ? `who has ${ipv6(b, at + 8)}?` : nd[t]! };
    if (t === 128 || t === 129) return { ...base, proto: 'ICMP', info: t === 128 ? 'echo request' : 'echo reply' };
    return { ...base, proto: 'ICMP', info: `type ${t}` };
  }
  if (proto === 1 && !v6 && b.length >= at + 1) return { ...base, proto: 'ICMP', info: `type ${b[at]}` };
  return { ...base, proto: v6 ? 'IPv6' : 'IPv4', info: `protocol ${proto}, ${plen} bytes` };
}

/**
 * A frame's layers, one line each, for the machine room (decision 0038): what `decode` reads, with
 * the fields of each header that the bytes kept hold. `len` is its length on the wire; past the
 * bytes kept, a line says so. Never throws.
 */
export function layers(b: Uint8Array, len: number): [string, string][] {
  const out: [string, string][] = [];
  const mac = (at: number) => [...b.subarray(at, at + 6)].map((x) => x.toString(16).padStart(2, '0')).join(':');
  const u16 = (at: number) => ((b[at] ?? 0) << 8) | (b[at + 1] ?? 0);
  const u32 = (at: number) => (((b[at] ?? 0) << 24) | ((b[at + 1] ?? 0) << 16) | ((b[at + 2] ?? 0) << 8) | (b[at + 3] ?? 0)) >>> 0;
  const cut = (at: number, what: string) => {
    if (b.length >= at) return false;
    out.push(['', `${what}: past the ${b.length} bytes kept`]);
    return true;
  };
  const PROTOS: Record<number, string> = { 1: 'ICMP', 6: 'TCP', 17: 'UDP', 58: 'ICMPv6', 0: 'hop-by-hop' };
  const ether = (at: number): void => {
    if (cut(at + 14, 'ethernet')) return;
    const type = u16(at + 12);
    const name = type === 0x0800 ? 'IPv4' : type === 0x86dd ? 'IPv6' : type === 0x0806 ? 'ARP' : `0x${type.toString(16).padStart(4, '0')}`;
    out.push(['ethernet', `${mac(at + 6)} → ${mac(at)}  ${name}`]);
    if (type === 0x0806) {
      if (cut(at + 42, 'arp')) return;
      const op = u16(at + 20);
      out.push(['arp', `${op === 1 ? 'request' : op === 2 ? 'reply' : `op ${op}`}  ${mac(at + 22)} ${ipv4(b, at + 28)} → ${mac(at + 32)} ${ipv4(b, at + 38)}`]);
    } else inet(at + 14, type);
  };
  const inet = (at: number, type: number): void => {
    if (type === 0x0800) {
      if (cut(at + 20, 'ipv4')) return;
      const ihl = ((b[at] ?? 0) & 0x0f) * 4;
      const p = b[at + 9] ?? 0;
      out.push(['ipv4', `${ipv4(b, at + 12)} → ${ipv4(b, at + 16)}  ttl ${b[at + 8]}  ${PROTOS[p] ?? `protocol ${p}`}  ${u16(at + 2)} bytes`]);
      transport(at + ihl, p, u16(at + 2) - ihl);
    } else if (type === 0x86dd) {
      if (cut(at + 40, 'ipv6')) return;
      let p = b[at + 6] ?? 0;
      let off = at + 40;
      let rest = u16(at + 4);
      out.push(['ipv6', `${ipv6(b, at + 8)} → ${ipv6(b, at + 24)}  hop limit ${b[at + 7]}  ${PROTOS[p] ?? `next header ${p}`}  ${rest} bytes of payload`]);
      if (p === 0 && b.length >= off + 8) {
        const hl = ((b[off + 1] ?? 0) + 1) * 8;
        p = b[off] ?? 0;
        out.push(['hop-by-hop', `${hl} bytes, then ${PROTOS[p] ?? p}`]);
        off += hl;
        rest -= hl;
      }
      transport(off, p, rest);
    }
  };
  const transport = (at: number, p: number, plen: number): void => {
    if (p === 6) {
      if (cut(at + 20, 'tcp')) return;
      const doff = ((b[at + 12] ?? 0) >> 4) * 4;
      const fl = b[at + 13] ?? 0;
      const flags = TCP_FLAGS.filter(([m]) => fl & m).map(([, n]) => n).join(', ') || 'no flags';
      const payload = Math.max(0, plen - doff);
      out.push(['tcp', `${u16(at)} → ${u16(at + 2)}  ${flags}  seq ${u32(at + 4)}  ack ${u32(at + 8)}  window ${u16(at + 14)}  ${payload} bytes of payload`]);
      if (payload > 0) {
        const line = httpLine(b.subarray(at + doff));
        const port = u16(at) === LINK_PORT || u16(at + 2) === LINK_PORT;
        out.push(['payload', line ? `HTTP  ${line}` : port ? 'a link between nodes (karyon): not decoded' : b.length > at + doff ? 'not decoded' : 'past the bytes kept']);
      }
    } else if (p === 17) {
      if (cut(at + 8, 'udp')) return;
      const sport = u16(at);
      const dport = u16(at + 2);
      out.push(['udp', `${sport} → ${dport}  ${u16(at + 4) - 8} bytes of payload`]);
      const s = stun(b, at + 8);
      if ((sport === TUNNEL_PORT || dport === TUNNEL_PORT) && s) out.push(['stun', `${s}  (a router’s, on the tunnel port)`]);
      else if ((sport === TUNNEL_PORT || dport === TUNNEL_PORT) && !cut(at + 16, 'geneve')) {
        const g = at + 8;
        const opt = ((b[g] ?? 0) & 0x3f) * 4;
        const ptype = u16(g + 2);
        const vni = ((b[g + 4] ?? 0) << 16) | ((b[g + 5] ?? 0) << 8) | (b[g + 6] ?? 0);
        out.push(['geneve', `tunnel id ${vni}  carries ${ptype === 0x6558 ? 'Ethernet' : ptype === 0x0800 ? 'IPv4' : ptype === 0x86dd ? 'IPv6' : `0x${ptype.toString(16)}`}${opt ? `  ${opt} bytes of options` : ''}`]);
        if (ptype === 0x6558) ether(g + 8 + opt);
        else if (ptype === 0x0800 || ptype === 0x86dd) inet(g + 8 + opt, ptype);
      } else if (sport === 5353 || dport === 5353) out.push(['payload', 'multicast DNS: not decoded']);
    } else if (p === 58 || p === 1) {
      if (cut(at + 4, 'icmp')) return;
      out.push([p === 58 ? 'icmpv6' : 'icmp', `type ${b[at]}  code ${b[at + 1]}`]);
    }
  };
  ether(0);
  out.push(['', `${len} bytes on the wire, ${b.length} kept`]);
  return out;
}

/** A hex dump of `b`: offset, sixteen bytes, and their printable ASCII. */
export function hexdump(b: Uint8Array): string {
  const rows: string[] = [];
  for (let o = 0; o < b.length; o += 16) {
    const row = [...b.subarray(o, o + 16)];
    const hex = row.map((x) => x.toString(16).padStart(2, '0')).join(' ');
    rows.push(`${o.toString(16).padStart(4, '0')}  ${hex.padEnd(48)} ${row.map((x) => (x >= 0x20 && x < 0x7f ? String.fromCharCode(x) : '.')).join('')}`);
  }
  return rows.join('\n');
}

const STARTS = ['GET ', 'PUT ', 'POST ', 'HEAD ', 'DELETE ', 'HTTP/1.'];
/** The first line of an HTTP message at the start of a TCP payload, if the payload begins with one in printable ASCII. */
function httpLine(d: Uint8Array): string | null {
  if (d.length < 8) return null;
  const head = String.fromCharCode(...d.subarray(0, Math.min(d.length, 120)));
  if (!STARTS.some((m) => head.startsWith(m))) return null;
  const end = head.indexOf('\r\n');
  const line = end >= 0 ? head.slice(0, end) : head;
  return /^[\x20-\x7e]+$/.test(line) ? line.replace(/^HTTP\/1\.\d /, '') : null;
}

/** A visit the reader is gathering frames for. */
interface Open {
  id: string;
  site: number;
  /** When it was sent and answered, ms of virtual time. */
  from: number;
  until: number | null;
  status: number | null;
  /** The visitor's IPv4 address at its place; the box the way in relayed to (-1 until seen), and the system addresses of the boxes it relayed to. */
  client: string;
  entry: number;
  systems: Set<string>;
  /** Each frame, where it went, and for a TCP segment its connection both ways round and whether it opens one or answers an opening. */
  frames: { frame: Frame; src: string; dst: string; conn: string; back: string; syn: boolean; synAck: boolean }[];
  /** App addresses the box sent to, and those that sent back. */
  asked: Set<string>;
  heard: Set<string>;
}

/** What one read gives the page. */
export interface Read {
  tail: Frame[];
  trips: Trip[];
  /** For the machine room's Packets, while they are on screen: the newest frames of the read, of the box they are filtered to. */
  packets: Frame[];
}

export class FrameReader {
  /** What the cables the page wires record: the first SNAP_LEN bytes of every frame, the newest `keep` packets. */
  readonly linkOptions: { capture: { record: boolean; snapLen: number; keep: Keep } };
  /** Capture bytes read so far, and in the last read. */
  bytesRead = { total: 0, last: 0, reads: 0 };
  private links: LinkInfo[] = [];
  private names = new Map<string, string>();
  /** App addresses (without port) by the box whose replica holds it. */
  private replicas = new Map<string, number>();
  private open: Open[] = [];
  private lastStep = 0;
  private lastWall = -Infinity;
  private wanted = false;
  private demanded = false;
  /** The machine room's Packets: on screen, and the box they are filtered to (null: every cable). */
  private packetsWanted = false;
  private packetsOf: number | null = null;

  constructor(
    private readonly net: Network,
    private readonly world: World,
    keep: Keep,
  ) {
    this.linkOptions = { capture: { record: true, snapLen: SNAP_LEN, keep } };
  }

  /** Whether the tail is on the person's screen: the reader reads while it is. */
  want(on: boolean): void {
    this.wanted = on;
  }
  /** Reads at the end of the next step, whatever the pace. */
  demand(): void {
    this.demanded = true;
  }
  /** Whether the machine room's Packets are on screen, and the box they are filtered to: the reader reads while they are, as for the tail. */
  packets(on: boolean, box: number | null): void {
    this.packetsWanted = on;
    this.packetsOf = box;
  }

  /**
   * Packet `n` of link `li`'s capture as the capture keeps it, or null when the ring no longer
   * does (or never did): read now, from the capture, and nothing kept.
   */
  bytes(li: number, n: number): FrameBytes | null {
    const name = this.net.links()[li]?.name;
    if (name === undefined) return null;
    const cap = this.net.pcap(li);
    const v = new DataView(cap.buffer, cap.byteOffset, cap.byteLength);
    const { ifaces, packets, first } = this.layout(cap, v, false);
    const at = packets[n - first];
    if (at === undefined) return null;
    const len = v.getUint32(at + 4, LE);
    if (len < 32) return null;
    const caplen = v.getUint32(at + 20, LE);
    if (at + 28 + caplen > at + len - 4) return null;
    const ts = (BigInt(v.getUint32(at + 12, LE)) << 32n) | BigInt(v.getUint32(at + 16, LE));
    return {
      link: name,
      n,
      at: ts.toString(),
      iface: ifaces[v.getUint32(at + 8, LE)] ?? '',
      dir: this.direction(v, at + 28 + ((caplen + 3) & ~3), at + len - 4),
      orig: v.getUint32(at + 24, LE),
      bytes: cap.slice(at + 28, at + 28 + caplen),
    };
  }

  /**
   * Where a capture's blocks are: its interfaces' names, the offset of each packet it keeps, and
   * the number of the first of them. A capture that keeps only its newest packets (decisions
   * 0037 and 0041) ends with an Interface Statistics Block per interface whose `isb_osdrop` says
   * how many packets that end dropped from the head: the first kept is numbered by their sum, so
   * a packet keeps its number while the ring turns. Only the blocks' headers are read.
   */
  private layout(cap: Uint8Array, v: DataView, device = true): { ifaces: string[]; packets: number[]; first: number } {
    const ifaces: string[] = [];
    const packets: number[] = [];
    let first = 0;
    for (let at = 0; at + 12 <= cap.length; ) {
      const type = v.getUint32(at, LE);
      const len = v.getUint32(at + 4, LE);
      if (len < 12 || len % 4 !== 0 || at + len > cap.length) break;
      if (type === 1) ifaces.push(this.ifName(cap, v, at + 16, at + len - 4, device));
      else if (type === 5) first += this.dropped(v, at + 20, at + len - 4);
      else if (type === 6) packets.push(at);
      at += len;
    }
    return { ifaces, packets, first };
  }

  /** Link `li`'s whole capture as the simulator keeps it (pcap-ng), and its name. */
  capture(li: number): { link: string; bytes: Uint8Array } | null {
    const name = this.net.links()[li]?.name;
    return name === undefined ? null : { link: name, bytes: this.net.pcap(li) };
  }

  /** A replica of box `box` at `address` (`[addr]:port`), from its `replica-start` line. */
  replica(box: number, address: string): void {
    const a = /^\[?([^\]]+)\]?:\d+$/.exec(address)?.[1];
    if (!a) return;
    this.replicas.set(a, box);
    for (const k of [...this.names.keys()]) if (k.endsWith(` ${a}`)) this.names.delete(k);
    if (this.replicas.size > NAMES) this.replicas.delete(this.replicas.keys().next().value!);
  }

  /** The run sent visit `id` from the visitor at `site` to the app's LAN name at `ms`. */
  visit(id: string, site: number, ms: number): void {
    const k = this.world.visitors.findIndex((c) => c.site === site);
    this.open.push({ id, site, entry: -1, from: ms, until: null, status: null, client: visitorIp(k), systems: new Set(), frames: [], asked: new Set(), heard: new Set() });
    // Visits not followed before forty more have been sent are forgotten unread.
    if (this.open.length > OPEN_VISITS) this.open.splice(0, this.open.length - OPEN_VISITS);
  }

  /** The visitor's client printed the answer to `id` at `at` ms. */
  answered(id: string, status: number, at: number): void {
    const o = this.open.find((x) => x.id === id);
    if (!o) return;
    o.status = status;
    o.until = at;
  }

  /** At the end of step `step` (`ms`): reads what is new on the drawn cables, if a read is due; answers the newest frames and the visits now complete. */
  read(step: number, ms: number): Read {
    const wall = performance.now();
    const due = this.demanded || ((this.wanted || this.packetsWanted) && step - this.lastStep >= READ_EVERY && wall - this.lastWall >= READ_WALL_MS);
    if (!due) return { tail: [], trips: [], packets: [] };
    this.demanded = false;
    this.lastStep = step;
    this.lastWall = wall;
    this.refresh();
    const from = Math.min(ms - TAIL_WINDOW_MS, ...this.open.map((o) => o.from));
    const fresh: { frame: Frame; d: Decoded }[] = [];
    let bytes = 0;
    for (const l of this.links) {
      if (l.cable === null) continue;
      const cap = this.net.pcap(l.index);
      bytes += cap.length;
      this.parse(l, cap, from, fresh);
    }
    this.bytesRead = { total: this.bytesRead.total + bytes, last: bytes, reads: this.bytesRead.reads + 1 };
    fresh.sort((a, b) => a.frame.at - b.frame.at);
    for (const f of fresh) this.tag(f.frame, f.d);
    const trips: Trip[] = [];
    for (const o of this.open) if ((o.until !== null && o.until <= ms) || ms - o.from > VISIT_MS) trips.push(this.finish(o));
    this.open = this.open.filter((o) => !((o.until !== null && o.until <= ms) || ms - o.from > VISIT_MS));
    const recent = fresh.filter((f) => f.frame.at >= ms - TAIL_WINDOW_MS);
    const tail = recent.slice(-TAIL).map((f) => f.frame);
    const box = this.packetsOf;
    const packets = this.packetsWanted ? recent.filter((f) => box === null || f.frame.cable === `box:${box}`).slice(-PACKETS).map((f) => f.frame) : [];
    return { tail, trips, packets };
  }

  /** Learns links made since the last read (the boxes' fabric makes routers and their cables while the run goes on). */
  private refresh(): void {
    const all = this.net.links();
    for (let index = this.links.length; index < all.length; index++) {
      const name = all[index]!.name;
      const ends = linkEnds(name);
      this.links.push({ index, name, ends, seen: 0, ...this.classify(ends) });
    }
  }

  /** The shelf's cable a link is, and its place; null for links the shelf does not draw. */
  private classify(ends: [string, string]): { cable: string | null; site: number } {
    const w = this.world;
    for (const [s, site] of w.sites.entries()) {
      if (ends.includes(site.gw) && ends.includes(WAN)) return { cable: `uplink:${s}`, site: s };
      if (!ends.includes(site.lan)) continue;
      const other = ends[0] === site.lan ? ends[1] : ends[0];
      if (other === site.gw) return { cable: `router:${s}`, site: s };
      // A box's own cable, its router's and its front's: one cable on the shelf.
      const box = w.boxes.findIndex((b, i) => b.device === other || router(i) === other || front(i) === other);
      if (box >= 0) return { cable: `box:${box}`, site: s };
      const visitor = w.visitors.findIndex((c) => c.device === other);
      if (visitor >= 0) return { cable: `visitor:${visitor}`, site: s };
    }
    return { cable: null, site: 0 };
  }

  /**
   * Walks the packets of `cap` it has not walked before (by number: `layout`); decodes the
   * outbound ones sent at or after `fromMs`.
   */
  private parse(l: LinkInfo, cap: Uint8Array, fromMs: number, out: { frame: Frame; d: Decoded }[]): void {
    const v = new DataView(cap.buffer, cap.byteOffset, cap.byteLength);
    const fromNs = BigInt(Math.max(0, Math.floor(fromMs))) * 1_000_000n;
    const { ifaces, packets, first } = this.layout(cap, v);
    for (let k = Math.max(0, l.seen - first); k < packets.length; k++) {
      const at = packets[k]!;
      const len = v.getUint32(at + 4, LE);
      if (len < 32) continue;
      const iface = v.getUint32(at + 8, LE);
      const ts = (BigInt(v.getUint32(at + 12, LE)) << 32n) | BigInt(v.getUint32(at + 16, LE));
      const caplen = v.getUint32(at + 20, LE);
      const orig = v.getUint32(at + 24, LE);
      const dataEnd = at + 28 + caplen;
      if (ts >= fromNs && dataEnd <= at + len - 4 && this.direction(v, at + 28 + ((caplen + 3) & ~3), at + len - 4) !== 'in') {
        const d = decode(cap.subarray(at + 28, dataEnd), orig);
        out.push({ frame: this.frame(l, first + k, Number(ts) / 1e6, ifaces[iface] ?? '', d), d });
      }
    }
    l.seen = Math.max(l.seen, first + packets.length);
  }

  /** An Interface Statistics Block's `isb_osdrop` (option 7, a u64), from its options between `from` and `to`; 0 without one. */
  private dropped(v: DataView, from: number, to: number): number {
    let at = from;
    while (at + 4 <= to) {
      const code = v.getUint16(at, LE);
      const len = v.getUint16(at + 2, LE);
      if (code === 0) break;
      if (code === 7 && len === 8 && at + 12 <= to) return Number(v.getBigUint64(at + 4, LE));
      at += 4 + ((len + 3) & ~3);
    }
    return 0;
  }

  /** An Interface Description Block's `if_name`: the device, and with `port` its port too. */
  private ifName(cap: Uint8Array, v: DataView, from: number, to: number, device = true): string {
    // The options start right after the block's fixed fields (`from`). Until decision 0038 this
    // began eight bytes further on, past the name: every interface read as unnamed.
    let at = from;
    while (at + 4 <= to) {
      const code = v.getUint16(at, LE);
      const len = v.getUint16(at + 2, LE);
      if (code === 0) break;
      if (code === 2) {
        const name = new TextDecoder().decode(cap.subarray(at + 4, at + 4 + len));
        return device ? name.replace(/[.:]\d+$/, '') : name;
      }
      at += 4 + ((len + 3) & ~3);
    }
    return '';
  }

  private direction(v: DataView, from: number, to: number): 'in' | 'out' | null {
    let at = from;
    while (at + 4 <= to) {
      const code = v.getUint16(at, LE);
      const len = v.getUint16(at + 2, LE);
      if (code === 0) break;
      if (code === 2 && len === 4 && at + 8 <= to) {
        const flags = v.getUint32(at + 4, LE) & 3;
        return flags === 1 ? 'in' : flags === 2 ? 'out' : null;
      }
      at += 4 + ((len + 3) & ~3);
    }
    return null;
  }

  private frame(l: LinkInfo, n: number, at: number, sender: string, d: Decoded): Frame {
    const shown = d.inner && d.inner.src ? d.inner : d;
    const from = this.name(shown.src, l.site) || this.deviceName(sender) || shown.src;
    const to = this.name(shown.dst, l.site) || shown.dst || this.deviceName(l.ends[0] === sender ? l.ends[1] : l.ends[0]);
    return { at, link: l.name, cable: l.cable!, from, to, proto: d.proto, info: d.info, lost: false, li: l.index, n };
  }

  private deviceName(device: string): string {
    const w = this.world;
    const b = w.boxes.findIndex((x) => x.device === device);
    if (b >= 0) return w.boxes[b]!.name;
    const r = w.boxes.findIndex((_, i) => router(i) === device);
    if (r >= 0) return `${w.boxes[r]!.name}’s router`;
    const s = w.sites.findIndex((x) => x.gw === device);
    if (s >= 0) return `${w.sites[s]!.place}’s router`;
    if (w.boxes.some((_, i) => front(i) === device)) return 'the way in';
    if (w.visitors.some((x) => x.device === device)) return 'visitor';
    return device;
  }

  /** What the world says is at `addr` on a cable at site `site`, or ''. */
  private name(addr: string, site: number): string {
    if (!addr) return '';
    const key = `${site} ${addr}`;
    const known = this.names.get(key);
    if (known !== undefined) return known;
    const w = this.world;
    let n = '';
    const lan4 = /^10\.0\.0\.(\d+)$/.exec(addr);
    const lan6 = /^fd00:1a::(?:(1|100):)?([0-9a-f]+)$/.exec(addr);
    const here = atSite(w, site);
    const byHost = (h: number) => here.find((i) => hostOf(w, i) === h);
    if (lan4) {
      const h = Number(lan4[1]);
      if (h === 254) n = `${w.sites[site]!.place}’s router`;
      else if (addr === serviceIp) n = 'the way in';
      else if (h > 200 && byHost(h - 200) !== undefined) n = `${w.boxes[byHost(h - 200)!]!.name}’s router`;
      else if (w.visitors.some((_, k) => visitorIp(k) === addr)) n = 'visitor';
      else if (byHost(h) !== undefined) n = w.boxes[byHost(h)!]!.name;
    } else if (lan6) {
      const h = parseInt(lan6[2]!, 16);
      if (lan6[1] === '1' && byHost(h) !== undefined) n = `${w.boxes[byHost(h)!]!.name}’s router`;
      else if (!lan6[1] && byHost(h) !== undefined) n = w.boxes[byHost(h)!]!.name;
    } else {
      const outer = w.sites.findIndex((_, s) => outerIp(s) === addr);
      const sys = w.boxes.findIndex((_, i) => systemAddress(i) === addr);
      if (outer >= 0) n = `${w.sites[outer]!.place}’s router`;
      else if (sys >= 0) n = w.boxes[sys]!.name;
      else if (this.replicas.has(addr)) n = `${w.boxes[this.replicas.get(addr)!]!.name}’s noticeboard`;
    }
    if (n) {
      this.names.set(key, n);
      if (this.names.size > NAMES) this.names.delete(this.names.keys().next().value!);
    }
    return n;
  }

  /** Adds a frame to the visit it belongs to, if any. */
  private tag(f: Frame, d: Decoded): void {
    const t = d.inner?.tcp ? d.inner : d;
    const tcp = t.tcp;
    if (!tcp) return;
    const here = (o: Open) => !d.inner && this.siteOf(f.cable) === o.site;
    const http = tcp.dport === INGRESS_PORT || tcp.sport === INGRESS_PORT;
    for (const o of this.open) {
      if (f.at < o.from || (o.until !== null && f.at > o.until) || o.frames.length >= TRIP_FRAMES) continue;
      const system = (a: string) => o.systems.has(a);
      const mine =
        // The visitor's own connection, to the way in, on its place's cables.
        (here(o) && http && (t.src === o.client || t.dst === o.client)) ||
        // The way in's relay to a box's layer 7 router, on the place's cables.
        (here(o) && http && (t.src === serviceIp || t.dst === serviceIp)) ||
        // That box's layer 7 router and a replica: from its system address to an app address, and back.
        (system(t.src) && this.isApp(t.dst)) ||
        (system(t.dst) && this.isApp(t.src)) ||
        // A replica the box asked, and a store.
        (o.asked.has(t.src) && tcp.dport === HTTP_PORT) ||
        (o.asked.has(t.dst) && tcp.sport === HTTP_PORT);
      if (!mine) continue;
      // The relay's opening names the box the way in hands the visit to.
      if (here(o) && t.src === serviceIp && tcp.dport === INGRESS_PORT && tcp.syn && !tcp.ack) {
        const h = Number(/^10\.0\.0\.(\d+)$/.exec(t.dst)?.[1] ?? 0);
        const box = atSite(this.world, o.site).find((i) => hostOf(this.world, i) === h);
        if (box !== undefined) {
          o.entry = box;
          o.systems.add(systemAddress(box));
        }
      }
      if (system(t.src) && this.isApp(t.dst)) o.asked.add(t.dst);
      if (system(t.dst) && this.isApp(t.src)) o.heard.add(t.src);
      // A connection is named per link: the same frame is recorded on each link it crosses (a box's drawn cable is several).
      const conn = `${f.link} ${t.src}:${tcp.sport}>${t.dst}:${tcp.dport}`;
      const back = `${f.link} ${t.dst}:${tcp.dport}>${t.src}:${tcp.sport}`;
      o.frames.push({ frame: { ...f, visit: o.id }, src: t.src, dst: t.dst, conn, back, syn: tcp.syn && !tcp.ack, synAck: tcp.syn && tcp.ack });
      f.visit = o.id;
      return;
    }
  }

  private siteOf(cable: string): number {
    const [kind = '', n = ''] = cable.split(':');
    const k = Number(n);
    if (kind === 'box') return this.world.boxes[k]?.site ?? -1;
    if (kind === 'visitor') return this.world.visitors[k]?.site ?? -1;
    return k;
  }

  /** An address in the unique local range that is neither a LAN address nor a system address: an app address. */
  private isApp(addr: string): boolean {
    return /^fd/.test(addr) && !addr.startsWith('fd00:1a:') && !addr.startsWith('fd62:7261:6d00:');
  }

  private finish(o: Open): Trip {
    // An app address the box asked that never sent anything back; and a SYN sent again on the
    // same connection and link before any answer to it: the one before went unanswered.
    const silent = new Set([...o.asked].filter((a) => !o.heard.has(a)));
    const again = new Set<number>();
    o.frames.forEach((x, j) => {
      if (!x.syn) return;
      for (let k = j + 1; k < o.frames.length; k++) {
        const y = o.frames[k]!;
        if (y.synAck && y.conn === x.back) return;
        if (y.syn && y.conn === x.conn) {
          again.add(j);
          return;
        }
      }
    });
    // A request the visitor got no answer to at all (its device said `failed=`, or it never
    // answered): the request it sent went unanswered (0030, finding 1: bytes sent to a front that
    // then went away).
    const noAnswer = (o.status ?? 0) === 0;
    const lost = (x: Open['frames'][number], j: number) => silent.has(x.dst) || again.has(j) || (noAnswer && x.src === o.client && x.frame.proto === 'HTTP');
    const frames = o.frames.map((x, j) => (lost(x, j) ? { ...x.frame, lost: true, info: `${x.frame.info}, no answer` } : x.frame));
    const unanswered: string[] = [];
    o.frames.forEach((x, j) => {
      if (lost(x, j) && !unanswered.includes(x.frame.to)) unanswered.push(x.frame.to);
    });
    const cables: string[] = [];
    for (const f of frames) if (!cables.includes(f.cable)) cables.push(f.cable);
    return { id: o.id, site: o.site, entry: o.entry, frames, cables, unanswered, status: o.status ?? 0 };
  }
}
