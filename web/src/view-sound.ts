// `bramble:speaker` and `bramble:microphone` (decision 0112) in the Worker of a view: what the view plays goes
// from its stream to the thread for sound, and what is heard comes from there, by a port that the page
// hands over when it has opened the one or the other (view-audio.ts).

import type { FromEar, FromMouth, ToEar, ToMouth } from './view-worklet.js';
import type { FromSenses } from './view-words.js';

/** A `stream<f32>` that the view writes, as its glue gives it. */
interface Samples {
  read(count: number): Promise<{ value?: ArrayLike<number>; done?: boolean }>;
  return?(): unknown;
}

const rated = (rate: number): boolean => rate >= 8000 && rate <= 96_000;
const refuse = (trouble: string): never => {
  throw Object.assign(new Error(trouble), { payload: trouble });
};

/** `moved` is called after anything that the view may have waited for. */
export function sound(tell: (word: FromSenses) => void, moved: () => void) {
  let count = 0;
  /** Whoever waits for one to be opened. */
  const waiting = new Map<number, { opened(port?: MessagePort): void; refused(trouble: string): void }>();
  /** What ends the sound of now, and the hearing of now. */
  let hush: () => void = () => {};
  let deafen: { id: number; end(): void } | undefined;
  let lost = 0;

  const ask = (word: FromSenses & { id: number }): Promise<MessagePort | undefined> =>
    new Promise((opened, fail) => {
      waiting.set(word.id, { opened, refused: (trouble) => fail(Object.assign(new Error(trouble), { payload: trouble })) });
      tell(word);
    });

  const speaker = {
    async play(rate: number, channels: number, samples: Samples): Promise<void> {
      if (!rated(rate) || (channels !== 1 && channels !== 2)) {
        await samples.return?.();
        return refuse('not-supported');
      }
      const id = (count += 1);
      hush();
      let aborted = false;
      const ended = new Promise<undefined>((r) => (hush = () => ((aborted = true), r(undefined))));
      let port: MessagePort | undefined;
      try {
        port = await Promise.race([ask({ kind: 'play', id, rate, channels }), ended]);
        if (port) await Promise.race([pour(samples, port, moved), ended]);
      } finally {
        port?.close();
        waiting.delete(id);
        tell({ kind: 'stop', id });
        await samples.return?.();
      }
      if (aborted) refuse('aborted');
    },
  };

  const microphone = {
    async listen(rate: number, voice: boolean): Promise<AsyncIterable<Float32Array>> {
      if (!rated(rate)) return refuse('not-supported');
      deafen?.end();
      const id = (count += 1);
      let port: MessagePort | undefined;
      let end!: () => void;
      let over = false;
      const ended = new Promise<undefined>((r) => (end = () => ((over = true), r(undefined))));
      deafen = { id, end };
      port = await ask({ kind: 'listen', id, rate, voice });
      lost = 0;
      if (!port) end();
      const close = (): IteratorResult<Float32Array> => {
        port?.close();
        port = undefined;
        tell({ kind: 'deaf', id });
        return { value: undefined, done: true };
      };
      const heard: AsyncIterableIterator<Float32Array> = {
        [Symbol.asyncIterator]: () => heard,
        async next() {
          if (over || !port) return close();
          const from = port;
          const some = new Promise<FromEar>((r) => (from.onmessage = ({ data }) => (r(data), moved())));
          from.postMessage((rate / 10) satisfies ToEar);
          const got = await Promise.race([some, ended]);
          if (!got) return close();
          lost = got.lost;
          return { value: got.samples, done: false };
        },
        // The view dropped it, perhaps while it waited for more.
        async return() {
          end();
          return close();
        },
      };
      return heard;
    },
    lost: (): bigint => BigInt(lost),
  };

  return {
    speaker,
    microphone,
    opened(id: number, port?: MessagePort): void {
      const one = waiting.get(id);
      if (one) one.opened(port);
      else port?.close();
      waiting.delete(id);
    },
    refused(id: number, trouble: string): void {
      waiting.get(id)?.refused(trouble);
      waiting.delete(id);
    },
    closed(id: number): void {
      if (deafen?.id === id) deafen.end();
    },
  };
}

/** Passes the samples on as fast as they are played, and is done when the last of them was. */
function pour(samples: Samples, port: MessagePort, moved: () => void): Promise<void> {
  return new Promise((done, fail) => {
    let room = 0;
    let busy = false;
    const more = async (): Promise<void> => {
      if (busy || room <= 0) return;
      busy = true;
      const { value, done: over } = await samples.read(room);
      busy = false;
      const some = Float32Array.from(value ?? []);
      room -= some.length;
      if (some.length) port.postMessage(some satisfies ToMouth, [some.buffer]);
      if (over) port.postMessage('end' satisfies ToMouth);
      else await more();
    };
    port.onmessage = ({ data }: MessageEvent<FromMouth>) => {
      if (data === 'end') done();
      else {
        room += data;
        more().catch(fail);
      }
      moved();
    };
  });
}
