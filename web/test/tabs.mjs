// Two tabs, one mesh (decision 0058), in headless Chromium: pages opened with `?tabs=host` and
// `?tabs=join`, at their own seeds, that meet, link by an RTCPeerConnection and carry their
// Internets' frames over its `frames` channel; the joining tab's boxes join the host's mesh with
// invites carried over its `owner` channel.
//
// First, two pages of one browser context meeting through a BroadcastChannel (the joining one
// asked to keep the frames it puts in, `&keep=1`; the host not):
//   1. Both links open; frames cross both ways; the two tabs' grounds differ.
//   2. Every box of each tab lists every box of the other and sees it `up`; the time from the link.
//   3. One shared map: every box of both tabs reports the same map digest.
//   4. The app's replicas run in both tabs; a note added in each tab is read in the other; a box
//      added in the joining tab and invited there joins the host's mesh.
//   5. With REST_S: both pages left alone that many seconds, linked, measured each minute as the
//      page check measures a rest (the page's heap after a collection, the run's Worker's heap
//      after a collection, the simulator, the devices) with the frames each way.
//   6. A replay of the joining tab's run from its seed, ground, actions and the frames it put in,
//      without the edge, gives the same journal. The host never kept its frames: it says so.
//   7. The joining tab closed: the host's boxes mark its boxes down, and the host's line says the
//      joining tab is gone. A joining tab opened again links and its boxes join, with new invites.
//   8. A page without the switch fetches none of the link's code, makes no link and shows nothing.
// Then two pages in two browser contexts that share nothing, met by hand: the envelope of each
// copied into the other's field, as a person would (and as T3's signaller will carry it):
//   9. They link and their boxes are one mesh, every box up. The host closed: the joining tab marks
//      its boxes down and says to reload once the host is back. "Start over" in the joining tab loads
//      it again: a new run, offering again (its seed is the page's `&seed=`, so the same ground).
//  10. No page errors in any of them.
//
//   node test/tabs.mjs     CHROMIUM=<path>  SPEED (default: the page's, 4)  REST_S (default 0)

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
const SPEED = process.env.SPEED ? Number(process.env.SPEED) : null;
const REST_S = Number(process.env.REST_S ?? 0);
const server = await serve(site, { port: 0 });
const base = `http://127.0.0.1:${server.address().port}/bramble/`;
const executablePath = process.env.CHROMIUM ?? (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : undefined);
const browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
const viewport = { width: 1360, height: 1600 };
const context = await browser.newContext({ viewport });

let failed = 0;
const check = (ok, what, detail = '') => {
  console.log(`[${ok ? 'pass' : 'FAIL'}] ${what}${detail ? ` ${detail}` : ''}`);
  if (!ok) failed += 1;
};
const t0 = performance.now();
const wall = () => Math.round(performance.now() - t0);
/** Each page's errors, by its name. */
const errors = {};
async function open(name, query, ctx = context) {
  const page = await ctx.newPage();
  errors[name] = [];
  page.on('pageerror', (e) => errors[name].push(e.message));
  page.on('console', (m) => {
    if (m.type() === 'error') errors[name].push(m.text());
  });
  await page.goto(`${base}?${query}${SPEED ? `&speed=${SPEED}` : ''}`);
  return page;
}
const state = (p) => p.evaluate(() => window.bramble?.tabs?.() ?? null);
const view = (p) => p.evaluate(() => window.bramble?.view?.() ?? null);
const line = (p) => p.evaluate(() => document.getElementById('tabs-line')?.textContent ?? null);
/** Waits until `pred()` answers a value other than false or null; answers it, or null after `ms`. */
async function until(pred, ms) {
  const end = performance.now() + ms;
  for (;;) {
    const v = await pred();
    if (v) return v;
    if (performance.now() > end) return null;
    await new Promise((r) => setTimeout(r, 250));
  }
}
const finish = async () => {
  for (const [name, es] of Object.entries(errors)) check(es.length === 0, `no page errors in the ${name} page`, es.slice(0, 5).join(' | '));
  console.log(`${wall()} ms wall`);
  await browser.close();
  server.close();
  console.log(failed ? `${failed} checks failed` : 'all checks passed');
  process.exit(failed ? 1 : 0);
};
/** The boxes a page made, with their node ids. */
const madeBoxes = (v) => v.boxes.filter((x) => x.power !== 'absent' && x.node);
/** Waits until every box of every page lists every box of all of them and sees it up; answers the views and the node ids. */
async function oneMesh(ps, count, ms) {
  return until(async () => {
    const vs = await Promise.all(ps.map(view));
    const each = vs.map(madeBoxes);
    if (each.some((b) => b.length === 0)) return null;
    const all = each.flat();
    if (all.length < count) return null;
    const nodes = all.map((x) => x.node);
    if (!all.every((x) => nodes.every((n) => x.members.includes(n)))) return null;
    // `up` said: a box holds every member down until it first hears its heartbeat, and says so only then.
    if (!all.every((x) => all.every((o) => o === x || x.health[o.node] === 'up'))) return null;
    return { vs, nodes };
  }, ms);
}
/** Links two pages met by hand: each envelope copied into the other's field, as a person would. */
async function byHand(offerer, answerer, ms) {
  const copy = async (from, to) => {
    const text = await from.evaluate(() => document.querySelector('#tabs textarea[readonly]')?.value ?? '');
    if (!text) return false;
    await to.fill('#tabs textarea:not([readonly])', text);
    await to.click('#tabs button');
    return true;
  };
  return until(async () => {
    const [a, b] = [await state(offerer), await state(answerer)];
    if (!a || !b) return null;
    if (a.state === 'open' && b.state === 'open') return { a, b };
    if (a.state === 'meeting' && (await copy(offerer, answerer))) await new Promise((r) => setTimeout(r, 300));
    if (b.envelope) await copy(answerer, offerer);
    return null;
  }, ms);
}

/** A page's run's Worker, reached through the page's own session (as the page check reaches it): its heap after a collection, MiB. */
async function workerOf(page) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Performance.enable');
  const workers = [];
  const replies = new Map();
  let next = 1;
  cdp.on('Target.attachedToTarget', (e) => e.targetInfo.type === 'worker' && workers.push(e.sessionId));
  cdp.on('Target.detachedFromTarget', (e) => {
    const i = workers.indexOf(e.sessionId);
    if (i >= 0) workers.splice(i, 1);
  });
  cdp.on('Target.receivedMessageFromTarget', (e) => {
    const m = JSON.parse(e.message);
    if (m.id !== undefined && replies.has(m.id)) {
      replies.get(m.id)(m.result ?? null);
      replies.delete(m.id);
    }
  });
  await cdp.send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: false });
  const inWorker = (sessionId, method) =>
    new Promise((resolve) => {
      const id = next++;
      replies.set(id, resolve);
      cdp.send('Target.sendMessageToTarget', { sessionId, message: JSON.stringify({ id, method, params: {} }) }).catch(() => resolve(null));
      setTimeout(() => replies.has(id) && (replies.delete(id), resolve(null)), 60_000);
    });
  return {
    /** The page's heap and the Worker's, after a collection, MiB. */
    heaps: async () => {
      await cdp.send('HeapProfiler.collectGarbage');
      const { metrics } = await cdp.send('Performance.getMetrics');
      const page = (metrics.find((x) => x.name === 'JSHeapUsedSize')?.value ?? 0) / 2 ** 20;
      const w = workers.at(-1);
      let worker = null;
      if (w) {
        await inWorker(w, 'HeapProfiler.collectGarbage');
        const u = await inWorker(w, 'Runtime.getHeapUsage');
        worker = u ? u.usedSize / 2 ** 20 : null;
      }
      return { page: +page.toFixed(2), worker: worker === null ? null : +worker.toFixed(1) };
    },
  };
}

// ======== one context, met through a BroadcastChannel ========
const host = await open('host', 'tabs=host&seed=1&room=check');
const join = await open('join', 'tabs=join&seed=2&room=check&keep=1');
const hostWorker = await workerOf(host);
const joinWorker = await workerOf(join);

// ---- 1. the link ----
const opened = await until(async () => {
  const [a, b] = [await state(host), await state(join)];
  return a?.state === 'open' && b?.state === 'open' ? { a, b } : null;
}, 120_000);
check(opened !== null, 'both tabs link (a BroadcastChannel meeting, an RTCPeerConnection, two data channels)', opened ? `(host open at ${opened.a.opened} ms, join at ${opened.b.opened} ms of each page; pair ${JSON.stringify(opened.b.pair)})` : JSON.stringify([await state(host), await state(join)]));
if (!opened) await finish();
const linkedAt = wall();
const crossed = await until(async () => {
  const [a, b] = [await state(host), await state(join)];
  return a.sent > 0 && a.received > 0 && b.sent > 0 && b.received > 0 ? { a, b } : null;
}, 60_000);
check(crossed !== null, 'frames cross both ways', crossed ? `(host out ${crossed.a.sent} in ${crossed.a.received}; join out ${crossed.b.sent} in ${crossed.b.received})` : '');
const grounds = await Promise.all([host, join].map((p) => p.evaluate(() => ({ seed: window.bramble.seed(), world: window.bramble.world, init: window.bramble.tabsInit() }))));
console.log(`  seeds ${grounds[0].seed} and ${grounds[1].seed}; labels ${grounds[0].world.sites.map((s) => s.label)} and ${grounds[1].world.sites.map((s) => s.label)}; outside addresses ${grounds[0].init.ground.outer} and ${grounds[1].init.ground.outer}`);
check(grounds[0].seed !== grounds[1].seed && grounds[0].world.sites[0].label !== grounds[1].world.sites[0].label && grounds[0].init.ground.outer[0] !== grounds[1].init.ground.outer[0] && grounds[0].init.ground.system[0] !== grounds[1].init.ground.system[0], 'the two tabs are two grounds: other seeds, labels, outside and system addresses');

// ---- 2. one mesh ----
const START = 3;
const meshed = await oneMesh([host, join], 2 * START, 240_000);
check(meshed !== null, 'every box of each tab lists every box of the other, and sees it up', meshed ? `(${meshed.nodes.length} members, ${wall() - linkedAt} ms of wall time after the link opened; the joining tab's boxes' clock at ${Math.round(meshed.vs[1].now)} ms)` : '');
if (!meshed) await finish();

// ---- 3. one map ----
const oneMap = await until(async () => {
  const [a, b] = [await view(host), await view(join)];
  const ds = [...a.boxes, ...b.boxes].filter((x) => x.power === 'on' && x.member).map((x) => x.mapDigest);
  return ds.length >= 2 * START && ds.every((d) => d && d === ds[0]) ? ds[0] : null;
}, 120_000);
check(oneMap !== null, 'every box of both tabs reports one shared map (the same digest)', oneMap ? `(${oneMap.slice(0, 16)}…)` : '');

// ---- 4. the app across them, and a box added where the mesh is not hosted ----
const replicas = await until(async () => {
  const [a, b] = [await view(host), await view(join)];
  const ready = (v) => v.boxes.filter((x) => x.replica === 'ready').map((x) => x.name);
  return ready(a).length > 0 && ready(b).length > 0 ? { a: ready(a), b: ready(b) } : null;
}, 180_000);
check(replicas !== null, 'the app runs a replica in each tab', replicas ? `(host: ${replicas.a.join(', ')}; joining: ${replicas.b.join(', ')})` : '');
const note = async (p, text) => {
  await p.fill('#note-text', text);
  await p.click('#add', { timeout: 120_000 });
};
await note(host, 'From the host tab');
await note(join, 'From the joining tab');
const boards = await until(async () => {
  const [a, b] = [await view(host), await view(join)];
  const texts = (v) => v.boards.flatMap((x) => (x ? x.notes.map((n) => n.text) : []));
  const all = [texts(a), texts(b)];
  return all.every((t) => t.includes('From the host tab') && t.includes('From the joining tab')) ? all : null;
}, 180_000);
check(boards !== null, 'a note added in each tab is on the board in the other', boards ? `(${boards.map((t) => t.length).join(' and ')} notes listed)` : '');
const added = (await join.evaluate(() => window.bramble.world.boxes.findIndex((b) => b.added)));
await join.evaluate((i) => window.bramble.act({ kind: 'add', box: i }), added);
await until(async () => (await view(join)).boxes[added].node, 60_000);
await join.evaluate((i) => window.bramble.act({ kind: 'invite', box: i }), added);
const seven = await oneMesh([host, join], 2 * START + 1, 180_000);
const addedNode = (await view(join)).boxes[added].node;
const seenBy = async (p) => (await view(p)).boxes.filter((x) => x.power === 'on' && x.member).map((x) => `${x.name}: health ${x.health[addedNode] ?? 'none'}, path ${x.paths[addedNode] ?? 'none'}, lists it ${x.members.includes(addedNode)}`);
check(seven !== null, 'a box added in the joining tab and invited there joins the host’s mesh, and every box sees it up', seven ? `(${seven.nodes.length} members)` : JSON.stringify({ added: addedNode?.slice(0, 8), host: await seenBy(host), join: await seenBy(join), its: (await view(join)).boxes[added] }));

// What the channel lost: frames one tab sent that the other did not receive (unordered, never retransmitted).
{
  const [a, b] = [await state(host), await state(join)];
  console.log(`  frames host → join: sent ${a.sent}, received ${b.received}; join → host: sent ${b.sent}, received ${a.received}; dropped before sending: host ${a.dropped}, join ${b.dropped} (counts read a moment apart: a few in flight)`);
  console.log(`  frame sizes: largest sent host ${a.largest}, join ${b.largest} bytes; over 1,150 bytes (two datagrams): host ${a.overChunk} of ${a.sent}, join ${b.overChunk} of ${b.sent}`);
  for (const [role, p] of [['host', host], ['join', join]]) console.log(`  ${role}'s link as the browser counted it: ${JSON.stringify(await p.evaluate(() => window.bramble.tabsStats()))}`);
}

// ---- 5. rest: both pages left alone, linked ----
if (REST_S > 0) {
  const sample = async () => {
    const out = {};
    for (const [role, p, w] of [['host', host, hostWorker], ['join', join, joinWorker]]) {
      const heaps = await w.heaps();
      const m = await p.evaluate(() => window.bramble.memoryLog().at(-1)?.memory ?? null);
      const s = await state(p);
      out[role] = { pageMib: heaps.page, workerMib: heaps.worker, simulatorMib: m ? +(m.simulator / 2 ** 20).toFixed(1) : null, devicesMib: m ? +(m.devices / 2 ** 20).toFixed(1) : null, journalLost: m?.journalLost ?? null, sent: s.sent, received: s.received };
    }
    return out;
  };
  console.log(`  at rest, linked, 0 s: ${JSON.stringify(await sample())}`);
  const minutes = Math.max(1, Math.round(REST_S / 60));
  for (let k = 1; k <= minutes; k++) {
    await new Promise((r) => setTimeout(r, (REST_S * 1000) / minutes));
    console.log(`  at rest, linked, ${Math.round((k * REST_S) / minutes)} s: ${JSON.stringify(await sample())}`);
  }
}

// ---- 6. the replay ----
const replay = await join.evaluate(async () => {
  const done = await window.bramble.finish();
  if (!done || !done.edge) return { error: 'no run, or no edge' };
  if (!done.edge.injected) return { error: 'the run did not keep the frames it put in' };
  const r = await window.bramble.replay(window.bramble.seed(), done.applied, done.step, 600_000, undefined, undefined, { tabs: window.bramble.tabsInit(), injected: done.edge.injected });
  return { live: done.digest, entries: done.entries, step: done.step, replay: r.digest ?? null, replayEntries: r.entries ?? null, error: r.error ?? null, frames: done.edge.in, out: done.edge.out, dropped: done.edge.dropped, kept: done.edge.injected.length };
});
check(replay.live && replay.live === replay.replay, 'a replay of the joining tab (asked to keep its frames) from its seed, ground, actions and the frames it put in gives the same journal', JSON.stringify(replay));

// ---- 7. the joining tab gone, and another in its place ----
const joinNodes = madeBoxes(await view(join)).map((x) => x.node);
await join.close();
const down = await until(async () => {
  const v = await view(host);
  const on = v.boxes.filter((x) => x.power === 'on' && x.member);
  return on.length > 0 && on.every((x) => joinNodes.every((n) => x.health[n] === 'down')) ? v : null;
}, 180_000);
check(down !== null, 'the joining tab closed: every box of the host marks its boxes down', down ? `(the host's boxes' clock at ${Math.round(down.now)} ms)` : await host.evaluate((ns) => { const v = window.bramble.view(); const ls = window.bramble.lines().filter((l) => l.kind === 'health' && ns.includes(l.f.node)); return JSON.stringify({ health: v.boxes.map((b) => ns.map((n) => `${n.slice(0, 8)}=${b.health[n] ?? 'none'}`)), joined: ns.map((n) => n.slice(0, 8)), last: ls.slice(-12).map((l) => `${Math.round(l.at)} ${l.device} ${l.f.node.slice(0, 8)} ${l.f.state}`) }); }, joinNodes));
const gone = await until(async () => {
  const [s, l] = [await state(host), await line(host)];
  return s.state === 'closed' && /joining tab is gone/.test(l) && l.includes(`${joinNodes.length} down`) ? l : null;
}, 60_000);
check(gone !== null, 'the host’s line says the joining tab is gone and its boxes are down', `(${gone ?? (await line(host))})`);
const again = await open('join-again', 'tabs=join&seed=3&room=check');
const againLinked = await until(async () => (await state(again))?.state === 'open' && (await state(host)).state === 'open', 120_000);
const againMesh = againLinked ? await until(async () => {
  const [h, a] = [await view(host), await view(again)];
  const fresh = madeBoxes(a);
  const hs = h.boxes.filter((x) => x.power === 'on' && x.member);
  return fresh.length >= START && fresh.every((x) => x.member) && hs.every((x) => fresh.every((f) => x.members.includes(f.node) && x.health[f.node] === 'up')) ? fresh.length : null;
}, 240_000) : null;
check(againLinked && againMesh !== null, 'a joining tab opened again links to the same host, and its boxes join with new invites', `(${againMesh ?? 0} boxes)`);
await again.close();

// ---- 8. a page without the switch ----
const plainPage = await context.newPage();
errors.plain = [];
plainPage.on('pageerror', (e) => errors.plain.push(e.message));
const asked = [];
plainPage.on('request', (r) => asked.push(new URL(r.url()).pathname));
await plainPage.goto(base);
await plainPage.waitForFunction(() => document.body.dataset.state === 'running', null, { timeout: 300_000 });
await plainPage.waitForTimeout(2_000);
const linkFiles = asked.filter((p) => /\/(tabs|ground|edge)\.js$/.test(p));
const plainState = await plainPage.evaluate(() => ({ tabs: window.bramble.tabs(), section: document.getElementById('tabs') !== null, labels: window.bramble.world.sites.map((s) => s.label) }));
check(linkFiles.length === 0 && plainState.tabs === null && !plainState.section && plainState.labels.join() === 'home,cabin', 'a page without the switch fetches none of the link’s code, makes no link and shows nothing of it', `(${asked.length} requests; link files ${JSON.stringify(linkFiles)}; labels ${plainState.labels})`);
await plainPage.close();
await host.close();
await context.close();

// ======== two contexts that share nothing, met by hand ========
const ctxA = await browser.newContext({ viewport });
const ctxB = await browser.newContext({ viewport });
const handHost = await open('hand-host', 'tabs=host&seed=4&meet=hand', ctxA);
const handJoin = await open('hand-join', 'tabs=join&seed=5&meet=hand', ctxB);
const handOpened = await byHand(handJoin, handHost, 120_000);
check(handOpened !== null, 'two pages in two browser contexts link by envelopes copied by hand', handOpened ? `(pair ${JSON.stringify(handOpened.a.pair)})` : JSON.stringify([await state(handJoin), await state(handHost)]));
const handMesh = handOpened ? await oneMesh([handHost, handJoin], 2 * START, 240_000) : null;
check(handMesh !== null, 'their boxes are one mesh, every box up', handMesh ? `(${handMesh.nodes.length} members)` : '');
// The host gone: the joining tab's boxes mark the host's down, and its line says what to do.
const hostNodes = madeBoxes(await view(handHost)).map((x) => x.node);
await handHost.close();
const hostGone = await until(async () => {
  const [v, s, l] = [await view(handJoin), await state(handJoin), await line(handJoin)];
  const on = v.boxes.filter((x) => x.power === 'on' && x.member);
  return s.state === 'closed' && /host tab is gone/.test(l) && on.length > 0 && on.every((x) => hostNodes.every((n) => x.health[n] === 'down')) ? l : null;
}, 180_000);
check(hostGone !== null, 'the host tab closed: the joining tab’s boxes mark its boxes down, and its line says to reload once the host is back', `(${hostGone ?? (await line(handJoin))})`);
const before = await state(handJoin);
await Promise.all([handJoin.waitForNavigation({ timeout: 60_000 }), handJoin.click('#reset')]);
const restarted = await until(async () => {
  const s = await state(handJoin);
  return s && s.state === 'meeting' && s.sent === 0 && s.posted !== null ? s : null;
}, 60_000);
check(restarted !== null, '“Start over” in a linked tab loads it again: a new run, offering again', restarted ? `(the old link had sent ${before.sent} frames; the new one is offering, seed ${restarted.seed} as the page’s address gives it)` : JSON.stringify(await state(handJoin)));
await finish();
