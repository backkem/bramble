// `wasi:keyvalue/store` for the view of this Worker: the little it keeps from one opening to the next
// (decision 0107), in the browser's IndexedDB under a name the page gives. The view's calls answer at
// once, so all of it is read before the view starts, and what it sets is written behind it: at once, or
// as soon as the last writing is done. A view for which the page names no place has no store.

/** The one store there is, by the name every view opens it. */
const NAME = 'view';
/** The most a view keeps: the bytes of its names and values together, and how many there are. */
const BYTES = 65_536;
const NAMES = 256;

const DATABASE = 'bramble-views';
const TABLE = 'kept';

type Refused = { tag: 'no-such-store' } | { tag: 'access-denied' } | { tag: 'other'; val: string };
/** How the translator is told the `err` of a `result`: a thrown value with a `payload`. */
const refuse = (payload: Refused): Error => Object.assign(new Error(payload.tag), { payload });

const long = (name: string): number => new TextEncoder().encode(name).length;

function done<T>(asked: IDBRequest<T>): Promise<T> {
  return new Promise((yes, no) => {
    asked.onsuccess = () => yes(asked.result);
    asked.onerror = () => no(asked.error);
  });
}

type All = Map<string, Uint8Array>;
let all: All | undefined;
let database: IDBDatabase;
let place: string;
let changed = false;
let writing: Promise<void> = Promise.resolve();
let busy = false;

/** What was put there, if it is a store of ours. */
function whole(found: unknown): All {
  const is = found instanceof Map && found.size <= NAMES && [...found].every(([name, value]) => typeof name === 'string' && value instanceof Uint8Array) && size(found) <= BYTES;
  return is ? found : new Map();
}

const size = (of: All, but?: string): number => [...of].reduce((n, [name, value]) => (name === but ? n : n + long(name) + value.length), 0);

/** Reads what is kept in this place. Without a place, or where the browser keeps nothing, there is no store. */
export async function find(at: string | undefined): Promise<void> {
  if (at === undefined) return;
  place = at;
  try {
    const opening = indexedDB.open(DATABASE, 1);
    opening.onupgradeneeded = () => opening.result.createObjectStore(TABLE);
    database = await done(opening);
    all = whole(await done(database.transaction(TABLE).objectStore(TABLE).get(place)));
  } catch (err) {
    console.warn('what this view keeps is not to be had:', err);
  }
}

/** Writes until nothing is changed. A view goes on whatever comes of it: it was told that it is kept, and
 * forgets when it is not. */
async function write(): Promise<void> {
  busy = true;
  while (changed) {
    changed = false;
    try {
      // One transaction: the old store or this one is there, and nothing between.
      const step = database.transaction(TABLE, 'readwrite');
      step.objectStore(TABLE).put(all, place);
      await new Promise<void>((yes, no) => {
        step.oncomplete = () => yes();
        step.onabort = () => no(step.error);
      });
    } catch (err) {
      console.warn('what this view keeps was not written:', err);
    }
  }
  // In one step with the last look at `changed`: what is set after this starts a writing of its own.
  busy = false;
}

function put(): void {
  changed = true;
  if (!busy) writing = write();
}

/** When all that was set is written, what was set meanwhile too. */
export async function written(): Promise<void> {
  while (busy) await writing;
}

function kept(): All {
  if (!all) throw refuse({ tag: 'access-denied' });
  return all;
}

class Bucket {
  get(name: string): Uint8Array | undefined {
    return kept().get(name);
  }
  set(name: string, value: Uint8Array): void {
    const all = kept();
    const old = all.get(name);
    if (old && old.length === value.length && old.every((byte, i) => byte === value[i])) return;
    if (size(all, name) + long(name) + value.length > BYTES) throw refuse({ tag: 'other', val: `a view keeps ${BYTES} bytes, its names among them` });
    if (!old && all.size === NAMES) throw refuse({ tag: 'other', val: `a view keeps ${NAMES} values` });
    // A copy: the bytes may lie in the view's own memory.
    all.set(name, value.slice());
    put();
  }
  delete(name: string): void {
    if (kept().delete(name)) put();
  }
  exists(name: string): boolean {
    return kept().has(name);
  }
  /** All of them at once: they are few. */
  listKeys(): { keys: string[]; cursor: undefined } {
    return { keys: [...kept().keys()].sort(), cursor: undefined };
  }
}

/** `wasi:keyvalue/store@0.2.0-draft2`. */
export const store = {
  Bucket,
  open(name: string): Bucket {
    kept();
    if (name !== NAME) throw refuse({ tag: 'no-such-store' });
    return new Bucket();
  },
};
