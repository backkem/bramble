// A phone joins by a code (decision 0090), in headless Chromium on loopback: the page built with
// the switch (`BRAMBLE_MEETING=device`) and a loopback relay, and `brambled` boxes with no key
// standing for phones, started here beside it as `test:meeting-box` starts its boxes. The tab is
// the keeper: "Add a device" in its "Expand this mesh" dialog makes the code; a box takes it by
// `brambled ctl <dir> join`, from standard input.
//
//   1. Tab a imports a key made by `brambled key new` and expands. Box P, started with `--meet` and
//      no key, joins by the tab's code under the name `check 7K2M 0QXR` (another code's words): the
//      tab asks "Add this device?" with the short code alone, the box shows the same code, and nothing
//      of the name is in the dialog before the Add. Added: the tab says the name, the box enters and
//      writes the root, and they are one mesh of four.
//   2. Refused, each in words: the used code again (box U), a code whose dialog was closed (box L),
//      a second caller of a code another box called first (box S2: nobody keeps the room), a No at
//      the question (box S1), then a new code at once, which box S1 joins with, a damaged code (before anything is sent), and box P again, which is in
//      a mesh already (before anything is sent).
//      Then what is really wrong, said as that: a tab whose clock is 10 minutes slow (in place of its
//      QR code) and a box whose clock is 10 minutes fast (its process alone: a library loaded before
//      it, compiled here with `cc`), each told its clock is off and by how much; a box with no way to
//      the relay told that; and a box the tab answered and no link reaches, told at once when the tab
//      goes Back.
//   3. No byte of the owner secret or the signaller root in the relay's traffic (both ways, the
//      tab's and the boxes'), in a line of a box or the tab, or in a file of a box but the root's own;
//      no code in a line or, at the end, in a file.
//   Screenshots of the dialog, light and dark, at a phone's width and a desktop's: before, the code, the
//   question, added.
//
//   node test/join.mjs   CHROMIUM=<path>  SIGGY_RELAY  BRAMBLED  BRAMBLE_COMPONENTS  SHOTS (default: shots/)
//
// It contacts no STUN server and nothing beyond loopback.

import { execFileSync, spawn } from 'node:child_process';
import { createPrivateKey } from 'node:crypto';
import fs from 'node:fs';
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
const SHOTS = process.env.SHOTS ?? path.join(web, 'shots');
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

async function until(pred, ms) {
  const end = performance.now() + ms;
  for (;;) {
    const v = await pred();
    if (v) return v;
    if (performance.now() > end) return null;
    await new Promise((r) => setTimeout(r, 200));
  }
}

// ---- the relay behind a recording front: the tab's plain one at the page's address, and a TLS
// one for the boxes; every byte each way is kept for the scan of step 3 ----
const traffic = [];
const tap = (a, b) => {
  a.on('data', (d) => traffic.push(Buffer.from(d)));
  b.on('data', (d) => traffic.push(Buffer.from(d)));
  a.pipe(b).pipe(a);
  a.on('error', () => b.destroy());
  b.on('error', () => a.destroy());
};
const free = await new Promise((r) => {
  const s = net.createServer();
  s.listen(0, '127.0.0.1', () => {
    const p = s.address().port;
    s.close(() => r(p));
  });
});
const relayLog = [];
const relay = keep(spawn(RELAY_BIN, ['--trust-proxy', 'loopback', '--ws-listen', `127.0.0.1:${free}`, '--no-wt', '--doorbell'], { stdio: ['ignore', 'pipe', 'pipe'] }));
for (const s of [relay.stdout, relay.stderr]) s.on('data', (d) => relayLog.push(...String(d).split('\n').filter(Boolean)));
const plain = net.createServer((s) => tap(s, net.connect(free, '127.0.0.1')));
await new Promise((r) => plain.listen(Number(new URL(relayUrl).port), '127.0.0.1', r));
const relayUp = await until(async () => {
  try {
    return (await fetch(`${relayUrl}/v1/info`)).ok;
  } catch {
    return false;
  }
}, 20_000);
if (!relayUp) throw new Error(`the relay did not answer: ${relayLog.slice(-5).join(' | ')}`);
const tlsKey = createPrivateKey({ key: fs.readFileSync(path.join(TLS, 'server.key.der')), format: 'der', type: 'pkcs8' }).export({ format: 'pem', type: 'pkcs8' });
const front = tls.createServer({ key: tlsKey, cert: fs.readFileSync(path.join(TLS, 'server.pem')) }, (s) => tap(s, net.connect(free, '127.0.0.1')));
await new Promise((r) => front.listen(0, '127.0.0.1', r));
const boxRelay = `https://198.51.100.1:${front.address().port}`;

// ---- the key and the boxes ----
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'join-'));
const keyFile = path.join(tmp, 'owner.key');
execFileSync(BRAMBLED, ['key', 'new', keyFile]);
const keyText = fs.readFileSync(keyFile, 'utf8').trim();
const boxes = [];

function startBox(n, name, { meet = boxRelay, wayOut = 'loopback', env = {} } = {}) {
  const dir = path.join(tmp, name);
  const args = ['--components', COMPONENTS, '--dir', dir, '--box', String(n), '--listen', '127.0.0.1:0', '--hello', 'off', '--discovery', 'off', '--meet', meet, '--way-out', wayOut, '--roots', path.join(TLS, 'ca.pem')];
  const p = keep(spawn(BRAMBLED, args, { stdio: ['pipe', 'pipe', 'pipe'], env: { ...process.env, ...env } }));
  const box = { name, dir, p, lines: [], exited: null };
  let rest = '';
  p.stdout.on('data', (d) => {
    rest += d;
    for (let i = rest.indexOf('\n'); i >= 0; i = rest.indexOf('\n')) {
      box.lines.push(rest.slice(0, i));
      rest = rest.slice(i + 1);
    }
  });
  p.stderr.on('data', (d) => box.lines.push(...String(d).split('\n').filter(Boolean).map((l) => `stderr ${l}`)));
  p.on('exit', (code, signal) => (box.exited = { code, signal }));
  boxes.push(box);
  return box;
}
const boxSays = (box, re, ms, from = 0) => until(() => box.lines.slice(from).find((l) => re.test(l)) ?? null, ms);
async function typeOn(box, line, re, ms = 10_000) {
  const from = box.lines.length;
  box.p.stdin.write(`${line}\n`);
  return boxSays(box, re, ms, from);
}
const field = (line, k) => new RegExp(`(?:^| )${k}=(\\S+)`).exec(line ?? '')?.[1] ?? null;

/** `brambled ctl <box> join - --name <name>`, the code on standard input: its lines, its error, its exit. */
function join(box, code, name = 'Pixel 10a') {
  const p = keep(spawn(BRAMBLED, ['ctl', box.dir, 'join', '-', '--name', name], { stdio: ['pipe', 'pipe', 'pipe'] }));
  const r = { out: [], err: '', exit: null };
  p.stdout.on('data', (d) => r.out.push(...String(d).split('\n').filter(Boolean)));
  p.stderr.on('data', (d) => (r.err += d));
  p.on('exit', (c) => (r.exit = c));
  p.stdin.end(`${code}\n`);
  return r;
}
const ended = (r, ms) => until(() => (r.exit !== null ? r : null), ms);

// ---- the page ----
const server = await serve(site, { port: 0 });
const origin = `http://localhost:${server.address().port}`;
const executablePath = process.env.CHROMIUM ?? (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : undefined);
const browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
const errors = [];
const consoled = [];

let told = false;
async function tell() {
  if (told) return;
  told = true;
  for (const b of boxes) {
    console.log(`  --- box ${b.name} (${b.exited ? `exited ${JSON.stringify(b.exited)}` : 'running'}): the last 40 of its lines but frames`);
    for (const l of b.lines.filter((l) => !/^(gossip|frame|beat) /.test(l)).slice(-40)) console.log(`  ${l}`);
  }
  try {
    const ls = await page.evaluate(() => (window.bramble?.lines?.() ?? []).filter((l) => /^(n0|m0)$/.test(l.device ?? '') && !/^(gossip|frame|beat|http)$/.test(l.kind ?? '')));
    console.log('  --- tab: the last 40 lines of n0 and m0');
    for (const l of ls.slice(-40)) console.log(`  ${l.device} ${l.kind} ${JSON.stringify(l.f ?? {})}`);
  } catch (e) {
    console.log(`  --- tab: not readable (${e})`);
  }
  console.log(`  --- tab: page errors ${JSON.stringify(errors)}; console ${JSON.stringify(consoled.slice(-20))}`);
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
  await check(errors.length === 0, 'no page errors in the tab', errors.slice(0, 5).join(' | '));
  console.log(`${wall()} ms wall`);
  await browser.close();
  server.close();
  front.close();
  plain.close();
  for (const b of boxes) if (!b.exited) b.p.kill('SIGTERM');
  relay.kill('SIGTERM');
  console.log(failed ? `${failed} checks failed` : 'all checks passed');
  process.exit(failed ? 1 : 0);
}

fs.mkdirSync(SHOTS, { recursive: true });
const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true });
// The code's text is never shown (decision 0090, "Drawn"): the check reads it as a person would, by Copy.
await ctx.grantPermissions(['clipboard-read', 'clipboard-write'], { origin });
const page = await ctx.newPage();
page.on('pageerror', (e) => errors.push(String(e)));
page.on('console', (m) => {
  if (m.type() === 'error' || m.type() === 'warning') consoled.push(`${m.type()}: ${m.text()}`);
});
await page.goto(`${origin}/bramble/#playground`);
await page.waitForFunction(() => document.body.dataset.state === 'running', null, { timeout: 120_000 });
/** How far the dialog would scroll: its phone part must not, at any of the sizes below. */
const scrolls = () =>
  page.evaluate(() => {
    const d = document.getElementById('mesh-dialog');
    return d ? d.scrollHeight - d.clientHeight : 0;
  });
/**
 * The dialog as it is, light and dark, at the phone's width, a desktop's and a small laptop's window
 * (`<name>-<scheme>.png`, `desktop-…`, `laptop-…`); with `still`, checked not to scroll at each.
 */
const shot = async (name, still = false) => {
  for (const [prefix, size] of [['', null], ['desktop-', { width: 1280, height: 900 }], ['laptop-', { width: 1024, height: 600 }]]) {
    if (size) await page.setViewportSize(size);
    for (const scheme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme: scheme });
      const file = path.join(SHOTS, `${prefix}${name.replace(/\.png$/, '')}-${scheme}.png`);
      await page.screenshot({ path: file });
      console.log(`  screenshot: ${file}`);
    }
    if (still) {
      const over = await scrolls();
      await check(over <= 0, `${name}: the dialog does not scroll at ${size ? `${size.width} by ${size.height}` : '390 by 844'}`, `(${over} px over)`);
    }
  }
  await page.setViewportSize({ width: 390, height: 844 });
  await page.emulateMedia({ colorScheme: 'light' });
};
const dialogOpen = () => page.evaluate(() => document.getElementById('mesh-dialog')?.open === true);
async function openDialog() {
  if (!(await dialogOpen())) await page.click('#expand');
  await page.waitForFunction(() => document.getElementById('mesh-dialog')?.open === true, null, { timeout: 10_000 });
}
const joinState = () => page.evaluate(() => window.bramble.login()?.join ?? null);
const text = (sel) => page.evaluate((s) => document.querySelector(s)?.textContent ?? '', sel);
const shown = (sel) =>
  page.evaluate((s) => {
    const e = document.querySelector(s);
    return !!e && e.getClientRects().length > 0;
  }, sel);
/** The code, as Copy puts it on the clipboard: its text is in no element of the page. */
async function copyCode() {
  await page.evaluate(() => navigator.clipboard.writeText(''));
  await page.click('#join-copy');
  return until(async () => {
    const t = await page.evaluate(() => navigator.clipboard.readText());
    return t.startsWith('BRAMBLE-JOIN:') ? t : null;
  }, 5_000);
}
/** "Add a device" (or "New code" where a room ended in the phone's part): its QR code shown, its code copied. */
async function makeCode() {
  await openDialog();
  if (await shown('#join-new')) await page.click('#join-new');
  else {
    if (await shown('#join-done')) await page.click('#join-done');
    await page.click('#join-make');
  }
  await page.waitForFunction(
    () => {
      const q = document.querySelector('#join-qr svg');
      return !!q && q.getClientRects().length > 0 && (document.getElementById('join-copy')?.getClientRects().length ?? 0) > 0;
    },
    null,
    { timeout: 120_000 },
  );
  return copyCode();
}
/** Whether a code's text is in the page's DOM: a run of its body. */
const inDom = (code) => page.evaluate((c) => document.documentElement.outerHTML.includes(c.slice(13, 45)), code);
const asked = () =>
  until(
    () =>
      page.evaluate(() => {
        const a = document.getElementById('join-ask');
        return a && !a.hidden ? document.getElementById('join-sas')?.textContent ?? null : null;
      }),
    90_000,
  );

// ---- 1. a phone joins ----
const p = startBox(1, 'p');
await openDialog();
await shot('phone-join-0-before.png');
await page.fill('#key-import', keyText);
await page.click('#key-import-go');
await check(!!(await boxSays(p, /^host ready/, 120_000)), 'box P starts with --meet and no key');
const pId = field(await boxSays(p, /^booted /, 60_000), 'node');
const code1 = await makeCode();
await check(!!code1 && code1.length <= 122, 'the tab makes a code: one line of a QR code\'s alphanumeric characters', code1 ? `(${code1.length} characters)` : '');
await check(!(await inDom(code1)), 'the code’s text is in no element of the page: drawn and copied, never shown');
const said1 = await text('#join-said');
const left1 = await text('#join-left');
await check(said1 === 'Scan it with the Bramble app, or copy it for brambled.' && /^[0-5]:\d\d left$/.test(left1), 'the phone’s part says “Scan it with the Bramble app” and the time left', `(“${said1}”, “${left1}”)`);
await check(!(await shown('#mesh-home')), 'once “Add a device” is pressed, the dialog shows the phone’s part alone');
// At the door with nobody linked, the header says so, not that it is still expanding.
const alone = await until(() => page.evaluate(() => (document.getElementById('expand')?.dataset.label === 'Mesh · 1 tab' ? true : null)), 30_000);
await check(!!alone, 'the header reads “Mesh · 1 tab” while the tab waits alone at the door', `(“${await page.evaluate(() => document.getElementById('expand')?.dataset.label ?? '')}”)`);
await shot('phone-join-1-code.png', true);
const nameCode = 'check 7K2M 0QXR';
const rp = join(p, code1, nameCode);
const sas = await asked();
await check(!!sas && /^[0-9A-Z]{4} [0-9A-Z]{4}$/.test(sas), 'the tab asks "Add this device?" with a short code', sas ?? '');
const boxSas = await until(() => rp.out.find((l) => l.startsWith('check that the other screen shows ')), 30_000);
await check(boxSas === `check that the other screen shows ${sas}`, 'box P shows the same code, in its words', boxSas ?? '');
const before = await page.evaluate(() => document.getElementById('mesh-dialog')?.innerText ?? '');
await check(!before.includes('7K2M') && !before.includes('0QXR'), 'nothing of the name the phone chose is in the dialog before the Add');
await check(!(await shown('#join-qr')), 'the question takes the QR code’s place');
await shot('phone-join-2-question.png', true);
await page.click('#join-add');
const added = await until(async () => ((await text('#join-said')).includes(`“${nameCode}” added`) ? true : null), 30_000);
await check(!!added, 'after the Add, the tab says the name as text: “check 7K2M 0QXR” added');
await check(await shown('#join-done'), 'added, the dialog offers Done');
await shot('phone-join-3-added.png', true);
await ended(rp, 60_000);
await check(rp.exit === 0 && rp.out.some((l) => /^reply command=enter mesh=/.test(l)), 'box P enters by the admission and writes the root', `(exit ${rp.exit}; ${rp.err.trim()})`);
const rootFile = path.join(p.dir, 'meeting', 'signaller-root');
await check(fs.existsSync(rootFile), 'box P holds the signaller root on its meeting disk');
const meshed = await until(async () => {
  const v = await page.evaluate(() => window.bramble?.view?.() ?? null);
  const bs = (v?.boxes ?? []).filter((x) => x.power === 'on' && x.member && x.node);
  return bs.length === 3 && bs.every((x) => x.members.includes(pId)) && p.lines.some((l) => l.startsWith('health ') && field(l, 'state') === 'up') ? bs.length + 1 : null;
}, 120_000);
await check(!!meshed, 'the tab\'s three boxes and box P are one mesh, box P listed by every box and seeing them up');

// ---- 2. refused, each in words ----
// The used code, and a code whose dialog was closed: nobody keeps either room.
const u = startBox(2, 'u');
const l = startBox(3, 'l');
const code2 = await makeCode();
await page.click('#mesh-close');
// A dialog's `close` event is a task of its own after the click: waited for, briefly.
const closedState = await until(async () => ((await joinState())?.phase === 'ended' ? true : null), 2_000);
await check(!!closedState, 'closing the dialog by its × ends the room');
// Back ends a room as well: a code made, Back, the room ended and the dialog at its sections.
await makeCode();
await page.click('#join-back');
const backState = await until(async () => ((await joinState())?.phase === 'ended' ? true : null), 2_000);
await check(!!backState && (await shown('#mesh-home')) && !(await shown('#join-view')), 'Back ends the room and shows the dialog’s sections again');
for (const b of [u, l]) await boxSays(b, /^host ready/, 120_000);
const ru = join(u, code1);
const rl = join(l, code2);
// A second caller: S1 calls, the tab asks; S2 calls the same code; the owner says No to S1.
const s1 = startBox(4, 's1');
const s2 = startBox(5, 's2');
for (const b of [s1, s2]) await boxSays(b, /^host ready/, 120_000);
const code3 = await makeCode();
const rs1 = join(s1, code3);
await asked();
const rs2 = join(s2, code3, 'Somebody');
await new Promise((r) => setTimeout(r, 3_000));
await page.click('#join-no');
await ended(rs1, 60_000);
await check(rs1.exit !== 0 && rs1.err.includes('the owner said no'), 'a No at the question reaches the phone in words', rs1.err.trim());
await check((await text('#join-said')).startsWith('Not added'), 'the tab says the phone was not added');
// The owner's own test: No, then a new code at once, and the phone told no joins with it.
const code4 = await makeCode();
const rs1b = join(s1, code4, 'Again');
await asked();
await page.click('#join-add');
await ended(rs1b, 60_000);
await check(rs1b.exit === 0 && rs1b.out.some((l) => /^reply command=enter mesh=/.test(l)), 'No, then a new code at once: the phone told no joins with it', `(exit ${rs1b.exit}; ${rs1b.err.trim()})`);
for (const [r, what] of [
  [ru, 'the used code'],
  [rl, 'a code whose dialog was closed'],
  [rs2, 'a second caller of a code another phone called'],
]) {
  await ended(r, 120_000);
  await check(r.exit !== 0 && r.err.includes('nobody keeps this room'), `${what}: refused in words`, r.err.trim());
}
for (const b of [u, l, s2]) {
  const keyless = !fs.existsSync(path.join(b.dir, 'meeting', 'signaller-root'));
  await check(keyless, `box ${b.name.toUpperCase()} holds no root`);
}
// A damaged code, and a box in a mesh already: refused before anything is sent.
const damaged = `${code3.slice(0, 20)}${code3[20] === 'A' ? 'B' : 'A'}${code3.slice(21)}`;
const rd = join(u, damaged);
await ended(rd, 20_000);
await check(rd.exit !== 0 && rd.err.includes('it is damaged'), 'a damaged code is refused before anything is sent', rd.err.trim());
const rm = join(p, code3);
await ended(rm, 30_000);
await check(rm.exit !== 0 && rm.err.includes('is in mesh') && rm.err.includes('a code is for a box in no mesh'), 'a box in a mesh already is refused before anything is sent', rm.err.trim());

// ---- 2b. a fresh tab adds a phone with one press ----
// A tab that never shared or imported a key: "Add a device" alone starts its boxes again as the
// mesh's first place, says so in one line, and shows the QR code once its device is at the door.
// Back before a phone joined: the mesh stays, nothing is said of a key.
{
  const ctx2 = await browser.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  const fresh = await ctx2.newPage();
  fresh.on('pageerror', (e) => errors.push(`fresh tab: ${String(e)}`));
  await fresh.goto(`${origin}/bramble/#playground`);
  await fresh.waitForFunction(() => document.body.dataset.state === 'running', null, { timeout: 120_000 });
  await fresh.click('#expand');
  await fresh.waitForFunction(() => document.getElementById('mesh-dialog')?.open === true, null, { timeout: 10_000 });
  const first = await fresh.evaluate(() => document.querySelector('#mesh-home section')?.id ?? '');
  await check(first === 'join', '“Add a device” is the dialog’s first section', `(the first: “${first}”)`);
  await fresh.click('#join-make');
  const starting = await until(() => fresh.evaluate(() => document.getElementById('join-said')?.textContent ?? '').then((t) => (t.startsWith('Starting this tab’s boxes again') ? t : null)), 10_000);
  await check(!!starting, 'a fresh tab’s “Add a device” says in one line that its boxes start again as the mesh’s first place', `(“${starting ?? ''}”)`);
  const drawn = await until(
    () => fresh.evaluate(() => (document.querySelector('#join-qr svg')?.getClientRects().length ? (document.querySelector('#join-qr svg')?.getAttribute('data-modules') ?? '') : null)),
    180_000,
  );
  await check(!!drawn && Number(drawn) >= 21 && Number(drawn) <= 41, 'and once its device is at the door, the QR code', `(${drawn ?? 'none'} modules a side)`);
  const st = await fresh.evaluate(() => window.bramble.login());
  await check(st?.expanded === true && st?.said === null, 'the tab expanded by that press alone, and said nothing of a key', `(expanded ${st?.expanded}, said ${JSON.stringify(st?.said)})`);
  await fresh.click('#join-back');
  const after = await until(() => fresh.evaluate(() => (window.bramble.login()?.join?.phase === 'ended' ? window.bramble.login() : null)), 5_000);
  const words = await fresh.evaluate(() => document.getElementById('mesh-dialog')?.innerText ?? '');
  await check(!!after && after.expanded === true && !/\bkey (was|is) (shared|copied)/i.test(words), 'Back before a phone joined: the room ends, the mesh stays, nothing said of a key');
  await ctx2.close();
}

// ---- 2c. what is really wrong is said as that ----
const codes = [code1, code2, code3, code4];
const runs = [ru, rl, rs1, rs1b, rs2, rp];
{
  // A tab whose clock is 10 minutes slow: the words in place of a QR code no phone could use.
  const ctx3 = await browser.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  await ctx3.addInitScript(() => {
    const real = Date.now;
    Date.now = () => real() - 600_000;
  });
  const slow = await ctx3.newPage();
  slow.on('pageerror', (e) => errors.push(`slow tab: ${String(e)}`));
  await slow.goto(`${origin}/bramble/#playground`);
  await slow.waitForFunction(() => document.body.dataset.state === 'running', null, { timeout: 120_000 });
  await slow.click('#expand');
  await slow.waitForFunction(() => document.getElementById('mesh-dialog')?.open === true, null, { timeout: 10_000 });
  await slow.click('#join-make');
  const words = await until(() => slow.evaluate(() => (window.bramble.login()?.join?.phase === 'ended' ? (document.getElementById('join-said')?.textContent ?? '') : null)), 120_000);
  await check(words === 'This device\'s clock is 10 minutes behind the relay\'s, and the relay refuses its requests: set the clock right.', 'a tab whose clock is 10 minutes slow says so where the QR code was', `(“${words}”)`);
  const left = await slow.evaluate(() => (document.querySelector('#join-qr svg')?.getClientRects().length ?? 0) > 0);
  await check(!left, 'and shows no QR code');
  await slow.screenshot({ path: path.join(SHOTS, 'phone-join-4-clock.png') });
  console.log(`  screenshot: ${path.join(SHOTS, 'phone-join-4-clock.png')}`);
  await ctx3.close();

  // The clock of one process alone: `clock_gettime` answered by a library loaded before the box's own,
  // off by the seconds a mapped file holds, so that it can be set right while the box runs.
  const c = path.join(tmp, 'clock.c');
  const so = path.join(tmp, 'clock.so');
  fs.writeFileSync(
    c,
    `#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <time.h>
static const volatile int32_t *off;
__attribute__((constructor)) static void map(void) {
  off = mmap(0, 4, PROT_READ, MAP_SHARED, open(getenv("CLOCK_OFF"), O_RDONLY), 0);
}
int clock_gettime(clockid_t id, struct timespec *t) {
  int (*real)(clockid_t, struct timespec *) = dlsym(RTLD_NEXT, "clock_gettime");
  int r = real(id, t);
  if (r == 0 && id == CLOCK_REALTIME && off) t->tv_sec += *off;
  return r;
}
`,
  );
  execFileSync('cc', ['-shared', '-fPIC', '-o', so, c, '-ldl']);
  /** A box whose clock is `s` seconds off, and what sets it right. */
  const clocked = (n, name, s) => {
    const file = path.join(tmp, `${name}.off`);
    const off = Buffer.alloc(4);
    off.writeInt32LE(s);
    fs.writeFileSync(file, off);
    const right = () => {
      // Written in place: the box has the file mapped.
      const fd = fs.openSync(file, 'r+');
      fs.writeSync(fd, Buffer.alloc(4), 0, 4, 0);
      fs.closeSync(fd);
    };
    return [startBox(n, name, { env: { LD_PRELOAD: so, CLOCK_OFF: file } }), right];
  };
  const [fast, setFast] = clocked(6, 'fast', 600);
  const [late, setLate] = clocked(9, 'late', -600);
  const away = startBox(7, 'away', { meet: `https://198.51.100.1:${await new Promise((r) => {
    // A port nobody listens at.
    const s = net.createServer().listen(0, '127.0.0.1', () => {
      const { port } = s.address();
      s.close(() => r(port));
    });
  })}` });
  // Granted a LAN that is not this machine's: the relay is reached, and no link to the tab.
  const far = startBox(8, 'far', { wayOut: 'any,loopback,192.168.77.0/24' });
  for (const b of [fast, late, away, far]) await boxSays(b, /^host ready/, 120_000);
  const code5 = await makeCode();
  codes.push(code5);
  let at = performance.now();
  const rfast = join(fast, code5);
  await ended(rfast, 60_000);
  await check(rfast.exit !== 0 && rfast.err.includes("this device's clock is 10 minutes ahead of the relay's, and the relay refuses its requests: set the clock right, and if this is said again, start Bramble again"), 'a box whose clock is 10 minutes fast is told so, and to start it again if setting the clock is not enough', `(${Math.round(performance.now() - at)} ms) ${rfast.err.trim()}`);
  at = performance.now();
  const raway = join(away, code5);
  await ended(raway, 60_000);
  await check(raway.exit !== 0 && raway.err.includes('the relay could not be reached: look at this device\'s connection to the Internet') && !raway.err.includes('nobody keeps'), 'a box with no way to the relay is told that, not that nobody keeps the room', `(${Math.round(performance.now() - at)} ms) ${raway.err.trim()}`);
  // Set right while they run: the slow box joins at once. The fast one's own clock never goes back.
  const rlate = join(late, code5);
  await ended(rlate, 60_000);
  await check(rlate.exit !== 0 && rlate.err.includes("this device's clock is 10 minutes behind the relay's"), 'a box whose clock is 10 minutes slow is told so', rlate.err.trim());
  setLate();
  setFast();
  await boxSays(late, /^host clock-stepped by-ms=/, 10_000);
  await boxSays(fast, /^host clock-ahead by-ms=/, 10_000);
  const rfast2 = join(fast, code5);
  await ended(rfast2, 60_000);
  await check(rfast2.exit !== 0 && rfast2.err.includes('if this is said again, start Bramble again'), 'its clock set right while it runs, the fast box is told so again: only a start mends it', rfast2.err.trim());
  const rlate2 = join(late, code5);
  await asked();
  await page.click('#join-no');
  await ended(rlate2, 60_000);
  await check(rlate2.err.includes('the owner said no'), 'its clock set right while it runs, the slow box joins as any (the owner says No here)', rlate2.err.trim());
  const code6 = await makeCode();
  codes.push(code6);
  const rfar = join(far, code6);
  const called = await until(async () => ((await joinState())?.phase === 'called' && rfar.out.includes('answered') ? true : null), 60_000);
  await check(!!called, 'a box no link reaches: answered on both sides', JSON.stringify(rfar.out));
  at = performance.now();
  await page.click('#join-back');
  await ended(rfar, 90_000);
  const ms = Math.round(performance.now() - at);
  await check(rfar.exit !== 0 && rfar.err.includes("the owner's side closed before it answered; ask for a new code") && ms < 10_000, 'the tab goes Back: the box is told at once', `(${ms} ms) ${rfar.err.trim()}`);
  runs.push(rfast, rfast2, rlate, rlate2, raway, rfar);
}

// ---- 3. what may not be anywhere ----
const b32 = (s) => {
  const A = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
  let bits = 0;
  let acc = 0;
  const out = [];
  for (const c of s) {
    acc = (acc << 5) | A.indexOf(c);
    bits += 5;
    if (bits >= 8) {
      bits -= 8;
      out.push((acc >> bits) & 255);
    }
  }
  return Buffer.from(out);
};
const body = (t) => b32(t.slice(t.indexOf(':') + 1)).subarray(1, 33);
const rootText = fs.readFileSync(rootFile, 'utf8').trim();
const secrets = [
  ['the owner secret', keyText, body(keyText)],
  ['the signaller root', rootText, body(rootText)],
];
const forms = (s, raw) => [s, s.slice(s.indexOf(':') + 1, s.indexOf(':') + 25), raw.toString('hex'), raw.toString('base64').slice(0, 32), raw.toString('base64url').slice(0, 32)];
const all = Buffer.concat(traffic);
for (const [what, s, raw] of secrets) {
  const hit = [raw, ...forms(s, raw).map((f) => Buffer.from(f))].some((f) => all.includes(f));
  await check(!hit, `no byte of ${what} in the relay's traffic, either way`, `(${all.length} bytes)`);
}
const tabLines = JSON.stringify(await page.evaluate(() => window.bramble.lines()));
const boxLines = boxes.flatMap((b) => b.lines).join('\n') + runs.map((r) => r.out.join('\n') + r.err).join('\n');
for (const [what, s, raw] of secrets) {
  const hit = forms(s, raw).some((f) => tabLines.includes(f) || boxLines.includes(f) || consoled.join('\n').includes(f));
  await check(!hit, `${what} in no line of a box, the tool or the tab`);
}
await check(!codes.some((c) => tabLines.includes(c.slice(13, 50)) || boxLines.includes(c.slice(13, 50))), 'no code in a line of a box, the tool or the tab');
const walk = (d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(d, e.name)) : [path.join(d, e.name)]));
// The root's own files: box P's, and s1's, which entered by the fourth code.
const rootFiles = [rootFile, path.join(s1.dir, 'meeting', 'signaller-root')];
const misplaced = [];
for (const b of boxes)
  for (const f of walk(b.dir)) {
    const bytes = fs.readFileSync(f);
    if (bytes.includes(body(keyText)) || bytes.includes(Buffer.from(keyText))) misplaced.push(`${f}: the owner secret`);
    if (!rootFiles.includes(f) && (bytes.includes(body(rootText)) || bytes.includes(Buffer.from(rootText)))) misplaced.push(`${f}: the root`);
    if (codes.some((c) => bytes.includes(Buffer.from(c.slice(13, 50))))) misplaced.push(`${f}: a code`);
  }
await check(misplaced.length === 0, "the root in no file of a box but its own (P's and s1's), the owner secret and the codes in none", misplaced.slice(0, 5).join(' | '));
await finish();
