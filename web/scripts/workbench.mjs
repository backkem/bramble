// The terminal that draws itself, for a workbench's page (decision 0116): `node scripts/workbench.mjs <view.wasm> <out>`, where
// the view is what `cargo run -p xtask -- view bramble-vt-view` makes. It writes the files that the page at `/?view` fetches
// from `view/`, by the names they have on the workbench's disk (`components/bramble-workbench/src/page.rs`): `page-view.` and
// the path, in small letters and with dots for the slashes. The host of the view, its translator's half and that of `wasi:webgpu` are the page's own.

import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { copyShim, packView } from './view.mjs';

const web = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const [view, out] = process.argv.slice(2).map((p) => resolve(p));
if (!out) {
  console.error('workbench: node scripts/workbench.mjs <view.wasm> <out>');
  process.exit(2);
}
const require = createRequire(import.meta.url);
const node = (script, ...args) => execFileSync(process.execPath, [script, ...args], { stdio: 'inherit' });

const made = mkdtempSync(join(web, 'workbench-'));
try {
  const config = join(made, 'tsconfig.json');
  const files = ['view.ts', 'view-host.ts', 'view-worklet.ts', 'gfx-shim/webgpu.d.ts'].map((f) => `../src/${f}`);
  writeFileSync(config, JSON.stringify({ extends: '../tsconfig.json', compilerOptions: { rootDir: '../src' }, include: [], files }));
  const all = join(made, 'view');
  node(join(dirname(require.resolve('typescript/package.json')), 'bin', 'tsc'), '-p', config, '--outDir', all);
  node(join(dirname(require.resolve('codelib-web/package.json')), 'dist', 'cli.js'), 'browser-files', '-o', join(all, 'codelib-web', 'dist'));
  copyShim(join(all, 'gfx-shim'));
  await packView('terminal', view, join(all, 'components'));

  mkdirSync(out, { recursive: true });
  let [count, bytes] = [0, 0];
  const named = new Set();
  for (const path of readdirSync(all, { recursive: true }).filter((f) => statSync(join(all, f)).isFile())) {
    if (/\.(d\.ts|map)$/.test(path)) continue;
    const name = `page-view.${relative(all, join(all, path)).split(/[\\/]/).join('.')}`.toLowerCase().replace(/license$/, 'license.txt');
    if (!/^[a-z0-9.-]+$/.test(name) || named.has(name)) throw new Error(`${path} finds no name of its own on the disk`);
    named.add(name);
    copyFileSync(join(all, path), join(out, name));
    count += 1;
    bytes += statSync(join(all, path)).size;
  }
  console.log(`workbench: ${count} files, ${(bytes / 1e6).toFixed(1)} MB -> ${out}`);
} finally {
  rmSync(made, { recursive: true, force: true });
}
