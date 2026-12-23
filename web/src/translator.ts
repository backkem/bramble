// The translator (decision 0071): a Worker of its own that turns a component's bytes into what
// the page runs, as the page's build does under Node with the host kit's `transpile`, here with
// the same code: jco's code generator (`js-component-bindgen`, itself a component, from
// `@bytecodealliance/jco-transpile`), the WASI shim it runs on and the kit's patches, which the
// build copies to tx/ (scripts/build.mjs) and this Worker imports the first time it is asked.
// The run starts it when its node supplies an image and ends it after (supply.ts), so the
// generator's memory goes with it, and so a translation that runs too long can be ended.
//
// Asked `{ name, digest, bytes }`, it checks the bytes against the digest, translates, and answers
// `{ glue, cores, ms }` (the glue's text; the core modules' bytes by file name, transferred) or
// `{ error }`. A page check (test/images.mjs) asserts that what it makes of a component the build
// translated is the build's, byte for byte, so these options cannot part from the kit's unseen.

declare const self: DedicatedWorkerGlobalScope;

/** What this Worker is asked. */
export interface TranslateAsk {
  /** The glue's file stem, as the kit's `transpile` takes it (`<name>.js`, `<name>.core.wasm`). */
  name: string;
  /** `sha256:<hex>` the bytes must have. */
  digest: string;
  bytes: ArrayBuffer;
}

/** What it answers. */
export type TranslateAnswer = { glue: string; cores: Record<string, ArrayBuffer>; ms: { check: number; generator: number; translate: number } } | { error: string };

interface Generator {
  callBindgen<T>(run: () => T): Promise<T>;
  generate(component: Uint8Array, options: Record<string, unknown>): { files: [string, Uint8Array][] };
}
interface Patches {
  PATCHED_MARKER: string;
  applyPatches(js: string): { js: string };
}
interface Versions {
  KIT: string;
  JCO: string;
}

/** The generator, its patches and their versions, imported once, the first time this Worker is asked. */
let parts: Promise<[Generator, Patches, Versions]> | null = null;
const load = () => {
  const at = (path: string) => new URL(`tx/${path}`, import.meta.url).href;
  parts ??= Promise.all([import(at('jco-transpile/dist/component.js')), import(at('codelib-web/dist/transpile/patches.js')), import(at('versions.js'))]) as Promise<[Generator, Patches, Versions]>;
  return parts;
};

/**
 * The options jco's `transpile` hands its generator for the kit's call (`transpile(bytes, { name,
 * noWasiAsync: true })`: async instantiation, JSPI, no WASI shim), as jco 1.42.0's `prepOpts` and
 * jco-transpile 0.24.0's `transpileBytes` derive them; but no TypeScript declarations, which the
 * page's build deletes. Asked of codelib as a browser entry of its own (`docs/wasmnet-needs.md`).
 */
const options = (name: string) => ({
  name,
  map: [],
  instantiation: { tag: 'async' },
  asyncMode: { tag: 'jspi', val: { imports: [], exports: [] } },
  importBindings: undefined,
  validLiftingOptimization: false,
  tracing: false,
  callTracking: false,
  noComponentErrorWrapping: false,
  noNodejsCompat: false,
  noTypescript: true,
  tlaCompat: false,
  base64Cutoff: 5000,
  noNamespacedExports: false,
  multiMemory: false,
  bindgenEnableWasmExnref: false,
  strict: false,
  perfStringsSkipCopyUtf8Validation: false,
  perfStringsSkipCopyUtf16Validation: false,
  cmRuntimeEsModule: undefined,
  flagsAsBigint: false,
  variantsInlineCases: false,
  useNamespaceObjects: false,
  enumValuesScreamingSnakeCase: false,
  optionalResultPayloads: false,
  nominalResources: false,
  asyncImportsMayReturnSync: false,
  typedErrorClasses: false,
  separateInterfaceTypes: false,
  idlImports: false,
  asmjs: false,
  emitConditionalSuspendingWasm: true,
});

const hex = (b: ArrayBuffer) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, '0')).join('');

self.onmessage = async ({ data }: MessageEvent<TranslateAsk>) => {
  try {
    let t = performance.now();
    const lap = () => {
      const now = performance.now();
      const ms = Math.round(now - t);
      t = now;
      return ms;
    };
    const got = `sha256:${hex(await crypto.subtle.digest('SHA-256', data.bytes))}`;
    if (got !== data.digest) throw new Error('its bytes are not those of its name');
    const check = lap();
    let gen: Generator, patches: Patches, versions: Versions;
    try {
      [gen, patches, versions] = await load();
    } catch {
      // The browser's own words name the module's URL; the node's line needs only what happened.
      parts = null;
      throw new Error('its translator could not be fetched');
    }
    const generator = lap();
    let files: Map<string, Uint8Array>;
    try {
      files = new Map((await gen.callBindgen(() => gen.generate(new Uint8Array(data.bytes), options(data.name)))).files);
    } catch (err) {
      throw new Error(`the generator refused it: ${err instanceof Error ? err.message : String(err)}`);
    }
    const js = files.get(`${data.name}.js`);
    if (js === undefined) throw new Error(`the code generator wrote no ${data.name}.js`);
    const glue = `${patches.PATCHED_MARKER} ${versions.KIT} for jco ${versions.JCO}; see docs/jco-patches.md */\n${patches.applyPatches(new TextDecoder().decode(js)).js}`;
    const cores: Record<string, ArrayBuffer> = {};
    for (const [file, bytes] of files) if (file.endsWith('.wasm')) cores[file] = bytes.slice().buffer as ArrayBuffer;
    const answer: TranslateAnswer = { glue, cores, ms: { check, generator, translate: lap() } };
    self.postMessage(answer, Object.values(cores));
  } catch (err) {
    const answer: TranslateAnswer = { error: err instanceof Error ? err.message : String(err) };
    self.postMessage(answer);
  }
};
