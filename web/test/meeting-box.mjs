// A `brambled` box and a tab of one owner key are one mesh (decision 0067, section 11.12), in
// headless Chromium on loopback: the page built with the switch (`BRAMBLE_MEETING=device`) and a
// loopback relay, and `brambled` processes started here beside it, as the page's checks start
// their relay. One relay for both: the page reaches it as built (plain `http:` on loopback); a box
// reaches the machine's loopback at its inside address (`198.51.100.1`) and over TLS, so the check
// puts a TLS front before the same relay, with the made-up authority of
// `components/bramble-http-client/tests/tls`, which the box is given by `--roots`.
//
//   1. A key made by `brambled key new`; box A started with `--meet`, entered by `ctl enter`, keeps
//      the door. Box O, of another key, at the same relay, keeps its own.
//   2. Tab a imports the key: it calls and links to box A (Chromium's peer connection against the
//      box's `bramble-peers`; the box offers its loopback as `127.0.0.1` and learns the tab's
//      address from its checks). One mesh of four boxes (the tab's three and box A), each seeing
//      the others up, one shared map; a note written in the tab read from the box's store, a value
//      put on the box read in the tab.
//   3. The tab's mark says replicated (box A says what it holds, by its node, a stopgap), and the
//      tab closes without a question; box A, alone, keeps the note and the value.
//   4. Tab b, opened afterwards, imports the same key and gets the note back from the box: the mesh
//      outlives the tab that started it, by a box.
//   5. Box A stopped: tab b says starved, and why, and asks before it closes.
//   Box O never links to a tab or to box A.
//   6. The other order, a visitor's (section 11.13): tab c makes its key and downloads it, and keeps
//      the door; box C, granted what a visitor types for a browser on the same machine
//      (`--way-out any,loopback`), entered with the downloaded file, calls: the box offers, the
//      tab answers. One mesh, a note and a value across, the tab's mark replicated.
//      And (decision 0092) the tab's noticeboard in this browser through box C's port of the
//      loopback (`--localhost`), as a phone that joined the page opens it: the tab's note on it, a
//      note back into the tab, another site's post refused, a followed link let; the tab closed,
//      box C alone serves both notes.
//   7. Box D, granted a LAN that is not this machine's, cannot hear the browser: its links never
//      open, it says so in words (`peers-unlinked`), and its meeting device survives the links it
//      gives up.
//   8. With `BRAMBLED_V2` and `BRAMBLE_COMPONENTS_V2` (a `brambled` and its components built from a
//      release of membership version 2; skipped, and said so, without them): tab e, at a phone's
//      width, makes its key and keeps the door; box V of that release, entered with the tab's
//      downloaded key by its own `ctl enter`, calls and links. They are not one mesh (decision
//      0081, "Two versions"): the tab's box hears the box speak version 2 (`gossip-older`), never
//      counts it a member, and the dialog says so in one line. A screenshot of the dialog.
//
//   9. Names (decision 0093): tab f, at a phone's width, keeps the door; box F is started with
//      `--name`, box G is given its name on its console, and, with `BRAMBLED_OLDER` and
//      `BRAMBLE_COMPONENTS_OLDER` (a release from before the names; skipped, and said so, without
//      them), box H of that release, which has none. One mesh: the tab's dialog lists the boxes by
//      name and short id, each box lists the tab's boxes by the names the tab gives them and the
//      other box by its own; box H stays a member that every box holds up. Screenshots.
//
//   node test/meeting-box.mjs   CHROMIUM=<path>  SIGGY_RELAY  BRAMBLED  BRAMBLE_COMPONENTS
//                               [BRAMBLED_V2  BRAMBLE_COMPONENTS_V2]
//                               [BRAMBLED_OLDER  BRAMBLE_COMPONENTS_OLDER]  SHOTS (default: shots/)
//
// `BRAMBLED` defaults to the tree's `target/debug/brambled` (`cargo build -p brambled`), and
// `BRAMBLE_COMPONENTS` to `target/components` (`cargo run -p xtask -- build`). It contacts no STUN
// server and nothing beyond loopback: the relay is there, and so is every peer.

import { execFileSync, spawn } from 'node:child_process';
import { createPrivateKey } from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import tls from 'node:tls';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

import { serve } from '../scripts/serve.mjs';
import { site } from '../scripts/site.mjs';
import { keep } from './children.mjs';

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const tree = path.resolve(web, '..');
const html = fs.existsSync(path.join(site, 'index.html')) ? fs.readFileSync(path.join(site, 'index.html'), 'utf8') : '';
const relayUrl = /<meta name="bramble-relay" content="([^"]+)">/.exec(html)?.[1] ?? null;
if (!relayUrl || !/^http:\/\/127\.0\.0\.1:\d+$/.test(relayUrl) || !html.includes('<meta name="bramble-meeting" content="device">')) {
  console.error('dist/ is not built with a loopback relay and the switch: BRAMBLE_MEETING=device BRAMBLE_RELAY=http://127.0.0.1:<port> pnpm run build');
  process.exit(2);
}
const RELAY_BIN = process.env.SIGGY_RELAY ?? path.join(web, 'vendor', 'siggy-target', 'release', 'siggy-relay');
const BRAMBLED = process.env.BRAMBLED ?? path.join(tree, 'target', 'debug', 'brambled');
const COMPONENTS = process.env.BRAMBLE_COMPONENTS ?? path.join(tree, 'target', 'components');
const TLS = path.join(tree, 'components', 'bramble-http-client', 'tests', 'tls');
for (const [file, how] of [
  [RELAY_BIN, '`node scripts/signaller.mjs --relay` builds it'],
  [BRAMBLED, '`cargo build -p brambled` builds it'],
  [path.join(COMPONENTS, 'node-bramble-meeting-box.wasm'), '`cargo run -p xtask -- build` builds the components'],
]) {
  if (!fs.existsSync(file)) {
    console.error(`no ${file}: ${how}`);
    process.exit(2);
  }
}

const t0 = performance.now();
const wall = () => Math.round(performance.now() - t0);
let failed = 0;

// ---- the relay, and its TLS front for the boxes ----
const relayLog = [];
const relay = keep(spawn(RELAY_BIN, ['--trust-proxy', 'loopback', '--ws-listen', relayUrl.replace('http://', ''), '--no-wt', '--doorbell'], { stdio: ['ignore', 'pipe', 'pipe'] }));
for (const s of [relay.stdout, relay.stderr]) s.on('data', (d) => relayLog.push(...String(d).split('\n').filter(Boolean)));
async function until(pred, ms) {
  const end = performance.now() + ms;
  for (;;) {
    const v = await pred();
    if (v) return v;
    if (performance.now() > end) return null;
    await new Promise((r) => setTimeout(r, 200));
  }
}
const relayUp = await until(async () => {
  try {
    return (await fetch(`${relayUrl}/v1/info`)).ok;
  } catch {
    return false;
  }
}, 20_000);
if (!relayUp) throw new Error(`the relay did not answer: ${relayLog.slice(-5).join(' | ')}`);
const relayPort = Number(new URL(relayUrl).port);
// The made-up server key is kept as DER (the HTTP client's tests read it so); node:tls takes PEM.
const tlsKey = createPrivateKey({ key: fs.readFileSync(path.join(TLS, 'server.key.der')), format: 'der', type: 'pkcs8' }).export({ format: 'pem', type: 'pkcs8' });
const front = tls.createServer({ key: tlsKey, cert: fs.readFileSync(path.join(TLS, 'server.pem')) }, (s) => {
  const up = net.connect(relayPort, '127.0.0.1');
  s.pipe(up).pipe(s);
  s.on('error', () => up.destroy());
  up.on('error', () => s.destroy());
});
await new Promise((r) => front.listen(0, '127.0.0.1', r));
const boxRelay = `https://198.51.100.1:${front.address().port}`;

// ---- the boxes ----
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'meeting-box-'));
const keyFile = path.join(tmp, 'owner.key');
const otherKey = path.join(tmp, 'other.key');
execFileSync(BRAMBLED, ['key', 'new', keyFile]);
execFileSync(BRAMBLED, ['key', 'new', otherKey]);
const keyText = fs.readFileSync(keyFile, 'utf8').trim();

/**
 * A `brambled` process that meets at the relay through its TLS front, granted `wayOut`: its lines
 * kept, its console on stdin. `release`: another `brambled` and its components (step 8's). `more`:
 * further arguments.
 */
function startBox(n, name, wayOut = 'loopback', release = { program: BRAMBLED, components: COMPONENTS }, more = []) {
  const dir = path.join(tmp, name);
  const args = ['--components', release.components, '--dir', dir, '--box', String(n), '--listen', '127.0.0.1:0', '--hello', 'off', '--discovery', 'off', '--meet', boxRelay, '--way-out', wayOut, '--roots', path.join(TLS, 'ca.pem'), ...more];
  const p = keep(spawn(release.program, args, { stdio: ['pipe', 'pipe', 'pipe'] }));
  const box = { name, dir, p, lines: [], at: [], exited: null };
  let rest = '';
  p.stdout.on('data', (d) => {
    rest += d;
    for (let i = rest.indexOf('\n'); i >= 0; i = rest.indexOf('\n')) {
      box.lines.push(rest.slice(0, i));
      box.at.push(wall());
      rest = rest.slice(i + 1);
    }
  });
  p.stderr.on('data', (d) => {
    for (const l of String(d).split('\n').filter(Boolean)) {
      box.lines.push(`stderr ${l}`);
      box.at.push(wall());
    }
  });
  p.on('exit', (code, signal) => (box.exited = { code, signal }));
  return box;
}
/** The first line of `box` from line `from` on that `re` matches, within `ms`. */
const boxSays = (box, re, ms, from = 0) => until(() => box.lines.slice(from).find((l) => re.test(l)) ?? null, ms);
/** Types `line` on the box's console and answers the first reply line after it that `re` matches. */
async function typeOn(box, line, re, ms = 10_000) {
  const from = box.lines.length;
  box.p.stdin.write(`${line}\n`);
  return boxSays(box, re, ms, from);
}
const field = (line, k) => new RegExp(`(?:^| )${k}=(\\S+)`).exec(line ?? '')?.[1] ?? null;
const enter = (box, key, program = BRAMBLED) => execFileSync(program, ['ctl', box.dir, 'enter', key], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });

// ---- the page and the browser ----
const server = await serve(site, { port: 0 });
const origin = `http://localhost:${server.address().port}`;
const executablePath = process.env.CHROMIUM ?? (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : undefined);
const browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
const boxes = [];
const pages = {};
const errors = {};
const consoled = {};

/** At the first failed check: what each box and tab said (the box's own devices and its health; the tab's node and meeting device). */
let told = false;
async function tell() {
  if (told) return;
  told = true;
  for (const b of boxes) {
    console.log(`  --- box ${b.name} (${b.exited ? `exited ${JSON.stringify(b.exited)}` : 'running'}): the last 60 of its lines but frames`);
    for (const l of b.lines.filter((l) => !/^(gossip|frame|beat) /.test(l)).slice(-60)) console.log(`  ${l}`);
  }
  for (const [name, page] of Object.entries(pages)) {
    try {
      const ls = await page.evaluate(() => (window.bramble?.lines?.() ?? []).filter((l) => /^(n0|m0|x0|h0)$/.test(l.device ?? '') && !/^(gossip|frame|beat|http)$/.test(l.kind ?? '')));
      console.log(`  --- tab ${name}: the last 60 lines of n0, m0, x0 and h0`);
      for (const l of ls.slice(-60)) console.log(`  ${l.device} ${l.kind} ${l.rec ?? ''} ${JSON.stringify(l.f ?? {})}`);
    } catch (e) {
      console.log(`  --- tab ${name}: not readable (${e})`);
    }
    console.log(`  --- tab ${name}: page errors ${JSON.stringify(errors[name] ?? [])}; console ${JSON.stringify((consoled[name] ?? []).slice(-20))}`);
  }
  console.log(`  --- relay: ${relayLog.slice(-10).join(' | ')}`);
}
const check = async (ok, what, detail = '') => {
  console.log(`[${ok ? 'pass' : 'FAIL'}] ${what}${detail ? ` ${detail}` : ''}`);
  if (!ok) {
    failed += 1;
    await tell();
  }
};
async function finish() {
  for (const [name, es] of Object.entries(errors)) await check(es.length === 0, `no page errors in tab ${name}`, es.slice(0, 5).join(' | '));
  console.log(`${wall()} ms wall`);
  await browser.close();
  server.close();
  front.close();
  for (const b of boxes) if (!b.exited) b.p.kill('SIGTERM');
  relay.kill('SIGTERM');
  console.log(failed ? `${failed} checks failed` : 'all checks passed');
  process.exit(failed ? 1 : 0);
}

async function tab(name, options = {}) {
  const ctx = await browser.newContext(options);
  const page = await ctx.newPage();
  errors[name] = [];
  consoled[name] = [];
  pages[name] = page;
  page.on('pageerror', (e) => errors[name].push(String(e)));
  page.on('console', (m) => {
    if (m.type() === 'error' || m.type() === 'warning') consoled[name].push(`${m.type()}: ${m.text()}`);
  });
  await page.goto(`${origin}/bramble/#playground`);
  await page.waitForFunction(() => document.body.dataset.state === 'running', null, { timeout: 120_000 });
  return page;
}
/** Imports the key as a person would: the dialog, the field, the button; the dialog closed after. */
async function importKey(page) {
  if (!(await page.evaluate(() => document.getElementById('mesh-dialog')?.open))) await page.click('#expand');
  await page.waitForFunction(() => document.getElementById('mesh-dialog')?.open === true, null, { timeout: 10_000 });
  await page.fill('#key-import', keyText);
  await page.click('#key-import-go');
}
const lines = (page, device) => page.evaluate((d) => window.bramble.lines().filter((l) => l.device === d), device);
const said = async (page, re) => (await lines(page, 'm0')).find((l) => l.kind === 'meeting-say' && re.test(l.f.words ?? ''));
const view = (page) => page.evaluate(() => window.bramble?.view?.() ?? null);
const tabBoxes = async (page) => ((await view(page))?.boxes ?? []).filter((x) => x.power === 'on' && x.member && x.node);
const door = (page) => page.evaluate(() => window.bramble?.door?.() ?? null);
const markOf = (page) =>
  page.evaluate(() => {
    const m = document.getElementById('replication');
    return m && m.style.display !== 'none' ? m.textContent : null;
  });
/** Closes a tab as a person would (its page unloads) and answers the browser's question: `dismiss` stays. */
async function leave(page, how) {
  const asks = [];
  const on = (d) => {
    asks.push(d.type());
    void (how === 'dismiss' ? d.dismiss() : d.accept());
  };
  page.on('dialog', on);
  await page.evaluate(() => setTimeout(() => location.assign('about:blank'), 0)).catch(() => {});
  await new Promise((r) => setTimeout(r, 3_000));
  page.off('dialog', on);
  let alive = false;
  try {
    alive = (await page.evaluate(() => document.body?.dataset.state ?? null)) === 'running';
  } catch {}
  return { asks, alive };
}
/** The box's value of `key` as tab `page`'s box 0 reads it, typed at its console. */
async function tabGet(page, key) {
  const from = (await lines(page, 'n0')).length;
  await page.evaluate((line) => window.bramble.act({ kind: 'type', box: 0, line }), `get ${key}`);
  const r = await until(async () => (await lines(page, 'n0')).slice(from).find((l) => l.kind === 'reply' && l.f.command === 'get'), 10_000);
  return r?.f ?? null;
}

/** Tab `page`'s three boxes and `box` one mesh of four, each listing the others and seeing them up, the box too: the members, or null. */
async function oneMesh(page, name, box, boxId) {
  const meshed = await until(async () => {
    const bs = await tabBoxes(page);
    if (bs.length !== 3 || !boxId) return null;
    const nodes = [...bs.map((x) => x.node), boxId];
    if (!bs.every((x) => nodes.every((n) => x.members.includes(n)) && nodes.every((n) => n === x.node || x.health[n] === 'up'))) return null;
    const boxUp = bs.every((x) => box.lines.some((l) => l.startsWith('health ') && field(l, 'node') === x.node && field(l, 'state') === 'up'));
    return boxUp ? nodes : null;
  }, 120_000);
  await check(!!meshed, `tab ${name}: one mesh of four (its three boxes and box ${box.name.toUpperCase()}), each listing the others and seeing them up, the box too`, meshed ? `(${meshed.length} members)` : '');
  const oneMap = await until(async () => {
    const digests = (await tabBoxes(page)).map((x) => x.mapDigest);
    const boxDigest = field(await typeOn(box, 'map', /^reply command=map /), 'digest');
    return boxDigest && digests.length === 3 && digests.every((d) => d === boxDigest) ? boxDigest : null;
  }, 120_000);
  await check(!!oneMap, `tab ${name} and box ${box.name.toUpperCase()}: one shared map`, oneMap ? `(${oneMap.slice(0, 16)}…)` : '');
  return meshed;
}
/** A note written in tab `page`, read from `box`'s store; a value put on `box`, read in the tab. */
async function acrossBothWays(page, name, box, text, key, value) {
  const B = box.name.toUpperCase();
  await page.fill('#note-text', text);
  await page.click('#add', { timeout: 120_000 });
  const appName = await page.evaluate(() => window.bramble.world.app.name);
  const noteKey = await until(async () => {
    const sent = ((await view(page))?.sent ?? []).find((s) => s.text === text);
    return sent ? `${appName}/notes/${sent.id}` : null;
  }, 60_000);
  const storedHash = await until(async () => {
    for (const d of ['n0', 'n1', 'n2']) {
      const l = (await lines(page, d)).find((x) => x.kind === 'stored' && x.f.key === noteKey);
      if (l) return l.f.hash;
    }
    return null;
  }, 120_000);
  const onBox = await until(async () => {
    const r = await typeOn(box, `object-get ${noteKey}`, /^reply command=object-get /);
    return r && field(r, 'hash') === storedHash && box.lines.some((l) => / hash=/.test(l) && field(l, 'hash') === storedHash && /^(replicated|stored) /.test(l)) ? r : null;
  }, 120_000);
  await check(!!noteKey && !!storedHash && !!onBox, `box ${B}: the note written in tab ${name} is in its store, its copy taken`, onBox ?? `${noteKey} ${storedHash}`);
  await check(!!(await typeOn(box, `put ${key} ${value}`, /^reply command=put /)), `box ${B}: a value put on its console`);
  const read = await until(async () => {
    const f = await tabGet(page, key);
    return f && JSON.stringify(f).includes(value) ? f : null;
  }, 60_000);
  await check(!!read, `tab ${name}: the value put on box ${B} is read on its box 0`, read ? JSON.stringify(read) : '');
  return { noteKey, storedHash };
}

/**
 * The mesh's noticeboard in this machine's own browser (decision 0092), as a phone that joined the
 * published page opens it: `box`, started with `--localhost`, leads a port of the loopback to its
 * router, and the board is at the name the page gives it on a LAN, `noticeboard`, its replicas on
 * the tab's boxes or the box. Then the tab is closed, and the box alone serves the notes.
 */
async function inThisMachinesBrowser(page, box) {
  const B = box.name.toUpperCase();
  const url = field(await boxSays(box, /^host app name=board .* ready=[1-9]/, 60_000), 'url');
  await check(/^http:\/\/noticeboard\.localhost:\d+\/$/.test(url ?? ''), `box ${B}: it says where a browser here opens the tab's noticeboard`, url ?? '');
  if (!url) return;
  const port = Number(new URL(url).port);
  // A browser asks ::1 first: another program there would be shown in the app's place, so the box has
  // the port at both addresses, but on a machine without ::1.
  const six = net.createServer();
  const taken = await new Promise((r) => six.once('error', (e) => r(e.code)).listen(port, '::1', () => six.close(() => r(null))));
  const none = ['EADDRNOTAVAIL', 'EAFNOSUPPORT'].includes(taken);
  await check(none || taken === 'EADDRINUSE', `box ${B}: another program cannot have the same port of ::1`, none ? 'this machine has no ::1' : String(taken));
  const ctx = await browser.newContext();
  const board = await ctx.newPage();
  errors.board = [];
  board.on('pageerror', (e) => errors.board.push(String(e)));
  const holds = (p, text, ms = 60_000) => until(() => p.evaluate((t) => (document.getElementById('notes')?.textContent ?? '').includes(t), text).catch(() => false), ms);
  const at = (await (await board.goto(url)).serverAddr())?.ipAddress;
  await check(none || at?.includes('::1'), `the browser asked the box at ${at}`);
  await check(!!(await holds(board, 'Written in tab c')), `the noticeboard at ${new URL(url).host}, through box ${B}: it shows the note written in the tab`);
  await board.fill('#text', 'Written through the port');
  await board.click('#add button');
  await check(!!(await holds(board, 'Written through the port')), 'a note written in it is on the board');
  const inTab = await until(async () => JSON.stringify((await view(page)) ?? {}).includes('Written through the port'), 60_000);
  await check(!!inTab, 'and the tab shows it');

  // Another web site's page, open in the same browser: a post it cannot read the answer of is
  // refused by the box's access core; a link followed opens the board.
  const site2 = http.createServer((_, r) => r.writeHead(200, { 'content-type': 'text/html' }).end(`<a id="go" href="${url}">the board</a>`));
  await new Promise((r) => site2.listen(0, '127.0.0.1', r));
  const other = await ctx.newPage();
  await other.goto(`http://127.0.0.1:${site2.address().port}/`);
  const from = box.lines.length;
  await other.evaluate((u) => fetch(`${u}notes`, { method: 'POST', mode: 'no-cors', body: 'x' }).catch(() => {}), url);
  const no = await boxSays(box, /^access no point=ingress .*missing=page/, 10_000, from);
  await check(!!no, `another site's page posts to it: refused by box ${B}'s access core`, no ?? '');
  await Promise.all([other.waitForURL(url), other.click('#go')]);
  await check(!!(await holds(other, 'Written in tab c')), 'a link to it on that page opens the board');
  await other.close();
  site2.close();

  // Both notes safe, as the page's mark says; the tab closed; the box runs the board itself.
  await until(async () => ((await door(page))?.replication?.state === 'replicated' ? true : null), 60_000);
  const gone = box.lines.length;
  await leave(page, 'accept');
  const own = await boxSays(box, /^replica-ready app=board /, 1);
  const ready = own ?? (await boxSays(box, /^replica-ready app=board /, 120_000, gone));
  await check(!!ready, `the tab closed: box ${B} runs the noticeboard itself`, ready ?? '');
  const served = await until(async () => {
    await board.reload().catch(() => {});
    return (await holds(board, 'Written in tab c', 3_000)) && (await holds(board, 'Written through the port', 1_000));
  }, 120_000);
  await check(!!served, `the noticeboard, box ${B} alone: both notes the page called safe`);
  await ctx.close();
}

// ---- 1. box A keeps the door; box O, of another key, keeps its own ----
const a = startBox(1, 'a');
const o = startBox(2, 'o');
boxes.push(a, o);
for (const b of [a, o]) await check(!!(await boxSays(b, /^host ready/, 120_000)), `box ${b.name} starts with --meet`);
const aId = field(await boxSays(a, /^booted /, 60_000), 'node');
const oId = field(await boxSays(o, /^booted /, 60_000), 'node');
enter(a, keyFile);
enter(o, otherKey);
const aKeeps = await boxSays(a, /^host m0 meeting-say words=door keeping/, 60_000);
await check(!!aKeeps, 'box A, entered by `ctl enter`, reaches the relay through its TLS front and keeps the door', aKeeps ?? '');
const oKeeps = await boxSays(o, /^host m1 meeting-say words=door keeping/, 60_000);
await check(!!oKeeps, 'box O, of another key, keeps its own door at the same relay', oKeeps ?? '');
if (!aKeeps) await finish();

// ---- 2. tab a imports the key, links to box A, and they are one mesh ----
const ta = await tab('a');
const aKey0 = performance.now();
await importKey(ta);
const called = await until(() => said(ta, /^door in .*Called/), 90_000);
await check(!!called, 'tab a: it calls at the door and links to box A', called ? called.f.words : '');
const linkedMs = called ? Math.round(performance.now() - aKey0) : null;
const aLinked = await boxSays(a, /^host m0 meeting-say words=door keeping .*links=(?!none)/, 30_000);
await check(!!aLinked, 'box A: it keeps a link to the tab', aLinked ?? '');
const opened = a.lines.find((l) => /^host m0 peers-open /.test(l));
const offered = a.lines.find((l) => /^host m0 peers-gathered /.test(l));
await check(!!offered && / mapped=198\.51\.100\.1:\d+ /.test(offered) && /_127\.0\.0\.1_\d+_typ_srflx/.test(offered), 'box A: its uplink names the loopback’s inside address, and it offers the tab 127.0.0.1', offered ?? '');
if (!called) await finish();
await ta.evaluate(() => document.getElementById('mesh-dialog')?.close());
const meshMs = (await oneMesh(ta, 'a', a, aId)) ? Math.round(performance.now() - aKey0) : null;
const { noteKey, storedHash } = await acrossBothWays(ta, 'a', a, 'Written in tab a', 'greeting', 'from-the-box');
console.log(`  measured: ${JSON.stringify({ tabKeyToLinkedMs: linkedMs, tabKeyToOneMeshMs: meshMs })}`);

// ---- 3. the mark, the close, and the box alone ----
const replicated = await until(async () => ((await door(ta))?.replication?.state === 'replicated' && (await markOf(ta)) === 'replicated' ? true : null), 120_000);
await check(!!replicated, 'tab a: its mark says replicated, box A having said what it holds', JSON.stringify((await door(ta))?.replication));
const aGone = await leave(ta, 'accept');
await check(aGone.asks.length === 0 && !aGone.alive, 'tab a: replicated, it closes without being asked', JSON.stringify(aGone));
delete pages.a;
const kept = await typeOn(a, `object-get ${noteKey}`, /^reply command=object-get /);
const keptValue = await typeOn(a, 'get greeting', /^reply command=get /);
await check(field(kept, 'hash') === storedHash && /value=from-the-box/.test(keptValue ?? ''), 'box A, the tab gone: it keeps the note and the value', `${kept} | ${keptValue}`);

// ---- 4. a second tab of the key gets the note back from the box ----
const tb = await tab('b');
const bKey0 = performance.now();
await importKey(tb);
const bCalled = await until(() => said(tb, /^door in .*Called/), 90_000);
await check(!!bCalled, 'tab b, opened afterwards: it imports the key and links to box A', bCalled ? bCalled.f.words : '');
await tb.evaluate(() => document.getElementById('mesh-dialog')?.close());
const board = await until(async () => {
  const v = await view(tb);
  const texts = (v?.boards ?? []).flatMap((x) => (x ? x.notes.map((n) => n.text) : []));
  return texts.includes('Written in tab a') ? texts : null;
}, 180_000);
await check(!!board, 'tab b: it gets the note written in tab a back from box A, the tab that wrote it gone', board ? `(${board.length} notes listed)` : '');
const bValue = await until(async () => {
  const f = await tabGet(tb, 'greeting');
  return f && JSON.stringify(f).includes('from-the-box') ? f : null;
}, 60_000);
await check(!!bValue, 'tab b: the value put on box A is read too');
const bReplicated = await until(async () => ((await door(tb))?.replication?.state === 'replicated' ? true : null), 120_000);
await check(!!bReplicated, 'tab b: its mark says replicated, box A its other place', JSON.stringify((await door(tb))?.replication));
console.log(`  measured: ${JSON.stringify({ secondTabKeyToNoteMs: board ? Math.round(performance.now() - bKey0) : null })}`);

// ---- 5. box A stopped: tab b alone ----
a.p.kill('SIGTERM');
const stopped = await until(() => a.exited, 30_000);
await check(!!stopped, 'box A stops', JSON.stringify(stopped));
const bStarved = await until(async () => {
  const r = (await door(tb))?.replication;
  return r?.state === 'starved' && /^replication starved/.test((await markOf(tb)) ?? '') ? r : null;
}, 90_000);
await check(!!bStarved && bStarved.why === 'alone', 'tab b, box A stopped: its mark says starved, and why: no other place is open', JSON.stringify(bStarved ?? (await door(tb))?.replication));
const stay = await leave(tb, 'dismiss');
await check(stay.asks.includes('beforeunload') && stay.alive, 'tab b: starved, closing it asks the browser to confirm, and dismissed, it stays', JSON.stringify(stay));

// ---- box O, of another key, never linked ----
const oLinked = o.lines.find((l) => /^host m1 meeting-say words=door .*links=(?!none)/.test(l) || /^host m1 peers-open /.test(l));
const oSeen = [...(await tabBoxes(tb))].some((x) => x.members.includes(oId));
await check(!oLinked && !oSeen && !a.lines.some((l) => l.startsWith('health ') && field(l, 'node') === oId), 'box O, of another key: it never linked to a tab or to box A', oLinked ?? '');
console.log(`  box A's first link: ${opened ?? 'none'}`);

// ---- 6. the other order: the tab keeps the door, the box calls ----
// As a visitor is likely to: the page first, a key made there and downloaded ("Expand mesh"), so
// the tab keeps the door; then the box, with the grant a visitor types for a browser on the same
// machine (`--way-out any,loopback`), entered with that file. The box calls, so it offers (str0m's
// description, its mid named at random) and the tab answers.
const tc = await tab('c');
if (!(await tc.evaluate(() => document.getElementById('mesh-dialog')?.open))) await tc.click('#expand');
await tc.waitForFunction(() => document.getElementById('mesh-dialog')?.open === true, null, { timeout: 10_000 });
const [download] = await Promise.all([tc.waitForEvent('download', { timeout: 20_000 }), tc.click('#key-download')]);
const downloaded = path.join(tmp, 'downloaded.key');
await download.saveAs(downloaded);
await tc.keyboard.press('Escape');
const cDoor = await until(() => said(tc, /^door keeping/), 90_000);
await check(!!cDoor, 'tab c: its key made and downloaded, it keeps the door', cDoor ? cDoor.f.words : '');
const c = startBox(3, 'c', 'any,loopback', undefined, ['--localhost', '0']);
boxes.push(c);
await check(!!(await boxSays(c, /^host ready/, 120_000)), 'box C starts with --meet and --way-out any,loopback');
const cId = field(await boxSays(c, /^booted /, 60_000), 'node');
// A browser saves the file readable by others; `ctl enter` refuses it and says what to type (on
// Linux and macOS), which a visitor does.
let refusal = '';
try {
  enter(c, downloaded);
} catch (e) {
  refusal = String(e.stderr ?? e);
}
await check(
  process.platform === 'win32' || (refusal.includes(downloaded) && refusal.includes(`chmod 600 ${downloaded}`)),
  'box C: `ctl enter` refuses the downloaded key file while others may read it, naming the file and `chmod 600`',
  refusal.trim(),
);
fs.chmodSync(downloaded, 0o600);
const cKey0 = performance.now();
const cFrom = c.lines.length;
enter(c, downloaded);
const cCalled = await boxSays(c, /^host m2 meeting-say words=door in .*Called/, 90_000);
await check(!!cCalled, 'box C, entered with the file the tab downloaded: it calls at the tab’s door and links (the box offers, the tab answers)', cCalled ?? '');
const cLinkedMs = cCalled ? Math.round(performance.now() - cKey0) : null;
const cKept = await until(() => said(tc, /^door keeping .*links=(?!none)/), 30_000);
await check(!!cKept, 'tab c: it keeps a link to box C', cKept ? cKept.f.words : '');
console.log(`  box C's candidates: ${JSON.stringify(c.lines.filter((l) => /^host m2 peers-(gathered|ungathered|unlinked|open) /.test(l)))}`);
// Where the time from the key to the link went, as the box's meeting device said it (ms after `ctl enter`).
const cEntered = Math.round(cKey0 - t0);
console.log(
  `  box C, from its key to its link: ${JSON.stringify(
    c.lines
      .map((l, i) => [c.at[i] - cEntered, l])
      .slice(cFrom)
      .filter(([, l]) => /^host m2 (meeting-|peers-)/.test(l) && !/ meeting-held /.test(l))
      .slice(0, 30)
      .map(([ms, l]) => `${ms} ${l.slice(8, 120)}`),
  )}`,
);
if (cCalled) {
  const cMeshMs = (await oneMesh(tc, 'c', c, cId)) ? Math.round(performance.now() - cKey0) : null;
  await acrossBothWays(tc, 'c', c, 'Written in tab c', 'reply', 'from-box-c');
  const cReplicated = await until(async () => ((await door(tc))?.replication?.state === 'replicated' && (await markOf(tc)) === 'replicated' ? true : null), 120_000);
  await check(!!cReplicated, 'tab c: its mark says replicated, box C having said what it holds', JSON.stringify((await door(tc))?.replication));
  console.log(`  measured: ${JSON.stringify({ boxKeyToLinkedMs: cLinkedMs, boxKeyToOneMeshMs: cMeshMs })}`);
  await inThisMachinesBrowser(tc, c);
}

// ---- 7. a box whose grant cannot hear the browser says why, and runs on ----
// Box D is granted a LAN that is not this machine's: its router names the machine's own address,
// which a browser here sends from, and which the grant refuses to hear. Its links never open; it
// says so in words (`peers-unlinked`, once per link, whether a link ends by itself or its meeting
// gives it up first), and its meeting device survives every link it drops.
const td = await tab('d');
await td.click('#expand');
await td.waitForFunction(() => document.getElementById('mesh-dialog')?.open === true, null, { timeout: 10_000 });
const [dDownload] = await Promise.all([td.waitForEvent('download', { timeout: 20_000 }), td.click('#key-download')]);
const dKey = path.join(tmp, 'downloaded-d.key');
await dDownload.saveAs(dKey);
fs.chmodSync(dKey, 0o600);
await td.keyboard.press('Escape');
await until(() => said(td, /^door keeping/), 90_000);
const d = startBox(4, 'd', 'any,loopback,192.168.77.0/24');
boxes.push(d);
await boxSays(d, /^host ready/, 120_000);
enter(d, dKey);
const dUnlinked = await boxSays(d, /^host m3 peers-unlinked offered=\S+ heard=\S+: /, 120_000);
await check(!!dUnlinked, 'box D, granted a LAN that is not this machine’s: its link to the tab never opens, and it says so in words', dUnlinked ?? '');
await new Promise((r) => setTimeout(r, 5_000));
const dCrashed = d.lines.find((l) => / device-crashed |^host failed /.test(l));
await check(!dCrashed && !d.exited && !(await said(td, /^door keeping .*links=(?!none)/)), 'box D: its meeting device survives the links it gave up, the box runs on, the tab never linked', dCrashed ?? JSON.stringify(d.exited));

// ---- 8. a box of membership version 2 meets a tab of its key, and the dialog says why they are not one mesh ----
const V2 = process.env.BRAMBLED_V2 && process.env.BRAMBLE_COMPONENTS_V2 ? { program: process.env.BRAMBLED_V2, components: process.env.BRAMBLE_COMPONENTS_V2 } : null;
if (!V2) {
  console.log('[skip] 8. a box of membership version 2: BRAMBLED_V2 and BRAMBLE_COMPONENTS_V2 are not set');
} else {
  const SHOTS = process.env.SHOTS ?? path.join(web, 'shots');
  fs.mkdirSync(SHOTS, { recursive: true });
  const te = await tab('e', { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  await te.click('#expand');
  await te.waitForFunction(() => document.getElementById('mesh-dialog')?.open === true, null, { timeout: 10_000 });
  const [eDownload] = await Promise.all([te.waitForEvent('download', { timeout: 20_000 }), te.click('#key-download')]);
  const eKey = path.join(tmp, 'downloaded-e.key');
  await eDownload.saveAs(eKey);
  fs.chmodSync(eKey, 0o600);
  await te.keyboard.press('Escape');
  const eDoor = await until(() => said(te, /^door keeping/), 90_000);
  await check(!!eDoor, 'tab e: its key made and downloaded, it keeps the door', eDoor ? eDoor.f.words : '');
  const v = startBox(5, 'v', 'any,loopback', V2);
  boxes.push(v);
  await check(!!(await boxSays(v, /^host ready/, 120_000)), 'box V, of a release of membership version 2, starts with --meet');
  const vId = field(await boxSays(v, /^booted /, 60_000), 'node');
  enter(v, eKey, V2.program);
  const vCalled = await boxSays(v, /^host m4 meeting-say words=door in .*Called/, 90_000);
  await check(!!vCalled, 'box V, entered by its own `ctl enter` with the tab’s key: it calls at the tab’s door and links', vCalled ?? '');
  const older = await until(async () => ((await view(te))?.older ?? []).includes(vId) ? (await view(te)).older : null, 90_000);
  await check(!!older, 'tab e: its boxes hear box V speak membership version 2 (`gossip-older`)', JSON.stringify(older));
  const members = ((await tabBoxes(te)).flatMap((x) => x.members));
  await check(!members.includes(vId), 'tab e: no box of the tab counts box V a member', `(${new Set(members).size} members)`);
  await te.click('#expand');
  await te.waitForFunction(() => document.getElementById('mesh-dialog')?.open === true, null, { timeout: 10_000 });
  const line = await until(async () => {
    const t = await te.evaluate(() => document.getElementById('mesh-linked')?.textContent ?? '');
    return /runs an older release \(membership version 2\): it cannot join this mesh until it is updated\./.test(t) ? t : null;
  }, 15_000);
  await check(!!line, 'tab e: the dialog says, in one line, that a box or tab of this key runs an older release and cannot join until it is updated', line ?? '');
  await (await te.$('#mesh-dialog')).screenshot({ path: path.join(SHOTS, 'phone-5-older.png') });
  console.log(`  screenshot: ${path.join(SHOTS, 'phone-5-older.png')}`);
}

// ---- 9. every box is called what it calls itself ----
{
  const OLDER = process.env.BRAMBLED_OLDER && process.env.BRAMBLE_COMPONENTS_OLDER ? { program: process.env.BRAMBLED_OLDER, components: process.env.BRAMBLE_COMPONENTS_OLDER } : null;
  if (!OLDER) console.log('[skip] 9. a box from before the names beside them: BRAMBLED_OLDER and BRAMBLE_COMPONENTS_OLDER are not set');
  const SHOTS = process.env.SHOTS ?? path.join(web, 'shots');
  fs.mkdirSync(SHOTS, { recursive: true });
  const tf = await tab('f', { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  const openDialog = async () => {
    await tf.click('#expand');
    await tf.waitForFunction(() => document.getElementById('mesh-dialog')?.open === true, null, { timeout: 10_000 });
  };
  await openDialog();
  const [fDownload] = await Promise.all([tf.waitForEvent('download', { timeout: 20_000 }), tf.click('#key-download')]);
  const fKey = path.join(tmp, 'downloaded-f.key');
  await fDownload.saveAs(fKey);
  fs.chmodSync(fKey, 0o600);
  await tf.keyboard.press('Escape');
  await until(() => said(tf, /^door keeping/), 90_000);
  // A name with the lists' own marks in it, and one in another script, right to left.
  const NAMES = { f: 'the attic, 1/2', g: 'Zoë’s טלפון' };
  const named = [startBox(6, 'f', 'any,loopback', undefined, ['--name', NAMES.f]), startBox(7, 'g', 'any,loopback')];
  if (OLDER) named.push(startBox(8, 'h', 'any,loopback', OLDER));
  boxes.push(...named);
  const ids = [];
  for (const b of named) {
    await boxSays(b, /^host ready/, 120_000);
    ids.push(field(await boxSays(b, /^booted /, 60_000), 'node'));
    enter(b, fKey, b.name === 'h' ? OLDER.program : BRAMBLED);
  }
  await typeOn(named[1], `name ${encodeURIComponent(NAMES.g)}`, /^reply command=name /);
  const wanted = named.map((b, i) => [NAMES[b.name] ?? 'no name', ids[i].slice(0, 8)]);
  const rows = () => tf.evaluate(() => [...document.querySelectorAll('#mesh-boxes li')].map((li) => [li.querySelector('bdi')?.textContent ?? '', li.querySelector('code')?.textContent ?? '']));
  await openDialog();
  const sorted = (x) => JSON.stringify([...x].sort());
  const listed = await until(async () => (sorted(await rows()) === sorted(wanted) ? true : null), 180_000);
  await check(!!listed, `tab f: its dialog lists the ${named.length} boxes by the names they give themselves, each with the start of its id`, JSON.stringify(await rows()));
  await (await tf.$('#mesh-boxes')).scrollIntoViewIfNeeded();
  const wide = await tf.evaluate(() => document.getElementById('mesh-dialog').scrollWidth <= document.getElementById('mesh-dialog').clientWidth);
  await check(wide, 'tab f: the dialog is no wider than the phone');
  await (await tf.$('#mesh-dialog')).screenshot({ path: path.join(SHOTS, 'phone-6-names.png') });
  console.log(`  screenshot: ${path.join(SHOTS, 'phone-6-names.png')}`);

  // Each box's own list: the tab's three by what the tab calls them, and every other box.
  const called = async (b) => {
    const items = (field(await typeOn(b, 'overview', /^reply command=overview /), 'boxes') ?? '').split(',').map((x) => x.split('/'));
    return Object.fromEntries(items.map((p) => [p[0], [p[1], decodeURIComponent(p.find((x) => x.startsWith('name='))?.slice(5) ?? '')]]));
  };
  const tabs = (await tabBoxes(tf)).map((x) => [x.node, x.name]);
  for (const b of named) {
    const older = b.name === 'h';
    const all = await until(async () => {
      const c = await called(b);
      const tabOk = tabs.every(([node, name]) => c[node]?.[0] === 'up' && (older || new RegExp(`^Chrome on .+ · ${name}$`).test(c[node][1])));
      const boxOk = named.every((o, i) => c[ids[i]]?.[0] === 'up' && c[ids[i]][1] === (older ? '' : (NAMES[o.name] ?? '')));
      return tabOk && boxOk && Object.keys(c).length === tabs.length + named.length ? c : null;
    }, 120_000);
    await check(!!all, older ? 'box H, from before the names: a member, it holds every box up and shows no names' : `box ${b.name.toUpperCase()}: it lists the tab’s boxes and the other boxes by their names, all up`, JSON.stringify(Object.values(all ?? (await called(b)))));
  }
}

await finish();
