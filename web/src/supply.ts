// What the run gives wasmnet's page binding for a component the node supplies (decision 0071):
// the binding's `NetworkOptions.supply(digest, bytes)`, which the simulator calls once a
// controller's `components.supply` passed its checks (the digest, the size limits, the import
// admission), and which answers where to load the component from. The bytes are translated in a
// Worker of their own (translator.ts), started for each translation and ended after it, so the
// generator's memory goes with it, and ended early past TRANSLATE_MS. The glue is loaded from a
// `blob:` URL (the page's policy names no scripts, decision 0071), the core modules compiled
// here. A translation that fails or is ended fails the replica wasmnet was making, and the node
// says so (`replica-failed reason=<these words>`, decision 0071); the tab runs on.

import type { ComponentSource } from './network.js';
import type { TranslateAnswer, TranslateAsk } from './translator.js';

/**
 * The longest a translation may take, in ms of the wall clock. The node's translation takes
 * about 0.7 s on a desktop and Pages' 0.4 s (decision 0071); a phone several times that. Past it
 * the Worker is ended: an image the generator cannot finish is the replica's failure, not the tab's.
 * The simulator waits for the translation inside its step, so the bound is under the page's own
 * (`STALL_MS`, 6 s), past which a step that has not ended stops the whole run.
 */
export const TRANSLATE_MS = 5_000;

/** One translation, as the run tells the page. */
export interface Translated {
  digest: string;
  bytes: number;
  /** Wall ms: the digest checked, the generator loaded (its first import, or nothing), translated, the core modules compiled. */
  ms: { check: number; generator: number; translate: number; compile: number; total: number };
  /** Why it failed, if it did. */
  error?: string;
}

/** The supply hook and what goes with it: `dropped` revokes a component's glue URL once the simulator let it go. */
export interface Supplier {
  supply(digest: string, bytes: Uint8Array): Promise<ComponentSource>;
  dropped(digest: string): void;
}

/** A component as `instantiate` takes it: where its glue is (a `blob:` URL, the caller's to revoke) and its core modules, compiled. */
export interface Made {
  url: string;
  modules: Record<string, WebAssembly.Module>;
  glue: string;
  ms: Omit<Translated['ms'], 'total'>;
}

/**
 * Translates a component in a translator Worker of its own, which is ended when it answers, fails or, if
 * `within` is given, runs past so many ms. Fails with the reason, in words.
 */
export async function make(ask: TranslateAsk, within?: number): Promise<Made> {
  const answer = await new Promise<TranslateAnswer>((resolve) => {
    const worker = new Worker(new URL('translator.js', import.meta.url), { type: 'module' });
    const end = (answer: TranslateAnswer) => {
      clearTimeout(timer);
      worker.terminate();
      resolve(answer);
    };
    const timer = within === undefined ? undefined : setTimeout(() => end({ error: `it took over ${within / 1000} s and was ended` }), within);
    worker.onmessage = ({ data }: MessageEvent<TranslateAnswer>) => end(data);
    worker.onerror = (e) => {
      e.preventDefault();
      end({ error: `its translator could not be started${e.message ? ` (${e.message})` : ''}` });
    };
    worker.postMessage(ask, [ask.bytes]);
  });
  if ('error' in answer) throw new Error(answer.error);
  const t1 = performance.now();
  const modules: Record<string, WebAssembly.Module> = {};
  try {
    for (const [file, core] of Object.entries(answer.cores)) modules[file] = await WebAssembly.compile(core);
  } catch (err) {
    throw new Error(`a core module did not compile: ${err instanceof Error ? err.message : String(err)}`);
  }
  const url = URL.createObjectURL(new Blob([answer.glue], { type: 'text/javascript' }));
  return { url, modules, glue: answer.glue, ms: { ...answer.ms, compile: Math.round(performance.now() - t1) } };
}

/** A supplier that reports each translation to `told`. */
export function supplier(told: (t: Translated) => void): Supplier {
  const urls = new Map<string, string>();
  const revoke = (digest: string) => {
    const url = urls.get(digest);
    if (url !== undefined) URL.revokeObjectURL(url);
    urls.delete(digest);
  };
  return {
    async supply(digest, bytes) {
      const t0 = performance.now();
      const all = (ms: Omit<Translated['ms'], 'total'>) => ({ digest, bytes: bytes.length, ms: { ...ms, total: Math.round(performance.now() - t0) } });
      try {
        const { url, modules, ms } = await make({ name: 'image', digest, bytes: bytes.slice().buffer as ArrayBuffer }, TRANSLATE_MS);
        revoke(digest);
        urls.set(digest, url);
        told(all(ms));
        return { url, modules, digest };
      } catch (err) {
        // All a person sees of a failure is the node's `replica-failed reason=<these words>`
        // (wasmnet translates when the replica is made, after the node's `image-supplied`): they
        // say that it was this tab, and why.
        const words = `this tab could not translate it: ${(err as Error).message}`;
        told({ ...all({ check: 0, generator: 0, translate: 0, compile: 0 }), error: words });
        throw new Error(words);
      }
    },
    dropped: revoke,
  };
}
