// Assembles the tab in dist/ (`pnpm run build`), or in another directory of web/ by `BRAMBLE_SITE`
// (scripts/site.mjs), after wasmnet's own page build (`web/scripts/build.mjs` there). `cargo run -p xtask -- web` stages the inputs first:
//
//   inputs/simulator.wasm          wasmnet's page simulator with its disks (wasmnet-disk-page)
//   inputs/components/<key>.wasm   the component bytes the scenarios run, by the page's key
//   inputs/imports.json            each component's import names
//   inputs/wit/<key>.wit           each component's interface, as `wasm-tools component wit` prints it
//   inputs/compositions/<key>.wac  the composition each composed file was made from
//   inputs/admission/bramble-admission.wasm  the owner key's admission component (decision
//                                  0081): the page's main thread runs it, never the run
//   inputs/qr/bramble-qr-modules.wasm  a join code's QR code (decision 0090), likewise
//   inputs/stage.json              each key's file name, and the wasmnet commit
//   inputs/on-demand/              what the page fetches only when asked (the terminal: decision
//                                  0039): <key>.wasm, .imports.json, .wit, .wac, and stage.json
//                                  with each key's file name and the wasmshim commit
//   inputs/views/<name>.wasm       the views, components that draw (decision 0098): the game
//   inputs/licences/               the licences of what others wrote in all these, and the list of those we take
//   src/network.ts, src/codec.ts   wasmnet's browser binding
//   vendor/codelib-web-*.tgz       the host kit (its transpiler and browser modules)
//
// and `node scripts/signaller.mjs` the signaller's package, vendor/siggy-client-*.tgz (decision
// 0060). It writes:
//
//   dist/index.html, style.css     the page (page/)
//   dist/main.js, run.js, ...      the page's modules (src/; run.js is the Worker), the binding
//   dist/codelib-web/dist/         the kit's browser modules
//   dist/siggy/                    the signaller's browser package and what it imports (decision
//                                  0060), fetched only by a tab that meets through it
//   dist/simulator.wasm
//   dist/components/<key>/         each component transpiled with the kit
//   dist/cores/<hash>.wasm         their core modules, once per content
//   dist/components/<view>/        each view, its core modules beside it (scripts/view.mjs)
//   dist/gfx-shim/                 the browser's half of wasi:webgpu, for the views
//   dist/files/<file>              each staged component file, as it is (the machine room's)
//   dist/wit/, dist/compositions/  their interfaces and compositions
//   dist/licences.txt              the licences of what others wrote and the page serves (scripts/licences.mjs)
//   dist/assets.json               what the page downloads, with sizes (`onDemand`: what it
//                                  fetches only when asked); the files' SHA-256

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { transpile } from 'codelib-web/transpile';

import { apkSettings, withApk } from './apk.mjs';
import { licences, packageOf } from './licences.mjs';
import { linkSettings, pageHead, policy } from './policy.mjs';
import { site } from './site.mjs';
import { copyTranslator } from './translator.mjs';
import { copyShim, packView } from './view.mjs';

const web = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = site;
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
const walk = (dir) => readdirSync(dir).flatMap((n) => (statSync(join(dir, n)).isDirectory() ? walk(join(dir, n)) : [join(dir, n)]));

/**
 * The signaller (decision 0060), for linked tabs that meet through it (`?tabs=…&meet=signaller`),
 * set when the page is built and never after: `BRAMBLE_RELAY` and `BRAMBLE_STUN`, none by default
 * (`scripts/policy.mjs` says what each takes).
 *
 * Writes into dist/index.html a content security policy whose `connect-src` is the page itself
 * and that relay's two origins, nothing else; both settings as `<meta>`
 * (read only by a linked tab); and an import map for the signaller's browser package and the three
 * packages it imports, whose modules it copies to dist/siggy/. The map fetches nothing: a page
 * that never imports the package fetches none of it. Answers the files it copied.
 */
function signaller() {
  const fail = (why) => {
    console.error(`build: ${why}`);
    process.exit(2);
  };
  let settings;
  try {
    settings = linkSettings(process.env);
  } catch (err) {
    fail(err.message);
  }

  // The package and what it imports, module by module from its index, as their own files under
  // dist/siggy/: the modules it can load and no others (each package keeps its own layout).
  const sdkIndex = fileURLToPath(import.meta.resolve('@siggy/client'));
  const fromSdk = createRequire(sdkIndex);
  const roots = { '@siggy/client': dirname(sdkIndex) };
  for (const [name, probe] of [['hashes', 'sha2.js'], ['curves', 'ed25519.js'], ['ciphers', 'aes.js']]) roots[`@noble/${name}`] = dirname(fromSdk.resolve(`@noble/${name}/${probe}`));
  // One copy of each: the curves the package imports must import the same hashes it does.
  const curvesHashes = dirname(createRequire(join(roots['@noble/curves'], 'ed25519.js')).resolve('@noble/hashes/sha2.js'));
  if (curvesHashes !== roots['@noble/hashes']) fail('@noble/curves imports another @noble/hashes than the signaller does: one import map cannot hold both');
  const served = (pkg) => join(out, 'siggy', pkg === '@siggy/client' ? 'client' : `noble/${pkg.slice('@noble/'.length)}`);
  const imports = {};
  for (const pkg of Object.keys(roots)) {
    const at = `./${relative(out, served(pkg)).split(/[\\/]/).join('/')}`;
    imports[pkg] = `${at}/index.js`;
    if (pkg !== '@siggy/client') imports[`${pkg}/`] = `${at}/`;
  }
  /** A module's file, and the package it belongs to, from a specifier in `from` (a file of `pkg`). */
  const target = (spec, from, pkg) => {
    if (spec.startsWith('.')) return { pkg, file: resolve(dirname(from), spec) };
    const owner = Object.keys(roots).find((p) => spec === p || spec.startsWith(`${p}/`));
    if (!owner) fail(`the signaller's modules import ${spec}, which the import map does not hold`);
    return { pkg: owner, file: join(roots[owner], spec === owner ? 'index.js' : spec.slice(owner.length + 1)) };
  };
  let bytes = 0;
  const seen = new Set();
  const queue = [{ pkg: '@siggy/client', file: sdkIndex }];
  while (queue.length) {
    const { pkg, file } = queue.pop();
    if (seen.has(file)) continue;
    seen.add(file);
    if (!existsSync(file)) fail(`the signaller's modules import ${file}, which is not there`);
    const text = readFileSync(file, 'utf8');
    const to = join(served(pkg), relative(roots[pkg], file));
    mkdirSync(dirname(to), { recursive: true });
    writeFileSync(to, text);
    bytes += text.length;
    for (const m of text.matchAll(/(?:^|[;\s])(?:import|export)\s(?:[^'"`;]*?\sfrom\s)?["']([^"']+)["']|\bimport\(\s*["']([^"']+)["']\s*\)/gm)) queue.push(target(m[1] ?? m[2], file, pkg));
  }

  const head = pageHead(settings, imports);
  const index = join(out, 'index.html');
  const html = readFileSync(index, 'utf8');
  const at = html.indexOf('<meta name="viewport"');
  const end = at < 0 ? -1 : html.indexOf('\n', at);
  if (end < 0) fail('page/index.html has no viewport <meta> to put the policy after');
  writeFileSync(index, `${html.slice(0, end + 1)}${head}\n${html.slice(end + 1)}`);
  console.log(`  signaller: ${(bytes / 1e3).toFixed(0)} kB in ${seen.size} modules in siggy/; relay ${settings.relay ?? '(none)'}; STUN ${settings.stun.join(', ') || '(none)'}; ${policy(settings)}`);
  return [...seen];
}

const require = createRequire(import.meta.url);
const tsc = join(dirname(require.resolve('typescript/package.json')), 'bin', 'tsc');
try {
  execFileSync(process.execPath, [tsc, '-p', web, '--outDir', out], { stdio: 'inherit' });
} catch {
  console.error('build: tsc failed');
  process.exit(1);
}
cpSync(join(web, 'page'), out, { recursive: true });
const signallers = signaller();
// The phone's app in "Take it home", where the build is told of one (scripts/apk.mjs).
try {
  const apk = apkSettings(process.env);
  const index = join(out, 'index.html');
  writeFileSync(index, withApk(readFileSync(index, 'utf8'), apk));
  console.log(`  the phone's app: ${apk ? `${apk.version}, ${apk.size}` : '(none)'}`);
} catch (err) {
  console.error(`build: ${err.message}`);
  process.exit(2);
}

const kitCli = join(dirname(require.resolve('codelib-web/package.json')), 'dist', 'cli.js');
execFileSync(process.execPath, [kitCli, 'browser-files', '-o', join(out, 'codelib-web', 'dist')], { encoding: 'utf8' });
// The translator's modules (decision 0071), for a tab asked to run an image it was not built with.
let translator;
try {
  translator = copyTranslator(join(out, 'tx'), import.meta.url);
} catch (err) {
  console.error(`build: the translator: ${err.message}`);
  process.exit(2);
}
console.log(`  translator: ${translator.files.length} files, ${(translator.bytes / 1e6).toFixed(2)} MB in tx/, from ${translator.packages.join(', ')}; on demand`);

cpSync(simulator, join(out, 'simulator.wasm'));
const assets = {
  simulator: { file: 'simulator.wasm', bytes: statSync(simulator).size },
  components: {},
  // Fetched only by a tab whose node is asked to run an image by its hash (decision 0071).
  translator: { onDemand: true, worker: 'translator.js', dir: 'tx', bytes: translator.bytes, files: translator.files, kit: translator.versions.kit, jco: translator.versions.jco },
};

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
// The owner key's admission component (decision 0081, "The page"), as `xtask web` staged it: the
// page's main thread instantiates it beside the owner key; it is never handed to the run. It
// imports nothing.
const ADMISSION = 'bramble-admission';
const admissionWasm = join(inputs, 'admission', `${ADMISSION}.wasm`);
if (!existsSync(admissionWasm)) {
  console.error(`build: missing ${relative(web, admissionWasm)}: run \`cargo run -p xtask -- web\` first`);
  process.exit(2);
}
assets.admission = await pack(ADMISSION, admissionWasm, []);
// A join code's QR code (decision 0090): the same kind of component, for the "Add a device" dialog.
const QR = 'bramble-qr-modules';
const qrWasm = join(inputs, 'qr', `${QR}.wasm`);
if (!existsSync(qrWasm)) {
  console.error(`build: missing ${relative(web, qrWasm)}: run \`cargo run -p xtask -- web\` first`);
  process.exit(2);
}
assets.qr = await pack(QR, qrWasm, []);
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
// The views (decision 0098), as `xtask web` staged them in inputs/views/: fetched when a view's tab is
// first opened (src/game.ts). Each component file goes to files/ as it is, with its SHA-256: the one file
// every other host of the view takes too (decision 0098, "One file").
const views = join(inputs, 'views');
const sha256 = (path) => createHash('sha256').update(readFileSync(path)).digest('hex');
assets.views = [];
mkdirSync(join(out, 'files'), { recursive: true });
try {
  const shim = copyShim(join(out, 'gfx-shim'));
  for (const file of readdirSync(views).filter((f) => f.endsWith('.wasm'))) {
    const name = file.replace(/\.wasm$/, '');
    const wasm = join(views, file);
    const bytes = await packView(name, wasm, join(out, 'components'));
    cpSync(wasm, join(out, 'files', file));
    assets.views.push({ name, path: `files/${file}`, bytes: statSync(wasm).size, sha256: sha256(wasm) });
    console.log(`  view ${name}: ${(bytes / 1e3).toFixed(0)} kB, and ${(shim / 1e3).toFixed(0)} kB of gfx-shim/; on demand`);
  }
} catch (err) {
  console.error(`build: ${err.message}`);
  process.exit(1);
}
// The machine room's Components (decision 0038): each staged file as it is, its SHA-256 from its
// bytes, its interface as `wasm-tools component wit` printed it at stage time, and the
// composition it was made from; the files themselves, to download and check.
const stage = JSON.parse(readFileSync(join(inputs, 'stage.json'), 'utf8'));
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
// The admission component, loaded at start.
cpSync(admissionWasm, join(out, 'files', `${ADMISSION}.wasm`));
assets.machine.files.push({ key: ADMISSION, file: `${ADMISSION}.wasm`, path: `files/${ADMISSION}.wasm`, bytes: statSync(admissionWasm).size, sha256: sha256(admissionWasm), wit: `wit/${ADMISSION}.wit`, wac: null, cores: assets.admission.coreModules.map((c) => c.path), patches: assets.admission.patches });
cpSync(qrWasm, join(out, 'files', `${QR}.wasm`));
assets.machine.files.push({ key: QR, file: `${QR}.wasm`, path: `files/${QR}.wasm`, bytes: statSync(qrWasm).size, sha256: sha256(qrWasm), wit: `wit/${QR}.wit`, wac: null, cores: assets.qr.coreModules.map((c) => c.path), patches: assets.qr.patches });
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
// What others wrote of all this, and under which licences.
try {
  const said = (file) => readFileSync(join(inputs, 'licences', file), 'utf8');
  const packages = [...signallers.map(packageOf), ...translator.dirs, packageOf(fileURLToPath(import.meta.resolve('@wasi-gfx/wasi-gfx-shim/webgpu')))];
  // The page's fonts carry theirs beside them (page/type/).
  const fonts = readdirSync(join(web, 'page', 'type')).filter((f) => f.endsWith('.txt')).map((f) => `\n${'='.repeat(100)}\n\n${f.replace('-OFL.txt', '')}, a font (OFL-1.1)\n\n${'-'.repeat(100)}\n\n${readFileSync(join(web, 'page', 'type', f), 'utf8').replace(/\r\n/g, '\n').trim()}\n`);
  const text = licences(said('built.txt'), JSON.parse(said('allowed.json')), packages, join(web, 'licences')) + fonts.join('');
  writeFileSync(join(out, 'licences.txt'), text);
  const size = `${Math.ceil(Buffer.byteLength(text) / 1e3)} kB`;
  const index = join(out, 'index.html');
  writeFileSync(index, readFileSync(index, 'utf8').replace('{{licences.size}}', size));
  console.log(`  licences: ${size} in licences.txt, of ${new Set(packages).size} npm packages among others`);
} catch (err) {
  console.error(`build: ${err.message}`);
  process.exit(1);
}
const total = walk(out).reduce((n, f) => n + statSync(f).size, 0);
console.log(`build: ${KEYS.length} components, ${(total / 1e6).toFixed(1)} MB -> ${relative(web, out)}`);
