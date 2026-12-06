// The Terminal tab's check, in headless Chromium (decision 0039, "The tab"): serve dist/, open the
// page, let the boxes start, and use the laptop on the LAN as a person would, reading what the tab
// shows and what the page reports of the run.
//
//   1. Nothing of the terminal is fetched before its tab is opened. The machine room's opener
//      opens it (its first tab): the page says it is fetching the terminal and how much, then,
//      the glue's fetch made to fail, that it could not, and fetches it again when asked. The
//      laptops are made, as an action of the run; the Components list the terminal's file, its
//      SHA-256 that of the bytes served, its interface and plugs; the Wiring draws the laptop on
//      its LAN, and "Open the terminal" opens it.
//   2. Lines typed at home: `ping` a box and an address nobody holds; `host noticeboard.local` and
//      the board by name; a box's store listing at its IPv6 address, and the IPv4 store address
//      refused; a note added on the page, a delete of it through the store refused (decision 0052:
//      the laptop holds no owner's key), and the note still on the board.
//   3. The visitor moves to the cabin: the tab follows, and the same address answers with the
//      cabin's box (the laptop's netstack resolved it to that box's MAC).
//   4. The guard: `sleep` stopped by Ctrl-C; a busy loop stopped by the run after 30 s of the
//      boxes' clock, and a printer after 1 MiB; the shell reads again after each.
//   5. The page's memory, at rest with the terminal open and idle (REST_S wall seconds, default
//      20), and after the guard: the main thread's heap and what it keeps flat, the laptop's
//      memory under its bound.
//   6. A replay of the seed and the actions, in a Worker of its own: the same journal, and each
//      laptop's screen has the same answers.
//
//   node test/terminal.mjs     CHROMIUM=<path>  REST_S (default 20)

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

import { serve } from '../scripts/serve.mjs';

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const site = path.join(web, 'dist');
if (!fs.existsSync(path.join(site, 'main.js'))) {
  console.error('dist/ is not built: run `pnpm run build` first');
  process.exit(2);
}
const assets = JSON.parse(fs.readFileSync(path.join(site, 'assets.json'), 'utf8'));
const TERM = 'bramble-terminal';
const demand = assets.onDemand?.[TERM];
if (!demand) {
  console.error('dist/ has no on-demand terminal: stage it with `cargo run -p xtask -- web`, then `pnpm run build`');
  process.exit(2);
}
const REST_S = Number(process.env.REST_S ?? 20);
const server = await serve(site, { port: 0 });
const url = `http://127.0.0.1:${server.address().port}/bramble/`;
const executablePath = process.env.CHROMIUM ?? (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : undefined);
const browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
const page = await browser.newPage({ viewport: { width: 1360, height: 1400 } });
const cdp = await page.context().newCDPSession(page);
await cdp.send('Performance.enable');

// What the page fetches only for the terminal: its glue, the core modules no component loaded at
// start shares, and the machine room's copies of its file and interface.
const atStart = new Set(Object.values(assets.components).flatMap((c) => c.coreModules.map((m) => m.path)));
const termFile = assets.machine.files.find((f) => f.key === TERM);
const demandPaths = [demand.module, ...demand.coreModules.map((m) => m.path).filter((p) => !atStart.has(p))];
const requests = [];
const errors = [];
/** Requests this test makes fail on purpose. */
const failing = new Set();
page.on('request', (r) => requests.push(r.url()));
page.on('pageerror', (e) => errors.push(e.message));
page.on('requestfailed', (r) => failing.has(r.url()) || errors.push(`request failed: ${r.url()}`));
page.on('response', (r) => {
  if (r.status() >= 400 && !failing.has(r.url())) errors.push(`${r.status()} ${r.url()}`);
});
page.on('console', (m) => {
  if (m.type() === 'error' && !/503/.test(m.text())) errors.push(m.text());
});
const fetchedDemand = () => requests.filter((u) => demandPaths.some((p) => u.endsWith(`/${p}`)));

function chromiumRss() {
  try {
    const out = execFileSync('ps', ['-eo', 'rss=,args='], { encoding: 'utf8' });
    let kb = 0;
    for (const line of out.split('\n')) {
      const m = line.trim().match(/^(\d+)\s+(.*)$/);
      if (m && /chrom/i.test(m[2])) kb += Number(m[1]);
    }
    return Math.round(kb / 1024);
  } catch {
    return null;
  }
}
/** The page's own memory: the main thread's heap after a collection, its DOM nodes, what it keeps of the run. */
async function pageMemory() {
  await cdp.send('HeapProfiler.collectGarbage');
  const { metrics } = await cdp.send('Performance.getMetrics');
  const m = Object.fromEntries(metrics.map((x) => [x.name, x.value]));
  const kept = await page.evaluate(() => window.bramble.kept());
  return { heapMb: +(m.JSHeapUsedSize / 2 ** 20).toFixed(2), nodes: m.Nodes, kept };
}

let failed = 0;
const check = (ok, what, detail = '') => {
  console.log(`[${ok ? 'pass' : 'FAIL'}] ${what}${detail ? ` ${detail}` : ''}`);
  if (!ok) failed += 1;
};
const view = () => page.evaluate(() => window.bramble.view());
const term = () => page.evaluate(() => window.bramble.terminal());
const t0 = performance.now();
const wall = () => Math.round(performance.now() - t0);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
/** Waits until `pred(x)` holds for `read()`, every 100 ms; answers it, or null after `ms`. */
async function until(what, read, pred, ms = 120_000) {
  const end = performance.now() + ms;
  for (;;) {
    const x = await read();
    if (x && pred(x)) return x;
    if (performance.now() > end) {
      check(false, `${what}: timed out after ${ms} ms`);
      return null;
    }
    await sleep(100);
  }
}
const drawn = () => page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
const said = (v, re) => v.story.find((s) => re.test(s.head));
const HOME = 0;
const CABIN = 1;

await page.goto(url);
await page.waitForFunction(() => document.body.dataset.state !== 'loading', null, { timeout: 300_000 });
check((await page.evaluate(() => document.body.dataset.state)) === 'running', 'the page loads and starts a run', `(${wall()} ms)`);
const seed = await page.evaluate(() => window.bramble.seed());
const booted = (x) => x.boards[HOME] !== null && x.way.every((w) => w !== null) && !!said(x, /noticeboard is up/);
let v = await until('the boxes, the noticeboard and a way in at each place', view, booted);
console.log(`-- booted at ${wall()} ms wall, the boxes' clock ${Math.round(v?.now ?? 0)} ms; chromium ${chromiumRss()} MB`);

// ---- 1. the tab, its fetch, the laptops ----
check(fetchedDemand().length === 0, 'nothing of the terminal is fetched before its tab is opened', `(${requests.length} requests so far; ${fetchedDemand().join(', ')})`);
{
  // The glue's first fetch fails; a core module is slow, so that "fetching" is seen.
  const glue = new URL(demand.module, url).href;
  const slow = demandPaths.find((p) => p.startsWith('cores/'));
  failing.add(glue);
  await page.route(glue, (r) => r.fulfill({ status: 503, body: 'not now' }));
  if (slow) await page.route(new URL(slow, url).href, async (r) => (await sleep(1_500), r.continue()));
  await page.click('#mrOpen');
  await drawn();
  const st = await page.evaluate(() => window.bramble.drawer());
  check(st.open && st.tab === 'sh' && (await page.getAttribute('#mrTab-sh', 'aria-selected')) === 'true' && !(await page.isHidden('#mrPane-sh')), 'the machine room opens on its first tab: Terminal', `(${JSON.stringify(st)})`);
  const fetching = await until('the tab says it is fetching the terminal', () => page.textContent('#shState'), (t) => /fetching the terminal: \d+\.\d MB of code/.test(t), 10_000);
  const t = await term();
  check(!!fetching && Math.abs(Number(/(\d+\.\d) MB/.exec(fetching)[1]) - t.bytes / 1e6) < 0.06, 'it says it is fetching the terminal, and how much', `(“${fetching}”; ${t.bytes} bytes)`);
  const failedText = await until('the tab says the fetch failed', () => page.textContent('#shState'), (x) => /could not be fetched/.test(x), 30_000);
  check(!!failedText && (await page.locator('#shRetry').count()) === 1 && !(await term()).made, 'a fetch that fails is said so, with a way to try again, and no laptop is made', `(“${failedText?.trim()}”)`);
  await page.unroute(glue);
  if (slow) await page.unroute(new URL(slow, url).href);
  failing.clear();
  await page.click('#shRetry');
}
const ready = await until('the laptops are made and the shell reads', term, (t) => t.made && t.screens[HOME]?.reading, 120_000);
if (!ready) {
  // Nothing after this can be checked: say what the page and the run have, and end.
  const t = await term();
  const x = await view();
  console.log(`  terminal: ${JSON.stringify({ ...t, screens: t.screens.map((s) => ({ ...s, text: s.text.slice(-400) })) })}`);
  console.log(`  run errors: ${JSON.stringify(x.errors)}; page errors: ${JSON.stringify(errors.slice(0, 5))}; applied: ${JSON.stringify(x.applied.slice(-5))}`);
  console.log(`  state: “${await page.textContent('#shState')}”`);
  await browser.close();
  server.close();
  console.log(`${failed} check(s) failed`);
  process.exit(1);
}
{
  const v1 = await view();
  const act = v1.applied.find((a) => a.action.kind === 'terminal');
  check(!!ready && !!act, 'the laptops are made by an action of the run, at its step', `(step ${act?.step}; load ${ready?.load})`);
  const got = fetchedDemand();
  check(demandPaths.every((p) => got.some((u) => u.endsWith(`/${p}`))), 'opening it fetched the terminal’s glue and core modules', `(${got.length} requests for ${demandPaths.length} files)`);
  // What went over the wire, as the browser measured it, beside the files' own size.
  const loadNow = await term();
  await drawn();
  const where = await page.textContent('#shWhere');
  check(loadNow.wire > 0 && loadNow.wire <= loadNow.bytes * 1.01 && where.includes('over the wire'), 'the tab says how big its code is, and what went over the wire', `(${loadNow.bytes} bytes of code, ${loadNow.wire} over the wire; “${where.trim()}”)`);
  const room = await page.evaluate(() => window.bramble.room());
  check(room.devices.t0?.component === TERM && room.devices.t1?.component === TERM, 'one laptop at each place, running the terminal', `(${JSON.stringify([room.devices.t0, room.devices.t1])})`);
  check(/laptop on the LAN at home/.test(await page.textContent('#shWhere')) && /This run is yours/.test(await page.textContent('#shState')) && /whatever a laptop on the LAN may do/.test(await page.textContent('#shState')), 'the tab says where the laptop is, and that the run is the visitor’s: whatever a laptop on the LAN may do, this one may');
}
// The Components list it once loaded: the bytes served, its interface and its plugs.
{
  await page.click('#mrTab-cmp');
  await drawn();
  const rows = await page.$$eval('#mrCmp tbody tr', (trs) => trs.map((tr) => ({ k: tr.dataset.k, file: tr.cells[0].textContent, sha: tr.cells[2].dataset.sha256 })));
  const row = rows.find((r) => r.file === termFile.file);
  const served = Buffer.from(await (await fetch(new URL(termFile.path, url))).arrayBuffer());
  const sha = createHash('sha256').update(served).digest('hex');
  check(!!row && row.sha === sha, 'the Components list the terminal’s file with the SHA-256 of the bytes served', `(${row?.file}: ${sha.slice(0, 16)}…, ${served.length} bytes)`);
  if (row) await page.click(`#mrCmp tbody tr[data-k="${row.k}"]`);
  const witText = fs.readFileSync(path.join(site, termFile.wit), 'utf8');
  const shown = await until('its interface and plugs', () => page.textContent('#mrWit'), (x) => x.includes('wasm-tools component wit') && x.includes(witText.split('\n').find((l) => l.includes('import ')).trim()) && /what is plugged into what/.test(x) && /wasmshim:/.test(x), 20_000);
  check(!!shown, 'its detail has the interface staged and what is plugged into what', `(${shown?.length ?? 0} characters)`);
}
// The Wiring draws the laptop on its LAN; its detail opens the terminal.
{
  await page.click('#mrTab-map');
  await drawn();
  check((await page.locator('#mrMap [data-sel="t0"]').count()) === 1 && (await page.locator('#mrMap [data-sel="t1"]').count()) === 1, 'the Wiring draws a laptop on each place’s LAN');
  await page.click('#mrMap [data-sel="t0"]');
  await drawn();
  const info = await page.textContent('#mapInfo');
  check(/the laptop at home/.test(info) && info.includes('10.0.0.160/24') && info.includes(termFile.file) && !(await page.isHidden('#mapSh')), 'a laptop’s detail has its addresses and its file, and “Open the terminal”');
  await page.click('#mapSh');
  await drawn();
  check((await page.evaluate(() => window.bramble.drawer())).tab === 'sh', '“Open the terminal” opens it');
}

// ---- 2. lines typed at home ----
/** Types `line` at the prompt; waits until the shell reads again; answers what it printed for it (after its echo, if any). */
async function type(line, s = HOME, ms = 90_000) {
  const was = (await term()).screens[s];
  await page.fill('#shIn', line);
  await page.press('#shIn', 'Enter');
  const t = await until(`“${line}” answered`, term, (x) => x.screens[s].offset !== was.offset && x.screens[s].reading, ms);
  const text = t?.screens[s].text ?? '';
  const echo = text.lastIndexOf(line);
  const out = echo >= 0 ? text.slice(echo + line.length) : text.slice(Math.max(0, was.text.length - 1));
  console.log(`  ${line}\n    ${out.trim().split('\n').slice(0, 12).join('\n    ')}`);
  return out;
}
const answers = [];
const answered = (out, ...want) => {
  answers.push(...want);
  return want.every((w) => out.includes(w));
};
{
  let out = await type('ping -c 2 10.0.0.1');
  check(answered(out, '64 bytes from 10.0.0.1', '2 packets transmitted, 2 received'), 'ping: a box answers');
  out = await type('ping -c 2 -W 1 10.0.0.99');
  check(answered(out, '2 packets transmitted, 0 received, 100% packet loss'), 'ping: nobody holds 10.0.0.99');
  out = await type('host noticeboard.local');
  check(answered(out, 'noticeboard.local has address 10.0.0.250'), 'host: the name, by multicast DNS through the laptop’s DNS stub');
  out = await type('curl -sS http://noticeboard.local/notes');
  check(answered(out, '{"board":1,"site":"home"'), 'curl: the board by name, through home’s way in');
  out = await type("curl -sS 'http://[fd00:1a::1]:8080/board?list-type=2'");
  check(answered(out, '<ListBucketResult', '<Name>board</Name>'), 'curl: a box’s store listing at its IPv6 address');
  out = await type('curl -sS http://10.0.0.1:8080/board?list-type=2');
  check(/Failed to connect to 10\.0\.0\.1 port 8080|Connection reset by peer/.test(out), 'curl: the store is not on IPv4', `(${out.trim().split('\n')[0]})`);
}
// Decision 19, as decision 0052 left it: the laptop may do what any host on the LAN may, which is
// to read the stores, not to write them. A note added on the page, a delete through the store
// refused, and the note still there.
{
  const before = (await view()).sent.length;
  await page.fill('#note-text', 'not to be deleted from the laptop');
  await page.click('#add');
  const sent = await until('the note is sent', view, (x) => x.sent.length > before);
  const id = sent?.sent.at(-1).id;
  await until('the note is on the board, copied', view, (x) => !!x.boards[HOME]?.notes.some((n) => n.id === id && n.copied), 60_000);
  const out = await type(`curl -sS -i -X DELETE 'http://[fd00:1a::1]:8080/board/notes/${id}'`);
  check(/HTTP\/1\.1 403/.test(out) && /<Code>AccessDenied<\/Code>/.test(out), 'a delete through the store from the laptop is refused: 403 AccessDenied', `(${out.trim().split('\n')[0]})`);
  const listing = await type("curl -sS 'http://[fd00:1a::1]:8080/board?list-type=2&prefix=notes/'");
  check(listing.includes(`notes/${id}`), 'the store still lists it');
  const still = await view();
  check(!!still.boards[HOME]?.notes.some((n) => n.id === id), 'and it is still on the board the visitor sees', `(${still.boards[HOME]?.notes.length} notes)`);
}

// ---- 3. at the cabin: the same address, the cabin's box ----
{
  await page.click(`#where button[data-s="${CABIN}"]`);
  await until('the visitor stands at the cabin', view, (x) => x.visitorAt === CABIN, 30_000);
  await page.click('#mrTab-sh');
  await until('the tab shows the cabin’s laptop', () => page.textContent('#shWhere'), (t) => /at the cabin/.test(t), 10_000);
  await until('the cabin’s laptop reads', term, (t) => t.screens[CABIN].reading, 30_000);
  const out = await type("curl -sS 'http://[fd00:1a::1]:8080/board?list-type=2'", CABIN);
  check(answered(out, '<ListBucketResult'), 'at the cabin the same address answers too');
  const ping = await type('ping -c 1 10.0.0.1', CABIN);
  check(answered(ping, '1 packets transmitted, 1 received'), 'and the same IPv4 address');
  // Which box: the laptop's netstack resolved the address to a MAC (boxConfig: box i has 02:00:00:00:00:<i+1>).
  const lines = await page.evaluate(() => window.bramble.lines());
  const res = lines.filter((l) => l.device === 't1' && l.rec === 'event' && /resolved/.test(l.kind) && (l.f.ip === 'fd00:1a::1' || l.f.ip === '10.0.0.1'));
  const world = await page.evaluate(() => window.bramble.world);
  const attic = world.boxes.findIndex((b) => b.site === CABIN);
  const mac = `02:00:00:00:00:${(attic + 1).toString(16).padStart(2, '0')}`;
  check(res.length > 0 && res.every((l) => l.f.mac === mac), 'it is the cabin’s box: the cabin’s laptop resolved it to that box’s MAC', `(${res.map((l) => `${l.kind} ${l.f.ip} ${l.f.mac}`).join('; ') || 'no resolution seen'}; ${world.boxes[attic].name} is ${mac})`);
}

// ---- 4. the guard ----
/** What the run's guard did at site `s` after `at` (ms of the boxes' clock). */
const news = async (s, at) => (await term()).news.filter((n) => n.site === s && n.at > at);
{
  const before = (await term()).screens[CABIN].offset;
  await page.fill('#shIn', 'sleep 100');
  await page.press('#shIn', 'Enter');
  await sleep(1_500);
  check(!(await term()).screens[CABIN].reading, 'sleep 100 holds the shell');
  await page.click('#shStop');
  const t = await until('Ctrl-C stops it', term, (x) => x.screens[CABIN].reading && x.screens[CABIN].offset > before, 20_000);
  check(!!t, 'Ctrl-C, the tab’s button, stops it and the shell reads again');
  // A loop of the shell's own: Ctrl-C after 30 s; it goes on (toybox's shell does not leave its
  // own loop on SIGINT), so 30 s later the laptop is started again, and its new shell reads.
  const v0 = await view();
  const busy = await type('while :; do :; done', CABIN, 240_000);
  const n1 = await news(CABIN, v0.now);
  const v1 = await view();
  const int1 = n1.find((n) => n.what === 'stopped');
  const re1 = n1.find((n) => n.what === 'restarted');
  check(!!int1 && /30 s/.test(int1.why) && int1.at - v0.now >= 30_000, 'a busy loop is interrupted (Ctrl-C) by the run after 30 s of the boxes’ clock', `(at ${int1?.at} ms, typed after ${Math.round(v0.now)} ms)`);
  check(!!re1 && re1.at - int1.at >= 30_000 && (await term()).screens[CABIN].reading, 'still busy 30 s later, the laptop is started again, and its shell reads', `(${re1 ? `at ${re1.at} ms: ${re1.why}` : 'not started again'}; ${((v1.now - v0.now) / 1000).toFixed(1)} s of the boxes' clock; “${busy.trim().slice(-60)}”)`);
  // The tab is drawn at most four times a second: what it says is read until it says it.
  const shState = (re) => until('the tab’s state line', () => page.textContent('#shState'), (t) => re.test(t), 5_000);
  const said1 = await shState(/started again at .*Ctrl-C did not stop it/);
  check(!!said1, 'the tab says so', `(“${(await page.textContent('#shState')).trim().slice(-120)}”)`);
  // A program that prints: interrupted after 1 MiB, and Ctrl-C ends it.
  const v2 = await view();
  const printer = await type('yes', CABIN, 240_000);
  const n2 = await news(CABIN, v2.now);
  const said2 = await shState(/interrupted at .*printed 1 MiB/);
  check(n2.length === 1 && n2[0].what === 'stopped' && /1 MiB/.test(n2[0].why) && !!said2, 'a printer is interrupted after 1 MiB, Ctrl-C ends it, and the tab says so', `(${n2.map((n) => `${n.what} at ${n.at} ms: ${n.why}`).join('; ')}; ${printer.length} characters on screen after it)`);
  // The screen says it too, where the output was cut, and the shell's prompt follows.
  const tail = (await term()).screens[CABIN].text.split('\n').slice(-6);
  const cut = tail.findIndex((l) => /^\[the page\] at [\d.]+ s the run interrupted this \(Ctrl-C\): it printed 1 MiB$/.test(l));
  check(cut >= 0 && tail.slice(cut + 1).some((l) => l.includes('$')), 'the screen says where the run cut the output, and the prompt is back', `(${JSON.stringify(tail)})`);
  const kept = await pageMemory();
  check(kept.kept.screens.every((n) => n <= 1_000), 'the screen keeps at most 1,000 lines', `(${kept.kept.screens.join(', ')})`);
}
// Past 16 MiB over its life the laptop is still heard (decision 0041): the simulator keeps its
// newest bytes and the page reads them by offset, where wasmnet used to refuse a device's writes
// past 16 MiB a stream. Lines that each print under the guard's 1 MiB, until the screen has read
// more than 16 MiB, then one more.
{
  const LIFE = 16 * 2 ** 20;
  let rounds = 0;
  while ((await term()).screens[CABIN].offset <= LIFE + 2 ** 20 && rounds < 40) {
    // About 659 KB each, in under three seconds of the boxes' clock.
    await type('seq 1 110000', CABIN, 60_000);
    rounds += 1;
  }
  const read = (await term()).screens[CABIN].offset;
  const after = await type('echo heard-again', CABIN);
  check(read > LIFE && after.includes('heard-again'), 'past 16 MiB of output over its life, the laptop is still heard: the next line is read', `(${(read / 2 ** 20).toFixed(1)} MiB read in ${rounds} lines)`);
}

// ---- 5. memory: at rest, the terminal open and idle; after the guard ----
{
  await type('echo rest', CABIN);
  const samples = [];
  for (let k = 0; k <= Math.max(1, Math.round(REST_S / 5)); k++) {
    if (k) await sleep(5_000);
    const m = await pageMemory();
    const x = await view();
    const lap = x.memory?.each.find((d) => d.name === 't1');
    samples.push({ heapMb: m.heapMb, nodes: m.nodes, sim: +(x.memory.simulator / 2 ** 20).toFixed(1), laptopMb: lap ? +(lap.memory / 2 ** 20).toFixed(1) : null, now: Math.round(x.now) });
  }
  console.log(`-- at rest, the terminal open and idle (${REST_S} s): ${samples.map((s) => `heap ${s.heapMb} MiB, ${s.nodes} nodes, simulator ${s.sim} MiB, laptop ${s.laptopMb} MiB at ${s.now} ms`).join('\n   ')}`);
  const first = samples[0];
  const last = samples.at(-1);
  check(last.heapMb - first.heapMb < 4 && last.nodes - first.nodes < 200, 'the page’s own memory stays flat with the terminal open and idle', `(heap ${first.heapMb} → ${last.heapMb} MiB, nodes ${first.nodes} → ${last.nodes})`);
  check(samples.every((s) => s.laptopMb !== null && s.laptopMb <= 192), 'the laptop stays within its 192 MiB', `(${samples.map((s) => s.laptopMb).join(', ')} MiB)`);
  check(samples.at(-1).laptopMb === samples[0].laptopMb, 'an idle laptop does not grow', `(${first.laptopMb} → ${last.laptopMb} MiB)`);
  // The simulator after the busy loop and the printer: the laptops' output is not journalled
  // line by line (a printer's 1 MiB journalled took it to about 570 MiB), and it stays flat at rest.
  check(first.sim < 96 && last.sim - first.sim < 8, 'the simulator stays small after the printer, and flat at rest', `(${first.sim} → ${last.sim} MiB)`);
}

// ---- 6. the replay ----
// The live run is ended after its step: what it ended with (its journal's digest, its actions and
// the laptops' console output, which is not journalled) is what a replay must give again.
check(errors.length === 0, 'no page errors before the replay', errors.slice(0, 5).join(' | '));
const d = await Promise.race([page.evaluate(() => window.bramble.finish()), sleep(60_000).then(() => null)]);
if (!d) {
  check(false, 'the run ends when asked, with its digest', '(no answer in 60 s: the run has stopped advancing)');
  await browser.close();
  server.close();
  console.log(`${failed} check(s) failed`);
  process.exit(1);
}
const applied = d.applied;
check(applied.filter((a) => a.action.kind === 'term').length >= 10, 'every line typed is an action of the run', `(${applied.filter((a) => a.action.kind === 'term').length} lines, ${applied.filter((a) => a.action.kind === 'interrupt').length} interrupts, ended at step ${d.step})`);
const r0 = performance.now();
const re = await Promise.race([page.evaluate(([s, a, n]) => window.bramble.replay(s, a, n, 600_000), [seed, applied, d.step]), sleep(400_000).then(() => ({ error: 'no answer in 400 s' }))]);
check(re.digest === d.digest && re.entries === d.entries, 'a replay typing the same lines gives the same journal', `(${re.entries} entries, ${re.digest?.slice(0, 16)}…, replayed in ${Math.round(performance.now() - r0)} ms${re.error ? `; ${re.error}` : ''})`);
// The laptops' output, all of it (its digest, read step by step) and the newest the simulator kept.
const same = re.laptops?.length === 2 && re.laptops.every((o, s) => o?.digest === d.laptops[s]?.digest && o?.total === d.laptops[s]?.total && o?.kept === d.laptops[s]?.kept);
check(same && d.laptops.every((o) => o && o.digest.length === 64), 'and the same output on the laptops’ consoles, byte for byte: everything they printed (its digest) and the newest the simulator kept', `(${d.laptops.map((o) => `${o?.total ?? 0} bytes, ${o?.kept.length ?? 0} kept`).join(' and ')}; ${answers.length} answers checked live)`);

check(errors.length === 0, 'no page errors', errors.slice(0, 5).join(' | '));
console.log(`chromium RSS at the end: ${chromiumRss()} MB; ${wall()} ms wall`);
await browser.close();
server.close();
console.log(failed === 0 ? 'all checks passed' : `${failed} check(s) failed`);
process.exit(failed === 0 ? 0 : 1);
