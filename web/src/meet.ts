// What the page serves a tab's node that meets (decision 0067, sections 10.2, 12 and 13.4), in the
// run's Worker, and nothing more: the node starts its HTTP edge device `x0` and its meeting device
// `m0` through its fabric, as `brambled`'s does, from the same component bytes; where `brambled`
// links a component into each image, the page serves the import from the browser instead.
//
// - `x0` (`bramble-http-edge-page`): `bramble:http-fetch/fetch`, a request whole, with the Worker's
//   `fetch`; `bramble:http-fetch/socket`, each WebSocket by number, with the Worker's `WebSocket`.
//   The node holds the rules (its one rule: the meeting device to the relay), the bounds and the
//   lines; the page holds none.
// - `m0` (`bramble-meeting`): `bramble:meeting/peers`, by messages to the page's main thread, which
//   alone has `RTCPeerConnection` (`peers.ts`); the real wall clock and the browser's random bytes,
//   which its keys and the relay's clock checks need (11.3's exception, as on `brambled`).
//
// Every answer lands at whatever instant the run is at when it comes, and nothing keeps it: a run
// that meets is not replayable past its first real answer (10.2).

import type { DeviceDescriptor } from './network.js';
import type { PeerEvent, PeerOp } from './protocol.js';
import { EDGE_IMAGE, MEETING_IMAGE } from './world.js';

type Imports = Record<string, Record<string, unknown>>;

/** jco reads a thrown value's `payload` as a WIT `result`'s error arm. */
const fail = (payload: unknown, words?: string) => Object.assign(new Error(words ?? JSON.stringify(payload)), { payload });
const words = (err: unknown) => (err instanceof Error ? err.message : String(err));

// ---- the HTTP edge device ----

/** Fields `fetch` writes itself or refuses: the edge device's request is checked already, and these belong to its connection. */
const OWN = new Set(['host', 'connection', 'content-length', 'transfer-encoding', 'upgrade', 'te', 'keep-alive', 'trailer', 'expect', 'proxy-connection']);

/** `bramble:http-fetch/fetch.send`: one request, whole, by the Worker's `fetch`. */
async function send(method: string, url: string, fields: [string, Uint8Array][], body: Uint8Array) {
  const headers = new Headers();
  const text = new TextDecoder();
  for (const [k, v] of fields) if (!OWN.has(k.toLowerCase())) headers.append(k, text.decode(v));
  let r: Response;
  try {
    r = await fetch(url, { method, headers, body: method === 'GET' || method === 'HEAD' ? undefined : (body as Uint8Array<ArrayBuffer>), credentials: 'omit', cache: 'no-store' });
  } catch (err) {
    throw fail(words(err), words(err));
  }
  const out: [string, Uint8Array][] = [];
  const bytes = new TextEncoder();
  r.headers.forEach((v, k) => out.push([k, bytes.encode(v)]));
  return { status: r.status, fields: out, body: new Uint8Array(await r.arrayBuffer()) };
}

type Message = { tag: 'text'; val: string } | { tag: 'binary'; val: Uint8Array };
/** Messages a WebSocket keeps that its device has not asked for yet; past it the socket is closed, as a message too large is (1009). */
const QUEUED = 1_024;

/** One WebSocket of the edge device, over the Worker's `WebSocket`. */
class Socket {
  private readonly queue: Message[] = [];
  private wake: (() => void) | null = null;
  ended: [number, string] | undefined;
  constructor(readonly ws: WebSocket) {
    ws.binaryType = 'arraybuffer';
    ws.onmessage = (e) => {
      if (this.queue.length >= QUEUED) return void this.close(1009, 'too many messages waiting');
      this.queue.push(typeof e.data === 'string' ? { tag: 'text', val: e.data } : { tag: 'binary', val: new Uint8Array(e.data as ArrayBuffer) });
      this.woken();
    };
    ws.onclose = (e) => {
      this.ended ??= [e.code, e.reason];
      this.woken();
    };
  }
  private woken(): void {
    const w = this.wake;
    this.wake = null;
    w?.();
  }
  send(m: Message): boolean {
    if (this.ended || this.ws.readyState !== WebSocket.OPEN) return false;
    this.ws.send(m.tag === 'text' ? m.val : (m.val as Uint8Array<ArrayBuffer>));
    return true;
  }
  async receive(): Promise<Message | undefined> {
    for (;;) {
      const m = this.queue.shift();
      if (m) return m;
      if (this.ended) return undefined;
      await new Promise<void>((r) => (this.wake = r));
    }
  }
  close(code: number, reason: string): void {
    this.ended ??= [code, reason];
    // A browser closes only with 1000 or 3000 to 4999; any other code goes as 1000, its own kept here.
    try {
      this.ws.close(code === 1000 || (code >= 3000 && code <= 4999) ? code : 1000, reason.slice(0, 120));
    } catch {
      this.ws.close();
    }
    this.woken();
  }
}

const sockets = new Map<number, Socket>();
let nextSocket = 1;

/**
 * `bramble:http-fetch/socket`: the edge device's WebSockets by number. A browser's WebSocket sends
 * no fields of its caller's (the meeting sends its credential as subprotocols, decision 0067, 11.6)
 * and does not say why an opening failed: a refusal and a broken connection are both `failed`.
 */
const socket = {
  open(url: string, protocols: string[]): Promise<[number, string | undefined]> {
    return new Promise((resolve, reject) => {
      let ws: WebSocket;
      try {
        ws = new WebSocket(url, protocols);
      } catch (err) {
        return reject(fail({ tag: 'failed', val: words(err) }, words(err)));
      }
      ws.onopen = () => {
        const id = nextSocket++;
        sockets.set(id, new Socket(ws));
        resolve([id, ws.protocol || undefined]);
      };
      ws.onerror = () => reject(fail({ tag: 'failed', val: 'the WebSocket did not open' }));
    });
  },
  async send(id: number, m: Message): Promise<boolean> {
    return sockets.get(id)?.send(m) ?? false;
  },
  async receive(id: number): Promise<Message | undefined> {
    return sockets.get(id)?.receive();
  },
  closed(id: number): [number, string] | undefined {
    const s = sockets.get(id);
    return s ? s.ended : [1006, 'unknown socket'];
  },
  async close(id: number, code: number, reason: string): Promise<void> {
    sockets.get(id)?.close(code, reason);
    sockets.delete(id);
  },
};

// ---- the meeting device ----

/** What the run posts to the page for a peer connection, and how it hears its events. */
export interface PeerLine {
  post(id: number, op: PeerOp): void;
}

/** The meeting device's peers by id, each waiting for its next event. */
const peers = new Map<number, Peer>();
let nextPeer = 1;

/** `bramble:meeting/peers`' `peer`: its calls go to the page's main thread, its events come back (`heard`). */
class Peer {
  private readonly id = nextPeer++;
  private readonly events: (PeerEvent | null)[] = [];
  private wake: (() => void) | null = null;
  private ended = false;
  constructor() {
    peers.set(this.id, this);
    line?.post(this.id, { kind: 'make' });
  }
  describe(offer: boolean): void {
    line?.post(this.id, { kind: 'describe', offer });
  }
  setRemote(offer: boolean, sdp: string): void {
    line?.post(this.id, { kind: 'remote', offer, sdp });
  }
  addCandidate(candidate: string): void {
    line?.post(this.id, { kind: 'candidate', candidate });
  }
  send(channel: number, text: boolean, data: Uint8Array): void {
    line?.post(this.id, { kind: 'send', channel, text, data: data.slice() });
  }
  async next(): Promise<PeerEvent | undefined> {
    for (;;) {
      const e = this.events.shift();
      if (e) return e;
      if (e === null || this.ended) {
        this.ended = true;
        return undefined;
      }
      await new Promise<void>((r) => (this.wake = r));
    }
  }
  heard(e: PeerEvent | null): void {
    this.events.push(e);
    const w = this.wake;
    this.wake = null;
    w?.();
  }
  /** The meeting device dropped it (jco calls `Symbol.dispose` on a host resource it drops, where there is one). */
  drop(): void {
    peers.delete(this.id);
    line?.post(this.id, { kind: 'close' });
  }
}

// `Symbol.dispose` where the browser has it: what jco calls when the guest drops a host resource.
const DISPOSE = (Symbol as { dispose?: symbol }).dispose;
if (DISPOSE) Object.defineProperty(Peer.prototype, DISPOSE, { value: Peer.prototype.drop });

let line: PeerLine | null = null;

/** An event the page heard on peer `id` (null: it failed or closed, and every event was given). */
export function peerHeard(id: number, event: PeerEvent | null): void {
  peers.get(id)?.heard(event);
}

const NS = 1_000_000_000n;
/** The real wall clock, as `wasi:clocks` gives it. */
/** How far the page's clock is from this Worker's, in ms. */
let wallSkew = 0;
/** Takes the page's clock as the meeting's: `ms`, the page's minus this Worker's. */
export function setWall(ms: number): void {
  wallSkew = ms;
}
function realNow() {
  const ns = BigInt(Date.now() + wallSkew) * 1_000_000n;
  return { seconds: ns / NS, nanoseconds: Number(ns % NS) };
}
function realBytes(len: bigint): Uint8Array {
  const out = new Uint8Array(Number(len));
  for (let o = 0; o < out.length; o += 65_536) crypto.getRandomValues(out.subarray(o, o + 65_536));
  return out;
}

/**
 * `Network.create`'s `deviceImports` for a run whose node meets: the edge device's and the meeting
 * device's imports, by the component each is made from; every other device gets nothing extra.
 */
export function meetingImports(to: PeerLine): (d: DeviceDescriptor) => Imports | undefined {
  line = to;
  return (d): Imports | undefined => {
    if (d.component === EDGE_IMAGE) return { 'bramble:http-fetch/fetch': { send }, 'bramble:http-fetch/socket': socket };
    if (d.component === MEETING_IMAGE) {
      return {
        'bramble:meeting/peers': { Peer },
        'wasi:clocks/wall-clock': { now: realNow },
        'wasi:clocks/system-clock': { now: realNow },
        'wasi:random/random': { getRandomBytes: realBytes, getRandomU64: () => new DataView(realBytes(8n).buffer).getBigUint64(0) },
      };
    }
    return undefined;
  };
}

const MAGIC = new TextEncoder().encode('wasmnet-disk/1\n');

/** A `wasmnet-disk/1` image of these entries (wasmnet's `image.rs`): keys ascending, integers big-endian. */
export function diskImage(entries: Map<string, Uint8Array>): Uint8Array {
  const sorted = [...entries].map(([k, v]) => [new TextEncoder().encode(k), v] as const).sort(([a], [b]) => compare(a, b));
  const size = sorted.reduce((n, [k, v]) => n + 4 + k.length + 8 + v.length, MAGIC.length + 20);
  const out = new Uint8Array(size);
  const view = new DataView(out.buffer);
  out.set(MAGIC);
  let o = MAGIC.length;
  let bytes = 0;
  for (const [k, v] of sorted) {
    view.setUint32(o, k.length);
    out.set(k, o + 4);
    o += 4 + k.length;
    view.setBigUint64(o, BigInt(v.length));
    out.set(v, o + 8);
    o += 8 + v.length;
    bytes += k.length + v.length;
  }
  view.setUint32(o, 0xffff_ffff);
  view.setBigUint64(o + 4, BigInt(sorted.length));
  view.setBigUint64(o + 12, BigInt(bytes));
  return out;
}

/** The entries of a `wasmnet-disk/1` image the simulator gave (`wn_disk_export`). */
export function diskEntries(image: Uint8Array): Map<string, Uint8Array> {
  const out = new Map<string, Uint8Array>();
  const view = new DataView(image.buffer, image.byteOffset, image.byteLength);
  let o = MAGIC.length;
  for (;;) {
    const kl = view.getUint32(o);
    if (kl === 0xffff_ffff) return out;
    const k = new TextDecoder().decode(image.subarray(o + 4, o + 4 + kl));
    o += 4 + kl;
    const vl = Number(view.getBigUint64(o));
    out.set(k, image.slice(o + 8, o + 8 + vl));
    o += 8 + vl;
  }
}

function compare(a: Uint8Array, b: Uint8Array): number {
  for (let i = 0; i < Math.min(a.length, b.length); i++) if (a[i] !== b[i]) return a[i]! - b[i]!;
  return a.length - b.length;
}

