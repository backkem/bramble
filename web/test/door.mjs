// The page's owner lines against `bramble-door`'s golden vectors (decision 0067): a tab and a
// `brambled` box say the same lines over the owner channel of their link, the page by its own
// encoder and decoder (src/lines.ts); this check holds them to the crate's bytes. Every line of
// lines.txt must decode and encode back byte for byte, its kind the vector's name's first word;
// every text of refused.txt must be refused (the reasons are the crate's; the page only ignores).
// `cargo run -p xtask -- web` stages the vectors in inputs/vectors/door/; dist/ must be built.
//
//   node test/door.mjs

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

import { site } from '../scripts/site.mjs';

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const vectors = path.join(web, 'inputs', 'vectors', 'door');
const linesFile = path.join(site, 'lines.js');
for (const [f, how] of [
  [path.join(vectors, 'lines.txt'), 'stage it with `cargo run -p xtask -- web`'],
  [linesFile, 'build the page with `pnpm run build`'],
]) {
  if (!fs.existsSync(f)) {
    console.error(`${path.relative(web, f)} is missing: ${how}`);
    process.exit(2);
  }
}
const { decodeLine, encodeLine, MAX_LINE } = await import(pathToFileURL(linesFile).href);

/** A vector file's rows, `name text`: the text is everything after the first space, and may be empty. */
const rows = (file) =>
  fs
    .readFileSync(path.join(vectors, file), 'utf8')
    .split('\n')
    .filter(Boolean)
    .map((l) => [l.slice(0, l.indexOf(' ')), l.slice(l.indexOf(' ') + 1)]);

let failed = 0;
const check = (ok, what, detail = '') => {
  console.log(`[${ok ? 'pass' : 'fail'}] ${what}${ok || !detail ? '' : ` ${detail}`}`);
  if (!ok) failed += 1;
};

const good = rows('lines.txt');
const bad = [];
for (const [name, text] of good) {
  const line = decodeLine(text);
  const kind = name.split('-')[0];
  if (line === null || encodeLine(line) !== text || Object.keys(line)[0] !== kind) bad.push(name);
}
check(good.length >= 10 && bad.length === 0, `the page decodes and writes back every line of bramble-door, byte for byte (${good.length})`, bad.join(', '));

const refused = rows('refused.txt');
const taken = refused.filter(([, text]) => decodeLine(text) !== null).map(([why, text]) => `${why}: ${text.slice(0, 80)}`);
check(refused.length >= 20 && taken.length === 0, `the page refuses every text bramble-door refuses (${refused.length})`, taken.join('; '));

// The page never writes what it would refuse: values out of bounds have no text.
const h = (k) => k.toString(16).padStart(64, '0');
check(
  encodeLine({ roster: [] }) === null &&
    encodeLine({ roster: Array.from({ length: 17 }, (_, k) => `0a1b2c${k.toString(16).padStart(2, '0')}`) }) === null &&
    encodeLine({ want: 'invites', boxes: 9 }) === null &&
    encodeLine({ held: [h(2), h(1)] }) === null &&
    encodeLine({ mesh: { contact: 'a"b', invites: [] } }) === null,
  'values out of their bounds have no text',
);
const full = encodeLine({ held: Array.from({ length: 1000 }, (_, k) => h(k)) });
check(full !== null && full.length === MAX_LINE && MAX_LINE === 67_010 && decodeLine(`${full} `) === null, 'the longest line is a full held line, 67,010 characters');
// Keys in any order in the page's own object: the text is still the one text.
check(encodeLine({ tab: { keeper: true, id: '0a1b2c3d' } }) === good.find(([n]) => n === 'tab-keeper')?.[1], 'the text does not depend on the order the page wrote the keys in');

console.log(failed === 0 ? 'all checks passed' : `${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
