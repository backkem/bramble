// A view for the page: a component of the world `bramble:screen/graphical` (decision 0098), translated by
// the kit into a folder that `src/view.ts` loads it from, and the half of `wasi:webgpu` it draws through.

import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { transpile } from 'codelib-web/transpile';

/** The calls of a view that are answered at once, or no host could draw with the screen (0098). */
const AT_ONCE = ['change', 'take', 'frame', 'back', 'hear', 'links'];

/** Translates the component file `wasm` into `<components>/<name>/`; answers the bytes a browser fetches. */
export async function packView(name, wasm, components) {
  const dir = join(components, name);
  await transpile(wasm, { outDir: dir, name, noWasiAsync: true });
  rmSync(join(dir, 'interfaces'), { recursive: true, force: true });
  rmSync(join(dir, `${name}.d.ts`), { force: true });
  // The translator makes promises of all these calls if the main module imports an async function of
  // the host's directly, as the component encoder of a Rust newer than the tree's writes it.
  const glue = readFileSync(join(dir, `${name}.js`), 'utf8');
  const late = AT_ONCE.filter((f) => new RegExp(`async function ${f}\\(`).test(glue));
  if (late.length) throw new Error(`the translator turned ${late.join(', ')} of the view ${name} into promises: build it with the Rust of rust-toolchain.toml (decision 0094, "Found on the way")`);
  return readdirSync(dir).reduce((n, f) => n + statSync(join(dir, f)).size, 0);
}

/**
 * The WebGPU half of wasi-gfx-shim as published: one module, those it imports, and the licence they came
 * with, into `dir`; answers its bytes.
 */
export function copyShim(dir) {
  const from = dirname(fileURLToPath(import.meta.resolve('@wasi-gfx/wasi-gfx-shim/webgpu')));
  mkdirSync(dir, { recursive: true });
  const webgpu = readFileSync(join(from, 'webgpu.js'), 'utf8');
  writeFileSync(join(dir, 'webgpu.js'), webgpu);
  for (const [, file] of webgpu.matchAll(/^import .* from '\.\/([^']+)';$/gm)) cpSync(join(from, file), join(dir, file));
  const licence = join(from, '..', 'LICENSE');
  if (!existsSync(licence)) throw new Error('wasi-gfx-shim came without its licence');
  cpSync(licence, join(dir, 'LICENSE'));
  return readdirSync(dir).filter((f) => f.endsWith('.js')).reduce((n, f) => n + statSync(join(dir, f)).size, 0);
}
