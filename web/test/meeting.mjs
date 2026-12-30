// A tab that meets through its own node (decision 0067, section 13.4), in headless Chromium,
// against a standalone relay built from the signaller's pinned revision and run here on loopback:
// the page built with the switch (`BRAMBLE_MEETING=device`) and a loopback relay. Two pages in
// browser contexts that share nothing, as two people's or two machines' would be.
//
//   1. Tab a copies its key, and so expands: its box 0's node starts its HTTP edge device `x0`,
//      its meeting device `m0` and its home router `h0` through its fabric; the root goes on
//      `m0`'s disk; `m0`'s requests reach the relay through `n0`'s out side, `x0` and the page's
//      `fetch` and `WebSocket` (the node's `http-out` and `ws-out` lines), and it keeps the door.
//   2. Tab b imports the key: its meeting device calls at the door, the two link over the
//      browsers' own peer connections (the page serves `peers`), and b's meeting gives its node the
//      keeper's contact.
//   3. Measures, not checks: the time from each tab's key to its door and to linked, the proof of
//      work as the meeting says it, the bytes of the two images fetched when the tab expanded.
//
//   node test/meeting.mjs   CHROMIUM=<path>  SIGGY_RELAY  SPEED
//
// It contacts no STUN server and nothing beyond loopback.

import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

import { serve } from '../scripts/serve.mjs';
import { site } from '../scripts/site.mjs';
import { keep } from './children.mjs';

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const html = fs.existsSync(path.join(site, 'index.html')) ? fs.readFileSync(path.join(site, 'index.html'), 'utf8') : '';
const relayUrl = /<meta name="bramble-relay" content="([^"]+)">/.exec(html)?.[1] ?? null;
if (!relayUrl || !/^http:\/\/127\.0\.0\.1:\d+$/.test(relayUrl) || !html.includes('<meta name="bramble-meeting" content="device">')) {
  console.error('dist/ is not built with a loopback relay and the switch: BRAMBLE_MEETING=device BRAMBLE_RELAY=http://127.0.0.1:<port> pnpm run build');
  process.exit(2);
}
const RELAY_BIN = process.env.SIGGY_RELAY ?? path.join(web, 'vendor', 'siggy-target', 'release', 'siggy-relay');
if (!fs.existsSync(RELAY_BIN)) {
  console.error(`no relay at ${RELAY_BIN}: \`node scripts/signaller.mjs --relay\` builds it`);
  process.exit(2);
}
const SPEED = process.env.SPEED ? Number(process.env.SPEED) : null;

const relayLog = [];
// `--public`: the relay asks proof of work of every Connect, Listen, Send and Ring, as the published
// relay does (its Info: 16 bits a Connect or Listen, 10 a Send or Ring; this one 18 and 10).
const relay = keep(spawn(RELAY_BIN, ['--trust-proxy', 'loopback', '--ws-listen', relayUrl.replace('http://', ''), '--no-wt', '--doorbell', '--public'], { stdio: ['ignore', 'pipe', 'pipe'] }));
for (const s of [relay.stdout, relay.stderr]) s.on('data', (d) => relayLog.push(...String(d).split('\n').filter(Boolean)));
{
  const end = performance.now() + 20_000;
  for (;;) {
    try {
      await fetch(`${relayUrl}/v1/info`);
      break;
    } catch {}
    if (performance.now() > end) throw new Error(`the relay did not answer: ${relayLog.slice(-5).join(' | ')}`);
    await new Promise((r) => setTimeout(r, 100));
  }
}
const server = await serve(site, { port: 0 });
const origin = `http://localhost:${server.address().port}`;
const executablePath = process.env.CHROMIUM ?? (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : undefined);
const browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });

let failed = 0;
const pages = {};
/** What a tab's console said as warnings and errors: shown at its first failed check, not checked. */
const consoled = {};
/** At a tab's first failed check: what its node and its own devices said, and the page's errors (the run's lines kept by `window.bramble`). */
const told = new Set();
async function tell(name) {
  try {
    await tellLines(name);
  } catch (e) {
    console.log(`  --- tab ${name}: its page cannot be read: ${e}`);
  }
}
async function tellLines(name) {
  const page = pages[name];
  if (!page || told.has(name)) return;
  told.add(name);
  const ls = await page.evaluate(() => (window.bramble?.lines?.() ?? []).filter((l) => /^(n0|m0|x0|h0)$/.test(l.device ?? '') && !/^(gossip|frame|beat|reply|http)$/.test(l.kind ?? '')));
  console.log(`  --- tab ${name}: ${ls.length} lines of n0, m0, x0 and h0 (the last 80)`);
  for (const l of ls.slice(-80)) console.log(`  ${l.device} ${l.kind} ${l.rec ?? ''} ${JSON.stringify(l.f ?? {})}`);
  console.log(`  --- tab ${name}: page errors ${JSON.stringify(errors[name] ?? [])}`);
  const images = await page.evaluate(() => performance.getEntriesByType('resource').map((e) => e.name.replace(/^.*\//, '')).filter((n) => /meeting|http-edge|meet\.js|peers\.js/.test(n)));
  console.log(`  --- tab ${name}: the page fetched ${JSON.stringify(images)}`);
  console.log(`  --- tab ${name}: console warnings and errors ${JSON.stringify((consoled[name] ?? []).slice(-30))}`);
}
const check = async (ok, what, detail = '') => {
  console.log(`[${ok ? 'pass' : 'FAIL'}] ${what}${detail ? ` ${detail}` : ''}`);
  if (!ok) {
    failed += 1;
    const name = /^tab (\w+)/.exec(what)?.[1];
    if (name) await tell(name);
  }
};
const t0 = performance.now();
const wall = () => Math.round(performance.now() - t0);
async function until(pred, ms) {
  const end = performance.now() + ms;
  for (;;) {
    const v = await pred();
    if (v) return v;
    if (performance.now() > end) return null;
    await new Promise((r) => setTimeout(r, 200));
  }
}
const errors = {};
/** A tab in a browser context of its own; `clockAhead` (ms) moves the page's clock, which its run signs by. */
async function tab(name, clockAhead = 0) {
  const ctx = await browser.newContext();
  if (clockAhead) {
    await ctx.addInitScript((ms) => {
      const real = Date.now;
      Date.now = () => real() + ms;
    }, clockAhead);
  }
  await ctx.grantPermissions(['clipboard-read', 'clipboard-write'], { origin });
  const page = await ctx.newPage();
  errors[name] = [];
  pages[name] = page;
  page.on('pageerror', (e) => errors[name].push(String(e)));
  consoled[name] = [];
  page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning' || m.type() === 'info') consoled[name].push(`${m.type()}: ${m.text()}`); });
  await page.goto(`${origin}/bramble/${SPEED ? `?speed=${SPEED}` : ''}#playground`);
  await page.waitForFunction(() => document.body.dataset.state === 'running', null, { timeout: 120_000 });
  return page;
}
/** The lines of the tab's run, of one device, as `window.bramble.lines()` keeps them. */
const lines = (page, device) => page.evaluate((d) => window.bramble.lines().filter((l) => l.device === d), device);
const said = async (page, re) => (await lines(page, 'm0')).find((l) => l.kind === 'meeting-say' && re.test(l.f.words ?? ''));
async function openDialog(page) {
  if (!(await page.evaluate(() => document.getElementById('mesh-dialog')?.open))) await page.click('#expand');
  await page.waitForFunction(() => document.getElementById('mesh-dialog')?.open === true, null, { timeout: 10_000 });
}

/** The end, from wherever the check stops: what each page said wrong, and the relay and the browser stopped. */
async function finish() {
  for (const [name, es] of Object.entries(errors)) await check(es.length === 0, `no page errors in ${name}`, es.slice(0, 5).join(' | '));
  console.log(`${wall()} ms wall`);
  await browser.close();
  server.close();
  relay.kill('SIGTERM');
  console.log(failed ? `${failed} checks failed` : 'all checks passed');
  process.exit(failed ? 1 : 0);
}

// ---- 0. a tab whose clock is off, either way: it says so where the visitor looks ----
for (const [name, ahead, way] of [
  ['ahead', 10 * 60_000, 'ahead of'],
  ['behind', -10 * 60_000, 'behind'],
]) {
  const t = await tab(name, ahead);
  await openDialog(t);
  const copied = performance.now();
  await t.click('#key-copy');
  const words = await until(
    () =>
      t.evaluate((w) => {
        const line = [...document.querySelectorAll('#mesh-dialog p')].map((p) => p.textContent).find((x) => x?.includes(`clock is 10 minutes ${w} the relay's`));
        const dot = document.getElementById('expand')?.dataset.dot;
        return line && dot === 'lost' ? { line, dot } : null;
      }, way),
    120_000,
  );
  await check(!!words, `tab ${name}: its clock 10 minutes ${way} the relay’s, the dialog says so in the meeting’s words and the control’s dot says trouble`, JSON.stringify(words));
  if (name === 'ahead') {
    // Refused for good (its clock): each meeting's doorbell backs off, and the place lets at most
    // six listens a minute reach the relay, every meeting of it together (the standalone relay's
    // limit for a room and role); one more is held back and tried later.
    await new Promise((r) => setTimeout(r, Math.max(0, 60_000 - (performance.now() - copied))));
    const said = (await lines(t, 'm0')).filter((l) => l.kind === 'meeting-say').map((l) => l.f.words ?? '');
    const ended = said.filter((w) => /the doorbell's listen \(socket \d+\) ended/.test(w)).length;
    const held = said.filter((w) => /a doorbell's listen held back/.test(w)).length;
    await check(ended - held > 0 && ended - held <= 6, `tab ${name}: refused for good, at most six of its doorbell’s listens a minute reach the relay`, `(${ended - held} reached it and were refused, ${held} held back, in its first minute)`);
  }
  await t.context().close();
}

// ---- 1. tab a expands, and keeps the door ----
const a = await tab('a');
await openDialog(a);
const aKey0 = performance.now();
const aPage0 = await a.evaluate(() => performance.now());
await a.click('#key-copy');
await a.waitForFunction(() => /^Copied: /.test(document.getElementById('key-said')?.textContent ?? ''), null, { timeout: 10_000 });
const key = await a.evaluate(() => navigator.clipboard.readText());
await a.keyboard.press('Escape');
const rooted = await until(() => said(a, /signaller root: meeting/), 90_000);
await check(!!rooted, 'tab a: its meeting device reads the signaller root the page put on its disk');
if (!rooted) await finish();
const out = await until(async () => (await lines(a, 'n0')).find((l) => l.kind === 'http-out' && /^2\d\d$/.test(l.f.status ?? '')), 60_000);
await check(!!out, 'tab a: a request of the meeting device reaches the relay through its node’s out side, its edge device and the page’s fetch', out ? JSON.stringify(out.f) : '');
const ws = await until(async () => (await lines(a, 'n0')).find((l) => l.kind === 'ws-out' && l.f.status === '101'), 60_000);
await check(!!ws, 'tab a: a WebSocket of the meeting device opens through the page’s WebSocket', ws ? JSON.stringify(ws.f) : '');
const keeping = await until(() => said(a, /^door keeping/), 60_000);
await check(!!keeping, 'tab a keeps the door', keeping ? keeping.f.words : '');
const aDoor = keeping ? Math.round(performance.now() - aKey0) : null;
// What the page fetched from the key's copy on: the two images' modules and the glue.
const fetched = await a.evaluate(
  (from) =>
    performance
      .getEntriesByType('resource')
      .filter((e) => e.startTime >= from && /\.(wasm|js)$/.test(new URL(e.name).pathname))
      .map((e) => ({ name: new URL(e.name).pathname.replace(/^.*\/(?=[^/]+\/[^/]+$)/, ''), wire: e.encodedBodySize, bytes: e.decodedBodySize })),
  aPage0,
);
const sum = (k) => fetched.reduce((n, e) => n + e[k], 0);
console.log(`  fetched on expanding: ${fetched.length} files, ${sum('bytes')} bytes (${sum('wire')} on the wire): ${JSON.stringify(fetched)}`);
if (!keeping) await finish();

// ---- 1b. the keeper waits, alone, past the node's 120 s idle bound for a WebSocket ----
// Not a check yet (decision 0067, section 11.14, open): on this path the out side closes some of
// the keeper's sockets idle (1001), its doorbell's listens and its session's connects among them,
// and the meeting opens new ones; tab b, which comes after, still links (part 2). What was closed,
// by kind, as the meeting names each socket's end:
{
  await new Promise((r) => setTimeout(r, 135_000));
  const idle = (await lines(a, 'm0')).filter((l) => l.kind === 'meeting-say' && / \(socket \d+\) ended: /.test(l.f.words ?? ''));
  const closed1001 = (await lines(a, 'n0')).filter((l) => l.kind === 'ws-out' && l.f.closed === '1001').length;
  console.log(`[note] tab a alone at the door for 135 s: ${closed1001} WebSockets closed idle by the out side; the meeting's words: ${JSON.stringify(idle.map((l) => l.f.words))}`);
}

// ---- 2. tab b imports the key, and links ----
const b = await tab('b');
await openDialog(b);
const bKey0 = performance.now();
await b.fill('#key-import', key);
await b.click('#key-import-go');
const called = await until(() => said(b, /^door in .*Called/), 120_000);
await check(!!called, 'tab b calls at the door and links', called ? called.f.words : '');
const bLinked = called ? Math.round(performance.now() - bKey0) : null;
const kept = await until(() => said(a, /links=.*Kept/), 30_000);
await check(!!kept, 'tab a keeps a link to tab b', kept ? kept.f.words : '');
const contact = await until(async () => (await lines(b, 'm0')).find((l) => l.kind === 'meeting-request' || l.kind === 'meeting-contact'), 30_000);
await check(!!contact, 'tab b’s meeting device speaks with its node', contact ? `${contact.kind} ${JSON.stringify(contact.f)}` : '');
if (!called) await finish();
// Every Listen, Connect, Send and Ring carried the admission the relay asks (decision 0067,
// section 11.15): no socket of either tab refused for it (402), no listen ended for it.
{
  const refused = [];
  for (const p of [a, b]) {
    for (const l of await lines(p, 'm0')) {
      if ((l.kind === 'meeting-socket' && l.f.refused === 'status 402') || (l.kind === 'meeting-say' && /ended: Admission/.test(l.f.words ?? ''))) refused.push(l.f);
    }
  }
  await check(refused.length === 0, 'tab a: with a relay that asks proof of work, no socket of either tab is refused for its admission', JSON.stringify(refused.slice(0, 6)));
}
// The dialog closed as a person would (the import leaves it open, as on the page's own door).
await b.evaluate(() => document.getElementById('mesh-dialog')?.close());

// ---- 3. one mesh across the link (what test:signaller asserts of two linked pages) ----
const view = (p) => p.evaluate(() => window.bramble?.view?.() ?? null);
const madeBoxes = (v) => v.boxes.filter((x) => x.power !== 'absent' && x.node);
const meshed = await until(async () => {
  const each = (await Promise.all([a, b].map(view))).map(madeBoxes);
  if (each.some((x) => x.length === 0)) return null;
  const all = each.flat();
  const nodes = all.map((x) => x.node);
  if (!all.every((x) => nodes.every((n) => x.members.includes(n)))) return null;
  if (!all.every((x) => all.every((o) => o === x || x.health[o.node] === 'up'))) return null;
  return { nodes, sizes: each.map((x) => x.length) };
}, 240_000);
await check(!!meshed, 'tab a: every box of each tab lists every box of the other, and sees it up', meshed ? `(${meshed.nodes.length} members, ${meshed.sizes.join(' and ')} boxes)` : '');
const bMeshed = meshed ? Math.round(performance.now() - bKey0) : null;
const oneMap = await until(async () => {
  const ds = (await Promise.all([a, b].map(view))).flatMap((v) => v.boxes.filter((x) => x.power === 'on' && x.member).map((x) => x.mapDigest));
  return ds.length >= 2 && ds.every((d) => d && d === ds[0]) ? ds[0] : null;
}, 120_000);
await check(!!oneMap, 'tab a: every box of both tabs reports one shared map', oneMap ? `(${oneMap.slice(0, 16)}…)` : '');
const note = async (p, text) => {
  await p.fill('#note-text', text);
  await p.click('#add', { timeout: 180_000 });
};
await note(a, 'Written in tab a');
await note(b, 'Written in tab b');
const boards = await until(async () => {
  const texts = (v) => v.boards.flatMap((x) => (x ? x.notes.map((n) => n.text) : []));
  const all = (await Promise.all([a, b].map(view))).map(texts);
  return all.every((t) => t.includes('Written in tab a') && t.includes('Written in tab b')) ? all : null;
}, 240_000);
await check(!!boards, 'tab a: a note written in each tab is read in the other', boards ? `(${boards.map((t) => t.length).join(' and ')} notes listed)` : '');
console.log(`  measured: ${JSON.stringify({ aKeyToDoorMs: aDoor, bKeyToLinkedMs: bLinked, bKeyToOneMeshMs: bMeshed })}`);
if (!boards) await finish();

// ---- 4. the replication mark and the close rules (decisions 0062 and 0064), on this path ----
const door = (p) => p.evaluate(() => window.bramble?.door?.() ?? null);
const markOf = (p) => p.evaluate(() => {
  const m = document.getElementById('replication');
  return m && m.style.display !== 'none' ? m.textContent : null;
});
const replicated = (p) => until(async () => ((await door(p))?.replication?.state === 'replicated' && (await markOf(p)) === 'replicated' ? true : null), 120_000);
await check(!!(await replicated(a)), 'tab a: its mark says replicated once tab b holds a copy of everything it holds (the held lines through the meeting devices)', JSON.stringify((await door(a))?.replication));
await check(!!(await replicated(b)), 'tab b: its mark says replicated too', JSON.stringify((await door(b))?.replication));
/** Closes a tab as a person would (its page unloads) and answers the browser's question: `dismiss` stays. */
async function leave(p, how) {
  const asks = [];
  const on = (d) => {
    asks.push(d.type());
    void (how === 'dismiss' ? d.dismiss() : d.accept());
  };
  p.on('dialog', on);
  await p.evaluate(() => setTimeout(() => location.assign('about:blank'), 0)).catch(() => {});
  await new Promise((r) => setTimeout(r, 3_000));
  p.off('dialog', on);
  let alive = false;
  try {
    alive = (await p.evaluate(() => document.body?.dataset.state ?? null)) === 'running';
  } catch {}
  return { asks, alive };
}
// The person has used tab a (clicks), as a browser needs before it asks anything on close.
const aGone = await leave(a, 'accept');
await check(aGone.asks.length === 0 && !aGone.alive, 'tab a: replicated, it closes without being asked', JSON.stringify(aGone));
// What a person sees: the mark drawn (each second), not only the facts behind it.
const bStarved = await until(async () => {
  const r = (await door(b))?.replication;
  return r?.state === 'starved' && /^replication starved/.test((await markOf(b)) ?? '') ? r : null;
}, 60_000);
await check(!!bStarved && bStarved.why === 'alone', 'tab b: alone with what it holds, its mark says starved, and why: no other tab is open', JSON.stringify(bStarved ?? (await door(b))?.replication));
const stay = await leave(b, 'dismiss');
await check(stay.asks.includes('beforeunload') && stay.alive, 'tab b: starved, closing it asks the browser to confirm, and dismissed, it stays', JSON.stringify(stay));

await finish();
