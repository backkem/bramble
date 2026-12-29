// The translator's modules for the page (decision 0071): what a tab imports to translate an app's
// image it was not built with (src/translator.ts), copied by scripts/build.mjs to dist/tx/ from
// the host kit's install, the same code the build runs under Node:
//
//   tx/jco-transpile/   jco's code generator, `js-component-bindgen`, a component: its
//                       instantiation module, its core modules (vendor/), its component.js
//   tx/preview2-shim/   the browser WASI the generator runs on
//   tx/codelib-web/     the kit's patches (dist/transpile/patches.js)
//   tx/versions.js      the kit's and jco's versions, for the glue's first line
//
// A Worker has no import map, so each module's bare imports are made relative as it is copied,
// as the build does for the signaller's package (decision 0060). Fetched only by a tab asked to
// run an image: assets.json lists them under `translator`, on demand.

import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, realpathSync, statSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, relative, resolve, sep } from 'node:path';

/** The jco the kit's patches are written for (codelib-web's `JCO_VERSION`, `JCO_TRANSPILE_VERSION`). */
const JCO = '1.42.0';
const JCO_TRANSPILE = '0.24.0';

const readJson = (p) => JSON.parse(readFileSync(p, 'utf8'));

/** The directory of package `name` as Node finds it from `fromFile` (pnpm's links followed), or null. */
function packageDir(name, fromFile) {
  for (let dir = dirname(realpathSync(fromFile)); dir !== dirname(dir); dir = dirname(dir)) {
    const pj = join(dir, 'node_modules', ...name.split('/'), 'package.json');
    if (existsSync(pj)) return dirname(realpathSync(pj));
  }
  return null;
}

/** A browser's pick of an `exports` target: the first of `browser`, `import`, `default`, in the object's order. */
function pick(target) {
  if (typeof target === 'string' || target === null) return target;
  if (Array.isArray(target)) return pick(target[0]);
  for (const [cond, value] of Object.entries(target)) if (cond === 'browser' || cond === 'import' || cond === 'default') return pick(value);
  return null;
}

/** The file `subpath` (`.` or `./x`) of the package at `dir` resolves to in a browser, or null. */
function exportsFile(dir, subpath) {
  const pj = readJson(join(dir, 'package.json'));
  let exp = pj.exports;
  if (exp === undefined) return join(dir, subpath === '.' ? (pj.module ?? pj.main ?? 'index.js') : subpath);
  if (typeof exp === 'string' || !Object.keys(exp).some((k) => k.startsWith('.'))) exp = { '.': exp };
  let target = exp[subpath];
  let star = null;
  if (target === undefined) {
    for (const [k, v] of Object.entries(exp)) {
      const at = k.indexOf('*');
      if (at < 0) continue;
      const pre = k.slice(0, at);
      const post = k.slice(at + 1);
      if (subpath.startsWith(pre) && subpath.endsWith(post) && subpath.length >= pre.length + post.length) {
        target = v;
        star = subpath.slice(pre.length, subpath.length - post.length);
        break;
      }
    }
  }
  const file = pick(target ?? null);
  if (typeof file !== 'string') return null;
  return join(dir, star === null ? file : file.replace('*', star));
}

/** Static and dynamic imports, by pattern: it also meets `import … from '…'` in comments and strings, and leaves those that name no package as written. */
const IMPORT = /((?:^|[;\s])(?:import|export)\s(?:[^'"`;]*?\sfrom\s)?)(["'])([^"']+)\2|(\bimport\(\s*)(["'])([^"']+)\5(\s*\))/gm;

/** Copies the translator's modules into `tx` (dist/tx/); answers its files (relative to `tx`), bytes, the versions, and its packages by name and directory. */
export function copyTranslator(tx, fromFile) {
  const require = createRequire(fromFile);
  const kitRoot = dirname(realpathSync(require.resolve('codelib-web/package.json')));
  const jcoTranspileDir = packageDir('@bytecodealliance/jco-transpile', join(kitRoot, 'package.json'));
  const jcoDir = packageDir('@bytecodealliance/jco', join(kitRoot, 'package.json'));
  if (!jcoTranspileDir || !jcoDir) throw new Error('codelib-web is installed without jco');
  const versions = { kit: readJson(join(kitRoot, 'package.json')).version, jco: readJson(join(jcoDir, 'package.json')).version, jcoTranspile: readJson(join(jcoTranspileDir, 'package.json')).version };
  if (versions.jco !== JCO || versions.jcoTranspile !== JCO_TRANSPILE) throw new Error(`the kit's patches are for jco ${JCO} (jco-transpile ${JCO_TRANSPILE}); found ${versions.jco} (${versions.jcoTranspile})`);

  const packages = new Map([
    [kitRoot, 'codelib-web'],
    [jcoTranspileDir, '@bytecodealliance/jco-transpile'],
  ]);
  const placeOf = (name) => join(tx, name.replace(/^@[^/]+\//, ''));
  const ownerOf = (file) => [...packages.keys()].find((d) => file === d || file.startsWith(d + sep));
  const copiedTo = (file) => {
    const owner = ownerOf(file);
    return join(placeOf(packages.get(owner)), relative(owner, file));
  };
  const queue = [join(jcoTranspileDir, 'dist', 'component.js'), join(kitRoot, 'dist', 'transpile', 'patches.js')];
  const seen = new Set();
  while (queue.length) {
    const file = queue.pop();
    if (seen.has(file)) continue;
    seen.add(file);
    const to = copiedTo(file);
    const rewrite = (spec) => {
      if (spec.startsWith('node:')) return spec;
      let target;
      if (spec.startsWith('.')) target = resolve(dirname(file), spec);
      else {
        const parts = spec.split('/');
        const name = spec.startsWith('@') ? parts.slice(0, 2).join('/') : parts[0];
        const dir = packageDir(name, file);
        target = dir ? exportsFile(dir, `.${spec.slice(name.length)}`) : null;
        if (!target || !existsSync(target)) return spec;
        if (!packages.has(dir)) packages.set(dir, name);
      }
      queue.push(target);
      const rel = relative(dirname(to), copiedTo(target)).split(sep).join('/');
      return rel.startsWith('.') ? rel : `./${rel}`;
    };
    const text = readFileSync(file, 'utf8').replace(IMPORT, (m, a, q, s, b, q2, s2, c) => (s !== undefined ? `${a}${q}${rewrite(s)}${q}` : `${b}${q2}${rewrite(s2)}${q2}${c}`));
    mkdirSync(dirname(to), { recursive: true });
    writeFileSync(to, text);
  }
  // The generator's core modules, which component.js fetches next to itself (`new URL(…, import.meta.url)`).
  for (const f of readdirSync(join(jcoTranspileDir, 'vendor')).filter((f) => f.endsWith('.wasm'))) {
    const to = join(placeOf('@bytecodealliance/jco-transpile'), 'vendor', f);
    mkdirSync(dirname(to), { recursive: true });
    cpSync(join(jcoTranspileDir, 'vendor', f), to);
  }
  writeFileSync(join(tx, 'versions.js'), `// Written by scripts/build.mjs from the installed packages.\nexport const KIT = ${JSON.stringify(versions.kit)};\nexport const JCO = ${JSON.stringify(versions.jco)};\n`);
  const walk = (dir) => readdirSync(dir).flatMap((n) => (statSync(join(dir, n)).isDirectory() ? walk(join(dir, n)) : [join(dir, n)]));
  const files = walk(tx).map((f) => relative(tx, f).split(sep).join('/')).sort();
  return { files, bytes: walk(tx).reduce((n, f) => n + statSync(f).size, 0), versions, packages: [...packages.values()], dirs: [...packages.keys()] };
}
