// Assembles the tab in dist/ (`npm run build`), after wasmnet's own page build
// (`web/scripts/build.mjs` there). `cargo run -p xtask -- web` stages the inputs first:
//
//   inputs/simulator.wasm          wasmnet's page simulator with its disks (wasmnet-disk-page)
//   inputs/components/<key>.wasm   the component bytes the scenarios run, by the page's key
//   inputs/imports.json            each component's import names
//   inputs/wit/<key>.wit           each component's interface, as `wasm-tools component wit` prints it
//   inputs/compositions/<key>.wac  the composition each composed file was made from
//   inputs/stage.json              each key's file name, and the wasmnet commit
//   inputs/on-demand/              what the page fetches only when asked (the terminal: decision
//                                  0039): <key>.wasm, .imports.json, .wit, .wac, and stage.json
//                                  with each key's file name and the wasmshim commit
//   src/network.ts, src/codec.ts   wasmnet's browser binding
//   vendor/codelib-web-*.tgz       the host kit (its transpiler and browser modules)
//
// It writes:
//
//   dist/index.html, style.css     the page (page/)
//   dist/main.js, run.js, ...      the page's modules (src/; run.js is the Worker), the binding
//   dist/codelib-web/dist/         the kit's browser modules
//   dist/simulator.wasm
//   dist/components/<key>/         each component transpiled with the kit
//   dist/cores/<hash>.wasm         their core modules, once per content
//   dist/files/<file>              each staged component file, as it is (the machine room's)
//   dist/wit/, dist/compositions/  their interfaces and compositions
//   dist/assets.json               what the page downloads, with sizes (`onDemand`: what it
//                                  fetches only when asked); the files' SHA-256

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { transpile } from 'codelib-web/transpile';

const web = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(web, 'dist');
const inputs = join(web, 'inputs');
const simulator = join(inputs, 'simulator.wasm');
const imports = JSON.parse(readFileSync(join(inputs, 'imports.json'), 'utf8'));
const KEYS = Object.keys(imports);

const missing = [simulator, join(web, 'src', 'network.ts'), ...KEYS.map((k) => join(inputs, 'components', `${k}.wasm`))].filter((p) => !existsSync(p));
if (missing.length > 0) {
  console.error(`build: missing ${missing.map((p) => relative(web, p)).join(', ')}: run \`cargo run -p xtask -- web\` first`);
  process.exit(2);
}

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

const require = createRequire(import.meta.url);
const tsc = join(dirname(require.resolve('typescript/package.json')), 'bin', 'tsc');
try {
  execFileSync(process.execPath, [tsc, '-p', web], { stdio: 'inherit' });
} catch {
  console.error('build: tsc failed');
  process.exit(1);
}
cpSync(join(web, 'page'), out, { recursive: true });

const walk = (dir) => readdirSync(dir).flatMap((n) => (statSync(join(dir, n)).isDirectory() ? walk(join(dir, n)) : [join(dir, n)]));
const kitCli = join(dirname(require.resolve('codelib-web/package.json')), 'dist', 'cli.js');
execFileSync(process.execPath, [kitCli, 'browser-files', '-o', join(out, 'codelib-web', 'dist')], { encoding: 'utf8' });

cpSync(simulator, join(out, 'simulator.wasm'));
const assets = { simulator: { file: 'simulator.wasm', bytes: statSync(simulator).size }, components: {} };

/** Transpiles one component with the kit into dist/components/<key>/, its core modules into dist/cores/; answers its assets entry. */
async function pack(key, wasm, importNames) {
  const dir = join(out, 'components', key);
  const t0 = performance.now();
  // WASI 0.2's blocking functions stay synchronous imports, as wasmnet's page build has them.
  const manifest = await transpile(wasm, { outDir: dir, name: key, noWasiAsync: true });
  rmSync(join(dir, 'interfaces'), { recursive: true, force: true });
  rmSync(join(dir, `${key}.d.ts`), { force: true });
  const coreModules = manifest.coreModules.map((file) => {
    const bytes = readFileSync(join(dir, file));
    const path = `cores/${createHash('sha256').update(bytes).digest('hex').slice(0, 32)}.wasm`;
    mkdirSync(join(out, 'cores'), { recursive: true });
    writeFileSync(join(out, path), bytes);
    rmSync(join(dir, file));
    return { file, path, bytes: bytes.length };
  });
  const patches = manifest.patches.map((p) => `${p.name}x${p.count}`).join(' ');
  console.log(`  ${key.padEnd(18)} ${manifest.coreModules.length} core modules, ${Math.round(performance.now() - t0)} ms; patches: ${patches || '(none)'}`);
  return {
    module: `components/${key}/${manifest.module}`,
    moduleBytes: statSync(join(dir, manifest.module)).size,
    componentBytes: statSync(wasm).size,
    coreModules,
    imports: importNames,
    digest: `sha256:${manifest.component}`,
    patches: manifest.patches.map((p) => ({ name: p.name, count: p.count })),
  };
}
for (const key of KEYS) assets.components[key] = await pack(key, join(inputs, 'components', `${key}.wasm`), imports[key]);
// The components the page fetches only when a visitor asks for them (the terminal: decision
// 0039), as `xtask web` staged them in inputs/on-demand/: transpiled the same way, listed apart,
// and not loaded at start.
const demandDir = join(inputs, 'on-demand');
const demand = existsSync(join(demandDir, 'stage.json')) ? JSON.parse(readFileSync(join(demandDir, 'stage.json'), 'utf8')) : { files: {}, wasmshim: '' };
const DEMAND = Object.keys(demand.files);
assets.onDemand = {};
for (const key of DEMAND) {
  const names = JSON.parse(readFileSync(join(demandDir, `${key}.imports.json`), 'utf8'));
  assets.onDemand[key] = await pack(key, join(demandDir, `${key}.wasm`), names);
}
// The machine room's Components (decision 0038): each staged file as it is, its SHA-256 from its
// bytes, its interface as `wasm-tools component wit` printed it at stage time, and the
// composition it was made from; the files themselves, to download and check.
const stage = JSON.parse(readFileSync(join(inputs, 'stage.json'), 'utf8'));
const sha256 = (path) => createHash('sha256').update(readFileSync(path)).digest('hex');
mkdirSync(join(out, 'files'), { recursive: true });
cpSync(join(inputs, 'wit'), join(out, 'wit'), { recursive: true });
cpSync(join(inputs, 'compositions'), join(out, 'compositions'), { recursive: true });
assets.machine = {
  wasmnet: stage.wasmnet,
  simulator: { file: 'wasmnet_disk_page.wasm', path: 'simulator.wasm', bytes: statSync(simulator).size, sha256: sha256(simulator) },
  files: KEYS.map((key) => {
    const wasm = join(inputs, 'components', `${key}.wasm`);
    const file = stage.files[key];
    cpSync(wasm, join(out, 'files', file));
    const wac = existsSync(join(inputs, 'compositions', `${key}.wac`)) ? `compositions/${key}.wac` : null;
    return { key, file, path: `files/${file}`, bytes: statSync(wasm).size, sha256: sha256(wasm), wit: `wit/${key}.wit`, wac, cores: assets.components[key].coreModules.map((c) => c.path), patches: assets.components[key].patches };
  }),
};
// The on-demand files too: the Components list each once the page has loaded it.
assets.machine.wasmshim = demand.wasmshim;
for (const key of DEMAND) {
  const wasm = join(demandDir, `${key}.wasm`);
  const file = demand.files[key];
  cpSync(wasm, join(out, 'files', file));
  cpSync(join(demandDir, `${key}.wit`), join(out, 'wit', `${key}.wit`));
  const hasWac = existsSync(join(demandDir, `${key}.wac`));
  if (hasWac) cpSync(join(demandDir, `${key}.wac`), join(out, 'compositions', `${key}.wac`));
  assets.machine.files.push({ key, file, path: `files/${file}`, bytes: statSync(wasm).size, sha256: sha256(wasm), wit: `wit/${key}.wit`, wac: hasWac ? `compositions/${key}.wac` : null, cores: assets.onDemand[key].coreModules.map((c) => c.path), patches: assets.onDemand[key].patches, onDemand: true });
}
writeFileSync(join(out, 'assets.json'), `${JSON.stringify(assets, null, 2)}\n`);
const total = walk(out).reduce((n, f) => n + statSync(f).size, 0);
console.log(`build: ${KEYS.length} components, ${(total / 1e6).toFixed(1)} MB -> ${relative(web, out)}`);
