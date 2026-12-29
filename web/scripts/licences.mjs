// The licences of what others wrote and the page serves, in one file beside it, `licences.txt`, which its footer
// leads to (decision 0066, "The licences of others"). What is made of Rust, and the terminal's programs, `cargo run -p xtask -- web`
// has said already (inputs/licences/built.txt); here come the npm packages of which the build took a file, each with:
//
//   its own licence files; for a package that carries none, web/licences/<name>.txt, from its repository
//   for one with WebAssembly in it, web/licences/<name>-<version>.txt too: what that was made of, which npm does not know
//
// A package without its text, or under a licence that is not on xtask's list (inputs/licences/allowed.json), fails the build.

import { existsSync, readFileSync, readdirSync, realpathSync } from 'node:fs';
import { dirname, join } from 'node:path';

/** The directory of the package that a file belongs to. */
export function packageOf(file) {
  for (let dir = dirname(realpathSync(file)); dir !== dirname(dir); dir = dirname(dir)) {
    const json = join(dir, 'package.json');
    if (existsSync(json) && JSON.parse(readFileSync(json, 'utf8')).version) return dir;
  }
  throw new Error(`${file} belongs to no package`);
}

/** Whether an SPDX expression leaves a choice of which every part is in `allowed`; one that is nested any deeper is none that we take. */
export function fits(licence, allowed) {
  const bare = (text) => text.trim().replace(/^\(([^()]*)\)$/, '$1').trim();
  return bare(licence ?? '').split(' OR ').some((one) => bare(one).split(' AND ').every((part) => allowed.includes(bare(part))));
}

const hasWasm = (dir) => readdirSync(dir, { withFileTypes: true }).some((e) => (e.isDirectory() ? e.name !== 'node_modules' && hasWasm(join(dir, e.name)) : e.name.endsWith('.wasm')));

/** The whole file: `built`, and the texts of the packages in the directories `packages`, those that `byHand` has for them among it. */
export function licences(built, allowed, packages, byHand) {
  const texts = new Map();
  const wrong = [];
  for (const dir of [...new Set(packages)].sort()) {
    const { name, version, license } = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
    const whose = `${name} ${version} (${license?.replace(/^\((.*)\)$/, '$1') ?? 'no licence said'})`;
    if (!fits(license, allowed)) wrong.push(`${whose}: its licence is on no list of ours`);
    const file = name.replace(/^@/, '').replace('/', '-');
    let own = readdirSync(dir).filter((f) => /^(licen[cs]e|copying|copyright|notice)/i.test(f)).sort().map((f) => join(dir, f));
    if (own.length === 0) own = [join(byHand, `${file}.txt`)];
    if (hasWasm(dir)) own.push(join(byHand, `${file}-${version}.txt`));
    for (const path of own) {
      if (!existsSync(path)) {
        wrong.push(`${whose}: there is no web/licences/${path.slice(byHand.length + 1)}, ${path.endsWith(`-${version}.txt`) ? 'the licences of what its WebAssembly was made of' : 'and it carries no text of its licence'}`);
        continue;
      }
      const text = readFileSync(path, 'utf8').replace(/\r\n/g, '\n').replace(/^\n+|\s+$/g, '');
      const words = text.split(/\s+/).join(' ');
      if (!texts.has(words)) texts.set(words, { text, whose: [] });
      texts.get(words).whose.push(whose);
    }
  }
  if (wrong.length > 0) throw new Error(`the licences of what the page serves:\n  ${wrong.join('\n  ')}`);
  const parts = [...texts.values()].map(({ text, whose }) => `\n${'='.repeat(100)}\n\n${whose.join('\n')}\n\n${'-'.repeat(100)}\n\n${text}\n`);
  return built + parts.join('');
}
