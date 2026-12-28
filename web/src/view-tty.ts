// `bramble:tty/program` (decision 0116) in the Worker of a view: a program at a terminal, behind three addresses. What it
// writes is the answer of `GET <at>screen`, which does not end; what is typed goes by `POST <at>keys`, one request after the
// other so that it stays in order, and the size by `POST <at>size`. A program that cannot be reached is asked for again and
// again, and what was typed meanwhile goes to it then.
// Where the program can hear, `GET <at>hears` answers; it tells that it listens, or no more, by a command of its own among what it
// writes, and what is said goes by `POST <at>hears/<n>` for the so-many-th that listens, until `DELETE`.

import type { FromProgram } from './view-words.js';

/** A stream of numbers that the view writes, as its glue gives it. */
interface Written {
  read(count: number): Promise<{ value?: ArrayLike<number>; done?: boolean }>;
  return?(): unknown;
}

interface Size {
  columns: number;
  rows: number;
}

/** What one request takes. */
const PIECE = 32 * 1024;
/** How long until a program that did not answer is asked again, in milliseconds, and until keys that did not arrive go again. */
const AGAIN = 1000;
const SOON = 300;
/** The command by which a program tells that it listens: `<n>`, or nothing when it does no more. And how often it hears that somebody is there, in milliseconds. */
const LISTENS = 7771;
const SIGN = 1000;
/** Bytes of a tenth of a second of what is said. */
const TENTH = 3200;

const later = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

/** `at`: where the program is; without it there is none. `moved` is called after anything the view may have waited for. */
export function program(at: () => string | undefined, moved: () => void, tell: (word: FromProgram) => void) {
  const post = async (what: string, body: string | Uint8Array<ArrayBuffer>): Promise<boolean> =>
    (await fetch(at() + what, { method: 'POST', body }).catch(() => undefined))?.ok ?? false;

  let joined = false;
  let there!: () => void;
  const isThere = new Promise<void>((r) => (there = r));
  let size: Size = { columns: 80, rows: 24 };
  let sized: Promise<unknown> = Promise.resolve();
  const say = (columns: number, rows: number): void => void (sized = sized.then(() => post('size', `${columns} ${rows}`)));

  /** The program that listens now, by its number, and whoever waits for one. */
  let listens = '';
  let wakes: (() => void) | undefined;
  /** What tells that one that nobody is heard any more. */
  let over: () => void = () => {};
  const listened = (word: string): void => {
    if (!/^\d*$/.test(word)) return;
    listens = word;
    over();
    if (word) wakes?.();
  };

  /** Passes on what is said, for as long as the program of this number listens. */
  async function speaks(from: Written): Promise<void> {
    const where = `hears/${listens}`;
    let ended = !listens;
    const end = new Promise<undefined>((r) => (over = () => ((ended = true), r(undefined))));
    let said: Uint8Array<ArrayBuffer>[] = [];
    let done = false;
    // A tenth of a second goes at once: the program's machine keeps so many pieces for it, however short they are.
    const waits = (): boolean => !done && said.reduce((all, piece) => all + piece.length, 0) < TENTH;
    let more: () => void = () => {};
    const send = async (): Promise<void> => {
      // The first at once, with nothing in it: somebody is here, though the microphone may not be open yet.
      while (!ended) {
        // Joined at once: what is said while something is waited for would be lost with the list it came to.
        const all = new Uint8Array(said.reduce((long, piece) => long + piece.length, 0));
        let to = 0;
        for (const piece of said) (all.set(piece, to), (to += piece.length));
        said = all.length > PIECE ? [all.subarray(PIECE)] : [];
        if (!(await post(where, all.subarray(0, PIECE)))) over();
        else if (!said.length && done) return void (await fetch(at() + where, { method: 'DELETE' }).catch(() => undefined));
        else if (waits()) await Promise.race([new Promise<void>((r) => (more = r)), later(SIGN)]);
      }
    };
    void send();
    while (!done) {
      const read = from.read(PIECE);
      const got = await Promise.race([read, end]);
      if (!got) {
        // What it was about to read is let come first.
        void read.then(() => from.return?.()).then(moved, moved);
        return;
      }
      if (got.value?.length) said.push(new Uint8Array(Int16Array.from(got.value).buffer));
      done = got.done ?? false;
      if (!waits()) more();
      moved();
    }
  }

  /** What is typed and has not gone. */
  let typed: Uint8Array<ArrayBuffer>[] = [];
  let sending = false;
  async function send(): Promise<void> {
    if (sending || !joined) return;
    sending = true;
    while (joined && typed.length > 0) {
      // Taken before the wait: what is typed during it comes after.
      const taken = typed;
      typed = [];
      const all = taken.length === 1 ? taken[0]! : new Uint8Array(await new Blob(taken).arrayBuffer());
      const piece = all.subarray(0, PIECE);
      if (all.length > PIECE) typed.unshift(all.subarray(PIECE));
      if (!(await post('keys', piece))) {
        typed.unshift(piece);
        await later(SOON);
      }
    }
    sending = false;
  }

  async function pass(from: Written): Promise<void> {
    for (;;) {
      const { value, done } = await from.read(PIECE);
      if (value?.length) {
        typed.push(Uint8Array.from(value));
        void send();
      }
      moved();
      if (done) return;
    }
  }

  const its = {
    async join(now: Size, from: Written): Promise<AsyncIterable<Uint8Array>> {
      size = now;
      if (at() === undefined) {
        const sentence = 'There is no program here for a terminal.';
        await from.return?.();
        throw Object.assign(new Error(sentence), { payload: sentence });
      }
      void pass(from);
      let answer: Response | undefined;
      for (;;) {
        answer = await fetch(at() + 'screen').catch(() => undefined);
        if (answer?.ok && answer.body) break;
        // Whoever stands before the program may know why.
        const words = answer ? (await answer.text().catch(() => '')).trim() : '';
        tell({ kind: 'joins', words: words.slice(0, 500) || 'Connecting' });
        await later(AGAIN);
      }
      joined = true;
      there();
      tell({ kind: 'joined' });
      // One row less and back: the program draws its screen whole, whatever the first bytes began in the middle of.
      say(size.columns, Math.max(2, size.rows - 1));
      say(size.columns, size.rows);
      void send();
      setTimeout(moved);
      const reader = answer.body!.getReader();
      const says: AsyncIterableIterator<Uint8Array> = {
        [Symbol.asyncIterator]: () => says,
        async next() {
          const { value } = await reader.read().catch(() => ({ value: undefined }));
          if (!value) joined = false;
          // Once the kit has it.
          setTimeout(moved);
          return value ? { value, done: false } : { value: undefined, done: true };
        },
        async return() {
          joined = false;
          await reader.cancel().catch(() => undefined);
          return { value: undefined, done: true };
        },
      };
      return says;
    },
    resize(now: Size): void {
      size = now;
      if (joined) say(now.columns, now.rows);
    },
    told(number: number, text: string): void {
      if (number === LISTENS) listened(text);
      tell({ kind: 'told', number, text });
    },
    follow: (address: string): void => tell({ kind: 'follow', address }),
  };
  const hearing = {
    async offered(): Promise<boolean> {
      if (at() === undefined) return false;
      await isThere;
      for (;;) {
        const answer = await fetch(at() + 'hears').catch(() => undefined);
        // Whoever stands before the program did not reach it, else: it has not said.
        if (answer && answer.status < 500) {
          setTimeout(moved);
          return answer.ok;
        }
        await later(AGAIN);
      }
    },
    async wanted(): Promise<void> {
      await new Promise<void>((r) => (wakes = r));
      setTimeout(moved);
    },
    hear: (sound: Written): void => void speaks(sound).catch((err) => console.warn('the microphone:', err)),
  };
  return { program: its, hearing };
}
