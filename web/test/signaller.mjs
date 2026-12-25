// Two tabs through the signaller (decision 0060), in headless Chromium, against a standalone relay
// built from the signaller's pinned revision and run here on loopback. Every page is in a browser
// context of its own (no storage, no BroadcastChannel shared): nothing passes between two pages but
// the invitation the host page shows, read off the page as a person would copy it.
//
//   0. The content security policy: the built page's allows the page and exactly the relay's two
//      origins; the build's rule gives `'self'` alone without a relay, and refuses a plain relay
//      off loopback. A page whose build named no relay says meeting through the signaller is not
//      configured.
//   1. A relay that accepts and never answers: the host page says it does not answer (the page's
//      guard); the relay not there: it says it cannot be reached; the relay started, it waits on
//      the relay's doorbell.
//   2. A joining page opened with the invitation links: the time from its load to the link, and to
//      every box of both pages saying every other `up`; one map; the same check code in both; a
//      note added in each page read in the other. The same invitation on a device a day ahead:
//      the page says it has expired.
//   3. The invitation opened a second time while the first joining page is linked: it waits; the
//      first one closed, the host meets again and the second links and joins. Then two pages open
//      the invitation at once: one links, and what the other says.
//   4. A device whose clock is five minutes ahead: the relay refuses it, and the page says so. A
//      relay over its daily allowance (`unavailable`): the page says so.
//   5. The relay requiring proof of work (`--public`): a new pair links; the times again.
//   6. A page without the switch fetches nothing of the signaller; no page errors.
//
//   node test/signaller.mjs   CHROMIUM=<path>  SPEED  SIGGY_RELAY (default: the one
//                             `node scripts/signaller.mjs --relay` builds)
//
// The page must be built with a loopback relay (`BRAMBLE_RELAY=http://127.0.0.1:<port> pnpm run
// build`); the check starts the relay at that address. It contacts no STUN server and nothing
// beyond loopback.

import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

import { linkSettings, policy } from '../scripts/policy.mjs';
import { serve } from '../scripts/serve.mjs';
import { site } from '../scripts/site.mjs';
import { keep } from './children.mjs';

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const html = fs.existsSync(path.join(site, 'index.html')) ? fs.readFileSync(path.join(site, 'index.html'), 'utf8') : '';
const relayUrl = /<meta name="bramble-relay" content="([^"]+)">/.exec(html)?.[1] ?? null;
if (!relayUrl || !/^http:\/\/127\.0\.0\.1:\d+$/.test(relayUrl)) {
  console.error('dist/ is not built with a loopback relay: BRAMBLE_RELAY=http://127.0.0.1:<port> pnpm run build');
  process.exit(2);
}
const RELAY_BIN = process.env.SIGGY_RELAY ?? path.join(web, 'vendor', 'siggy-target', 'release', 'siggy-relay');
if (!fs.existsSync(RELAY_BIN)) {
  console.error(`no relay at ${RELAY_BIN}: \`node scripts/signaller.mjs --relay\` builds it from the revision signaller.json pins (or SIGGY_RELAY names one)`);
  process.exit(2);
}
const SPEED = process.env.SPEED ? Number(process.env.SPEED) : null;
const listen = relayUrl.replace('http://', '');

// ---- the relay ----
let relay = null;
const relayLog = [];
/** Starts the relay with these flags besides the address and the doorbell; answers its `GET /v1/info`'s status and bytes. */
async function startRelay(flags = []) {
  const args = ['--trust-proxy', 'loopback', '--ws-listen', listen, '--no-wt', '--doorbell', ...flags];
  relay = keep(spawn(RELAY_BIN, args, { stdio: ['ignore', 'pipe', 'pipe'] }));
  for (const s of [relay.stdout, relay.stderr]) s.on('data', (d) => relayLog.push(...String(d).split('\n').filter(Boolean)));
  const end = performance.now() + 20_000;
  while (performance.now() < end) {
    try {
      const r = await fetch(`${relayUrl}/v1/info`);
      return { status: r.status, bytes: Buffer.from(await r.arrayBuffer()) };
    } catch {}
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error(`the relay did not answer at ${relayUrl}: ${relayLog.slice(-5).join(' | ')}`);
}
async function stopRelay() {
  if (!relay) return;
  const p = relay;
  relay = null;
  const gone = new Promise((r) => p.once('exit', r));
  p.kill('SIGTERM');
  await Promise.race([gone, new Promise((r) => setTimeout(r, 5_000))]);
  if (p.exitCode === null) p.kill('SIGKILL');
}

const server = await serve(site, { port: 0 });
const base = `http://127.0.0.1:${server.address().port}/bramble/`;
const executablePath = process.env.CHROMIUM ?? (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : undefined);
const browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
const viewport = { width: 1360, height: 1600 };

let failed = 0;
/** The last check made: where the check was when a page said an error. */
let after = 'the start';
const check = (ok, what, detail = '') => {
  console.log(`[${ok ? 'pass' : 'FAIL'}] ${what}${detail ? ` ${detail}` : ''}`);
  if (!ok) failed += 1;
  after = what;
};
const t0 = performance.now();
const wall = () => Math.round(performance.now() - t0);
/** A page's error as kept: its text, the resource it names (a refused request's URL), when, and after which check. */
const kept = (text, url = '') => `${text} [${url ? `${url}; ` : ''}${wall()} ms, after “${after}”]`;
/** Each page's errors, by its name; `expected` drops the console lines a page is meant to cause (a relay down, a refusal). */
const errors = {};
const expected = {};
const contexts = [];
/**
 * Opens a page in a browser context of its own; `clockAhead` (ms) moves its `Date.now`;
 * `withoutRelay` serves it the page as a build without a relay would write it.
 */
async function open(name, url, { clockAhead = 0, withoutRelay = false } = {}) {
  const ctx = await browser.newContext({ viewport });
  contexts.push(ctx);
  if (withoutRelay) {
    await ctx.route(
      (u) => u.pathname.endsWith('/bramble/') || u.pathname.endsWith('/index.html'),
      async (route) => {
        const r = await route.fetch();
        const body = (await r.text()).replace(/<meta name="bramble-relay"[^>]*>\n/, '').replace(/(connect-src 'self')[^"]*/, '$1');
        await route.fulfill({ response: r, body });
      },
    );
  }
  if (clockAhead) await ctx.addInitScript((ms) => {
    const real = Date.now;
    Date.now = () => real() + ms;
  }, clockAhead);
  const page = await ctx.newPage();
  errors[name] = [];
  page.on('pageerror', (e) => errors[name].push(kept(e.message)));
  page.on('console', (m) => {
    if (m.type() === 'error' && !(expected[name] ?? []).some((re) => re.test(m.text()))) errors[name].push(kept(m.text(), m.location()?.url));
  });
  const loadAt = wall();
  const u = new URL(url);
  if (SPEED) u.searchParams.set('speed', String(SPEED));
  await page.goto(u.href);
  return Object.assign(page, { loadAt });
}
const state = (p) => p.evaluate(() => window.bramble?.tabs?.() ?? null);
const view = (p) => p.evaluate(() => window.bramble?.view?.() ?? null);
const line = (p) => p.evaluate(() => document.getElementById('tabs-line')?.textContent ?? null);
async function until(pred, ms) {
  const end = performance.now() + ms;
  for (;;) {
    const v = await pred();
    if (v) return v;
    if (performance.now() > end) return null;
    await new Promise((r) => setTimeout(r, 200));
  }
}
const finish = async () => {
  for (const [name, es] of Object.entries(errors)) check(es.length === 0, `no page errors in the ${name} page`, es.slice(0, 5).join(' | '));
  console.log(`${wall()} ms wall`);
  await browser.close();
  server.close();
  await stopRelay();
  console.log(failed ? `${failed} checks failed` : 'all checks passed');
  process.exit(failed ? 1 : 0);
};
const madeBoxes = (v) => v.boxes.filter((x) => x.power !== 'absent' && x.node);
async function oneMesh(ps, count, ms) {
  return until(async () => {
    const vs = await Promise.all(ps.map(view));
    const each = vs.map(madeBoxes);
    if (each.some((b) => b.length === 0)) return null;
    const all = each.flat();
    if (all.length < count) return null;
    const nodes = all.map((x) => x.node);
    if (!all.every((x) => nodes.every((n) => x.members.includes(n)))) return null;
    if (!all.every((x) => all.every((o) => o === x || x.health[o.node] === 'up'))) return null;
    return { vs, nodes };
  }, ms);
}
const invitationOf = (p) => until(async () => (await state(p))?.invitation ?? null, 30_000);
/** The invitation with a seed for the joining page, before the fragment (the fragment is the bundle). */
const withSeed = (inv, seed) => {
  const u = new URL(inv);
  u.searchParams.set('seed', String(seed));
  return u.href;
};
const START = 3;

/** Links a host page and a joining page opened with its invitation; answers the times, from the joining page's load. */
async function pair(name, host, seed) {
  const inv = await invitationOf(host);
  const waiting = await until(async () => (await state(host))?.signaller?.doorbell === 'listening' || null, 60_000);
  const join = await open(name, withSeed(inv, seed));
  const linked = await until(async () => {
    const [a, b] = [await state(host), await state(join)];
    return a?.state === 'open' && b?.state === 'open' ? { a, b } : null;
  }, 60_000);
  const linkWall = wall() - join.loadAt;
  return { join, inv, waiting, linked, linkWall };
}

// ======== 0. the policy, and a page built without a relay ========
{
  const csp = /<meta http-equiv="Content-Security-Policy" content="([^"]+)">/.exec(html)?.[1] ?? null;
  const want = `connect-src 'self' ${relayUrl} ${relayUrl.replace('http://', 'ws://')}`;
  check(csp === want && csp === policy(linkSettings({ BRAMBLE_RELAY: relayUrl })), 'the built page’s content security policy allows the page and exactly the relay’s two origins, and sets nothing else', `(${csp})`);
  const none = policy(linkSettings({}));
  const https = policy(linkSettings({ BRAMBLE_RELAY: 'https://relay.example:8443/siggy/' }));
  let refused = null;
  try {
    linkSettings({ BRAMBLE_RELAY: 'http://relay.example' });
  } catch (err) {
    refused = err.message;
  }
  check(none === "connect-src 'self'" && https === "connect-src 'self' https://relay.example:8443 wss://relay.example:8443" && refused !== null, 'the build’s rule: no relay is the page alone; an https relay its https and wss origins, no path, nothing wider; plain http off loopback refused', `(${JSON.stringify([none, https, refused])})`);
}
{
  const bare = await open('no-relay', `${base}?tabs=host&meet=signaller&seed=10`, { withoutRelay: true });
  const said = await until(async () => {
    const l = await line(bare);
    return l && /Meeting through the signaller is not configured on this page/.test(l) ? l : null;
  }, 60_000);
  const fetched = await bare.evaluate(() => performance.getEntriesByType('resource').map((r) => new URL(r.name).pathname).filter((p) => p.includes('/siggy/')).length);
  check(said !== null, 'a page built without a relay, asked to meet through the signaller, says plainly that it is not configured', `(${said ?? (await line(bare))}; ${fetched} of the signaller's modules fetched)`);
  await bare.close();
}

// ======== 1. a relay that never answers, then none, then one ========
const { createServer } = await import('node:net');
const held = new Set();
const mute = createServer((s) => {
  held.add(s);
  s.on('error', () => {});
});
await new Promise((r) => mute.listen(Number(listen.split(':')[1]), '127.0.0.1', r));
expected.host = [/ERR_CONNECTION_REFUSED/, /ERR_EMPTY_RESPONSE/, /ERR_CONNECTION_RESET/, /WebSocket connection to .* failed/];
const host = await open('host', `${base}?tabs=host&meet=signaller&seed=11`);
const silent = await until(async () => {
  const s = await state(host);
  return s?.signaller?.problem && /does not answer/.test(s.signaller.problem) ? await line(host) : null;
}, 45_000);
check(silent !== null, 'a relay that accepts connections and never answers: the host page says it does not answer (the page’s guard), and starts again', `(${silent ?? (await line(host))}; ${held.size} connections held)`);
const muted = new Promise((r) => mute.close(r));
for (const s of held) s.destroy();
await muted;
const unreachable = await until(async () => {
  const s = await state(host);
  return s?.signaller?.problem && /cannot be reached/.test(s.signaller.problem) ? await line(host) : null;
}, 60_000);
check(unreachable !== null, 'the relay not running: the host page says it cannot be reached', `(${unreachable ?? (await line(host))})`);
const info = (await startRelay()).bytes;
const listening = await until(async () => {
  const s = await state(host);
  return s?.signaller?.doorbell === 'listening' && s.signaller.problem === null ? s : null;
}, 90_000);
check(listening !== null, 'the relay started: the host page waits on its doorbell, the trouble gone from its line', listening ? `(${await line(host)})` : JSON.stringify((await state(host))?.signaller));

// ======== 2. a joining page, by the invitation alone ========
const first = await pair('join', host, 12);
const join = first.join;
check(first.linked !== null, 'a joining page opened with the invitation alone links with the host page (two contexts that share nothing)', first.linked ? `(the joining page linked ${first.linked.b.opened} ms after its load by its own clock, ${first.linkWall} ms by the check's; it rang ${first.linked.b.signaller.rang}, the host was rung: ${first.linked.a.signaller.rung}; pair ${JSON.stringify(first.linked.b.pair)})` : JSON.stringify({ host: (await state(host))?.signaller, join: (await state(join))?.signaller }));
if (!first.linked) await finish();
const meshed = await oneMesh([host, join], 2 * START, 240_000);
check(meshed !== null, 'every box of each page lists every box of the other, and sees it up', meshed ? `(${meshed.nodes.length} members, ${wall() - join.loadAt} ms after the joining page's load)` : '');
if (!meshed) await finish();
const sas = await until(async () => {
  const [a, b] = [await state(host), await state(join)];
  return a.signaller.sas && b.signaller.sas ? [a.signaller.sas, b.signaller.sas] : null;
}, 30_000);
check(sas !== null && sas[0] === sas[1], 'both pages show the same check code (the signaller’s short authentication string)', `(${sas?.join(' and ')})`);
const relayLeft = await until(async () => {
  const [a, b] = [await state(host), await state(join)];
  return a.signaller.relayState === 'closed' && b.signaller.relayState === 'closed' ? true : null;
}, 30_000);
check(relayLeft !== null, 'both pages have left the relay once linked', JSON.stringify([(await state(host)).signaller.relayState, (await state(join)).signaller.relayState]));
const oneMap = await until(async () => {
  const [a, b] = [await view(host), await view(join)];
  const ds = [...a.boxes, ...b.boxes].filter((x) => x.power === 'on' && x.member).map((x) => x.mapDigest);
  return ds.length >= 2 * START && ds.every((d) => d && d === ds[0]) ? ds[0] : null;
}, 120_000);
check(oneMap !== null, 'every box of both pages reports one shared map', oneMap ? `(${oneMap.slice(0, 16)}…)` : '');
const note = async (p, text) => {
  await p.fill('#note-text', text);
  await p.click('#add', { timeout: 180_000 });
};
await note(host, 'Written in the host page');
await note(join, 'Written in the joining page');
const boards = await until(async () => {
  const [a, b] = [await view(host), await view(join)];
  const texts = (v) => v.boards.flatMap((x) => (x ? x.notes.map((n) => n.text) : []));
  const all = [texts(a), texts(b)];
  return all.every((t) => t.includes('Written in the host page') && t.includes('Written in the joining page')) ? all : null;
}, 240_000);
check(boards !== null, 'a note written in each page is read in the other', boards ? `(${boards.map((t) => t.length).join(' and ')} notes listed)` : '');
{
  // The room is valid for a day: the same invitation on a device a day and an hour ahead.
  const late = await open('expired', withSeed(first.inv, 19), { clockAhead: 25 * 3600_000 });
  const said = await until(async () => {
    const l = await line(late);
    return l && /invitation has expired/.test(l) ? l : null;
  }, 60_000);
  check(said !== null, 'an invitation past its day: the page says it has expired, and meets no one', `(${said ?? (await line(late))})`);
  await late.close();
}

// ======== 3. the invitation opened twice ========
const second = await open('join-twice', withSeed(first.inv, 13));
await new Promise((r) => setTimeout(r, 8_000));
const secondWaits = await state(second);
check(secondWaits?.state === 'meeting' && (await state(join)).state === 'open', 'the invitation opened again while the first joining page is linked: the second waits, the first stays linked', `(${await line(second)})`);
const joinNodes = madeBoxes(await view(join)).map((x) => x.node);
await join.close();
const secondLinked = await until(async () => ((await state(second))?.state === 'open' && (await state(host)).state === 'open' ? true : null), 90_000);
const secondMesh = secondLinked
  ? await until(async () => {
      const [h, s] = [await view(host), await view(second)];
      const fresh = madeBoxes(s);
      const hs = h.boxes.filter((x) => x.power === 'on' && x.member);
      return fresh.length >= START && hs.every((x) => fresh.every((f) => x.members.includes(f.node) && x.health[f.node] === 'up')) ? fresh.length : null;
    }, 240_000)
  : null;
check(secondLinked !== null && secondMesh !== null, 'the first joining page closed: the host meets again, and the second links and its boxes join', `(${secondMesh ?? 0} boxes; the first page's ${joinNodes.length} boxes left as members; ${await line(second)})`);
await second.close();
{
  // Two pages open the invitation at once, the host waiting again: one links; the other says what it meets.
  await until(async () => (await state(host))?.signaller?.doorbell === 'listening' || null, 60_000);
  // Both ring as the room's responder: the relay counts rings per room and role, and may refuse one (429, `rate_limited`).
  expected['join-x'] = [/status of 429/];
  expected['join-y'] = [/status of 429/];
  const [x, y] = await Promise.all([open('join-x', withSeed(first.inv, 17)), open('join-y', withSeed(first.inv, 18))]);
  const one = await until(async () => {
    const [a, b] = [await state(x), await state(y)];
    return a?.state === 'open' || b?.state === 'open' ? { a, b } : null;
  }, 90_000);
  await new Promise((r) => setTimeout(r, 5_000));
  const [a, b] = [await state(x), await state(y)];
  const other = a.state === 'open' ? y : x;
  const otherLine = await line(other);
  check(one !== null && [a, b].filter((s) => s.state === 'open').length === 1 && !/; linked/.test(otherLine), 'two pages open the invitation at once: one links, the other does not, and its line does not say linked', `(linked: ${a.state === 'open' ? 'the first' : 'the second'}, ${wall() - x.loadAt} ms after both loaded; the other's line: ${otherLine})`);
  console.log(`  the other page's steps: ${JSON.stringify((await state(other)).signaller?.steps.slice(-12))}`);
  await x.close();
  await y.close();
}
await host.close();

// ======== 4. a clock five minutes ahead ========
expected.clock = [/status of 401/, /WebSocket connection to .* failed/];
const clock = await open('clock', `${base}?tabs=host&meet=signaller&seed=14`, { clockAhead: 5 * 60_000 });
const skewed = await until(async () => {
  const l = await line(clock);
  return l && /clock is about 5 minutes ahead/.test(l) ? l : null;
}, 60_000);
check(skewed !== null, 'a device whose clock is five minutes ahead: the relay refuses it, and the page says so', `(${skewed ?? (await line(clock))})`);
await clock.close();
await stopRelay();
{
  // A relay over its daily allowance answers everything `unavailable` (specs/doorbell-relay.md §4.5).
  const spent = await startRelay(['--daily-allowance', '0']);
  expected.unavailable = [/status of 503/, /WebSocket connection to .* failed/];
  const page = await open('unavailable', `${base}?tabs=host&meet=signaller&seed=20`);
  const said = await until(async () => {
    const l = await line(page);
    return l && /relay is unavailable/.test(l) ? l : null;
  }, 60_000);
  check(spent.status === 503 && said !== null, 'a relay over its daily allowance answers unavailable: the page says so, and keeps trying', `(info ${spent.status}; ${said ?? (await line(page))})`);
  // Each attempt fails twice, its refused request and the WebSocket that then does not open, in
  // either order: the relay's answer must stand, and "cannot be reached" never replace it while
  // the relay keeps answering (decision 0060, found before publishing). Watched over several
  // attempts.
  let reached = 0;
  let unreached = null;
  const failures = async () => ((await state(page))?.signaller?.steps ?? []).filter((s) => / error (info|connect)/.test(s));
  const before = new Set(await failures());
  for (const end = performance.now() + 20_000; performance.now() < end; ) {
    const l = await line(page);
    if (l && /cannot be reached/.test(l)) {
      unreached = l;
      break;
    }
    if (l && /relay is unavailable/.test(l)) reached += 1;
    await new Promise((r) => setTimeout(r, 100));
  }
  const attempts = (await failures()).filter((s) => !before.has(s)).length;
  check(said !== null && unreached === null && attempts > 0, 'while the relay keeps answering unavailable, its answer stays on the line: never “cannot be reached”, whichever failure of an attempt comes last', `(${attempts} failures of attempts in 20 s, the line read ${reached} times; ${unreached ?? 'unavailable throughout'})`);
  await page.close();
  await stopRelay();
}

// ======== 5. the relay requiring proof of work ========
await startRelay(['--public']);
const offers = await (await fetch(`${relayUrl}/v1/info`)).arrayBuffer();
const powHost = await open('pow-host', `${base}?tabs=host&meet=signaller&seed=15`);
const powPair = await pair('pow-join', powHost, 16);
check(powPair.linked !== null, 'with the relay requiring proof of work (--public: 18 bits a connection, 10 a ring), a joining page links by the invitation alone', powPair.linked ? `(the host waited on the doorbell: ${powPair.waiting !== null}; the joining page linked ${powPair.linked.b.opened} ms after its load by its own clock, ${powPair.linkWall} ms by the check's; info ${offers.byteLength} bytes against ${info.length} without)` : JSON.stringify({ host: (await state(powHost))?.signaller, join: (await state(powPair.join))?.signaller }));
const powMesh = powPair.linked ? await oneMesh([powHost, powPair.join], 2 * START, 240_000) : null;
check(powMesh !== null, 'and every box of both sees every other up', powMesh ? `(${wall() - powPair.join.loadAt} ms after the joining page's load)` : '');
await powHost.close();
await powPair.join.close();

// ======== 6. a page without the switch ========
const plainCtx = await browser.newContext({ viewport });
const plain = await plainCtx.newPage();
errors.plain = [];
plain.on('pageerror', (e) => errors.plain.push(kept(e.message)));
const asked = [];
plain.on('request', (r) => asked.push(new URL(r.url()).pathname));
await plain.goto(base);
await plain.waitForFunction(() => document.body.dataset.state === 'running', null, { timeout: 300_000 });
await plain.waitForTimeout(2_000);
const theirs = asked.filter((p) => /\/(siggy\/|signaller\.js|tabs\.js)/.test(p));
check(theirs.length === 0, 'a page without the switch fetches nothing of the signaller or the link', `(${asked.length} requests; the signaller's ${JSON.stringify(theirs)})`);
await finish();
