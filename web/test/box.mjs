// The page's boxes against `bramble-box`'s golden vectors (decision 0057, section 4.2, way (a)):
// the page writes its boxes' config itself (src/world.ts), and two of the vectors in
// `crates/bramble-box/tests/vectors/` are boxes as the page makes them: `site-home-host-2.txt`,
// the second box at the home site, and `joined-place-reachable.txt`, the first box at the home site
// of a tab that joins a mesh another tab runs, reachable itself (decision 0062). This check
// compares each with the page's key by key, the devices and the two cables, and allows exactly
// the differences listed in PAGE_ONLY below, each for a reason: anything else that differs, a key
// on one side only or another value, fails it. `cargo run -p xtask -- web` stages the vectors in
// inputs/vectors/; dist/ must be built (`pnpm run build`).
//
//   node test/box.mjs

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

import { site } from '../scripts/site.mjs';

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const vectors = path.join(web, 'inputs', 'vectors');
/**
 * The vectors the page's boxes are checked against: box `i` of the page's world, the node id of
 * its tab's box 0 (`node0`), and the contact of another tab's mesh it is given (`reach`).
 */
const CASES = [
  // Index 1, host 2 at home; its contact names a node id of 32 bytes of 0x01.
  { file: 'site-home-host-2.txt', i: 1, node0: '01'.repeat(32), reach: undefined },
  // Index 0, host 1 at home, given the contact of another tab's box 0 (32 bytes of 0x02).
  { file: 'joined-place-reachable.txt', i: 0, node0: null, reach: `${'02'.repeat(32)}@[fd62:7261:6d00::4]:7000 via 203.0.113.3:6081` },
  // Index 0, host 1 at home, a tab that expanded: its node meets (decision 0067, section 13.4), on
  // the ground the vector draws from fixed bytes, at the vector's relay.
  { file: 'tab-box-0-meets.txt', i: 0, node0: null, reach: undefined, meet: { relay: 'https://relay.example', outer: '198.18.4.7', mac: '02:a5:06:07:08:00' }, name: 'Chrome on Windows · shed' },
];
const worldFile = path.join(site, 'world.js');
for (const [f, how] of [
  ...CASES.map((c) => [path.join(vectors, c.file), 'stage it with `cargo run -p xtask -- web`']),
  [worldFile, 'build the page with `pnpm run build`'],
]) {
  if (!fs.existsSync(f)) {
    console.error(`${path.relative(web, f)} is missing: ${how}`);
    process.exit(2);
  }
}
const { WORLD, boxConfig, nodePort, routerPort, segment, systemSegment, router, front } = await import(pathToFileURL(worldFile).href);

/**
 * Where the page's box differs from the vector's, on purpose. The vector's box has the tree's
 * three images, a fuel budget and its front cabled to a named port; the page's:
 * - declares the one image it runs, `board:1` (the vector has it too), not Pages' two;
 * - sets no replica fuel: the browser's simulator does not meter fuel (decision 0024);
 * - cables its front to its LAN switch's first free port, not a named one (the page's world
 *   has no fixed port for it: a box the person adds takes ports when it is made).
 */
const PAGE_ONLY = {
  'app.bramble-fabric.image.pages:1': { page: undefined, why: 'the page declares board:1 only' },
  'app.bramble-fabric.image.pages-nocache:1': { page: undefined, why: 'the page declares board:1 only' },
  'app.bramble-fabric.replica-fuel': { page: undefined, why: 'the browser’s simulator meters no fuel (decision 0024)' },
  'app.bramble-fabric.front-uplink': { page: 'lan0', why: 'the page cables a front to its LAN’s first free port' },
};

let failed = 0;
for (const { file, i, node0, reach, meet, name: called } of CASES) {
  const text = fs.readFileSync(path.join(vectors, file), 'utf8');
  const vector = {};
  const devices = [];
  const cables = [];
  for (const line of text.split('\n')) {
    if (!line) continue;
    if (line.startsWith('# devices: ')) devices.push(...line.slice(11).split(' '));
    else if (line.startsWith('# cable: ')) cables.push(line.slice(9));
    else if (line.startsWith('#')) continue;
    else {
      const k = line.indexOf('=');
      vector[line.slice(0, k)] = line.slice(k + 1);
    }
  }
  const page = boxConfig(WORLD, i, node0, [nodePort(WORLD, i), routerPort(WORLD, i)], reach, meet, called);
  const failures = [];
  let same = 0;
  for (const key of [...new Set([...Object.keys(vector), ...Object.keys(page)])].sort()) {
    const want = key in PAGE_ONLY ? PAGE_ONLY[key].page : vector[key];
    if (page[key] === want) {
      if (!(key in PAGE_ONLY)) same += 1;
      continue;
    }
    failures.push(`${key}: the page has ${page[key] === undefined ? 'no such key' : JSON.stringify(page[key])}, the vector ${vector[key] === undefined ? 'no such key' : JSON.stringify(vector[key])}${key in PAGE_ONLY ? ` (allowed: ${JSON.stringify(PAGE_ONLY[key].page)}, ${PAGE_ONLY[key].why})` : ''}`);
  }
  const b = WORLD.boxes[i];
  const lan = WORLD.sites[b.site].lan;
  const pageDevices = [b.device, segment(i), systemSegment(i), router(i), front(i)];
  if (pageDevices.join(' ') !== devices.join(' ')) failures.push(`devices: the page makes ${pageDevices.join(' ')}, the vector ${devices.join(' ')}`);
  const pageCables = [`${b.device}.0 ${lan}.${nodePort(WORLD, i)}`, `${b.device}.1 ${systemSegment(i)}.0`];
  if (pageCables.join(', ') !== cables.join(', ')) failures.push(`cables: the page wires ${pageCables.join(', ')}, the vector ${cables.join(', ')}`);
  const name = file.replace(/\.txt$/, '');
  if (failures.length > 0) {
    for (const f of failures) console.log(`[fail] ${name}: ${f}`);
    failed += 1;
    continue;
  }
  console.log(`[pass] the page's box ${b.device} (${b.name}) is bramble-box's ${name}: ${same} keys the same, ${Object.keys(PAGE_ONLY).length} differences allowed (${Object.keys(PAGE_ONLY).join(', ')}), its ${devices.length} devices and ${cables.length} cables`);
}
process.exit(failed ? 1 : 0);
