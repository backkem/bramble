// A view's sound on the browser's own thread for sound (decision 0112): what it plays (`mouth`) and what it
// hears (`ear`), each a ring of samples whose port the page hands to the Worker of the view. Neither waits for
// the view, nor for the page: a ring that is empty is a gap, one that is full loses its oldest.

export {};

declare const sampleRate: number;
declare function registerProcessor(name: string, processor: new (options: { processorOptions: never }) => AudioWorkletProcessor): void;
declare class AudioWorkletProcessor {
  readonly port: MessagePort;
}

/** Samples in the order they came, in memory that does not grow. */
class Ring {
  private readonly all: Float32Array;
  private from = 0;
  length = 0;
  constructor(readonly most: number) {
    this.all = new Float32Array(most);
  }
  push(sample: number): void {
    this.all[(this.from + this.length) % this.most] = sample;
    this.length += 1;
  }
  shift(): number {
    const sample = this.all[this.from]!;
    this.from = (this.from + 1) % this.most;
    this.length -= 1;
    return sample;
  }
}

/** From the Worker: samples, never more than it was told there is room for; or the end. */
export type ToMouth = Float32Array | 'end';
/** To the Worker: there is room for so many more; or the last of it was played. */
export type FromMouth = number | 'end';

class Mouth extends AudioWorkletProcessor {
  private readonly channels: number;
  private readonly ring: Ring;
  private ended = false;
  /** It holds back until the ring is half full, or this many moments have gone by: at the start and after a gap. */
  private waits: number;
  private readonly patience: number;
  private played = 0;
  /** The last sound, and what is still taken from it where one that does not join on follows: no crackle. */
  private readonly last: number[];
  private readonly step: number[];
  private broken = true;
  private begun = false;

  constructor({ processorOptions: { channels } }: { processorOptions: { channels: number } }) {
    super();
    this.channels = channels;
    this.ring = new Ring(Math.round(sampleRate / 20) * channels);
    this.port.postMessage(this.ring.most satisfies FromMouth);
    this.waits = this.patience = Math.round(sampleRate / 40);
    this.last = Array(channels).fill(0);
    this.step = Array(channels).fill(0);
    this.port.onmessage = ({ data }: MessageEvent<ToMouth>) => {
      if (data === 'end') this.ended = true;
      else for (const sample of data) this.ring.push(Math.max(-1, Math.min(1, sample || 0)));
    };
  }

  process(_: Float32Array[][], [out]: Float32Array[][]): boolean {
    const { ring, channels, last, step } = this;
    const count = out![0]!.length;
    for (let i = 0; i < count; i += 1) {
      const some = ring.length >= channels;
      if (some && this.waits > 0) this.waits = this.ended || ring.length * 2 >= ring.most ? 0 : this.waits - 1;
      const sounds = some && this.waits === 0;
      // The first of it begins from silence as it is.
      const joins = sounds === !this.broken || !this.begun;
      this.begun ||= sounds;
      if (!some && !this.broken) this.waits = this.patience;
      for (let c = 0; c < channels; c += 1) {
        const sample = sounds ? ring.shift() : 0;
        if (!joins) step[c] = last[c]! - sample;
        step[c] = Math.abs(step[c]!) < 1e-4 ? 0 : step[c]! * 0.98;
        out![c]![i] = last[c] = sample + step[c]!;
      }
      this.broken = !sounds;
      if (sounds) this.played += channels;
    }
    if (this.played * 4 >= ring.most || (this.played && this.ended)) {
      this.port.postMessage(this.played satisfies FromMouth);
      this.played = 0;
    }
    if (!this.ended || ring.length >= channels || step.some((rest) => rest !== 0)) return true;
    this.port.postMessage('end' satisfies FromMouth);
    return false;
  }
}

/** From the Worker: so many samples at most, once there are some. */
export type ToEar = number;
/** To the Worker: samples, and how many were lost until now. */
export interface FromEar {
  samples: Float32Array;
  lost: number;
}

class Ear extends AudioWorkletProcessor {
  private readonly ring = new Ring(sampleRate);
  private lost = 0;
  private wants = 0;

  constructor() {
    super();
    this.port.onmessage = ({ data }: MessageEvent<ToEar>) => (this.wants = data);
  }

  private give(): void {
    const samples = new Float32Array(Math.min(this.wants, this.ring.length));
    for (let i = 0; i < samples.length; i += 1) samples[i] = this.ring.shift();
    this.wants = 0;
    this.port.postMessage({ samples, lost: this.lost } satisfies FromEar, [samples.buffer]);
  }

  process([heard]: Float32Array[][]): boolean {
    for (const sample of heard?.[0] ?? []) {
      if (this.ring.length === this.ring.most) {
        this.ring.shift();
        this.lost += 1;
      }
      this.ring.push(sample);
    }
    // Some at a time: a hundredth of a second.
    if (this.wants > 0 && this.ring.length >= Math.min(this.wants, sampleRate / 100)) this.give();
    return true;
  }
}

registerProcessor('mouth', Mouth as never);
registerProcessor('ear', Ear as never);
