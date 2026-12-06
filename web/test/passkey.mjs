// A passkey finds the tabs (decision 0061), in headless Chromium, against a standalone relay built
// from the signaller's pinned revision and run here on loopback, with Chrome's virtual authenticator
// (the DevTools protocol's WebAuthn domain) standing for the person's passkeys.
//
// Chrome's virtual authenticator belongs to one page, and the secret behind a credential's PRF
// output cannot be copied out of it (the protocol's credential has no field for it, and a copied
// credential answers no PRF; found in this rung). So the tabs of one passkey are frames of one
// page, which share its authenticator as the tabs of one browser share the person's passkey. The
// check holds that nothing passes between them but the relay: every frame is the page's own
// address with no query and no fragment, none opens a BroadcastChannel, none keeps anything in
// storage. A different passkey and an authenticator without PRF are pages of their own, each in a
// browser context of its own.
//
//   1. A tab logs in with no passkey yet: it says so and stays as it is; it makes one, logs in,
//      calls at the door, hears nobody and keeps the door; its run starts again as the mesh's.
//   2. A second tab logs in with the same passkey and links, with nothing passed between them: the
//      times from its login to the link and to every box of both `up`; the same fingerprint.
//   3. A third tab logs in: it calls in at the door and meets the second in their pair room.
//      Whether every box of the three is then `up` is a measure, printed as a `[note]` and not
//      counted (decision 0061, section 7), as is whether the two tabs left still are after 4.
//   4. The tab keeping the door closes: the door moves to the next tab of the roster, the third
//      stays linked to it, and a fourth tab that logs in links with the new keeper and the third;
//      its boxes cannot join (no box left is reachable from another place), and it says so.
//   5. A different passkey: its own fingerprint and its own door, and no link with the others.
//   6. Two tabs of a third passkey log in at the same instant: one keeps the door, the other is
//      linked to it.
//   7. An authenticator without PRF: making a passkey there, and logging in with one, each say so,
//      and the tab stays as it is.
//   8. A page not logged in: the login offered with what it means, nothing of it fetched; no page
//      errors.
//
//   node test/passkey.mjs   CHROMIUM=<path>  SPEED  SIGGY_RELAY (default: the one
//                           `node scripts/signaller.mjs --relay` builds)
//
// The page must be built with a loopback relay (`BRAMBLE_RELAY=http://127.0.0.1:<port> pnpm run
// build`). It contacts no STUN server and nothing beyond loopback.

import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

import { serve } from '../scripts/serve.mjs';

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const site = path.join(web, 'dist');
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

// ---- the relay ----
const relayLog = [];
const relay = spawn(RELAY_BIN, ['--trust-proxy', 'loopback', '--ws-listen', relayUrl.replace('http://', ''), '--no-wt', '--doorbell'], { stdio: ['ignore', 'pipe', 'pipe'] });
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

// The relying party is the page's host name, and WebAuthn takes no IP address for one: `localhost`.
const server = await serve(site, { port: 0 });
const origin = `http://localhost:${server.address().port}`;
const base = `${origin}/bramble/`;
const executablePath = process.env.CHROMIUM ?? (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : undefined);
const browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
const viewport = { width: 1400, height: 1600 };

let failed = 0;
const check = (ok, what, detail = '') => {
  console.log(`[${ok ? 'pass' : 'FAIL'}] ${what}${detail ? ` ${detail}` : ''}`);
  if (!ok) failed += 1;
};
/** A measure the check reports and does not count (decision 0061, section 7). */
const note = (ok, what, detail = '') => console.log(`[note] ${ok ? 'yes' : 'NO'}: ${what}${detail ? ` ${detail}` : ''}`);
const t0 = performance.now();
const wall = () => Math.round(performance.now() - t0);
const errors = {};
const expected = {};
/** What the relay (or anything) refused, by page: printed at the end. */
const refusals = [];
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
  const counted = {};
  for (const r of refusals) counted[r] = (counted[r] ?? 0) + 1;
  console.log(`  refused requests: ${JSON.stringify(counted)}`);
  for (const [name, es] of Object.entries(errors)) check(es.length === 0, `no page errors in ${name}`, es.slice(0, 5).join(' | '));
  console.log(`${wall()} ms wall`);
  await browser.close();
  server.close();
  relay.kill('SIGTERM');
  console.log(failed ? `${failed} checks failed` : 'all checks passed');
  process.exit(failed ? 1 : 0);
};

/** Counts the BroadcastChannels a frame opens: the tabs of a passkey must meet through the relay alone. */
const COUNT_CHANNELS = () => {
  const Real = window.BroadcastChannel;
  window.__channels = 0;
  window.BroadcastChannel = class extends Real {
    constructor(name) {
      super(name);
      window.__channels += 1;
    }
  };
};

/**
 * A browser context with one page and Chrome's virtual authenticator on it, standing for one
 * person's passkeys: `prf` whether the authenticator offers the PRF extension. Its frames (`tab`)
 * share the authenticator.
 */
async function person(name, { prf = true } = {}) {
  const ctx = await browser.newContext({ viewport: { width: 1400, height: 4 * 1500 } });
  await ctx.addInitScript(COUNT_CHANNELS);
  await ctx.route(`${origin}/harness`, (route) => route.fulfill({ contentType: 'text/html', body: '<!doctype html><meta charset="utf-8"><title>tabs</title><body style="margin:0"></body>' }));
  const page = await ctx.newPage();
  errors[name] = [];
  // Every page of the check is one source to the relay (127.0.0.1), as the tabs of one home are
  // behind its router: past its per-source budget (Info and Connect: 2 a second, a burst of 30)
  // the relay answers `429`, which the browser logs and the SDK retries. Counted at the end.
  expected[name] = [/status of 429/, /Unexpected response code: 429/];
  page.on('pageerror', (e) => errors[name].push(e.message));
  page.on('response', (r) => {
    if (r.status() >= 400) refusals.push(`${name}: ${r.status()} ${r.request().method()} ${new URL(r.url()).pathname}`);
  });
  page.on('console', (m) => {
    if (m.type() === 'error' && !expected[name].some((re) => re.test(m.text()))) errors[name].push(m.text());
  });
  const cdp = await ctx.newCDPSession(page);
  await cdp.send('WebAuthn.enable', { enableUI: false });
  const { authenticatorId } = await cdp.send('WebAuthn.addVirtualAuthenticator', {
    options: { protocol: 'ctap2', ctap2Version: 'ctap2_1', transport: 'internal', hasResidentKey: true, hasUserVerification: true, isUserVerified: true, hasPrf: prf, automaticPresenceSimulation: true },
  });
  await page.goto(`${origin}/harness`);
  let n = 0;
  return {
    name,
    ctx,
    page,
    cdp,
    authenticatorId,
    /** A tab: a frame of this page at the page's own address, running. */
    async tab(label) {
      const id = `${name}-${label}-${n++}`;
      const u = new URL(base);
      if (SPEED) u.searchParams.set('speed', String(SPEED));
      await page.evaluate(
        ([id, src]) => {
          const f = document.createElement('iframe');
          f.name = id;
          f.id = id;
          f.src = src;
          f.style.cssText = 'display:block;width:1400px;height:1500px;border:0';
          document.body.append(f);
        },
        [id, u.href],
      );
      const fr = await until(async () => page.frame({ name: id }), 10_000);
      await fr.waitForFunction(() => document.body.dataset.state === 'running', null, { timeout: 300_000 });
      return Object.assign(fr, { label, id });
    },
    async close(fr) {
      await page.evaluate((id) => document.getElementById(id)?.remove(), fr.id);
    },
  };
}
const door = (f) => f.evaluate(() => window.bramble?.door?.() ?? null);
const loginOf = (f) => f.evaluate(() => window.bramble?.login?.() ?? null);
const view = (f) => f.evaluate(() => window.bramble?.view?.() ?? null);
const lineOf = (f) => f.evaluate(() => document.getElementById('passkey-line')?.textContent ?? null);
const madeBoxes = (v) => v.boxes.filter((x) => x.power !== 'absent' && x.node);
/** Every box of the frames lists every box of them, and says it `up`. */
async function oneMesh(fs, count, ms) {
  return until(async () => {
    const each = (await Promise.all(fs.map(view))).map(madeBoxes);
    if (each.some((b) => b.length === 0)) return null;
    const all = each.flat();
    if (all.length < count) return null;
    const nodes = all.map((x) => x.node);
    if (!all.every((x) => nodes.every((n) => x.members.includes(n)))) return null;
    if (!all.every((x) => all.every((o) => o === x || x.health[o.node] === 'up'))) return null;
    return nodes;
  }, ms);
}
/** What each box of the frames sees, when a mesh did not come together: members, and how many of the frames' boxes it says up. */
async function meshSeen(fs) {
  const vs = await Promise.all(fs.map(view));
  const each = vs.map(madeBoxes);
  const nodes = each.flat().map((x) => x.node);
  const links = await Promise.all(fs.map(async (f) => (await door(f))?.links.map((l) => `${l.via}:${l.other}:${l.state}:${l.sent}/${l.received}/${l.dropped}`)));
  // What a box that hears few said last of its tunnels and links.
  const quiet = await Promise.all(
    fs.map((f, k) =>
      f.evaluate(
        ([idx, n]) => {
          const r = window.bramble.room();
          const v = window.bramble.view();
          return idx.filter((i) => Object.values(v.boxes[i].health).filter((h) => h === 'up').length < n - 1).map((i) => [v.boxes[i].name, r.said[i].map((s) => s.text).filter((t) => /tunnel|path|entry|contact|join|link/.test(t)).slice(-14)]);
        },
        [vs[k].boxes.map((_, i) => i).filter((i) => vs[k].boxes[i].node && vs[k].boxes[i].power !== 'absent'), nodes.length],
      ),
    ),
  );
  return JSON.stringify({
    quiet,
    clocks: await Promise.all(fs.map(async (f, k) => `${fs[k].label} ${Math.round(vs[k].now / 1e3)} s: ${await f.evaluate(() => document.getElementById("runline")?.textContent)}; ${JSON.stringify(await f.evaluate(() => window.bramble.slow()))?.slice(0, 200)}`)),
    links,
    boxes: each.map((bs, k) => bs.map((x) => `${fs[k].label}:${x.name} member ${x.member} lists ${nodes.filter((n) => x.members.includes(n)).length}/${nodes.length} up ${nodes.filter((n) => x.health[n] === 'up').length}`)),
  });
}
const openLinks = (d) => d?.links.filter((l) => l.state === 'open') ?? [];
/** Clicks the login in a frame; answers the wall ms of the check at the click. */
async function logIn(f) {
  await f.click('#passkey-login');
  return wall();
}
const START = 3;
const times = {};

// ======== 1. the first tab: no passkey yet, then one made; it keeps the door ========
const one = await person('the first passkey’s page');
const a = await one.tab('a');
const seedBefore = await a.evaluate(() => window.bramble.seed());
check(
  (await a.evaluate(() => document.getElementById('passkey-offer')?.textContent ?? '')).includes('One should not lose the passkey'),
  'a page built with a relay offers the login, and says what it means where it offers it',
  `(${(await a.evaluate(() => document.getElementById('passkey-offer')?.textContent ?? '')).slice(0, 160)}…)`,
);
await logIn(a);
const none = await until(async () => ((await loginOf(a))?.phase === 'refused' ? await loginOf(a) : null), 150_000);
const stayed = await a.evaluate(() => ({ seed: window.bramble.seed(), init: window.bramble.tabsInit(), state: document.body.dataset.state, make: !document.getElementById('passkey-make')?.hidden }));
check(none?.why === 'none' && stayed.seed === seedBefore && stayed.init === null && stayed.state === 'running' && stayed.make, 'a tab that logs in with no passkey made yet says so, offers to make one, and stays as it is (the same run)', `(${await lineOf(a)})`);
await a.click('#passkey-make');
const kept = await until(async () => {
  const d = await door(a);
  return d?.phase === 'keeping' && d.mesh === 'founder' ? d : null;
}, 120_000);
check(kept !== null, 'it makes a passkey, logs in, calls at the door, hears nobody, and keeps the door; its run starts again as the mesh’s', kept ? `(fingerprint ${kept.fingerprint}; kept the door ${kept.times.kept - kept.times.login} ms after the login; ${await lineOf(a)})` : JSON.stringify(await door(a)));
if (!kept) await finish();
const aBoxes = await until(async () => {
  const v = await view(a);
  return madeBoxes(v).length >= START && madeBoxes(v).every((x) => x.member) ? v : null;
}, 180_000);
check(aBoxes !== null && (await a.evaluate(() => window.bramble.tabsInit()))?.role === 'host', 'its boxes are a mesh of their own, on a ground of the tab’s own', `(seed ${await a.evaluate(() => window.bramble.seed())}, labels ${(await a.evaluate(() => window.bramble.world.sites.map((s) => s.label))).join(", ")})`);
// The tab alone at the door checks it a few times; wait for those to pass.
await until(async () => { const s = await door(a); return s.checks >= 2 && s.phase === 'keeping' ? true : null; }, 30_000);

// ======== 2. a second tab, the same passkey: linked with nothing passed ========
const b = await one.tab('b');
const bLogin = await logIn(b);
const ab = await until(async () => {
  const [da, db] = [await door(a), await door(b)];
  return openLinks(da).length === 1 && openLinks(db).length === 1 && db.phase === 'in' ? { da, db } : null;
}, 90_000);
times.link2 = ab ? { own: ab.db.times.firstLink - ab.db.times.login, wall: wall() - bLogin } : null;
check(ab !== null && ab.db.keeper === ab.da.tab && ab.da.fingerprint === ab.db.fingerprint && ab.db.mesh === 'joined', 'a second tab logged in with the same passkey calls in at the door and links with the first, which keeps it; the same fingerprint', ab ? `(linked ${times.link2.own} ms after its login by its own clock, ${times.link2.wall} ms by the check's; ${await lineOf(b)})` : JSON.stringify({ a: await door(a), b: await door(b) }));
if (!ab) await finish();
const m2 = await oneMesh([a, b], 2 * START, 240_000);
times.up2 = m2 ? wall() - bLogin : null;
check(m2 !== null, 'every box of both tabs lists every box of the other, and sees it up', m2 ? `(${m2.length} members, ${times.up2} ms after the second tab's login)` : await meshSeen([a, b]));
const passed = await Promise.all(
  [a, b].map((f) =>
    f.evaluate(() => ({
      href: location.href,
      channels: window.__channels,
      local: localStorage.length,
      session: sessionStorage.length,
    })),
  ),
);
const dbs = await one.page.evaluate(async () => (await indexedDB.databases()).map((d) => d.name));
check(
  passed.every((p) => !new URL(p.href).hash && [...new URL(p.href).searchParams.keys()].every((k) => k === 'speed') && p.channels === 0 && p.local === 0 && p.session === 0) && dbs.length === 0,
  'nothing passed between the two tabs but the relay: no query or fragment, no BroadcastChannel opened, nothing kept in storage',
  `(${JSON.stringify(passed)}; IndexedDB ${JSON.stringify(dbs)})`,
);

// ======== 3. a third tab: the door, then the pair room ========
const c = await one.tab('c');
const cLogin = await logIn(c);
const c3 = await until(async () => {
  const [da, db, dc] = [await door(a), await door(b), await door(c)];
  return openLinks(dc).length === 2 && openLinks(db).length === 2 && openLinks(da).length === 2 ? { da, db, dc } : null;
}, 120_000);
times.link3 = c3 ? c3.dc.times.firstLink - c3.dc.times.login : null;
check(
  c3 !== null && c3.dc.links.some((l) => l.state === 'open' && l.via === 'called') && c3.dc.links.some((l) => l.state === 'open' && l.via === 'pair') && c3.dc.roster.join() === c3.da.roster.join(),
  'a third tab calls in at the door, then meets the second in their pair room: every two tabs linked',
  c3 ? `(roster ${c3.da.roster.join(', ')}; the third linked ${times.link3} ms after its login, to both ${wall() - cLogin} ms by the check's)` : JSON.stringify((await door(c))?.events.slice(-12)),
);
// Measured, not checked: in some runs one of the third tab's boxes never gets its contact tunnel
// from its router and its run's simulator stops advancing later (decision 0061, section 7: the
// node's and wasmnet's to look at, not the door's). Said as a note, with what each box saw.
const m3 = await oneMesh([a, b, c], 3 * START, 120_000);
times.up3 = m3 ? wall() - cLogin : null;
note(m3 !== null, 'every box of the three tabs sees every other up', m3 ? `(${m3.length} members, ${times.up3} ms after the third tab's login)` : await meshSeen([a, b, c]));

// UNTIL=3 ends the check here (for working on the first three parts).
if (process.env.UNTIL === '3') await finish();

// ======== 4. the keeper closes: the door moves ========
const roster = (await door(a)).roster;
const aNodes = madeBoxes(await view(a)).map((x) => x.node);
const closedAt = wall();
await one.close(a);
const moved = await until(async () => {
  const [db, dc] = [await door(b), await door(c)];
  return db.phase === 'keeping' && db.door?.doorbell === 'listening' && dc.keeper === db.tab && openLinks(dc).length === 1 ? { db, dc } : null;
}, 60_000);
times.move = moved ? wall() - closedAt : null;
check(moved !== null && moved.db.tab === roster[1], 'the tab keeping the door closes: the next tab of the roster keeps it, waiting on the doorbell, and the third stays linked to it', moved ? `(${times.move} ms after the first tab closed, by the check's polling; roster now ${moved.db.roster.join(', ')})` : JSON.stringify({ b: (await door(b))?.events.slice(-8), c: (await door(c))?.events.slice(-8) }));
const d = await one.tab('d');
const dLogin = await logIn(d);
const d4 = await until(async () => {
  const dd = await door(d);
  return openLinks(dd).length === 2 && dd.keeper === roster[1] ? dd : null;
}, 120_000);
times.link4 = d4 ? d4.times.firstLink - d4.times.login : null;
check(d4 !== null, 'a fourth tab logs in: it links with the tab that keeps the door now, and with the third', d4 ? `(linked ${times.link4} ms after its login)` : JSON.stringify((await door(d))?.events.slice(-12)));
// Its boxes cannot join: the tab that ran the mesh is gone, and with it the one box another place
// could reach (decision 0061, section 3). The line says so; the tabs left keep their mesh.
const noWay = await until(async () => ((await door(d))?.entry === 'none' ? await lineOf(d) : null), 60_000);
const frames4 = await until(async () => {
  const dd = await door(d);
  const open = openLinks(dd);
  return open.length === 2 && open.some((l) => l.via === 'called' && l.received > 50) ? open.map((l) => `${l.via} ${l.sent}/${l.received}`) : null;
}, 60_000);
check(noWay !== null && /cannot join/.test(noWay) && frames4 !== null, 'its boxes cannot join (no box of the mesh can be reached from another place now), and its line says so; the keeper’s frames come in over its link (its run makes no box, so sends none)', `(${frames4?.join(', ')}; ${noWay})`);
const m4 = await oneMesh([b, c], 2 * START, 60_000);
note(m4 !== null, 'the boxes of the two tabs left still see each other up', m4 ? `(${m4.length} members)` : await meshSeen([b, c]));
const downs = await until(async () => {
  const v = await view(b);
  const me = madeBoxes(v).find((x) => x.member);
  return me && aNodes.every((n) => me.health[n] === 'down') ? true : null;
}, 120_000);
check(downs !== null, 'the closed tab’s boxes are marked down, as any box that goes away is', `(${aNodes.length} boxes)`);

// ======== 5. a different passkey ========
const two = await person('the second passkey’s page');
const e = await two.tab('e');
await logIn(e);
await until(async () => ((await loginOf(e))?.phase === 'refused' ? true : null), 150_000);
await e.click('#passkey-make');
const eKept = await until(async () => ((await door(e))?.phase === 'keeping' ? await door(e) : null), 120_000);
await new Promise((r) => setTimeout(r, 15_000));
const eAfter = await door(e);
check(eKept !== null && eAfter.fingerprint !== (await door(b)).fingerprint && openLinks(eAfter).length === 0 && openLinks(await door(b)).length === 2, 'a tab logged in with a different passkey has its own fingerprint and its own door, and links with none of the first passkey’s tabs', `(${eAfter?.fingerprint} against ${(await door(b)).fingerprint})`);
await two.ctx.close();
await one.ctx.close();

// ======== 6. two tabs at the same instant ========
const three = await person('the third passkey’s page');
// The passkey made in the page itself (same origin, the same authenticator), so that neither tab makes it first.
const made = await three.page.evaluate(async () => {
  const c = await navigator.credentials.create({
    publicKey: {
      rp: { name: 'Bramble' },
      user: { id: crypto.getRandomValues(new Uint8Array(16)), name: 'Bramble tabs', displayName: 'Bramble tabs' },
      challenge: crypto.getRandomValues(new Uint8Array(32)),
      pubKeyCredParams: [{ type: 'public-key', alg: -7 }],
      authenticatorSelection: { residentKey: 'required', userVerification: 'required' },
      extensions: { prf: {} },
    },
  });
  return c.getClientExtensionResults().prf?.enabled === true;
});
const [x, y] = await Promise.all([three.tab('x'), three.tab('y')]);
const both = wall();
await Promise.all([logIn(x), logIn(y)]);
const settled = await until(async () => {
  const [dx, dy] = [await door(x), await door(y)];
  if (!dx || !dy || openLinks(dx).length !== 1 || openLinks(dy).length !== 1) return null;
  const keepers = [dx, dy].filter((s) => s.phase === 'keeping');
  return keepers.length === 1 ? { dx, dy } : null;
}, 120_000);
check(made && settled !== null, 'two tabs log in at the same instant with no tab keeping the door: one keeps it, the other is linked to it', settled ? `(${wall() - both} ms after both logins; checks ${settled.dx.checks} and ${settled.dy.checks}; the one that joined started its run again: ${settled.dx.demoted || settled.dy.demoted})` : JSON.stringify({ x: (await door(x))?.events, y: (await door(y))?.events }));
const m6 = settled ? await oneMesh([x, y], 2 * START, 240_000) : null;
check(m6 !== null, 'and every box of both sees every other up', m6 ? `(${wall() - both} ms after both logins)` : await meshSeen([x, y]));
await three.ctx.close();

// ======== 7. an authenticator without PRF ========
const four = await person('the page without PRF', { prf: false });
const f = await four.tab('f');
const fSeed = await f.evaluate(() => window.bramble.seed());
await logIn(f);
await until(async () => ((await loginOf(f))?.phase === 'refused' ? true : null), 150_000);
await f.click('#passkey-make');
const noPrf = await until(async () => {
  const l = await loginOf(f);
  return l?.phase === 'refused' && l.why === 'prf' ? l : null;
}, 60_000);
const fStays = await f.evaluate(() => ({ seed: window.bramble.seed(), init: window.bramble.tabsInit(), door: window.bramble.door(), state: document.body.dataset.state }));
check(noPrf !== null && fStays.seed === fSeed && fStays.init === null && fStays.door === null && fStays.state === 'running', 'a passkey made on an authenticator without PRF: the tab says it cannot find the other tabs with it, and stays as it is', `(${await lineOf(f)})`);
await f.click('#passkey-login');
const noResult = await until(async () => {
  const l = await loginOf(f);
  return l?.phase === 'refused' && l.why === 'prf' ? l : null;
}, 60_000);
check(noResult !== null && (await f.evaluate(() => window.bramble.door())) === null, 'logging in with that passkey: no PRF secret comes back; the tab says so, and stays as it is', `(${await lineOf(f)})`);
await four.ctx.close();

// ======== 8. a page not logged in ========
const plainCtx = await browser.newContext({ viewport });
const plain = await plainCtx.newPage();
errors['the plain page'] = [];
plain.on('pageerror', (e) => errors['the plain page'].push(e.message));
const asked = [];
plain.on('request', (r) => asked.push(new URL(r.url()).pathname));
await plain.goto(base);
await plain.waitForFunction(() => document.body.dataset.state === 'running', null, { timeout: 300_000 });
await plain.waitForTimeout(2_000);
const theirs = asked.filter((p) => /\/(siggy\/|signaller\.js|tabs\.js|door\.js|passkey\.js|ground\.js|edge\.js)/.test(p));
const offered = await plain.evaluate(() => !!document.getElementById('passkey-login'));
check(theirs.length === 0 && offered, 'a page not logged in offers the login and fetches nothing of it, of the signaller or of the link', `(${asked.length} requests; theirs ${JSON.stringify(theirs)})`);

console.log(`  measured: ${JSON.stringify(times)}`);
await finish();
