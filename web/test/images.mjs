// A tab runs an app's image it was not built with (decisions 0070 and 0071), in headless
// Chromium, on the page's own run: the boxes' nodes, their fabric and the simulator as the page
// starts them, the owner played by the page through box 0's node, as it applies the noticeboard.
//
//   1. The page holds no Pages: no component of its build has the image's digest, and the
//      translator is not fetched while no image is asked for (on demand, assets.json).
//   2. The owner puts a site's two files and two images into the store (each one object,
//      decisions 0070 and 0072, `putImage`): Pages and Pages with one custom section more (other
//      bytes, the same program); a few bytes under the name of others are refused by the store.
//   3. The translator taken away from the server: a Deployment of the second fails its replicas
//      in the node's words, and the tab runs on.
//   4. The translator back: a Deployment of Pages by its hash, a replica in the tab made from the
//      run's own translation (the supply hook: the node's `image-supplied`, then the run's
//      translation of that digest, then `replica-ready`), and a visitor's request answered 200
//      with the site's page. The first image then runs too, once its backoff is over.
//   5. The third, whose bytes the store refused: `image-absent`, and nothing translated.
//   6. No drift: the tab's translation of a component the build translated (the client) is the
//      build's, byte for byte: its glue and every core module.
//   7. Measures, not checks: the translations' times, the renderer's peak and resident memory
//      before the first image and after it runs, the simulator's and devices' memory.
//   8. "Add an app" (decision 0108): test/added.mjs, with BRAMBLE_ADDED.
//
//   node test/images.mjs   CHROMIUM=<path>  BRAMBLE_COMPONENTS  SPEED
//
// The image is `node-bramble-app-pages.wasm` from BRAMBLE_COMPONENTS (default:
// ../target/components, `cargo run -p xtask -- build`). It contacts nothing beyond loopback.

import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

import { serve } from '../scripts/serve.mjs';
import { site } from '../scripts/site.mjs';
import { added } from './added.mjs';

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
if (!fs.existsSync(path.join(site, 'main.js')) || !fs.existsSync(path.join(site, 'tx'))) {
  console.error('dist/ is not built with the translator: run `pnpm run build` first');
  process.exit(2);
}
const COMPONENTS = process.env.BRAMBLE_COMPONENTS ?? path.join(web, '..', 'target', 'components');
const PAGES_FILE = path.join(COMPONENTS, 'node-bramble-app-pages.wasm');
if (!fs.existsSync(PAGES_FILE)) {
  console.error(`no ${PAGES_FILE}: \`cargo run -p xtask -- build\`, or BRAMBLE_COMPONENTS`);
  process.exit(2);
}
const SPEED = Number(process.env.SPEED ?? 4);

let failed = 0;
const check = (ok, what, detail = '') => {
  console.log(`[${ok ? 'pass' : 'FAIL'}] ${what}${detail ? ` ${detail}` : ''}`);
  if (!ok) failed += 1;
};
const sha = (b) => createHash('sha256').update(b).digest('hex');

// ---- the owner's objects: one helper (decisions 0070 and 0072) ----

/**
 * The object that puts `bytes` into the store as the image named `name` (`sha256:<hex>`, the
 * hash of the bytes or, for a check of the hash, of others): one object `_images/<hex>`, named by
 * its hash, which the page puts in pieces past a line's room. The store takes there only the
 * bytes the name names. The only place this check knows how an image is stored.
 */
function putImage(name, bytes) {
  const hex = name.slice('sha256:'.length);
  return [{ key: `_images/${hex}`, bytes, type: 'application/wasm', sha256: hex }];
}
/** A site's two files in bucket `bucket`, as the images scenario puts them. */
const INDEX = '<!doctype html>\n<html><head><title>Bramble</title></head>\n<body><h1>Served by an image from the store</h1></body></html>\n';
const putSite = (bucket) => [
  { key: `${bucket}/index.html`, bytes: Buffer.from(INDEX), type: 'text/html; charset=utf-8' },
  { key: `${bucket}/404.html`, bytes: Buffer.from('<!doctype html>\n<h1>Not here</h1>\n'), type: 'text/html; charset=utf-8' },
];
/** A Deployment of `image` as `name`, serving bucket `name` (the images scenario's). */
const deployment = (name, image) =>
  JSON.stringify({
    apiVersion: 'apps/v1',
    kind: 'Deployment',
    metadata: { name, labels: { app: name } },
    spec: {
      replicas: 1,
      selector: { matchLabels: { app: name } },
      template: {
        metadata: { labels: { app: name } },
        spec: {
          containers: [
            {
              name: 'web',
              image,
              env: [
                { name: 'app.bramble-app-pages.bucket', value: name },
                { name: 'app.bramble-app-pages.listen', value: '[::]:8080' },
              ],
              ports: [{ containerPort: 8080 }],
            },
          ],
        },
      },
    },
  });
/** `bytes` with a custom section appended: another component, the same program. */
function withSection(bytes, label) {
  const name = Buffer.from(label);
  const payload = Buffer.concat([Buffer.from([name.length]), name, Buffer.from('1')]);
  return Buffer.concat([bytes, Buffer.from([0x00, payload.length]), payload]);
}

const pages = fs.readFileSync(PAGES_FILE);
const PAGES = `sha256:${sha(pages)}`;
const other = withSection(pages, 'bramble-test');
const OTHER = `sha256:${sha(other)}`;
const FAKE = `sha256:${sha(Buffer.from('not these bytes'))}`;

// ---- the page ----

/** The largest peak and current resident memory (VmHWM, VmRSS; MiB) of the browser's renderer processes. */
function renderer() {
  let hwm = 0;
  let rss = 0;
  const each = [];
  for (const pid of fs.readdirSync('/proc').filter((p) => /^\d+$/.test(p))) {
    try {
      const cmd = fs.readFileSync(`/proc/${pid}/cmdline`, 'utf8');
      if (!/chrom/i.test(cmd) || !cmd.includes('--type=renderer')) continue;
      const status = fs.readFileSync(`/proc/${pid}/status`, 'utf8');
      const h = Number(/VmHWM:\s+(\d+) kB/.exec(status)?.[1] ?? 0);
      const r = Number(/VmRSS:\s+(\d+) kB/.exec(status)?.[1] ?? 0);
      each.push(`${pid} ${Math.round(h / 1024)}/${Math.round(r / 1024)}`);
      hwm = Math.max(hwm, h);
      rss = Math.max(rss, r);
    } catch {
      // gone
    }
  }
  return { peakMb: Math.round(hwm / 1024), rssMb: Math.round(rss / 1024), each: each.join(', ') };
}

const server = await serve(site, { port: 0 });
const url = `http://127.0.0.1:${server.address().port}/bramble/?speed=${SPEED}#playground`;
const executablePath = process.env.CHROMIUM ?? (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : undefined);
const browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
const page = await browser.newPage({ viewport: { width: 1360, height: 2000 } });
const errors = [];
const requested = [];
page.on('request', (r) => requested.push(r.url()));
page.on('pageerror', (e) => errors.push(e.message));
page.on('requestfailed', (r) => errors.push(`request failed: ${r.url()}`));
page.on('response', (r) => {
  if (r.status() >= 400) errors.push(`${r.status()} ${r.url()}`);
});
page.on('console', (m) => {
  if (m.type() === 'error') errors.push(m.text());
});

const view = () => page.evaluate(() => window.bramble.view());
const lines = () => page.evaluate(() => window.bramble.lines());
const t0 = performance.now();
const wall = () => Math.round(performance.now() - t0);
/** Waits until `pred(view, lines)` holds; answers the view, or null after `ms` (the run failing ends the check). */
async function until(what, pred, ms = 120_000) {
  const end = performance.now() + ms;
  for (;;) {
    const v = await view();
    if (v?.errors?.length) {
      check(false, `the run failed while waiting for: ${what}`, `(${v.errors.join('; ')})`);
      await done();
    }
    if (v && pred(v, await lines())) return v;
    if (performance.now() > end) {
      check(false, `in time: ${what}`, `(${ms / 1000} s)`);
      return null;
    }
    await new Promise((r) => setTimeout(r, 200));
  }
}
const boxLines = (ls, kind, app) => ls.filter((l) => l.rec === 'out' && /^n\d+$/.test(l.device) && l.kind === kind && (app === undefined || l.f.app === app));
const act = (a) => page.evaluate((x) => window.bramble.act(x), a);
/** The owner's objects, typed to box 0's node a few at a time: each its bytes as base64 through the page. */
async function put(objects) {
  for (let i = 0; i < objects.length; i += 8) {
    const batch = objects.slice(i, i + 8).map((o) => ({ key: o.key, type: o.type, sha256: o.sha256, b64: Buffer.from(o.bytes).toString('base64') }));
    await page.evaluate(
      (xs) => window.bramble.act({ kind: 'put', objects: xs.map((o) => ({ key: o.key, ...(o.type ? { type: o.type } : {}), ...(o.sha256 ? { sha256: o.sha256 } : {}), bytes: Uint8Array.from(atob(o.b64), (c) => c.charCodeAt(0)) })) }),
      batch,
    );
  }
}
async function done() {
  await browser.close();
  server.close();
  console.log(failed ? `${failed} failed` : 'all checks passed');
  process.exit(failed ? 1 : 0);
}

// 1. The page, and what it holds.
const assets = JSON.parse(fs.readFileSync(path.join(site, 'assets.json'), 'utf8'));
const held = [...Object.values(assets.components), ...Object.values(assets.onDemand ?? {})].map((c) => c.digest);
const files = fs.readdirSync(path.join(site, 'files')).map((f) => `sha256:${sha(fs.readFileSync(path.join(site, 'files', f)))}`);
check(!held.includes(PAGES) && !files.includes(PAGES), 'the build does not hold the image', `(${PAGES.slice(0, 19)}…, ${pages.length} bytes; the build's ${held.length} components and ${files.length} files)`);
check(assets.translator?.onDemand === true && assets.translator.files.length > 0, 'assets.json lists the translator, on demand', `(${assets.translator?.files.length} files, ${(assets.translator?.bytes / 1e6).toFixed(2)} MB; kit ${assets.translator?.kit}, jco ${assets.translator?.jco})`);

await page.goto(url);
await page.waitForFunction(() => document.body.dataset.state !== 'loading', null, { timeout: 300_000 });
check((await page.evaluate(() => document.body.dataset.state)) === 'running', 'the page loads and starts a run', `(${wall()} ms)`);
let v = await until('every box a member and the noticeboard ready', (x) => x.boxes.filter((b) => b.power === 'on').every((b) => b.member) && x.boxes.some((b) => b.replica === 'ready'), 180_000);
if (!v) await done();
const trail = [];
/** The renderer's peak and resident memory, and the run's own count, at a point of the check. */
const mark = async (label) => trail.push({ label, ...renderer(), run: (await page.evaluate(() => window.bramble.memoryLog())).at(-1)?.memory ?? null });
await mark('the playground running, no image');
const before = trail[0];
const memBefore = (await page.evaluate(() => window.bramble.memoryLog())).at(-1)?.memory ?? null;
check(!requested.some((u) => u.includes('/tx/') || u.endsWith('/translator.js')), 'nothing of the translator is fetched before an image is asked for', `(${requested.length} requests)`);

// 2. The owner's objects.
const objects = [...putSite('pages'), ...putSite('other'), ...putImage(PAGES, pages), ...putImage(OTHER, other)];
const forged = putImage(FAKE, Buffer.from('a few bytes, under the name of others'));
const putAt = wall();
await put([...objects, ...forged]);
v = await until(
  `box 0 says each of the ${objects.length} objects is safe, and refuses the forged one`,
  (_, ls) => {
    const safe = new Set(ls.filter((l) => l.device === 'n0' && l.kind === 'safe').map((l) => l.f.key));
    const said = ls.some((l) => l.device === 'n0' && l.kind === 'reply' && l.f.key === forged[0].key && l.f.refused);
    return objects.every((o) => safe.has(o.key)) && said;
  },
  240_000,
);
const refused = (await lines()).filter((l) => l.device === 'n0' && l.kind === 'reply' && /^object-put/.test(l.f.command ?? '') && l.f.refused);
check(
  v !== null && refused.length === 1 && refused[0].f.key === forged[0].key,
  'the owner puts the site and two images through box 0; bytes under the name of others refused',
  `(${objects.length} objects, ${objects.reduce((n, o) => n + o.bytes.length, 0)} bytes, safe ${wall() - putAt} ms wall after; refused: ${refused.map((l) => `${l.f.key}: ${l.f.refused}`).join(', ')})`,
);
await mark('the site and two images put through box 0 (3.3 MB)');

// 3. The translator taken away: the replica fails in the node's words, and the tab runs on.
const tx = path.join(site, 'tx');
const txAway = path.join(site, 'tx.away');
fs.renameSync(tx, txAway);
const errorsBefore = errors.length;
await act({ kind: 'apply', text: deployment('other', OTHER) });
v = await until('the image whose translator could not be fetched fails its replica', (_, ls) => boxLines(ls, 'replica-failed', 'other').length > 0, 120_000);
const failedLine = boxLines(await lines(), 'replica-failed', 'other')[0];
const told = await page.evaluate(() => window.bramble.images());
check(
  !!failedLine && /this tab could not translate it: its translator could not be fetched/.test(`${failedLine.f.reason} ${failedLine.f.why ?? ''}`) && told.some((t) => t.digest === OTHER && t.error),
  'a tab that cannot fetch the translator fails that replica and says so',
  `(${failedLine?.device}: replica-failed reason=${failedLine?.f.reason}${failedLine?.f.why ? ` why=${failedLine.f.why}` : ''})`,
);
const nowAt = v?.now ?? 0;
v = await until('the run goes on after it', (x) => x.now > nowAt + 5_000, 60_000);
check(v !== null && v.errors.length === 0, 'the tab runs on', `(the boxes' clock ${Math.round(nowAt)} -> ${Math.round(v?.now ?? 0)} ms)`);
await mark('the second image failing for want of the translator');
fs.renameSync(txAway, tx);
const slowSteps = () => page.evaluate(() => window.bramble.slow().slow.map((s) => `step ${s.step} ${s.wallMs} ms`).join(", "));
console.log(`  translations so far: ${JSON.stringify(told.map((t) => ({ digest: t.digest.slice(0, 15), ms: t.ms, error: t.error })))}; slow steps: ${(await slowSteps()) || "none"}`);
// The translator's requests that failed while it was away are this step's own.
for (let i = errors.length - 1; i >= errorsBefore; i -= 1) if (/\/tx\//.test(errors[i])) errors.splice(i, 1);

// 4. Pages by its hash, run in the tab and answering a visitor.
const applyAt = await view().then((x) => x.now);
await act({ kind: 'apply', text: deployment('pages', PAGES) });
v = await until('a replica of the image is ready', (_, ls) => boxLines(ls, 'replica-ready', 'pages').length > 0, 180_000);
const ls4 = await lines();
const supplied = ls4.filter((l) => l.kind === 'image-supplied' && l.f.image === PAGES);
const ready = boxLines(ls4, 'replica-ready', 'pages')[0];
const translated = (await page.evaluate(() => window.bramble.images())).filter((t) => t.digest === PAGES);
check(
  supplied.length > 0 && translated.length > 0 && !translated[0].error && !!ready && supplied[0].at <= ready.at,
  'the node supplies the image and the run translates it: the supply hook is the path',
  `(${supplied[0]?.device} image-supplied at ${Math.round(supplied[0]?.at ?? 0)} ms, after-ms=${supplied[0]?.f['after-ms']}; translated ${translated.length}x; ${ready?.device} replica-ready at ${Math.round(ready?.at ?? 0)} ms, ${Math.round((ready?.at ?? 0) - applyAt)} ms after the apply)`,
);
await mark('Pages translated, its replica ready');
if (translated[0]) {
  const ms = translated[0].ms;
  console.log(`  translation of ${translated[0].bytes} bytes: digest ${ms.check} ms, generator loaded ${ms.generator} ms, translated ${ms.translate} ms, cores compiled ${ms.compile} ms, total ${ms.total} ms (wall)`);
}
let answer = null;
for (let i = 0; i < 10 && !answer; i += 1) {
  const id = `ipages${i}`;
  await act({ kind: 'visit', id, app: 'pages', path: '/' });
  await until(`the visitor's answer ${id}`, (_, ls) => ls.some((l) => l.kind === 'response' && l.f.id === id), 60_000);
  const r = (await lines()).find((l) => l.kind === 'response' && l.f.id === id);
  if (r?.f.status === '200') answer = r;
  else {
    console.log(`  ${id}: status=${r?.f.status} ${r?.f.failed ?? ''}`);
    await new Promise((res) => setTimeout(res, 1_000));
  }
}
check(!!answer && (answer.f.body ?? '').includes('Served by an image from the store'), "a visitor's request is answered by the replica with the site's page", `(${answer ? `status ${answer.f.status} from ${answer.f.instance ?? answer.f.address ?? '?'}` : 'no 200'})`);
await mark('a visitor answered by it');
const after = renderer();
const memAfter = (await page.evaluate(() => window.bramble.memoryLog())).at(-1)?.memory ?? null;
v = await until('the first image runs too, once its backoff is over', (_, ls) => boxLines(ls, 'replica-ready', 'other').length > 0, 240_000);
check(v !== null, 'the image that failed for want of the translator runs once it is back');
await mark('the second image translated and running too');

// 5. The name whose wrong bytes the store refused.
await act({ kind: 'apply', text: deployment('fake', FAKE) });
v = await until('the image whose bytes the store refused fails', (_, ls) => boxLines(ls, 'replica-failed', 'fake').length > 0, 120_000);
const fake = boxLines(await lines(), 'replica-failed', 'fake');
check(
  fake.length > 0 && fake.every((l) => l.f.reason === 'image-absent') && !(await page.evaluate(() => window.bramble.images())).some((t) => t.digest === FAKE),
  'wrong bytes under a name never stored: image-absent, and nothing translated',
  `(${fake.map((l) => `${l.device} reason=${l.f.reason}`).join(', ')})`,
);

await mark('a third image absent');
// 6. No drift: the tab's translation of the client is the build's.
{
  const client = assets.machine.files.find((f) => f.key === 'bramble-client');
  const tab = await page.evaluate(([p, n]) => window.bramble.translate(p, n), [client.path, 'bramble-client']);
  const built = assets.components['bramble-client'];
  const glue = sha(fs.readFileSync(path.join(site, built.module)));
  const cores = Object.fromEntries(built.coreModules.map((c) => [c.file, sha(fs.readFileSync(path.join(site, c.path)))]));
  const same = !tab.error && tab.glue === glue && Object.keys(cores).length === Object.keys(tab.cores ?? {}).length && Object.entries(cores).every(([f, h]) => tab.cores[f] === h);
  check(same, "the tab's translation of the client is the build's, byte for byte", tab.error ? `(${tab.error})` : `(glue ${tab.glueBytes} characters, ${Object.keys(cores).length} core modules; ${tab.ms.translate} ms)`);
}

await mark('the client translated for the drift check');
// 7. Measures.
console.log(`  steps that took 2 s or more of the wall clock: ${(await slowSteps()) || "none"}`);
const peak = renderer();
const mb = (m) => (m ? `simulator ${(m.simulator / 2 ** 20).toFixed(0)} MiB, devices ${(m.devices / 2 ** 20).toFixed(0)} MiB` : '?');
console.log(`  memory: renderer peak ${before.peakMb} MiB (rss ${before.rssMb}) before any image; ${after.peakMb} MiB (rss ${after.rssMb}) with Pages translated and serving; ${peak.peakMb} MiB at the end (three translations and the drift check)`);
console.log(`  the run's own count: before ${mb(memBefore)}; after ${mb(memAfter)}`);
for (const t of trail) console.log(`  at: ${t.label}: renderer peak ${t.peakMb} MiB, resident ${t.rssMb} MiB (each renderer process, pid peak/resident MiB: ${t.each}); ${mb(t.run)}`);
console.log(`  translations: ${JSON.stringify(await page.evaluate(() => window.bramble.images().map((t) => ({ digest: t.digest.slice(0, 15), bytes: t.bytes, ms: t.ms, error: t.error }))))}`);
check(errors.length === 0, 'no page errors', errors.length ? `(${errors.slice(0, 5).join(' | ')})` : '');
// 8. The same by a person's hand (decision 0108), in a browser of its own once this one's memory is given back.
await page.close();
await added(url, check);
await done();
