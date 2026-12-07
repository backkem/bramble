// Two tabs, linked by hand (decision 0058): the page's end of the link, on the main thread. Only a
// page opened with `?tabs=host` or `?tabs=join` makes any of it; any other page never reaches this
// code past `tabsFromQuery`, and fetches, opens and draws nothing more than before.
//
// - The meeting: decision 0056's seam, a room of exactly two peers that carries opaque envelopes
//   and keeps none (`Meeting`: `post` and `listen`). Its stand-ins: a `BroadcastChannel` named for
//   the room, between two tabs of one browser (`&meet=channel`, the default), and the person (`&meet=hand`:
//   the page shows its envelope as text, to copy into the other tab).
// - Or the signaller (`&meet=signaller`, decision 0060): not a third `Meeting` but a third way to
//   the same connection. The signaller's SDK makes the `RTCPeerConnection` and negotiates it
//   itself (`signaller.ts`); the page adds its two channels to it as it does to its own (`adopt`),
//   and everything after the channels open is the same.
// - The envelope: 0056's `bwm1`: kind (1 offer, 2 answer), a session of 8 random bytes, the SDP
//   with every candidate in it (no trickle). The joining tab offers, and posts its offer every
//   second until an answer for its session comes; the host answers every offer, the same answer
//   for a session it has heard.
// - The link: the browser's own `RTCPeerConnection`, no ICE servers (one browser, or one machine:
//   host candidates are enough), two negotiated data channels: `frames` (id 0), unordered and
//   never retransmitted, one frame a message, both ways; `owner` (id 1), ordered and reliable, for
//   the few lines the two tabs' owners exchange: the joining tab asks for invites, the host answers
//   with its contact and one invite for each box. `frames` is id 2, not 0, since decision 0060:
//   the signaller's SDK holds id 0 for its own channel, and one layout serves every meeting.

import type { Ground } from './ground.js';
import { decodeLine, encodeLine, type Line } from './lines.js';
import type { Action, FromRun, ToRun } from './protocol.js';
import type { SignallerMeeting, SignallerState } from './signaller.js';

/** Who a tab is in the link: the host answers and its mesh is the one joined; the other offers and joins it. */
export type Role = 'host' | 'join';

/** How the two tabs meet: a `BroadcastChannel`, the person, or the signaller (decision 0060). */
export type Meet = 'channel' | 'hand' | 'signaller';

/** What the switch asked for (`?tabs=host|join`, `&room=`, `&meet=channel|hand|signaller`, `&keep=1`). */
export interface TabsAsked {
  role: Role;
  room: string;
  meet: Meet;
  /** Keep the frames put in, so that the run can be replayed (`edge.ts`); a digest of them is kept always. */
  keep: boolean;
  /** The joining tab's invitation through the signaller: the fragment it was opened with (never sent to a server). */
  invitation: string | null;
}

/** The run's part of the switch: its role, its ground, and whether it keeps the frames it puts in. */
export interface TabsInit {
  role: Role;
  ground: Ground;
  keep: boolean;
  /**
   * A founding tab that applies its app as soon as its own boxes are members (decision 0064), as
   * the page alone does, rather than once a joining tab's boxes are in (0058's `?tabs=host`, which
   * waits so that the app's first placement spreads over both tabs).
   */
  alone?: boolean;
  /**
   * The tab meets through its own node (decision 0067, section 13.4; the build's `BRAMBLE_MEETING`):
   * its box 0 starts its meeting device, HTTP edge device and home router through its fabric, as a
   * `brambled` box that meets does, with no page link and no edge at its Internet. `relay`: the
   * relay's base URL; `root`: the signaller root's text, put on the meeting device's own disk.
   */
  meet?: { relay: string; root: string };
}

/** The switch, from the page's query; null for every page without `tabs=`. */
export function tabsFromQuery(params: URLSearchParams): TabsAsked | null {
  const role = params.get('tabs');
  if (role !== 'host' && role !== 'join') return null;
  const room = (params.get('room') ?? 'bramble').replace(/[^a-zA-Z0-9_-]/g, '').slice(0, 64) || 'bramble';
  const m = params.get('meet');
  const meet: Meet = m === 'hand' || m === 'signaller' ? m : 'channel';
  let invitation: string | null = null;
  if (meet === 'signaller' && role === 'join' && location.hash.length > 1) {
    // The bundle is the whole of this tab's access to the room: out of the address bar and its
    // history at once, kept in memory only (a reload needs the invitation again; "Start over" has it).
    invitation = location.hash.slice(1);
    history.replaceState(null, '', location.pathname + location.search);
  }
  return { role, room, meet, keep: params.get('keep') === '1', invitation };
}

// ---- the meeting ----

/** Decision 0056's meeting seam: a room of two peers that carries envelopes and keeps none. */
export interface Meeting {
  /** Posts an envelope to the other peer; lost if it is not there. */
  post(envelope: Uint8Array): void;
  /** Each envelope the other peer posted, as it comes. */
  listen(heard: (envelope: Uint8Array) => void): void;
  close(): void;
}

/** Two tabs of one browser: a `BroadcastChannel` named for the room. */
export function channelMeeting(room: string): Meeting {
  const bc = new BroadcastChannel(`bramble-tabs-${room}`);
  return {
    post: (e) => bc.postMessage(e),
    listen: (heard) => {
      bc.onmessage = (m) => {
        if (m.data instanceof Uint8Array) heard(m.data);
      };
    },
    close: () => bc.close(),
  };
}

/** The person: the page shows each envelope it posts as text, and takes one pasted (`paste`). */
export function handMeeting(show: (text: string) => void): Meeting & { paste(text: string): boolean } {
  let heard: ((e: Uint8Array) => void) | null = null;
  return {
    post: (e) => show(btoa(String.fromCharCode(...e))),
    listen: (h) => {
      heard = h;
    },
    paste: (text) => {
      try {
        const bytes = Uint8Array.from(atob(text.trim()), (c) => c.charCodeAt(0));
        if (!heard || !unseal(bytes)) return false;
        heard(bytes);
        return true;
      } catch {
        return false;
      }
    },
    close: () => {},
  };
}

const MAGIC = [0x62, 0x77, 0x6d, 0x31]; // "bwm1"
const OFFER = 1;
const ANSWER = 2;
const hex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');

/** 0056's envelope: "bwm1" | kind | session (8) | length (u32, big-endian) | SDP (UTF-8). */
export function seal(kind: number, session: Uint8Array, sdp: string): Uint8Array {
  const body = new TextEncoder().encode(sdp);
  const b = new Uint8Array(17 + body.length);
  b.set(MAGIC, 0);
  b[4] = kind;
  b.set(session, 5);
  new DataView(b.buffer).setUint32(13, body.length);
  b.set(body, 17);
  return b;
}
/** An envelope read, or null for any other bytes (another version, a length that does not add up, SDP that is not UTF-8). */
export function unseal(b: Uint8Array): { kind: number; session: string; sdp: string } | null {
  if (b.length < 17 || MAGIC.some((m, i) => b[i] !== m)) return null;
  const len = new DataView(b.buffer, b.byteOffset, b.byteLength).getUint32(13);
  if (b.length !== 17 + len || (b[4] !== OFFER && b[4] !== ANSWER)) return null;
  try {
    return { kind: b[4]!, session: hex(b.subarray(5, 13)), sdp: new TextDecoder('utf-8', { fatal: true }).decode(b.subarray(17)) };
  } catch {
    return null;
  }
}

// ---- the link ----

/**
 * The page's two channels on a connection, the same for every meeting (decisions 0058 and 0060)
 * and for the tabs a passkey finds (0061): `owner` (id 1), ordered and reliable, lines of JSON;
 * `frames` (id 2), unordered and never retransmitted, one Ethernet frame a message. Negotiated, so
 * neither side announces them in-band, and a carrier at the other end (a box's, decision 0056)
 * needs no more than these two ids; id 0 is the signaller's.
 */
export function linkChannels(pc: RTCPeerConnection): { frames: RTCDataChannel; owner: RTCDataChannel } {
  const frames = pc.createDataChannel('frames', { negotiated: true, id: 2, ordered: false, maxRetransmits: 0 });
  const owner = pc.createDataChannel('owner', { negotiated: true, id: 1 });
  frames.binaryType = 'arraybuffer';
  return { frames, owner };
}

/** How often the joining tab posts its offer until it is answered (0056: the meeting keeps nothing). */
const RESEND_MS = 1_000;
/** Frames waiting in the channel's buffer past which more are dropped, as a full queue drops them. */
const BUFFERED_MAX = 1 << 20;
/**
 * A frame larger than this goes as two datagrams: Chrome's SCTP fragments a message under its path
 * MTU of 1,200 bytes of IP packet, about 1,150 of chunk payload after the DTLS, UDP and SCTP headers
 * (0056 measured str0m at 1,150). Counted, to set beside what the connection's statistics say.
 */
const CHUNK = 1_150;

/** What the owners say over `owner`: the joining tab's ask, and the host's answer (two of the owner lines, decision 0067). */
type OwnerLine = Extract<Line, { want: 'invites' } | { mesh: unknown }>;

/** The link's state, for the page and the checks. */
export interface TabsState {
  role: Role;
  room: string;
  meet: Meet;
  seed: string;
  /** `meeting`: no channel yet; `open`: both channels open; `closed`: it was open and closed. */
  state: 'meeting' | 'open' | 'closed';
  /** Wall ms from the page's start: the offer or the answer posted first, the channels open. */
  posted: number | null;
  opened: number | null;
  /** Frames sent and received over `frames`, their bytes, and frames dropped (channel not open, or full). */
  sent: number;
  sentBytes: number;
  received: number;
  receivedBytes: number;
  dropped: number;
  /** The largest frame sent, and how many sent were over `CHUNK` bytes (two datagrams on the wire, decision 0056, section 5). */
  largest: number;
  overChunk: number;
  /** Lines over `owner`, as sent and received. */
  owner: { sent: string[]; received: string[] };
  /** The candidate pair ICE chose: each side's type. */
  pair: { local: string; remote: string } | null;
  /** The envelope to copy, when the meeting is by hand. */
  envelope: string | null;
  /** Through the signaller: the meeting as it stands, the invitation the host tab shows, or why the tab cannot meet at all. */
  signaller: SignallerState | null;
  invitation: string | null;
  unable: string | null;
}

export class TabsLink {
  readonly state: TabsState;
  private pc: RTCPeerConnection | null = null;
  private frames: RTCDataChannel | null = null;
  private owner: RTCDataChannel | null = null;
  private session: Uint8Array | null = null;
  private answered = new Map<string, Uint8Array>();
  private resend: ReturnType<typeof setInterval> | null = null;
  private inbound: Uint8Array[] = [];
  private flushing = false;
  private readonly meeting: (Meeting & { paste?(text: string): boolean }) | null;
  private signaller: SignallerMeeting | null = null;
  /** Redraws the line the page shows of the link. */
  private readonly line: () => void;
  private changed(): void {
    this.line();
  }

  constructor(
    asked: TabsAsked,
    seed: string,
    /** The joining tab's boxes of the start: how many invites it asks for. */
    private readonly boxes: number,
    /** Sends to the run (frames to put in), and carries out an action of the run (the owners' lines). */
    private readonly toRun: (m: ToRun) => void,
    private readonly act: (a: Action) => void,
    /** The other tab's boxes as this tab's boxes see them, in words, for the line. */
    readonly others: () => string,
  ) {
    const { invitation: _secret, ...shown } = asked;
    this.state = { ...shown, seed, state: 'meeting', posted: null, opened: null, sent: 0, sentBytes: 0, received: 0, receivedBytes: 0, dropped: 0, largest: 0, overChunk: 0, owner: { sent: [], received: [] }, pair: null, envelope: null, signaller: null, invitation: null, unable: null };
    this.line = showLink(this);
    if (asked.meet === 'signaller') {
      this.meeting = null;
      void this.meetBySignaller(asked);
      return;
    }
    this.meeting =
      asked.meet === 'hand'
        ? handMeeting((text) => {
            this.state.envelope = text;
            this.changed();
          })
        : channelMeeting(asked.room);
    this.meeting.listen((e) => void this.heard(e));
    if (asked.role === 'join') void this.offer();
  }

  /** The joining tab's invitation, kept for "Start over" (`again`). */
  private invitation: string | null = null;

  /**
   * Through the signaller (decision 0060): its module and package fetched now, the room made (the
   * host) or read from the invitation (the joining tab), and the SDK's driver started; every
   * connection it makes gets the page's channels.
   */
  private async meetBySignaller(asked: TabsAsked): Promise<void> {
    const unable = (why: string) => {
      this.state.unable = why;
      this.changed();
    };
    let mod: typeof import('./signaller.js');
    try {
      mod = await import('./signaller.js');
    } catch (err) {
      return unable(`The signaller could not be loaded: ${err instanceof Error ? err.message : String(err)}`);
    }
    const settings = mod.signallerSettings();
    if (!settings.relay) return unable('Meeting through the signaller is not configured on this page: it was built without a relay. Two tabs of one browser can still link without one (leave out &meet=signaller), and two browsers by hand (&meet=hand).');
    let bundle;
    try {
      if (asked.role === 'host') {
        const room = mod.makeRoom(settings);
        bundle = room.bundle;
        this.state.invitation = room.invitation;
      } else {
        if (!asked.invitation) return unable('This tab has no invitation: open the link the host tab shows (a reload forgets it; the invitation is kept in this tab’s memory only).');
        const read = mod.bundleFromInvitation(asked.invitation, settings);
        if (typeof read === 'string') return unable(read);
        bundle = read;
        this.invitation = asked.invitation;
      }
      this.signaller = new mod.SignallerMeeting(bundle, settings, (pc) => this.adopt(pc), () => this.changed());
      this.state.signaller = this.signaller.state;
      this.signaller.start();
    } catch (err) {
      return unable(`The signaller could not start: ${err instanceof Error ? err.message : String(err)}`);
    }
  }

  /**
   * "Start over" in a linked tab loads it again (decision 0058); a joining tab that met through the
   * signaller loads its invitation again, which it kept in memory, not in the address.
   */
  again(): void {
    if (this.invitation) history.replaceState(null, '', `${location.pathname}${location.search}#${this.invitation}`);
    location.reload();
  }

  /** An envelope pasted by the person (`&meet=hand`); false when it is not one. */
  paste(text: string): boolean {
    return this.meeting?.paste?.(text) ?? false;
  }

  /** What the run sent for the link: frames handed out, or the host's answer for the joining tab. */
  fromRun(m: FromRun): void {
    if (m.type === 'edge') {
      for (const f of m.frames) {
        if (this.frames?.readyState !== 'open' || this.frames.bufferedAmount > BUFFERED_MAX) {
          this.state.dropped += 1;
          continue;
        }
        this.frames.send(f as Uint8Array<ArrayBuffer>);
        this.state.sent += 1;
        this.state.sentBytes += f.length;
        if (f.length > this.state.largest) this.state.largest = f.length;
        if (f.length > CHUNK) this.state.overChunk += 1;
      }
    } else if (m.type === 'mesh') this.say({ mesh: { contact: m.contact, invites: m.invites } });
  }

  close(): void {
    if (this.resend) clearInterval(this.resend);
    this.signaller?.stop();
    this.pc?.close();
    this.meeting?.close();
  }

  /** The page's own exchange (a `BroadcastChannel`, or by hand): a connection it makes itself. */
  private connection(): RTCPeerConnection {
    const pc = new RTCPeerConnection({ iceServers: [] });
    this.adopt(pc);
    return pc;
  }

  /**
   * The page's two channels on a connection, whoever makes it: the page's own exchange, or the
   * signaller's SDK (decision 0060), which then holds id 0 for its `siggy-signaling` channel.
   */
  private adopt(pc: RTCPeerConnection): void {
    const { frames, owner } = linkChannels(pc);
    // A new connection through the signaller after the last link closed: meeting again.
    if (this.signaller && this.state.state === 'closed') this.state.state = 'meeting';
    frames.binaryType = 'arraybuffer';
    frames.onmessage = (e) => {
      const f = new Uint8Array(e.data as ArrayBuffer);
      this.state.received += 1;
      this.state.receivedBytes += f.length;
      this.inbound.push(f);
      if (!this.flushing) {
        this.flushing = true;
        queueMicrotask(() => {
          this.flushing = false;
          this.toRun({ type: 'edge', frames: this.inbound.splice(0) });
        });
      }
    };
    const opened = () => {
      if (frames.readyState !== 'open' || owner.readyState !== 'open' || this.state.state !== 'meeting') return;
      this.state.state = 'open';
      this.state.opened = Math.round(performance.now());
      if (this.resend) clearInterval(this.resend);
      if (this.state.role === 'join') this.say({ want: 'invites', boxes: Math.min(this.boxes, 8) });
      void this.readPair();
      this.changed();
    };
    frames.onopen = opened;
    owner.onopen = opened;
    owner.onmessage = (e) => this.heardOwner(String(e.data));
    // The other tab gone (closed, reloaded, its machine asleep): its channels close, or ICE gives
    // up on the pair. A connection this one replaced says nothing.
    const closed = () => {
      if (this.pc !== pc || this.state.state !== 'open') return;
      this.state.state = 'closed';
      // Through the signaller the host meets again, for the next joining tab (the SDK's session
      // ended with the link); a joining tab does not (decision 0058: its boxes joined this host).
      if (this.signaller && this.state.role === 'host') {
        pc.close();
        this.signaller.start();
      }
      this.changed();
    };
    frames.onclose = closed;
    owner.onclose = closed;
    // A listener, not the handler: the signaller's SDK sets its own on a connection it makes.
    pc.addEventListener('connectionstatechange', () => {
      if (pc.connectionState === 'failed' || pc.connectionState === 'closed') closed();
    });
    this.pc = pc;
    this.frames = frames;
    this.owner = owner;
  }

  /** The SDP with every candidate in it: the meeting carries one envelope each way. */
  private static async gathered(pc: RTCPeerConnection): Promise<string> {
    if (pc.iceGatheringState !== 'complete') {
      await new Promise<void>((r) => {
        pc.addEventListener('icegatheringstatechange', () => pc.iceGatheringState === 'complete' && r());
      });
    }
    return pc.localDescription!.sdp;
  }

  private async offer(): Promise<void> {
    const pc = this.connection();
    await pc.setLocalDescription();
    const sdp = await TabsLink.gathered(pc);
    this.session = crypto.getRandomValues(new Uint8Array(8));
    const envelope = seal(OFFER, this.session, sdp);
    const post = () => {
      this.state.posted ??= Math.round(performance.now());
      this.meeting?.post(envelope);
    };
    post();
    this.resend = setInterval(post, RESEND_MS);
  }

  private async heard(bytes: Uint8Array): Promise<void> {
    const e = unseal(bytes);
    if (!e) return;
    if (this.state.role === 'join') {
      if (e.kind !== ANSWER || !this.session || e.session !== hex(this.session) || this.pc?.signalingState !== 'have-local-offer') return;
      await this.pc.setRemoteDescription({ type: 'answer', sdp: e.sdp });
      return;
    }
    if (e.kind !== OFFER) return;
    // The same answer to an offer heard before; a new session only while no link is open.
    const again = this.answered.get(e.session);
    if (again) return this.meeting?.post(again);
    if (this.state.state === 'open') return;
    this.pc?.close();
    const pc = this.connection();
    this.state.state = 'meeting';
    await pc.setRemoteDescription({ type: 'offer', sdp: e.sdp });
    await pc.setLocalDescription();
    const sdp = await TabsLink.gathered(pc);
    const answer = seal(ANSWER, Uint8Array.from(e.session.match(/../g)!, (h) => parseInt(h, 16)), sdp);
    this.answered.set(e.session, answer);
    this.state.posted ??= Math.round(performance.now());
    this.meeting?.post(answer);
  }

  private say(line: OwnerLine): void {
    const text = encodeLine(line);
    if (text === null || this.owner?.readyState !== 'open') return;
    this.owner.send(text);
    this.state.owner.sent.push(text);
    this.changed();
  }

  /** The other owner's line: the host is asked for invites; the joining tab is given them. Each becomes an action of the run. */
  private heardOwner(text: string): void {
    this.state.owner.received.push(text);
    // Only an owner line in its one text (decision 0067); anything else is ignored.
    const line = decodeLine(text);
    if (line === null) return;
    if (this.state.role === 'host' && 'want' in line) this.act({ kind: 'invites', boxes: line.boxes });
    else if (this.state.role === 'join' && 'mesh' in line) this.act({ kind: 'mesh', contact: line.mesh.contact, invites: line.mesh.invites });
    this.changed();
  }

  /**
   * What the browser counted for the link: the `frames` channel's messages and bytes each way, and
   * the chosen candidate pair's datagrams and bytes (every channel's, with SCTP's acknowledgements
   * and DTLS's records). More datagrams than messages, beyond the acknowledgements, is frames split.
   */
  async stats(): Promise<Record<string, number> | null> {
    const stats = await this.pc?.getStats();
    if (!stats) return null;
    const out: Record<string, number> = {};
    stats.forEach((s: Record<string, unknown>) => {
      if (s.type === 'data-channel' && s.label === 'frames') {
        for (const k of ['messagesSent', 'messagesReceived', 'bytesSent', 'bytesReceived']) out[`frames.${k}`] = Number(s[k] ?? 0);
      }
      if (s.type === 'transport' && typeof s.selectedCandidatePairId === 'string') {
        const pair = stats.get(s.selectedCandidatePairId) as Record<string, unknown> | undefined;
        for (const k of ['packetsSent', 'packetsReceived', 'bytesSent', 'bytesReceived']) out[`pair.${k}`] = Number(pair?.[k] ?? 0);
      }
    });
    return out;
  }

  private async readPair(): Promise<void> {
    const stats = await this.pc?.getStats();
    stats?.forEach((s: { type: string; selectedCandidatePairId?: string }) => {
      if (s.type !== 'transport' || !s.selectedCandidatePairId) return;
      const pair = stats.get(s.selectedCandidatePairId) as { localCandidateId: string; remoteCandidateId: string } | undefined;
      if (!pair) return;
      const type = (id: string) => (stats.get(id) as { candidateType?: string } | undefined)?.candidateType ?? '?';
      this.state.pair = { local: type(pair.localCandidateId), remote: type(pair.remoteCandidateId) };
    });
    this.changed();
  }
}

/**
 * What the page shows of the link, and nothing else: one line (the role, the room, the seed, the
 * link's state, the frames each way), and, met by hand, the envelope to copy and a field for the
 * other tab's. Redrawn when the link changes, and every second for the counts.
 */
/** What the page says of the STUN servers it was built with, or nothing: each learns a tab's address. */
function stunNote(): string {
  const stun = (document.querySelector('meta[name="bramble-stun"]')?.getAttribute('content') ?? '').split(',').filter(Boolean);
  if (stun.length === 0) return '';
  return ` To find a way between two networks this tab also asks ${stun.map((s) => s.replace(/^stuns?:/, '')).join(' and ')} for its own outside address: whoever runs that learns this tab’s address, and nothing else.`;
}

/** Where a meeting through the signaller stands, in words (decision 0060). */
function meetingWords(s: TabsState): string {
  const g = s.signaller;
  if (!g) return s.unable ? 'not meeting' : 'loading the signaller';
  if (g.phase === 'negotiating' || g.phase === 'handover') return 'meeting the other tab through the relay';
  const waiting = s.role === 'host' ? 'waiting for the other tab to open the invitation' : 'waiting for the host tab';
  const bell = g.doorbell === 'listening' ? ', listening on the relay’s doorbell' : '';
  const rung = g.rung ? '; the other tab rang' : g.rang > 0 ? `; rang ${g.rang} ${g.rang === 1 ? 'time' : 'times'}` : '';
  const relay = g.relayState === 'subscribed' ? ', on the relay' : g.relayState === 'connecting' ? ', connecting to the relay' : '';
  return `${waiting}${relay}${bell}${rung}`;
}

function showLink(link: TabsLink): () => void {
  const el = document.createElement('section');
  el.id = 'tabs';
  el.setAttribute('aria-label', 'Linked tabs');
  el.style.cssText = 'font: 13px/1.4 system-ui, sans-serif; padding: 6px 16px;';
  const p = document.createElement('p');
  p.id = 'tabs-line';
  p.style.margin = '0';
  el.append(p);
  let out: HTMLTextAreaElement | null = null;
  if (link.state.meet === 'hand') {
    const hand = document.createElement('div');
    out = document.createElement('textarea');
    out.readOnly = true;
    out.rows = 2;
    out.setAttribute('aria-label', 'This tab’s envelope, to copy into the other tab');
    const input = document.createElement('textarea');
    input.rows = 2;
    input.setAttribute('aria-label', 'The other tab’s envelope');
    const take = document.createElement('button');
    take.type = 'button';
    take.textContent = 'Take the other tab’s envelope';
    take.addEventListener('click', () => {
      if (link.paste(input.value)) input.value = '';
    });
    for (const t of [out, input]) t.style.cssText = 'width: 100%; box-sizing: border-box; font: 11px monospace;';
    hand.append('This tab’s envelope, to copy:', out, 'The other tab’s, pasted:', input, take);
    el.append(hand);
  }
  // Through the signaller (decision 0060): the host's invitation to copy, and what the relay's
  // operator learns, said where the relay is first used.
  let invite: HTMLInputElement | null = null;
  let note: HTMLParagraphElement | null = null;
  if (link.state.meet === 'signaller') {
    note = document.createElement('p');
    note.id = 'tabs-relay';
    note.style.cssText = 'margin: 4px 0 0; font-size: 12px; opacity: .8;';
    if (link.state.role === 'host') {
      const row = document.createElement('div');
      row.style.cssText = 'display: flex; gap: 6px; margin-top: 4px;';
      invite = document.createElement('input');
      invite.id = 'tabs-invitation';
      invite.readOnly = true;
      invite.setAttribute('aria-label', 'The invitation: open it in the other tab, on this machine or another');
      invite.style.cssText = 'flex: 1; font: 11px monospace;';
      const copy = document.createElement('button');
      copy.type = 'button';
      copy.textContent = 'Copy the invitation';
      copy.addEventListener('click', () => {
        if (!invite?.value) return;
        invite.select();
        void navigator.clipboard?.writeText(invite.value).catch(() => {});
      });
      row.append(invite, copy);
      el.append(row);
    }
    el.append(note);
  }
  document.body.prepend(el);
  const draw = () => {
    const s = link.state;
    const g = s.signaller;
    const what =
      s.state === 'meeting'
        ? s.meet === 'signaller'
          ? meetingWords(s)
          : s.role === 'join'
            ? 'offering'
            : 'waiting for an offer'
        : s.state === 'open'
          ? `linked${g?.sas ? `; check code ${g.sas} (compare it with the other tab’s: when both show the same, nobody sits between them)` : ''}`
          : 'the link closed';
    const others = link.others();
    // What is not supported, said where it happens (decision 0058, "What a person meets").
    const gone =
      s.state !== 'closed'
        ? ''
        : s.role === 'host'
          ? ' The joining tab is gone: its boxes are marked down here as any box that goes away is. A tab that joins again (reloaded, or another) is linked and invited as before; its boxes are new boxes.'
          : s.meet === 'signaller'
            ? ' The host tab is gone: its boxes are marked down here, and this tab’s boxes stay in a mesh no one hosts. To join again, open a new invitation from the host tab (Start over opens this one again, which links only while the same host tab is open).'
            : ' The host tab is gone: its boxes are marked down here, and this tab’s boxes stay in a mesh no one hosts. To join again, reload this tab once the host tab is back.';
    const met = s.meet === 'hand' ? `room ${s.room}, met by hand` : s.meet === 'signaller' ? `met through the relay ${g?.relay ?? ''}` : `room ${s.room}, met in this browser`;
    const trouble = s.unable ?? (s.state !== 'open' ? g?.problem : null) ?? null;
    p.textContent = `Linked tabs: this tab ${s.role === 'host' ? 'hosts the mesh' : 'joins the other tab’s mesh'}; ${met}; seed ${s.seed}; ${what}; frames out ${s.sent}, in ${s.received}${s.dropped ? `, dropped ${s.dropped}` : ''}${others ? `; ${others}` : ''}.${trouble ? ` ${trouble}` : ''}${gone} Start over reloads a linked tab.`;
    if (out && s.envelope !== null && out.value !== s.envelope) out.value = s.envelope;
    if (invite && s.invitation && invite.value !== s.invitation) invite.value = s.invitation;
    if (note && g) {
      note.textContent = `The relay at ${g.relay} carries the two tabs’ meeting sealed end to end, and is left once they are linked. Its operator learns this tab’s address, when it waits and meets, its device’s clock offset and how long its proof of work took, which other address it meets in this room, and the sizes and timing of what passes; never the invitation, the link’s addresses (its candidates) or anything sent after.${stunNote()} Whoever holds the invitation can join this tab’s mesh while its room lasts, a day: pass it only to the tab you mean.`;
    }
  };
  setInterval(draw, 1_000);
  return draw;
}
