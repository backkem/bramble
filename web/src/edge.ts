// The run's end of the link between two tabs (decision 0058): where the other tab's Internet
// attaches to this one's, and what the run keeps of the frames the other tab sent.
//
// The other tab's world attaches at this tab's Internet switch (`wan`), through a stand-in for the
// far side: a switch with one port (`far`), cabled to the Internet's last port like a home router's
// cable, whose port is wasmnet's edge (`Network.setEdge`, wasmnet `bbb5f7f`). Every frame the
// Internet sends towards it is handed out (`onEdge`) and posted to the page, which sends it over
// the data channel; every frame the other tab sent is put in at the same port (`inject`) at the end
// of the step it reached the run in, one nanosecond after that step's deadline, so after `now()`.
//
// Frames put in are the run's inputs. The run always keeps a SHA-256 chained over all of them (each
// one's step, instant and bytes, in order). Asked to (`&keep=1`), it also keeps the frames
// themselves, up to `KEEP_FRAMES` and `KEEP_BYTES`; a replay (`Init.injected`) puts them in at the
// same steps and instants, in a network without the edge, and so gives the same journal, as
// wasmnet's "Edges" says it does. Not asked, or past either bound, `Done.edge.injected` is null and
// the run cannot be replayed: at rest two linked tabs exchange about 18,000 frames a minute each
// way (decision 0058), which no tab should keep unasked.

import type { EdgeFrame, Network, PortRef } from './network.js';

/** A frame the run put in: the step at whose end, the instant (ns) and the bytes. */
export interface Injected {
  step: number;
  at: bigint;
  bytes: Uint8Array;
}

/** What the run says of its edge when it ends. */
export interface EdgeDone {
  /** Frames handed out to the page, and put in from it, and their bytes. */
  out: number;
  outBytes: number;
  in: number;
  inBytes: number;
  /** Frames from the other tab dropped because the run's queue was full (the run was paused, or behind). */
  dropped: number;
  /** SHA-256, chained over every frame put in (its step, instant and bytes), as hex. */
  digest: string;
  /** The frames put in, when the run was asked to keep them and kept all of them; null otherwise. */
  injected: Injected[] | null;
}

/** The stand-in for the far side, and its cable to the Internet. */
export const FAR = 'far';
/** The most frames the run keeps for a replay, and their bytes (decision 0041's bounds). */
const KEEP_FRAMES = 200_000;
const KEEP_BYTES = 64 << 20;
/** The most frames waiting to be put in, past which they are dropped as a full queue drops them. */
const QUEUE = 4_096;

const hex = (b: ArrayBuffer) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, '0')).join('');

export class Edge {
  private queue: Uint8Array[] = [];
  private kept: Injected[] | null;
  private keptBytes = 0;
  private chain = '';
  private counts = { out: 0, outBytes: 0, in: 0, inBytes: 0, dropped: 0 };

  private constructor(
    private readonly net: Network,
    private readonly port: PortRef,
    /** A replay's frames to put in, by step; null in a live run. */
    private readonly script: Map<number, Injected[]> | null,
    keep: boolean,
  ) {
    this.kept = keep && !script ? [] : null;
  }

  /**
   * Makes the stand-in and cables it to `wan`'s port `wanPort` with `latency` (ns) and the cable
   * options `options`. A live run (`script` null) makes the port an edge; a replay does not, and
   * puts in `script`'s frames instead. `keep`: a live run keeps the frames it puts in, for a replay.
   */
  static async make(net: Network, wan: { port(id: number): PortRef }, wanPort: number, latency: bigint, options: Parameters<Network['link']>[3], script: Injected[] | null, keep: boolean): Promise<Edge> {
    const far = await net.device(FAR, 'switch', { ports: '1' });
    net.link(wan.port(wanPort), far.port(0), latency, options);
    const port = far.port(0);
    if (!script) net.setEdge(port);
    const byStep = script ? new Map<number, Injected[]>() : null;
    for (const f of script ?? []) {
      const at = byStep!.get(f.step);
      if (at) at.push(f);
      else byStep!.set(f.step, [f]);
    }
    return new Edge(net, port, byStep, keep);
  }

  /** The frames the network sent towards the far side, for the page to send (`run`'s `onEdge`). */
  handOut(frames: EdgeFrame[]): Uint8Array[] {
    this.counts.out += frames.length;
    for (const f of frames) this.counts.outBytes += f.bytes.length;
    // Copied to their own buffers: a view would carry its whole buffer to the page.
    return frames.map((f) => f.bytes.slice());
  }

  /** Frames the other tab sent, waiting for the step's end. */
  take(frames: Uint8Array[]): void {
    for (const f of frames) {
      if (this.queue.length >= QUEUE) this.counts.dropped += 1;
      else this.queue.push(f);
    }
  }

  /** Puts in, at the end of step `step` (`at`: after its deadline), what waited, or the replay's frames of that step. */
  async putIn(step: number, at: bigint): Promise<void> {
    const frames = this.script ? (this.script.get(step) ?? []) : this.queue.splice(0).map((bytes) => ({ step, at, bytes }));
    for (const f of frames) {
      this.net.op({ kind: 'inject', device: this.port.device, port: this.port.port, bytes: f.bytes, at: f.at });
      this.counts.in += 1;
      this.counts.inBytes += f.bytes.length;
      if (this.kept) {
        this.keptBytes += f.bytes.length;
        if (this.kept.length >= KEEP_FRAMES || this.keptBytes > KEEP_BYTES) this.kept = null;
        else this.kept.push(f);
      }
    }
    if (frames.length > 0) {
      const head = new TextEncoder().encode(`${this.chain}\n${step} ${frames.map((f) => `${f.at}:${f.bytes.length}`).join(' ')}\n`);
      const all = new Uint8Array(head.length + frames.reduce((n, f) => n + f.bytes.length, 0));
      all.set(head);
      let o = head.length;
      for (const f of frames) {
        all.set(f.bytes, o);
        o += f.bytes.length;
      }
      this.chain = hex(await crypto.subtle.digest('SHA-256', all));
    }
  }

  done(): EdgeDone {
    return { ...this.counts, digest: this.chain, injected: this.kept };
  }
}
