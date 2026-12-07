// The meeting device's peer connections in a tab (decision 0067, sections 10.2 and 11.8):
// `bramble:meeting/peers` served with the browser's own `RTCPeerConnection`, on the page's main
// thread, which alone has one. Glue and nothing more: the meeting device (the door, the rooms,
// the owner lines, which frame goes over which link) decides everything; this carries out what it
// asks and gives back what happened, in the interface's words.
//
// Each peer has the link's three negotiated channels: signalling (id 0) and owner (id 1), ordered
// and reliable; frames (id 2), unordered and never sent again. A description carries no candidate
// (each is trickled after it; the empty text ends them), as `bramble-peers` gives them on a box.

import type { PeerEvent, PeerOp } from './protocol.js';

/** Bytes waiting in a channel past which a message is dropped, as a full queue drops a frame. */
const BUFFERED_MAX = 1 << 20;
const CHANNELS: (RTCDataChannelInit & { id: number; label: string })[] = [
  { id: 0, label: 'signalling', negotiated: true },
  { id: 1, label: 'owner', negotiated: true },
  { id: 2, label: 'frames', negotiated: true, ordered: false, maxRetransmits: 0 },
];

interface Held {
  pc: RTCPeerConnection;
  channels: Map<number, RTCDataChannel>;
  /** Its calls in order: a candidate is added only once the description before it is set. */
  chain: Promise<unknown>;
}

export class Peers {
  private readonly held = new Map<number, Held>();

  constructor(
    /** An event of peer `id` for the run; null: it failed or closed. */
    private readonly heard: (id: number, event: PeerEvent | null) => void,
    private readonly iceServers: RTCIceServer[] = [],
  ) {}

  serve(id: number, op: PeerOp): void {
    if (op.kind === 'make') return this.make(id);
    const p = this.held.get(id);
    if (!p) return;
    if (op.kind === 'send') {
      const c = p.channels.get(op.channel);
      if (c?.readyState === 'open' && c.bufferedAmount <= BUFFERED_MAX) {
        if (op.text) c.send(new TextDecoder().decode(op.data));
        else c.send(op.data as Uint8Array<ArrayBuffer>);
      }
      return;
    }
    if (op.kind === 'close') return this.end(id, false);
    p.chain = p.chain.then(() => this.apply(id, p.pc, op)).catch(() => this.end(id, true));
  }

  /** Every peer closed (the run that asked for them ended). */
  closeAll(): void {
    for (const id of [...this.held.keys()]) this.end(id, false);
  }

  private make(id: number): void {
    const pc = new RTCPeerConnection({ iceServers: this.iceServers });
    const channels = new Map<number, RTCDataChannel>();
    for (const { id: n, label, ...init } of CHANNELS) {
      const c = pc.createDataChannel(label, { ...init, id: n });
      c.binaryType = 'arraybuffer';
      c.onopen = () => this.heard(id, { tag: 'channel-open', val: n });
      // A channel that closes is the other end gone (its tab closed, its page left): the browser
      // says `failed` only many seconds later, and the door must know at once (decision 0063).
      c.onclose = () => this.end(id, true);
      c.onmessage = (e) => {
        const text = typeof e.data === 'string';
        this.heard(id, { tag: 'message', val: [n, text, text ? new TextEncoder().encode(e.data as string) : new Uint8Array(e.data as ArrayBuffer)] });
      };
      channels.set(n, c);
    }
    pc.onicecandidate = (e) => this.heard(id, { tag: 'candidate', val: e.candidate?.candidate ?? '' });
    pc.onconnectionstatechange = () => {
      if (pc.connectionState === 'failed' || pc.connectionState === 'closed') this.end(id, true);
    };
    this.held.set(id, { pc, channels, chain: Promise.resolve() });
  }

  private async apply(id: number, pc: RTCPeerConnection, op: Exclude<PeerOp, { kind: 'make' | 'send' | 'close' }>): Promise<void> {
    if (op.kind === 'describe') {
      await pc.setLocalDescription(op.offer ? await pc.createOffer() : await pc.createAnswer());
      this.heard(id, { tag: 'description', val: [op.offer, pc.localDescription?.sdp ?? ''] });
    } else if (op.kind === 'remote') {
      await pc.setRemoteDescription({ type: op.offer ? 'offer' : 'answer', sdp: op.sdp });
    } else {
      // By the m-line's index, the one there is: a box's offer (str0m) names its mid at random,
      // a browser's `0` (decision 0067, section 11.12).
      await pc.addIceCandidate({ candidate: op.candidate, sdpMLineIndex: 0 });
    }
  }

  private end(id: number, tell: boolean): void {
    const p = this.held.get(id);
    if (!p) return;
    this.held.delete(id);
    p.pc.close();
    if (tell) this.heard(id, null);
  }
}
