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

/** A supplier that reports each translation to `told`. */
export function supplier(told: (t: Translated) => void): Supplier {
  const urls = new Map<string, string>();
  const revoke = (digest: string) => {
    const url = urls.get(digest);
    if (url !== undefined) URL.revokeObjectURL(url);
    urls.delete(digest);
  };
  /** Asks a translator Worker of its own; it is ended when it answers, fails or runs past TRANSLATE_MS. */
  const translate = (ask: TranslateAsk) =>
    new Promise<TranslateAnswer>((resolve) => {
      const worker = new Worker(new URL('translator.js', import.meta.url), { type: 'module' });
      const end = (answer: TranslateAnswer) => {
        clearTimeout(timer);
        worker.terminate();
        resolve(answer);
      };
      const timer = setTimeout(() => end({ error: `it took over ${TRANSLATE_MS / 1000} s and was ended` }), TRANSLATE_MS);
      worker.onmessage = ({ data }: MessageEvent<TranslateAnswer>) => end(data);
      worker.onerror = (e) => {
        e.preventDefault();
        end({ error: `its translator could not be started${e.message ? ` (${e.message})` : ''}` });
      };
      worker.postMessage(ask, [ask.bytes]);
    });
  return {
    async supply(digest, bytes) {
      const t0 = performance.now();
      const answer = await translate({ name: 'image', digest, bytes: bytes.slice().buffer as ArrayBuffer });
      const told1 = { digest, bytes: bytes.length };
      // All a person sees of a failure is the node's `replica-failed reason=<these words>`
      // (wasmnet translates when the replica is made, after the node's `image-supplied`): they
      // say that it was this tab, and why.
      const refuse = (why: string): never => {
        const words = `this tab could not translate it: ${why}`;
        told({ ...told1, ms: { check: 0, generator: 0, translate: 0, compile: 0, total: Math.round(performance.now() - t0) }, error: words });
        throw new Error(words);
      };
      if ('error' in answer) return refuse(answer.error);
      const t1 = performance.now();
      const modules: Record<string, WebAssembly.Module> = {};
      try {
        for (const [file, core] of Object.entries(answer.cores)) modules[file] = await WebAssembly.compile(core);
      } catch (err) {
        return refuse(`a core module did not compile: ${err instanceof Error ? err.message : String(err)}`);
      }
      const compile = Math.round(performance.now() - t1);
      revoke(digest);
      const url = URL.createObjectURL(new Blob([answer.glue], { type: 'text/javascript' }));
      urls.set(digest, url);
      told({ ...told1, ms: { ...answer.ms, compile, total: Math.round(performance.now() - t0) } });
      return { url, modules, digest };
    },
    dropped: revoke,
  };
}
