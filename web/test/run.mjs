// The playground's check, in headless Chromium (decisions 0027, 0029 and 0032): serve dist/, open
// the page and use it as a person would, reading only what the page shows and what it reports of
// the run. The world is two places: Shed and Barn at home, Attic at the cabin, a place for a
// fourth; the noticeboard on two replicas, and a front per place that a visitor reaches by the
// name `noticeboard.local`, with nothing configured but an address.
//
//   1. It loads and starts the boxes and the noticeboard live at the default pace (four to one):
//      every box a member, a replica at each place, each place's way in held by one box, and the
//      visitor at home served by name. The machine room (decision 0038) opens below, on Wiring:
//      the way in drawn on the box whose front-holder lines say it holds it, at the address its
//      front-take gave; the replicas at the addresses their replica-start gave; a box's app subnet
//      as its appnet-net said; a pair tunnel wherever a box's path line says it reaches the other
//      place. In shed's console, `members` (not one of its commands) and `map` are typed and
//      answered by the node, each an action of the run; the owner's `invite` is refused by the
//      page. Every file
//      the Components list has the SHA-256 of the bytes xtask staged and the page serves, and the
//      composed node's interface and plugs are those staged.
//   2. A note is written and added at home: the board shows it, copied, and the shelf shows it on
//      two boxes; a visitor at the cabin sees it too.
//   3. With the packet tail on screen, the plug of the box holding home's way in is pulled: the
//      way in moves to the other home box (the story says so, from its `front-take`), every look
//      begun 8 s after the pull is answered at the same address, the others suspect the box and
//      mark it down, every note has two copies on boxes that are on. The tail lists a request
//      that was retried or waited; following it shows the unanswered attempt, and "watch it on
//      the shelf" lights the cables it crossed. The Wiring draws the way in on its new holder and
//      the box off, whose console takes nothing. In Packets a frame shows its layers and bytes,
//      and the visitor's cable is saved as a pcap-ng file: read strictly, it holds the followed
//      request's frames at their numbers and instants (and `capinfos` reads it, where installed).
//   4. It is plugged back in, and `objects` is typed to it as it starts: answered once it has
//      booted. It returns with its disk, every box reports one view; 30 s on, the
//      run keeps its pace and the requests are answered (but for one in flight when the way in
//      moved back: decision 0030, finding 1).
//   5. The cabin is cut off: home is served by home; a note added at home is on home's board;
//      the visitor moves to the cabin, whose board does not have it; a note added at the cabin is
//      shown not yet copied; the link is put back: every box reports one view, both boards list
//      every note, copied, and the story says the notes caught up. While apart the Wiring draws
//      the uplink cut and no tunnel between the places; after the join, the tunnels again.
//   6. A box's network cable is pulled (it keeps power): the others mark it down, home's way in
//      stays where it is; it is put back and every box reports one view. Every request at home
//      sent after the run carried the pull out is answered (but for a 503 in the second after the
//      cable's return); one already sent to a replica on that box is lost, and only counted.
//   7. A fourth box is added at the cabin and invited: it joins, and every box lists it.
//   8. Every box at the cabin is switched off: the cabin's visitor is told the noticeboard cannot
//      be reached there, and home's is not affected. They are switched back on.
//   9. The story said each of these, each line from a line of the run. No page errors; a replay
//      of the same seed and the same actions, in a Worker of its own, gives the same journal (its
//      digest at the same step) and types the machine room's lines at the same steps, answered
//      the same; a box started again 1 ms after a whole even second boots, at
//      each instant one faulted at (decision 0032, finding 8), in a page of its own (each start
//      booted, or refused in the simulator's words, or not booted when the replay ended); a start
//      the simulator refuses (made to fail in a page of its own) shows the box off with its words
//      and the refusal in the console, and plugged in again the box boots; and replayed on to 305 s
//      the boxes' clock still moves. The replays run last, after the live run is ended.
//
// Before the replays, with REST_S set, the Terminal is opened and used once and the page is left
// alone that many wall seconds at the default pace with the shelf on screen and the machine room
// open (on Wiring, then on Packets; REST_DRAWER=0: closed, and no Terminal). Each minute it prints
// the page's own memory (the main thread's heap after a collection, its DOM nodes, what it keeps
// of the run), the simulator's and the devices' memories, the run Worker's heap after a collection
// and the renderer's resident memory. The page's own must stay flat, and after the first WARM_MIN
// minutes so must the simulator, the devices and the Worker, each within its ceiling (decision
// 0041), and the run must have read every journal entry. At the end the tail is brought on screen
// again: it shows new frames, and a request begun after the rest is followed to its journey.
//
//   node test/run.mjs     CHROMIUM=<path>  SPEED (default: the page's, 4)  REST_S (default 0)  SHOT=<png path>

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

import { serve } from '../scripts/serve.mjs';
import { site } from '../scripts/site.mjs';

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
if (!fs.existsSync(path.join(site, 'main.js'))) {
  console.error('dist/ is not built: run `pnpm run build` first');
  process.exit(2);
}
const SPEED = process.env.SPEED ? Number(process.env.SPEED) : null;
const PACE = SPEED ?? 4;
const REST_S = Number(process.env.REST_S ?? 0);
/** Whether the rest is taken with the machine room open (Wiring, then Packets): REST_DRAWER=0 takes it closed. */
const REST_DRAWER = process.env.REST_DRAWER !== '0';
/**
 * The rest's warm-up, in minutes (the captures' rings fill), and what may grow after it (decision
 * 0041, from its 30-minute rest at four to one, four boxes, the machine room open and the
 * Terminal used once): the simulator grew 3.1 MiB in one step, when Packets first had the run copy
 * every cable's ring, and nothing else; the devices 0.2 MiB; the run Worker's heap after a
 * collection 0.9 MiB, slowly. Each ceiling is about twice the measure or more; the simulator's
 * and the devices' hold however long the rest, the Worker's is for a rest of about that length.
 */
const WARM_MIN = 5;
const REST_SIM_MIB = 6;
const REST_DEVICES_MIB = 4;
const REST_WORKER_MIB = 8;
/** Whether the rest opened and used the Terminal (it does with the machine room open). */
let terminalUsed = false;
const SHOT = process.env.SHOT;
const server = await serve(site, { port: 0 });
const url = `http://127.0.0.1:${server.address().port}/bramble/${SPEED ? `?speed=${SPEED}` : ''}#playground`;
const executablePath = process.env.CHROMIUM ?? (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : undefined);
const browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
// Tall enough that the shelf and the packet tail are both on screen: the run reads the cables'
// captures only while the tail is seen.
const page = await browser.newPage({ viewport: { width: 1360, height: 3200 } });
const cdp = await page.context().newCDPSession(page);
await cdp.send('Performance.enable');
const errors = [];
/** Every URL the page asked for: a run that never opens the Terminal fetches nothing of it (decision 0039). */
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

function chromiumRss() {
  try {
    const out = execFileSync('ps', ['-eo', 'rss=,args='], { encoding: 'utf8' });
    let kb = 0;
    let renderer = 0;
    for (const line of out.split('\n')) {
      const m = line.trim().match(/^(\d+)\s+(.*)$/);
      if (!m || !/chrom/i.test(m[2])) continue;
      kb += Number(m[1]);
      if (/--type=renderer/.test(m[2])) renderer = Math.max(renderer, Number(m[1]));
    }
    return { totalMb: Math.round(kb / 1024), rendererMb: Math.round(renderer / 1024) };
  } catch {
    return null;
  }
}
/** The page's own memory: the main thread's JavaScript heap after a collection, its DOM nodes and listeners, and what it keeps of the run. */
async function pageMemory() {
  await cdp.send('HeapProfiler.collectGarbage');
  const { metrics } = await cdp.send('Performance.getMetrics');
  const m = Object.fromEntries(metrics.map((x) => [x.name, x.value]));
  const kept = await page.evaluate(() => window.bramble.kept());
  return { heapMb: +(m.JSHeapUsedSize / 2 ** 20).toFixed(2), nodes: m.Nodes, listeners: m.JSEventListeners, kept };
}
// The run's Worker, through the page's session (not flattened): its JavaScript heap, where the
// host kit runs the devices' runtime (decision 0041: codelib-web 0.1.3 frees what each stream,
// future and copy left there).
const workers = [];
const workerReplies = new Map();
let workerMsg = 1;
cdp.on('Target.attachedToTarget', (e) => {
  if (e.targetInfo.type === 'worker') workers.push(e.sessionId);
});
cdp.on('Target.detachedFromTarget', (e) => {
  const i = workers.indexOf(e.sessionId);
  if (i >= 0) workers.splice(i, 1);
});
cdp.on('Target.receivedMessageFromTarget', (e) => {
  const m = JSON.parse(e.message);
  if (m.id !== undefined && workerReplies.has(m.id)) {
    workerReplies.get(m.id)(m.result ?? null);
    workerReplies.delete(m.id);
  }
});
await cdp.send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: false });
const inWorker = (sessionId, method, params = {}) =>
  new Promise((resolve) => {
    const id = workerMsg++;
    workerReplies.set(id, resolve);
    cdp.send('Target.sendMessageToTarget', { sessionId, message: JSON.stringify({ id, method, params }) }).catch(() => resolve(null));
    setTimeout(() => workerReplies.has(id) && (workerReplies.delete(id), resolve(null)), 60_000);
  });
/** The run's Worker's JavaScript heap after a collection, MiB (the newest Worker the page started); null if it cannot be read. */
async function workerHeap() {
  const w = workers.at(-1);
  if (!w) return null;
  await inWorker(w, 'HeapProfiler.collectGarbage');
  const u = await inWorker(w, 'Runtime.getHeapUsage');
  return u ? +(u.usedSize / 2 ** 20).toFixed(1) : null;
}

let failed = 0;
const check = (ok, what, detail = '') => {
  console.log(`[${ok ? 'pass' : 'FAIL'}] ${what}${detail ? ` ${detail}` : ''}`);
  if (!ok) failed += 1;
};
const view = () => page.evaluate(() => window.bramble.view());
const t0 = performance.now();
const wall = () => Math.round(performance.now() - t0);
/** Waits until `pred(view)` holds, reading the view every 100 ms; answers the view, or null after `ms`. */
async function until(what, pred, ms = 120_000) {
  const end = performance.now() + ms;
  for (;;) {
    const v = await view();
    // The run itself failed (the network faulted): nothing after it can be checked, and its digest
    // would never come. Say so with what a replay needs (the seed and the actions), and end.
    if (v?.errors?.length) {
      check(false, `the run failed while waiting for: ${what}`, `(${v.errors.join('; ')})`);
      console.log(`  the run failed at the boxes' clock ${Math.round(v.now)} ms; seed ${await page.evaluate(() => window.bramble.seed())}; actions for a replay: ${JSON.stringify(v.applied)}`);
      console.log(`  incarnations raised: ${JSON.stringify(v.incarnations)}`);
      console.log(`  story so far:\n  ${v.story.slice(-10).map((s) => `${Math.round(s.at)} ${s.head} [${s.cause}]`).join('\n  ')}`);
      await browser.close();
      server.close();
      console.log(`${failed} check(s) failed`);
      process.exit(1);
    }
    if (v && pred(v)) {
      console.log(`-- ${what}: at ${wall()} ms wall, the boxes' clock ${Math.round(v.now)} ms; simulator ${Math.round((v.memory?.simulator ?? 0) / 2 ** 20)} MiB; captures read ${Math.round((v.memory?.frames?.total ?? 0) / 2 ** 20)} MiB in ${v.memory?.frames?.reads ?? 0} reads; chromium ${JSON.stringify(chromiumRss())}`);
      return v;
    }
    if (performance.now() > end) {
      check(false, `${what}: timed out after ${ms} ms`);
      const last = v?.story?.slice(-14).map((s) => `${Math.round(s.at)} ${s.head} ${s.detail} [${s.cause}]`).join('\n  ');
      console.log(`  story so far:\n  ${last}`);
      console.log(`  boxes: ${v?.boxes.map((b) => `${b.name}: ${b.status}, notes ${b.notes.length}`).join(', ')}; way ${JSON.stringify(v?.way)}`);
      console.log(`  boards: ${JSON.stringify(v?.boards)}; run errors: ${JSON.stringify(v?.errors)}; page errors: ${JSON.stringify(errors.slice(0, 3))}`);
      console.log(`  last requests: ${JSON.stringify(v?.visits.slice(-6))}`);
      const quiet = /^(reply|http|changed|digest|ingress|endpoint-live|route-added|router-programmed|appnet-net|listening|stats|memory|tunnel)$/;
      const lines = await page.evaluate(() => window.bramble.lines());
      // A box that raised its incarnation (a restart the others had not seen end): what decision
      // 0029's finding 7 needs, printed whole.
      console.log(`  incarnations raised: ${JSON.stringify(v?.incarnations ?? [])}`);
      console.log(`  the boxes' last lines:\n  ${lines.filter((l) => !quiet.test(l.kind) && l.rec === 'out').slice(-40).map((l) => `${Math.round(l.at)} ${l.device} ${l.kind} ${JSON.stringify(l.f).slice(0, 200)}`).join('\n  ')}`);
      const slow = await page.evaluate(() => window.bramble.slow());
      console.log(`  the page read the last step ${slow.lag} ms after the run posted it; slow steps: ${slow.slow.length}`);
      if (process.env.STOP_ON_FAIL) {
        await browser.close();
        process.exit(1);
      }
      return null;
    }
    await new Promise((r) => setTimeout(r, 100));
  }
}
const heads = (v) => v.story.map((s) => s.head);
const T = (s) => s.charAt(0).toUpperCase() + s.slice(1);
const said = (v, re, after = -1) => v.story.find((s) => re.test(s.head) && s.at > after);
/** The page draws the view at its next animation frame: wait two, so what is read is what the view said. */
const drawn = () => page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
/** What each card on the shelf shows: status line, its notes count and whether it holds the way in. */
const cards = async () => {
  await drawn();
  return page.evaluate(() =>
    [...document.querySelectorAll('#cards .card')].map((c) => ({
      status: c.dataset.status,
      off: c.classList.contains('off'),
      notes: Number(c.querySelector('.chip[data-kind="notes"]')?.dataset.count ?? 0),
      way: c.querySelector('.chip[data-kind="way"]')?.dataset.state === 'held',
    })),
  );
};
/** The notes the visitor's pane lists now. */
const listed = async () => {
  await drawn();
  return page.evaluate(() => [...document.querySelectorAll('#page .notes li')].map((li) => ({ id: li.dataset.id, copied: li.dataset.copied === 'true', apart: li.dataset.apart === 'true', text: li.querySelector('.nt')?.textContent ?? '' })));
};
/**
 * Waits until the pane lists what `pred` asks of its notes (the pane shows the latest answer at
 * the visitor's place, which a request that just failed can replace for a look); answers the list.
 */
async function paneLists(pred, ms = 20_000) {
  const end = performance.now() + ms;
  for (;;) {
    const l = await listed();
    if (pred(l) || performance.now() > end) return l;
    await new Promise((r) => setTimeout(r, 100));
  }
}
const present = (v) => v.boxes.filter((b) => b.power !== 'absent');
const ok = (q) => q.status >= 200 && q.status < 300;
const sentAt = (q) => q.at - q.elapsedMs;
const onBoard = (v, s, id, copied = true) => !!v.boards[s]?.notes.some((n) => n.id === id && (!copied || n.copied));
/** Adds a note through the form; answers its id once the run has carried it out. */
async function addNote(text) {
  const before = (await view()).sent.length;
  await page.fill('#note-text', text);
  await page.click('#add');
  const v = await until(`the note "${text}" is sent`, (x) => x.sent.length > before && x.sent.at(-1).text === text, 30_000);
  return v?.sent.at(-1).id ?? null;
}
async function stand(s) {
  await page.click(`#where button[data-s="${s}"]`);
  return (await until(`the visitor stands at ${s === 0 ? 'home' : 'the cabin'}`, (x) => x.visitorAt === s, 30_000))?.now ?? 0;
}

// ---- the machine room (decision 0038) ----
const escRe = (s) => s.replace(/[.*+?^$()|[\]\\/{}]/g, '\\$&');
/**
 * Reads a pcap-ng file strictly, as the format says and apart from the page's own reader: a
 * Section Header Block first (little-endian), every block's length a multiple of four and repeated
 * at its end, Interface Description Blocks (Ethernet, a snap length, a name), Enhanced Packet
 * Blocks of known interfaces, each kept no longer than its interface's snap length or its own
 * length, and, for a capture that keeps only its newest packets, an Interface Statistics Block per
 * interface at the end, after every packet (decision 0041: `isb_osdrop`, the packets that end
 * dropped from the head). Answers the packets, numbered from the dropped ones, or the first thing
 * wrong.
 */
function readPcapng(buf) {
  const v = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  const ifaces = [];
  const packets = [];
  let dropped = 0;
  let stats = 0;
  let at = 0;
  const opts = (from, to) => {
    const o = new Map();
    while (from + 4 <= to) {
      const code = v.getUint16(from, true);
      const len = v.getUint16(from + 2, true);
      if (code === 0) break;
      o.set(code, buf.subarray(from + 4, from + 4 + len));
      from += 4 + ((len + 3) & ~3);
    }
    return o;
  };
  if (buf.length < 28 || v.getUint32(0, true) !== 0x0a0d0d0a || v.getUint32(8, true) !== 0x1a2b3c4d) return { error: 'no section header block, little-endian, first' };
  while (at < buf.length) {
    if (at + 12 > buf.length) return { error: `a block cut short at ${at}` };
    const type = v.getUint32(at, true);
    const len = v.getUint32(at + 4, true);
    if (len < 12 || len % 4 !== 0 || at + len > buf.length || v.getUint32(at + len - 4, true) !== len) return { error: `block at ${at}: length ${len} not repeated or not a multiple of four` };
    if (type === 1) {
      const name = opts(at + 16, at + len - 4).get(2);
      ifaces.push({ linktype: v.getUint16(at + 8, true), snaplen: v.getUint32(at + 12, true), name: name ? Buffer.from(name).toString() : '' });
    } else if (type === 5) {
      if (v.getUint32(at + 8, true) >= ifaces.length) return { error: `statistics of an unknown interface at ${at}` };
      const d = opts(at + 20, at + len - 4).get(7);
      if (d) dropped += Number(Buffer.from(d).readBigUInt64LE(0));
      stats += 1;
    } else if (type === 6) {
      if (stats > 0) return { error: `a packet block after the statistics, at ${at}` };
      const iface = v.getUint32(at + 8, true);
      const caplen = v.getUint32(at + 20, true);
      const orig = v.getUint32(at + 24, true);
      const ifc = ifaces[iface];
      if (!ifc || caplen > orig || (ifc.snaplen && caplen > ifc.snaplen) || at + 28 + caplen > at + len - 4) return { error: `packet block at ${at}: interface ${iface}, ${caplen} of ${orig} bytes` };
      const ts = (BigInt(v.getUint32(at + 12, true)) << 32n) | BigInt(v.getUint32(at + 16, true));
      packets.push({ n: packets.length, iface, ts, caplen, orig, data: buf.subarray(at + 28, at + 28 + caplen) });
    } else if (type === 0x0a0d0d0a && at !== 0) return { error: 'a second section' };
    at += len;
  }
  if (ifaces.length === 0 || ifaces.some((i) => i.linktype !== 1)) return { error: 'no Ethernet interface' };
  if (stats > 0 && stats !== ifaces.length) return { error: `${stats} statistics blocks for ${ifaces.length} interfaces` };
  // The packets are numbered from those dropped before the first kept, which the end says.
  for (const p of packets) p.n += dropped;
  return { ifaces, packets, dropped, stats };
}
const drawerState = () => page.evaluate(() => window.bramble.drawer());
/** Opens the drawer (on `tab`, if given): it docks to the bottom of the window. */
async function openDrawer(tab) {
  // Through the page's hook, not the opener: the opener opens the Terminal, its first tab, and
  // this run never opens it (test/terminal.mjs does).
  const st = await drawerState();
  if (!st?.open) await page.evaluate((t) => window.bramble.show(t), tab ?? (st?.tab === 'sh' ? 'map' : st?.tab ?? 'map'));
  if (tab) await page.click(`#mrTab-${tab}`);
  await drawn();
  await page.waitForTimeout(300);
}
/** Closes it: the shelf's tail lies under it in this tall window. */
async function closeDrawer() {
  if ((await drawerState())?.open) await page.click('#mrClose');
  await drawn();
}
/** What the Wiring draws now: which box holds a way in, the replicas, the tunnels and links, the cut wires. */
const wiring = () =>
  page.evaluate(() => {
    const sels = (s) => [...document.querySelectorAll(`#mrMap ${s}`)].map((e) => e.getAttribute('data-sel'));
    return {
      fronts: sels('rect[data-sel$=".front"]').map((s) => Number(/^box(\d+)/.exec(s)[1])),
      reps: sels('rect[data-sel*=".rep:"]').map((s) => ({ box: Number(/^box(\d+)/.exec(s)[1]), replica: s.split('.rep:')[1] })),
      tunnels: sels('path.tun'),
      links: document.querySelectorAll('#mrMap path.lnk').length,
      uplinksCut: [...document.querySelectorAll('#mrMap path[data-uplink].cut')].map((e) => Number(e.getAttribute('data-uplink'))),
    };
  });
/** Clicks a thing in the Wiring (`box0`, `box1.front`, `lan0`, ...) and answers what the detail says of it. */
async function pick(sel) {
  await page.locator(`#mrMap rect[data-sel="${sel}"]`).first().click({ position: { x: 30, y: 8 } });
  await drawn();
  await page.waitForTimeout(100);
  return (await page.textContent('#mapInfo')) ?? '';
}
/** The last line of `kind` each box printed, among the lines the page keeps, by box index. */
const lastOf = (lines, kind) => world.boxes.map((b) => lines.filter((l) => l.rec === 'out' && l.device === b.device && l.kind === kind).at(-1) ?? null);
/** Checks the Wiring against the boxes' own lines: who holds each way in (`front-holder`, the reader's), the address its `front-take` gave, the replicas `replica-start` and `replica-ready` named. */
async function checkWiring(when) {
  await openDrawer('map');
  const v = await view();
  const w = await wiring();
  const lines = await page.evaluate(() => window.bramble.lines());
  const holders = v.way.filter((x) => x !== null).sort();
  check(JSON.stringify([...w.fronts].sort()) === JSON.stringify(holders), `${when}: the Wiring draws the way in on the box that holds it, by the boxes’ front-holder lines`, `(drawn on ${w.fronts.map((i) => v.boxes[i].name).join(', ') || 'none'}; held by ${holders.map((i) => v.boxes[i].name).join(', ')})`);
  const takes = lastOf(lines, 'front-take').map((l, i) => lastOf(lines, 'front-change')[i] ?? l);
  const fronts = [];
  for (const i of w.fronts) fronts.push({ i, info: await pick(`box${i}.front`), said: takes[i]?.f.address ?? null });
  check(fronts.every((f) => f.said === null || f.info.includes(`address ${f.said}`)), `${when}: each way in’s detail has the address its box’s front-take line gave`, `(${fronts.map((f) => `${v.boxes[f.i].name}: ${f.said}`).join(', ')})`);
  const ready = v.boxes.filter((b) => b.replica !== 'none').map((b) => b.index).sort();
  const drawnReady = [...new Set(w.reps.map((r) => r.box))].sort();
  const starts = lines.filter((l) => l.rec === 'out' && l.kind === 'replica-start');
  const repOk = [];
  for (const r of w.reps) {
    const said = starts.findLast((l) => l.device === world.boxes[r.box].device && l.f.replica === r.replica);
    if (!said) continue;
    repOk.push((await pick(`box${r.box}.rep:${r.replica}`)).includes(said.f.address));
  }
  check(JSON.stringify(drawnReady) === JSON.stringify(ready) && repOk.every(Boolean), `${when}: the Wiring draws a replica on each box whose replica-ready said so, at the address its replica-start gave`, `(drawn on ${drawnReady.map((i) => v.boxes[i].name).join(', ')}; ready on ${ready.map((i) => v.boxes[i].name).join(', ')}; ${repOk.length} addresses checked)`);
  return { v, w, lines };
}

await page.goto(url);
await page.waitForFunction(() => document.body.dataset.state !== 'loading', null, { timeout: 300_000 });
check((await page.evaluate(() => document.body.dataset.state)) === 'running', 'the page loads and starts a run', `(${wall()} ms)`);
{
  // The berries are filled with gradients the page itself must define: without them only the
  // dark edge shows, and nothing fails.
  const paint = await page.evaluate(() => {
    const drupes = [...document.querySelectorAll('.berry .dr')];
    const ids = [...new Set(drupes.map((d) => (/#([^")]+)/.exec(getComputedStyle(d).fill) || [])[1] ?? ''))];
    return {
      drupes: drupes.length,
      mark: document.querySelectorAll('#mark .dr').length,
      ids,
      defined: ids.map((id) => id !== '' && document.getElementById(id) instanceof SVGGradientElement),
    };
  });
  check(paint.mark > 0 && paint.defined.length > 0 && paint.defined.every(Boolean), 'every berry is filled with a gradient the page defines', `(${paint.drupes} drupes, ${paint.mark} in the mark; fills ${paint.ids.join(', ')})`);
}
const loadMs = await page.evaluate(() => window.bramble.loadMs);
console.log(`download and compile: ${loadMs} ms; chromium RSS ${JSON.stringify(chromiumRss())}`);
const world = await page.evaluate(() => window.bramble.world);
const HOME = 0;
const CABIN = 1;
const serviceAddr = '10.0.0.250:80';

// ---- 1. boot: two places, the noticeboard, a way in at each ----
// The story's boot lines are told without a time to be after, so waiting for them cannot miss them.
const booted = (x) => !!said(x, /formed one mesh/) && !!said(x, /started the noticeboard/) && !!said(x, /answers at home, through/) && !!said(x, /answers at the cabin, through/) && !!said(x, /noticeboard is up/);
let v = await until('the boxes at two places, the noticeboard and a way in at each', (x) => x.boards[HOME] !== null && x.boxes.filter((b) => b.replica === 'ready').length === 2 && x.way.every((w) => w !== null) && booted(x));
if (v) {
  const tm = v.timings;
  console.log(`boot: every box a member at virtual ${tm['three-members']?.virtualMs} ms, wall ${tm['three-members']?.wallMs} ms; the board first served at virtual ${tm['first-board']?.virtualMs} ms, wall ${tm['first-board']?.wallMs} ms (pace ${PACE}x); the way in: ${v.way.map((w, s) => `${world.sites[s].place}: ${v.boxes[w]?.name}`).join(', ')}`);
  check(present(v).length === 3 && present(v).every((b) => b.member && b.power === 'on'), 'every box is a member and on', `(${v.boxes.map((b) => `${b.name}: ${b.status}`).join(', ')})`);
  // Every tab's mesh is rooted in its owner key (decision 0064): box 0 is entered by an admission
  // the page made, an action of the run; nothing typed or recorded holds the owner secret.
  const entered = v.applied.filter((a) => a.action.kind === 'enter');
  const mark = await page.evaluate(() => window.bramble.mark());
  const formed = said(v, /formed one mesh/);
  check(entered.length === 1 && entered[0].action.box === 0 && /^BRAMBLE-ADMISSION:[A-Z2-7]+$/.test(entered[0].action.text) && !JSON.stringify(v.applied).includes('BRAMBLE-OWNER-SECRET') && /owner key/.test(formed?.detail ?? '') && /^[0-9a-f]{8}$/.test(mark ?? ''), 'box 0 is entered by the tab’s owner key: the page’s admission is an action of the run, and no action holds the owner secret', `(mesh ${mark}; ${formed?.detail})`);
  check(new Set(v.boxes.filter((b) => b.replica === 'ready').map((b) => b.site)).size === 2, 'the noticeboard runs at each place', `(${v.boxes.filter((b) => b.replica === 'ready').map((b) => b.name).join(', ')})`);
  const c = await cards();
  check(c.filter((x) => x.status === 'serving visitors').length === 2, 'two cards say "serving visitors"', `(${c.map((x) => x.status).join(', ')})`);
  check(world.sites.every((_, s) => c.filter((x, i) => x.way && v.boxes[i].site === s).length === 1) && v.way.every((w, s) => c[w]?.way && v.boxes[w].site === s), 'one box at each place holds its way in, from the boxes’ front-holder lines, and its card says so', `(${v.way.map((w) => v.boxes[w]?.name).join(', ')})`);
  const first = v.visits.find(ok);
  check(!!first && v.visits.filter(ok).every((q) => q.address === serviceAddr), 'the visitor comes in by name, at the place’s service address', `(${first?.address}, resolved ${first?.cached ? 'from its cache' : 'by mDNS'})`);
  // "Up" is said from the visitor's own answer at home, which needs home's way in: it cannot come first.
  const up = said(v, /noticeboard is up/);
  const homeWay = said(v, /answers at home, through/);
  check(booted(v) && up.at >= homeWay.at, 'the story told the boot: both places’ ways in, then the noticeboard up at home', `(${heads(v).join(' | ')}; home’s way in at ${Math.round(homeWay.at)} ms [${homeWay.cause}], up at ${Math.round(up.at)} ms)`);
}

// ---- 1b. the machine room on the live run (decision 0038) ----
// It opens on the first of its tabs, Wiring; what it draws is checked against the boxes' lines.
let typed = { members: null, map: null };
{
  await page.evaluate(() => window.bramble.show('map'));
  await drawn();
  const st = await drawerState();
  check(st.open && st.tab === 'map' && (await page.getAttribute('#mrOpen', 'aria-expanded')) === 'true' && (await page.getAttribute('#mrTab-map', 'aria-selected')) === 'true' && !(await page.isHidden('#mrPane-map')), 'the machine room opens, docked below, on Wiring (this run never opens the Terminal, its first tab)', `(${JSON.stringify(st)})`);
  const { v: v1, w, lines } = await checkWiring('at the start');
  // A box's addresses: its app subnet as its appnet-net line said; how it reaches each other box as its link-up and path lines said.
  const net0 = lastOf(lines, 'appnet-net')[0];
  const info0 = await pick('box0');
  check(!!net0 && info0.includes(`app net  ${net0.f.subnet}`) && info0.includes('10.0.0.1/24') && info0.includes('fd62:7261:6d00::1'), 'a box’s detail has its addresses, its app subnet as its appnet-net line gave it', `(${net0?.f.subnet})`);
  const paths = new Map();
  for (const l of lines) if (l.rec === 'out' && l.kind === 'path') paths.set(`${l.device} ${l.f.peer}`, l.f);
  const pairs = new Set();
  for (const [k, f] of paths) {
    const a = world.boxes.findIndex((b) => b.device === k.split(' ')[0]);
    const end = f.via === 'relay' ? f.relay : f.peer;
    const c = v1.boxes.findIndex((b) => b.node === end);
    if (f.via !== 'none' && a >= 0 && c >= 0) pairs.add(`tun${Math.min(a, c)}-${Math.max(a, c)}`);
  }
  check(w.tunnels.length > 0 && JSON.stringify([...w.tunnels].sort()) === JSON.stringify([...pairs].sort()), 'the Wiring draws a pair tunnel where a box’s path line says it reaches a box at the other place', `(${w.tunnels.join(', ')}; ${w.links} link(s) between nodes on a LAN)`);
  const reach = info0.split('how it reaches the others')[1] ?? '';
  check(v1.boxes.filter((b) => b.index !== 0 && b.power === 'on').every((b) => new RegExp(`${b.name}\\s+linked`).test(reach)), 'a box’s detail says how it reaches each other box, from its link-up lines', `(${reach.trim().split('\n').map((x) => x.trim().slice(0, 60)).join(' | ')})`);

  // Node console: shed's own command line. `members` is not one of its commands; its answer is its own.
  await page.click('#mapCon');
  await drawn();
  check((await drawerState()).tab === 'con' && (await drawerState()).box === 0, '“Open its console” opens the box’s console');
  const at0 = (await view()).now;
  for (const line of ['members', 'map', 'invite']) {
    await page.fill('#mrIn', line);
    await page.press('#mrIn', 'Enter');
  }
  const answered = async (re) => {
    const end = performance.now() + 20_000;
    while (performance.now() < end) {
      const said = (await page.evaluate(() => window.bramble.room().said[0])).filter((s) => s.at >= at0);
      const asked = said.find((s) => s.rec === 'in' && s.by === 'you' && re.typed.test(s.text));
      const answer = asked ? said.find((s) => s.rec === 'out' && s.at >= asked.at && re.answer.test(s.text)) : null;
      if (answer) return { asked, answer };
      await new Promise((r) => setTimeout(r, 200));
    }
    return null;
  };
  typed.members = await answered({ typed: /^members$/, answer: /^command-error reason=members:/ });
  typed.map = await answered({ typed: /^map$/, answer: /^reply command=map / });
  // The drawer draws at most four times a second.
  await page.waitForTimeout(400);
  await drawn();
  const log = await page.textContent('#mrLog');
  check(!!typed.members && log.includes('> members') && log.includes(typed.members.answer.text), 'a typed members is answered by the node itself, in its console: not one of its commands, and its own list of them', `(${typed.members?.answer.text.slice(0, 90)}…)`);
  check(!!typed.map && log.includes(typed.map.answer.text), 'a typed map is answered by the node, with its map’s digest', `(${typed.map?.answer.text})`);
  const applied = (await view()).applied.filter((a) => a.action.kind === 'type');
  check(applied.map((a) => a.action.line).join(',') === 'members,map' && /did not type “invite”/.test(log), 'each typed line is an action of the run, recorded with its step; the owner’s invite is refused by the page and not typed', `(${JSON.stringify(applied)})`);

  // Components: every listed file's SHA-256 is that of the bytes `xtask web` staged, and of the file the page serves.
  await openDrawer('cmp');
  const stage = JSON.parse(fs.readFileSync(path.join(web, 'inputs', 'stage.json'), 'utf8'));
  const rows = await page.evaluate(() => [...document.querySelectorAll('#mrCmp tr[data-k]')].map((r) => ({ file: r.cells[0].textContent, bytes: Number(r.cells[1].textContent.replace(/,/g, '')), sha256: r.cells[2].dataset.sha256 })));
  const sha = (b) => createHash('sha256').update(b).digest('hex');
  const wanted = [
    ...Object.entries(stage.files).map(([key, file]) => ({ file, path: path.join(web, 'inputs', 'components', `${key}.wasm`), served: `files/${file}` })),
    { file: 'wasmnet_disk_page.wasm', path: path.join(web, 'inputs', 'simulator.wasm'), served: 'simulator.wasm' },
    // The owner key's admission component (decision 0081), run by the page, not the run.
    { file: 'bramble-admission.wasm', path: path.join(web, 'inputs', 'admission', 'bramble-admission.wasm'), served: 'files/bramble-admission.wasm' },
    // A join code's QR code (decision 0090, section 8), drawn by the page likewise.
    { file: 'bramble-qr-modules.wasm', path: path.join(web, 'inputs', 'qr', 'bramble-qr-modules.wasm'), served: 'files/bramble-qr-modules.wasm' },
  ];
  const bad = [];
  for (const f of wanted) {
    const bytes = fs.readFileSync(f.path);
    const row = rows.find((r) => r.file === f.file);
    const served = Buffer.from(await (await fetch(new URL(f.served, url.replace(/[?#].*$/, '')))).arrayBuffer());
    if (!row || row.sha256 !== sha(bytes) || row.bytes !== bytes.length || sha(served) !== sha(bytes)) bad.push(f.file);
  }
  check(rows.length === wanted.length && bad.length === 0, 'every file the Components list, its size and SHA-256 those of the bytes xtask staged, and of the file the page serves', `(${rows.length} files${bad.length ? `; not matching: ${bad.join(', ')}` : ''})`);
  // A composed file: its interface as staged, and what is plugged into what as its composition says.
  const k = rows.findIndex((r) => r.file === stage.files['bramble-node']);
  await page.locator(`#mrCmp tr[data-k="${k}"]`).click();
  await page.waitForFunction(() => /world root/.test(document.getElementById('mrWit').textContent), null, { timeout: 10_000 }).catch(() => {});
  const wit = await page.textContent('#mrWit');
  const staged = fs.readFileSync(path.join(web, 'inputs', 'wit', 'bramble-node.wit'), 'utf8');
  const wac = fs.readFileSync(path.join(web, 'inputs', 'compositions', 'bramble-node.wac'), 'utf8').replace(/\/\/[^\n]*/g, '');
  const plugs = [...wac.matchAll(/"([^"]+)"\s*:\s*([\w-]+)\[/g)].map((m) => [m[1], m[2]]);
  check(wit.includes(staged.trim()) && plugs.length > 0 && plugs.every(([imp, from]) => new RegExp(escRe(imp) + '\\s+<- ' + from + '\\b').test(wit)), 'the composed node’s interface is the one staged, and what is plugged into what is its composition’s', `(${plugs.map(([i, f]) => `${i} <- ${f}`).join(', ')})`);
  await closeDrawer();
}

// ---- 2. a note at home, copied; seen at the cabin ----
const first = await addNote('Bring jars to the Café on Saturday 🍓');
v = await until('the note is on home’s board, copied', (x) => onBoard(x, HOME, first) && x.visitorAt === HOME && x.lastVisit?.site === HOME, 60_000);
if (v) {
  const li = (await paneLists((l) => l.some((n) => n.id === first && n.copied))).find((n) => n.id === first);
  check(!!li && li.copied && /Bring jars to the Café on Saturday 🍓/.test(li.text) && !/not yet copied/.test(li.text), 'the pane lists the note, copied, as the app served it', `(${JSON.stringify(li)}; ${await page.textContent('#sent')})`);
  const holders = v.boxes.filter((b) => b.notes.includes(first));
  const c = await cards();
  check(holders.length >= 2 && holders.every((b) => c[b.index].notes >= 1), 'the shelf shows the note on two boxes, from their stored and replicated lines', `(${holders.map((b) => b.name).join(', ')}; cards ${c.map((x) => x.notes).join(', ')})`);
  check(!!said(v, /^Saved on/) && !!said(v, /^Your note is copied/) && !!said(v, /^Your note is on the board/), 'the story told the note', `(${[said(v, /^Saved on/), said(v, /^Your note is copied/)].map((s) => `${s?.head} [${s?.cause}]`).join(' ')})`);
  const note = v.boards[HOME].notes.find((n) => n.id === first);
  console.log(`the note as served: ${JSON.stringify(note)}; added ${Math.round(v.visits.find((q) => q.kind === 'note')?.elapsedMs ?? 0)} ms, ack ${v.sent.at(-1).state}`);
  // A visitor's requests are answered by a replica at their own place while one runs there
  // (decision 0034): so a note added at home was taken at home, and says so.
  check(note?.site === 'home', 'the note added at home was taken at home, and says “Home”', `(site ${note?.site}, taken by ${v.boxes[v.visits.find((q) => q.kind === 'note' && ok(q))?.by]?.name})`);
  const both = said(v, /started the noticeboard/).at;
  const away = v.visits.filter((q) => ok(q) && sentAt(q) > both && v.boxes[q.by]?.site !== q.site);
  check(away.length === 0, 'every request begun once each place ran the noticeboard was answered at the visitor’s own place', `(${v.visits.filter((q) => ok(q) && sentAt(q) > both).length} answered, ${away.map((q) => `${q.id} by ${v.boxes[q.by]?.name}`).join(', ') || 'none from the other place'})`);
}
const movedAt = await stand(CABIN);
v = await until('the cabin’s visitor sees the note', (x) => x.boards[CABIN] && x.boards[CABIN].at > movedAt && onBoard(x, CABIN, first), 60_000);
if (v) check((await paneLists((l) => l.some((n) => n.id === first && n.copied))).some((n) => n.id === first && n.copied), 'a visitor at the cabin sees it too, through the cabin’s way in', `(the cabin’s way in: ${v.boxes[v.way[CABIN]]?.name}; served by ${v.boxes[v.boards[CABIN].by]?.name})`);
await stand(HOME);

// ---- 3. pull the plug on home's way in, with the tail on screen ----
v = await view();
// What the steps ask for: the box the visitor's browser names is the one whose plug is pointed at.
await drawn();
const asked = await page.evaluate(() => ({ hinted: [...document.querySelectorAll('#plugs .plug.hint')].map((p) => Number(p.dataset.box)), by: document.getElementById('by').textContent, step: window.bramble.view().step }));
check(asked.step === 2 && asked.hinted.length === 1 && asked.by.endsWith(`answered by ${v.boxes[asked.hinted[0]].name.replace(/^./, (c) => c.toUpperCase())}`), 'the plug pointed at is the one of the box that answers', JSON.stringify(asked));
const victim = v.way[HOME];
const victimName = v.boxes[victim].name;
const victimRan = v.boxes[victim].replica === 'ready';
console.log(`pulling the plug on ${victimName}, which holds home’s way in (${victimRan ? 'and runs the noticeboard' : 'and does not run the noticeboard'}; it holds ${v.boxes[victim].notes.length} notes)`);
await page.click(`#plugs .plug[data-box="${victim}"]`);
// When the run stopped it: the story's line from the simulator's device-stopped event.
const pullAt = (await until('the plug is pulled', (x) => x.boxes[victim].power === 'off' && !!said(x, /lost power/, v.now - 1), 30_000).then((x) => (x ? said(x, /lost power/, v.now - 1).at : null))) ?? v.now;
v = await until('the way in moved, and the board is answered again', (x) => !!said(x, /^The way in moved to/, pullAt) && x.visits.some((q) => q.site === HOME && ok(q) && q.at > pullAt && q.entry !== victim), 120_000);
let newHolder = -1;
if (v) {
  const moved = said(v, /^The way in moved to/, pullAt);
  newHolder = v.way[HOME];
  check(v.boxes[victim].power === 'off', 'the box is off');
  check(newHolder !== null && newHolder !== victim && v.boxes[newHolder].site === HOME && /front-(take|change)$/.test(moved.cause), 'the story says the way in moved, from the run’s own line', `(${moved.head} ${moved.detail} [${moved.cause}], ${((moved.at - pullAt) / 1000).toFixed(2)} s after the pull)`);
  const firstAfter = v.visits.find((q) => q.site === HOME && ok(q) && q.at > pullAt);
  console.log(`the takeover as the visitor saw it: the way in moved ${((moved.at - pullAt) / 1000).toFixed(2)} s after the pull; the first answer after it at +${((firstAfter.at - pullAt) / 1000).toFixed(2)} s, a request begun at +${((sentAt(firstAfter) - pullAt) / 1000).toFixed(2)} s that waited ${firstAfter.elapsedMs} ms (${firstAfter.tries} tries, address ${firstAfter.address}${firstAfter.cached ? ', cached' : ''})`);
  console.log(`requests at home across the pull: ${v.visits.filter((q) => q.site === HOME && q.at > pullAt - 2000).map((q) => `${q.id} sent +${((sentAt(q) - pullAt) / 1000).toFixed(1)} s: ${q.status || q.failed} in ${q.elapsedMs} ms`).join('; ')}`);
  // The machine room after the pull: the way in drawn on its new holder, nothing on the box that is off, whose console takes nothing.
  const { w } = await checkWiring('after the pull');
  const off = await page.evaluate((i) => document.querySelector(`#mrMap rect[data-sel="box${i}"]`)?.closest('g')?.classList.contains('off'), victim);
  check(off && !w.fronts.includes(victim) && !w.reps.some((r) => r.box === victim), 'the Wiring draws the box that lost power off, holding nothing', `(${victimName})`);
  await pick(`box${victim}`);
  await page.click('#mapCon');
  await drawn();
  check(await page.isDisabled('#mrIn'), 'its console takes no line while it has no power', `(${await page.textContent('#mrPs')})`);
  await closeDrawer();
}
v = await until('the copies restored, 30 s of requests after the pull', (x) => x.boxes.filter((b) => b.power === 'on').length >= 2 && x.sent.every((s) => x.boxes.filter((b) => b.power === 'on' && b.notes.includes(s.id)).length >= 2) && x.now > pullAt + 30_000 + 8_000, 180_000);
if (v) {
  const late = v.visits.filter((q) => q.site === HOME && sentAt(q) >= pullAt + 8_000);
  check(late.length >= 5 && late.every(ok), 'every request begun 8 s after the pull is answered', `(${late.filter(ok).length} of ${late.length})`);
  check(v.visits.filter((q) => q.site === HOME && q.at > pullAt && ok(q)).every((q) => q.address === serviceAddr), 'all at the same address, with nothing changed on the visitor', `(${serviceAddr})`);
  check((await paneLists((l) => l.some((n) => n.id === first))).some((n) => n.id === first), 'the pane still shows the board by the same name', `(${(await listed()).length} notes; ${await page.textContent('#by')})`);
  check(!!said(v, /^No word from/, pullAt) && !!said(v, /is marked down/, pullAt), 'the others suspected it and marked it down', `(${[said(v, /^No word from/, pullAt), said(v, /is marked down/, pullAt)].map((s) => s?.cause).join(', ')})`);
  const c = await cards();
  check(/off · marked down/.test(c[victim].status) && !c[victim].way && c[newHolder]?.way, 'its card reads what the others say of it, and the way in is on the new holder’s card', `(${c[victim].status}; way in on ${v.boxes[newHolder]?.name})`);
  // A stand-in starts once the victim has been `down` for the apps' stand-in interval (about 14 s
  // and 30 s): that can come after the copies are restored and the 38 s above, so it is waited
  // for (up to a minute more) rather than taken from the same moment.
  if (victimRan) {
    const standIn = /starts running the noticeboard/;
    const stood = said(v, standIn, pullAt) ?? said((await until('a stand-in for the noticeboard', (x) => !!said(x, standIn, pullAt), 60_000)) ?? v, standIn, pullAt);
    check(!!stood, 'a stand-in started', `(${stood?.head} at ${Math.round((stood?.at ?? pullAt) - pullAt)} ms after the pull)`);
  }
  const copies = v.sent.map((s) => v.boxes.filter((b) => b.power === 'on' && b.notes.includes(s.id)).map((b) => b.name));
  check(copies.every((h) => h.length >= 2), 'every note has two copies on boxes that are on', `(${copies.map((h) => h.join('+')).join(', ')})`);
  console.log(`the browser’s wait: ${said(v, /browser waited/, pullAt)?.head ?? '(no request was in flight across the move)'}`);
  await drawn();
  const step3 = await page.textContent('#step3');
  const unanswered = v.visits.filter((q) => q.at > pullAt && !ok(q));
  check(/^(Still there|It was gone for a moment)/.test(step3), 'the steps at the top say it is still there', `(${step3}; requests not answered since the pull: ${unanswered.map((q) => `${q.id}: ${q.status || q.failed}`).join(', ') || 'none'})`);
  const prompt = await page.evaluate(() => ({ step: document.getElementById('step4').textContent, form: document.getElementById('owner').classList.contains('cur'), more: document.getElementById('more').hidden }));
  check(/add another note/.test(prompt.step) && prompt.form && prompt.more, 'and then ask for another note', JSON.stringify(prompt));
  const again = await addNote('And the syrup');
  if (await until('the second note is on the board, with the box still off', (x) => onBoard(x, HOME, again) && x.step === 5, 60_000)) {
    await drawn();
    const done = await page.evaluate(() => ({ step: document.getElementById('step4').textContent, more: document.getElementById('more').hidden, all: [...document.querySelectorAll('#steps li')].every((l) => l.className === 'done') }));
    check(/^Your second note is up, and .+ is still off\.$/.test(done.step) && !done.more && done.all, 'written with that box off, it says so, and what to try next shows', JSON.stringify(done));
  }
}

// ---- the packet tail: a request retried or waited, followed ----
// Which request the pull catches depends on where it falls between looks: one whose SYN to the way
// in goes unanswered until the takeover (retried), or one whose bytes all reached the old front
// and that gets no answer (0030, finding 1). Either is an unanswered attempt to follow.
const caught = (t) => t.unanswered.length > 0 && (t.frames[0]?.at ?? 0) >= pullAt - 1_000;
v = await until('a request in the tail that was retried or got no answer', (x) => x.trips.some(caught), 60_000);
const retried = v?.trips.findLast(caught);
if (retried) {
  await drawn();
  const chip = page.locator(`#trips button[data-r="${retried.id}"]`);
  const kind = await chip.getAttribute('class').catch(() => null);
  check((await chip.count()) === 1 && /retried|failed/.test(kind ?? ''), 'the tail lists a request that was retried or got no answer', `(${retried.id}, ${retried.status ? `answered ${retried.status}` : 'no answer'}, unanswered: ${retried.unanswered.join(', ')}; ${await chip.textContent().catch(() => '')})`);
  await chip.click();
  await drawn();
  const pinned = await view();
  check(pinned.pinned === retried.id, 'following it pins its journey', `(${await page.textContent('#trip')})`);
  const lost = retried.frames.filter((f) => f.lost);
  check(lost.length > 0 && lost.every((f) => f.to === 'the way in' || f.to === `${victimName}’s noticeboard`) && (await page.locator('#pcap .lost').count()) > 0, 'the journey shows the unanswered attempt', `(${lost.length} frames to ${[...new Set(lost.map((f) => f.to))].join(', ')}, e.g. ${lost[0]?.info})`);
  await page.click('#watch');
  const lit = (await page.evaluate(() => document.getElementById('g').dataset.lit ?? '')).split(' ');
  const traced = await page.locator('#g .trace').count();
  const want = ['visitor:', ...(retried.entry >= 0 ? [`box:${retried.entry}`] : [])];
  check(want.every((w) => lit.some((c) => c.startsWith(w))) && traced >= 2, 'watching it lights the cables it crossed', `(lit ${lit.join(' ')}; ${traced} drawn; in through ${retried.entry >= 0 ? pinned.boxes[retried.entry].name : '?'})`);
  console.log(`the journey: ${await page.textContent('#trip')}`);
  await page.click('#pinbtn');

  // Packets: the frames listed with their layers and bytes; the visitor's cable saved as pcap-ng,
  // holding the request just followed (decision 0038).
  await openDrawer('pk');
  await page.waitForSelector('#mrPk tr[data-k]', { timeout: 30_000 }).catch(() => {});
  const row = page.locator('#mrPk tr[data-k]').first();
  await row.click();
  await page.waitForFunction(() => /bytes on the wire/.test(document.getElementById('mrHex').textContent) || /no longer keeps/.test(document.getElementById('mrHex').textContent), null, { timeout: 30_000 }).catch(() => {});
  const hex = await page.textContent('#mrHex');
  check(/ethernet/.test(hex) && /the first \d+ kept/.test(hex) && /^0000 {2}[0-9a-f]{2} /m.test(hex), 'a frame clicked in Packets shows its layers and the bytes its capture kept', `(${hex.split('\n').slice(0, 4).join(' | ')})`);
  const link = retried.frames.find((f) => f.cable.startsWith('visitor:'))?.link;
  if (link) await page.selectOption('#mrLink', link);
  const [dl] = await Promise.all([page.waitForEvent('download', { timeout: 30_000 }), page.click('#mrPcap')]);
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'bramble-')), dl.suggestedFilename());
  await dl.saveAs(file);
  const cap = readPcapng(fs.readFileSync(file));
  // The followed request's frames on that cable, at their packet numbers and instants.
  const mine = retried.frames.filter((f) => f.link === link);
  const found = mine.filter((f) => {
    const p = cap.packets?.find((x) => x.n === f.n);
    return p && Math.abs(Number(p.ts) / 1e6 - f.at) < 0.001;
  });
  const asked = cap.packets?.some((p) => p.ts >= BigInt(Math.floor(retried.frames[0].at * 1e6)) && Buffer.from(p.data).includes('GET /notes') && Buffer.from(p.data).includes(Buffer.from([10, 0, 0, 150])));
  let capinfos = 'capinfos not found';
  try {
    capinfos = execFileSync('capinfos', [file], { encoding: 'utf8' }).split('\n').find((l) => /Number of packets/.test(l))?.trim() ?? 'capinfos read it';
  } catch (e) {
    if (e.code !== 'ENOENT') capinfos = `capinfos failed: ${e.message}`;
  }
  check(!cap.error && dl.suggestedFilename() === `${link}.pcapng` && mine.length > 0 && found.length === mine.length && asked && !/failed/.test(capinfos), 'the visitor’s cable saved as a pcap-ng file that parses and holds the followed request', `(${dl.suggestedFilename()}: ${cap.error ?? `${cap.packets.length} packets, ${cap.dropped} dropped before the first kept, ${cap.ifaces.map((i) => i.name).join(' and ')}`}; ${found.length} of the request’s ${mine.length} frames on it at their numbers and instants; ${capinfos})`);
  await closeDrawer();
}

// ---- 4. plug it back in ----
await page.click(`#plugs .plug[data-box="${victim}"]`);
// A line typed to it as it starts again waits until it says booted (decision 0032, finding 8); the
// node answers it then. The console says which.
{
  await openDrawer('con');
  await page.click(`#mrBoxes [data-b="${victim}"]`);
  const on = await until('the box has power again', (x) => x.boxes[victim].power === 'on', 30_000);
  await page.fill('#mrIn', 'objects');
  await page.press('#mrIn', 'Enter');
  const end = performance.now() + 60_000;
  let got = null;
  while (performance.now() < end && !got) {
    const all = await page.evaluate((i) => window.bramble.room().said[i], victim);
    const said = all.filter((s) => s.at >= (on?.now ?? 0) - 5_000);
    const asked = said.find((s) => s.rec === 'in' && s.by === 'you' && s.text === 'objects');
    const answer = asked ? said.find((s) => s.rec === 'out' && s.at >= asked.at && /^reply command=objects /.test(s.text)) : null;
    const boot = answer ? all.findLast((s) => s.rec === 'out' && s.text.startsWith('booted ') && s.at <= answer.at) : null;
    if (answer) got = { asked, answer, boot, sent: said.find((s) => s.rec === 'in' && s.by === 'you' && s.text === 'objects' && !s.held) };
    else await new Promise((r) => setTimeout(r, 200));
  }
  check(!!got && !!got.boot && got.answer.at >= got.boot.at && (!got.asked.held || (got.sent && got.sent.at >= got.boot.at)), 'a line typed to a box started again is answered once it has booted, held until then if it came first', `(${got ? `typed at ${Math.round(got.asked.at)} ms${got.asked.held ? ', held' : ''}; booted at ${got.boot ? Math.round(got.boot.at) : '?'} ms; ${got.answer.text}` : 'no answer'})`);
  typed.objects = got;
  await closeDrawer();
}
// The way in stays with the box that took it over (decision 0035): the returning box's own
// `front-holder` names it, and nothing moves, so the story says so and nothing else.
v = await until('one view again, and the way in kept', (x) => !!said(x, /agree again/, pullAt) && !!said(x, /keeps the way in/, pullAt), 180_000);
const poweredAt = v ? said(v, /has power again/, pullAt)?.at ?? pullAt : pullAt;
if (v) {
  check(v.boxes[victim].power === 'on' && v.boxes[victim].boots === 2, 'the box returned', `(${v.boxes[victim].status}; it booted with ${v.boxes[victim].objectsAtBoot} objects)`);
  check(v.oneView, 'every box reports one view', `(maps ${[...new Set(v.boxes.map((b) => b.mapDigest))].join(',')})`);
  const kept = said(v, /keeps the way in/, pullAt);
  check(v.way[HOME] === newHolder && !said(v, /^The way in moved to/, poweredAt) && kept.head === `${T(v.boxes[newHolder].name)} keeps the way in.`, 'the way in stays where it is when the box comes back, and the story says so once', `(${kept.head} ${kept.detail} [${kept.cause}]; the way in at home: ${v.boxes[v.way[HOME]]?.name})`);
}
{
  const a = await view();
  const w0 = performance.now();
  const b = await until('30 s on', (x) => x.now >= a.now + 30_000, 30_000 / PACE + 60_000);
  if (b) {
    const pace = (b.now - a.now) / (performance.now() - w0);
    // Every request begun after the box was started again: nothing moves, so none is cut off
    // (0030's finding 1 came from the move back, which no longer happens).
    const after = b.visits.filter((q) => q.site === HOME && sentAt(q) > poweredAt);
    const missed = after.filter((q) => !ok(q));
    check(pace > PACE * 0.5, 'the run keeps its pace after the box is back', `(${pace.toFixed(2)} virtual per wall, asked ${PACE})`);
    console.log(`requests after it not answered: ${missed.map((q) => `${q.id} sent at ${Math.round(sentAt(q))} ms: ${q.status || q.failed}`).join(', ') || 'none'}`);
    check(after.length >= 10 && missed.length === 0 && b.way[HOME] === newHolder, 'every request begun after the box came back is answered, and the way in has not moved', `(${after.filter(ok).length} of ${after.length}; the way in at home: ${b.boxes[b.way[HOME]]?.name})`);
  }
}

// ---- 5. cut the cabin off; a note on each side; join them again ----
const cutAt = (await view()).now;
await page.click('#wans .net.wan[data-site="1"]');
// When the run carried the cut out: the end of the step it was applied at, which is later than
// the page's clock at the click by however far the page's reading lags the run, and a step more.
// A request begun before that may be answered by the cabin; only those begun after it count.
const cutDone = (x) => {
  const a = x.applied.findLast((p) => p.action.kind === 'uplink' && p.action.site === CABIN && !p.action.up);
  return a ? a.step * 50 : null;
};
const afterCut = (x) => x.visits.filter((q) => q.site === HOME && ok(q) && sentAt(q) > cutDone(x));
// The requests themselves: five answered at home, begun after the run carried the cut out.
v = await until('five requests at home begun after the cut, answered', (x) => cutDone(x) !== null && afterCut(x).length >= 5, 120_000);
if (v) {
  const done = cutDone(v);
  check(!v.uplinks[CABIN], 'the cabin’s link to the internet is cut', `(${said(v, /is cut off/, cutAt - 1)?.head})`);
  const home = afterCut(v);
  check(home.length >= 5 && home.every((q) => v.boxes[q.by]?.site === HOME), 'a visitor at home is served by home', `(${home.length} requests begun after the cut, by ${[...new Set(home.map((q) => v.boxes[q.by]?.name))].join(', ')})`);
  const across = v.visits.filter((q) => q.site === HOME && sentAt(q) > cutAt && sentAt(q) <= done);
  console.log(`the cut: clicked at the page's ${Math.round(cutAt)} ms, carried out at ${done} ms; requests at home begun between: ${across.map((q) => `${q.id} sent ${Math.round(sentAt(q))} ms, ${q.status || q.failed} by ${v.boxes[q.by]?.name ?? '-'}`).join('; ') || 'none'}`);
}
// The machine room during the cut: the cabin's uplink drawn cut, and no tunnel between the places
// once the boxes' path lines say there is none.
{
  await checkWiring('with the cabin cut off');
  const end = performance.now() + 60_000;
  let w = await wiring();
  while (performance.now() < end && w.tunnels.length > 0) {
    await new Promise((r) => setTimeout(r, 500));
    w = await wiring();
  }
  const none = (await page.evaluate(() => window.bramble.lines())).filter((l) => l.rec === 'out' && l.kind === 'path' && l.f.via === 'none' && l.at > cutAt);
  check(w.uplinksCut.includes(CABIN) && w.tunnels.length === 0 && none.length > 0, 'the Wiring draws the cabin’s uplink cut, and no tunnel between the places once the boxes’ path lines say none', `(${none.length} path lines with via=none since the cut, from ${[...new Set(none.map((l) => l.device))].join(', ')})`);
  await closeDrawer();
}
// And, separately, that the story told it: from a request begun after the cut, so after it.
{
  const t = await until('the story says home is served by home', (x) => cutDone(x) !== null && !!said(x, /^A visitor at home is served by home/), 30_000);
  const line = t ? said(t, /^A visitor at home is served by home/) : null;
  check(!!line && line.at > cutDone(t), 'the story says a visitor at home is served by home, after the cut', `(${line ? `${line.head} at ${Math.round(line.at)} ms, the cut at ${cutDone(t)} ms [${line.cause}]` : 'not told'})`);
}
const homeNote = await addNote('Milk and bread, from home');
v = await until('home’s note on home’s board', (x) => onBoard(x, HOME, homeNote, false), 60_000);
if (v) check((await paneLists((l) => l.some((n) => n.id === homeNote && n.apart))).some((n) => n.id === homeNote && n.apart), 'home’s board shows the note added at home while apart', `(${JSON.stringify((await listed()).find((n) => n.id === homeNote))})`);
const atCabin = await stand(CABIN);
v = await until('the cabin’s board, read while apart', (x) => x.boards[CABIN] && x.boards[CABIN].at > atCabin, 60_000);
if (v) {
  check(!onBoard(v, CABIN, homeNote, false) && onBoard(v, CABIN, first), 'the cabin’s board does not have home’s note, and has the one before', `(${v.boards[CABIN].notes.length} notes there)`);
  check(!!said(v, /^The cabin’s board has .* not the one/, cutAt), 'the story says what each side has', `(${said(v, /board has/, cutAt)?.head} [${said(v, /board has/, cutAt)?.cause}])`);
}
const cabinNote = await addNote('Wood is stacked, from the cabin');
v = await until('the cabin’s note on the cabin’s board', (x) => onBoard(x, CABIN, cabinNote, false), 60_000);
if (v) {
  const alone = v.boxes.filter((b) => b.site === CABIN && b.power === 'on').length === 1;
  const li = (await paneLists((l) => l.some((n) => n.id === cabinNote))).find((n) => n.id === cabinNote);
  check(!!li && li.apart && (!alone || (!li.copied && /not yet copied to a second box/.test(li.text))), 'the cabin’s note is shown added while apart, and not yet copied with one box at the cabin', `(${JSON.stringify(li)}; ${await page.textContent('#sent')})`);
  const there = v.visits.filter((q) => q.site === CABIN && q.at > atCabin);
  check(there.every((q) => ok(q) && v.boxes[q.by]?.site === CABIN), 'a visitor at the cabin is served by the cabin', `(${there.filter(ok).length} of ${there.length}, by ${[...new Set(there.map((q) => v.boxes[q.by]?.name))].join(', ')})`);
}
const healAt = (await view()).now;
await page.click('#wans .net.wan[data-site="1"]');
const all = [first, homeNote, cabinNote];
// "The notes caught up" is told only for a board asked for after the join, so it cannot come before it.
v = await until('one view after the heal, the cabin’s board has every note, copied, and the notes caught up', (x) => !!said(x, /agree again/, healAt) && all.every((id) => onBoard(x, CABIN, id)) && x.boards[CABIN].at > healAt && !!said(x, /^The notes caught up/, healAt), 180_000);
if (v) {
  check(v.uplinks[CABIN] && v.oneView, 'after the heal every box reports one view', `(${Math.round((said(v, /agree again/, healAt).at - healAt) / 100) / 10} s after the link was back; ${said(v, /reaches .* again/, healAt)?.head ?? ''})`);
  check((await paneLists((l) => all.every((id) => l.some((n) => n.id === id && n.copied)))).filter((n) => all.includes(n.id)).every((n) => n.copied) && !!said(v, /^The notes caught up/, healAt), 'the cabin’s board lists every note, copied, and the story says the notes caught up', `(${said(v, /caught up/, healAt)?.detail})`);
  const sf = said(v, /^Your note is copied/, healAt);
  console.log(`the cabin’s note copied: ${sf ? `${((sf.at - healAt) / 1000).toFixed(2)} s after the heal [${sf.cause}]` : 'not said'}`);
  let { w } = await checkWiring('after the heal');
  for (const end = performance.now() + 60_000; performance.now() < end && w.tunnels.length === 0; w = await wiring()) await new Promise((r) => setTimeout(r, 500));
  check(w.uplinksCut.length === 0 && w.tunnels.length > 0, 'after the heal the Wiring draws the uplink back and the tunnels between the places again', `(${w.tunnels.join(', ')})`);
  await closeDrawer();
}
const home2 = await stand(HOME);
v = await until('home’s board has every note, copied', (x) => x.boards[HOME] && x.boards[HOME].at > home2 && all.every((id) => onBoard(x, HOME, id)), 60_000);
if (v) check(all.every((id) => onBoard(v, HOME, id)), 'home’s board lists every note too, copied', `(${v.boards[HOME].notes.length} notes)`);

// ---- 6. a network cable ----
v = await view();
const cabled = v.boxes.findIndex((b, i) => b.site === HOME && v.way[HOME] !== i && b.power === 'on' && b.member);
const wayBefore = v.way[HOME];
const cableAt = v.now;
await page.click(`#nets .net[data-box="${cabled}"]`);
v = await until(`${v.boxes[cabled].name}’s cable out, noticed`, (x) => !!said(x, /is marked down/, cableAt), 120_000);
if (v) {
  const c = await cards();
  check(v.boxes[cabled].power === 'on' && !v.boxes[cabled].cable && c[cabled].status === 'on · cable out', 'a box with its cable out keeps power, and the others mark it down', `(${c[cabled].status}; ${said(v, /is marked down/, cableAt)?.head})`);
  check(v.way[HOME] === wayBefore, 'home’s way in stays where it was', `(${v.boxes[v.way[HOME]]?.name}${said(v, /with its cable out, takes/, cableAt) ? `; ${said(v, /with its cable out, takes/, cableAt).head}` : ''})`);
}
const backAt = (await view()).now;
await page.click(`#nets .net[data-box="${cabled}"]`);
v = await until('one view with the cable back', (x) => !!said(x, /agree again/, backAt), 120_000);
if (v) check(v.oneView && v.boxes[cabled].cable && v.way[HOME] === wayBefore, 'its cable back in, every box reports one view, and the way in is where it was', `(the way in at home: ${v.boxes[v.way[HOME]]?.name})`);
{
  // What holds from a cable pulled (decision 0035, addendum of 2026-12-06). Counted from the step
  // at which the run carried the pull out, not from the page's clock at the click, which lags it
  // (as section 5 counts from cutDone):
  // - every request at home sent after the pull is answered: one sent to a replica on the box
  //   behind the cable fails to connect within 300 ms and is tried at another replica (0015).
  //   The exception: the box whose cable was out took a way in of its own behind it; with the
  //   cable back it lets go once it hears the holder again, and until then its front may answer
  //   a request with its router's 503 (0035, finding 1: up to about 0.6 s). So a request not
  //   answered must be a 503 answered within a second of the cable's return.
  // - a request already sent when the cable is pulled, and being answered by a replica on that
  //   box, is lost: its answer is behind the cable, and the router waits 10 s for an answer head
  //   (0015), as long as the visitor. Such requests are counted and printed, not failed.
  const x = await view();
  const out = x.applied.find((p) => p.action.kind === 'cable' && p.action.box === cabled && !p.action.up && p.step * 50 >= cableAt - 50);
  const outMs = out ? out.step * 50 : cableAt;
  const back = x.applied.findLast((p) => p.action.kind === 'cable' && p.action.box === cabled && p.action.up);
  const backMs = back ? back.step * 50 : Infinity;
  const home = x.visits.filter((q) => q.site === HOME);
  // The pull is carried out at the end of its step, before what the visitor sends there; a
  // visitor sends only at a step's end, so a request sent before the pull was sent at least a
  // step (50 ms) before it. Half a step tells them apart, whatever the rounding of the times.
  const afterPull = (q) => sentAt(q) >= outMs - 25;
  const missed = home.filter((q) => afterPull(q) && !ok(q));
  const inFlight = home.filter((q) => !afterPull(q) && q.at > outMs && !ok(q));
  const ls = await page.evaluate(() => window.bramble.lines());
  // Where a request not answered went: what the routers at home said in the 12 s after it was sent.
  const where = (q) => {
    const s = sentAt(q);
    const near = ls.filter((l) => l.rec === 'out' && ['n0', 'n1', 'n2'].includes(l.device) && l.at >= s - 200 && l.at <= s + 12_000 && ((l.kind === 'ingress' && l.f.status !== '200') || l.kind === 'ingress-retry' || l.kind === 'health'));
    return near.map((l) => `${Math.round(l.at)} ${l.device} ${l.kind} ${Object.entries(l.f).map(([k, w]) => `${k}=${k === 'owner' || k === 'node' ? `${String(w).slice(0, 6)}${w === x.boxes[cabled].node ? ` (${x.boxes[cabled].name})` : ''}` : w}`).join(' ')}`).join('; ') || 'no router line';
  };
  const ready = ls.filter((l) => l.rec === 'out' && l.kind === 'replica-ready' && l.at <= outMs).map((l) => `${l.device} ${l.f.replica}`);
  console.log(`the cable of ${x.boxes[cabled].name} (n${cabled}): clicked at the page's ${Math.round(cableAt)} ms, carried out at ${outMs} ms, back at ${backMs} ms; replicas ready before: ${ready.join('; ') || 'none read'}; the looks at home in the 20 s before, sent and taken (ms): ${home.filter((q) => !afterPull(q) && sentAt(q) > outMs - 20_000).map((q) => `${Math.round(sentAt(q))}+${q.elapsedMs}${ok(q) ? '' : ` ${q.status || q.failed}`} by ${x.boxes[q.by]?.name ?? '-'}`).join(', ')}`);
  console.log(`requests at home sent from the pull on, not answered: ${missed.map((q) => `${q.id} sent ${Math.round(sentAt(q))} ms, answered ${Math.round(q.at)} ms: ${q.status || q.failed}`).join(', ') || 'none'}`);
  console.log(`requests at home in flight when the cable was pulled, lost: ${inFlight.length}${inFlight.map((q) => `; ${q.id} sent ${Math.round(sentAt(q))} ms, ended ${Math.round(q.at)} ms: ${q.status || q.failed} [${where(q)}]`).join('')}`);
  for (const q of missed) console.log(`  around ${q.id}: ${where(q)}`);
  const after = home.filter((q) => afterPull(q) && sentAt(q) < backMs);
  check(out !== undefined && after.length >= 2 && missed.every((q) => q.status === 503 && q.at >= backMs && q.at <= backMs + 1_000), 'every request at home sent after the cable was pulled is answered, but for a 503 within a second of the cable’s return', `(${after.filter(ok).length} of ${after.length} sent while it was out answered; ${missed.length} not answered; ${inFlight.length} in flight at the pull lost)`);
  // A request lost in flight was being answered on the box behind the cable: the router that
  // sent it there says so when it gives up on it, 10 s on (`504`, owner that box).
  const onCabled = (q) => ls.some((l) => l.rec === 'out' && l.kind === 'ingress' && l.f.status === '504' && l.f.owner === x.boxes[cabled].node && l.at >= sentAt(q) && l.at <= sentAt(q) + 12_000);
  check(inFlight.every(onCabled), 'a request lost in flight at the pull was being answered by a replica on the box whose cable was pulled', `(${inFlight.length} such${inFlight.length ? `: ${inFlight.map((q) => `${q.id} [${where(q)}]`).join('; ')}` : ''})`);
}
{
  // What the boxes at home said of the way in from the cable pull on (decision 0032, finding 2).
  const fl = (await page.evaluate(() => window.bramble.lines())).filter((l) => l.at > cableAt && /^(front-take|front-change|front-release|front-holder|front-named|front-renamed|front-conflict|front-probing|device-added|device-removed|device-stopped)$/.test(l.kind) && ['n0', 'n1', 'f0', 'f1'].includes(l.device));
  console.log(`home's way in from the cable pull on: ${fl.map((l) => `${Math.round(l.at)} ${l.device} ${l.kind}${l.f.node ? ` ${l.f.node.slice(0, 6)}` : ''}${l.f.holder ? ` holder ${l.f.holder.slice(0, 6)}` : ''}`).join('; ') || 'nothing'}`);
}

// ---- 7. add a box and invite it ----
const added = (await view()).boxes.findIndex((b) => b.power === 'absent');
await page.click(`.invite.add[data-box="${added}"]`);
v = await until('the new box booted', (x) => x.boxes[added].booted, 60_000);
if (v) check(v.boxes[added].power === 'on' && !v.boxes[added].member, 'a fourth box starts, not yet a member', `(${v.boxes[added].name}: ${v.boxes[added].status})`);
await page.click(`.invite.inv[data-box="${added}"]`);
v = await until('every box lists the new box', (x) => present(x).length === 4 && x.boxes[added].node && present(x).every((b) => b.members.includes(x.boxes[added].node)), 120_000);
if (v) check(v.boxes[added].member && !!said(v, /^Every box lists/), 'it is invited, joins, and every box lists it as a member', `(${said(v, /joined the mesh/)?.head} ${said(v, /^Every box lists/)?.head})`);

// ---- 8. every box at the cabin off ----
v = await view();
const cabinBoxes = v.boxes.filter((b) => b.site === CABIN && b.power === 'on').map((b) => b.index);
for (const i of cabinBoxes) await page.click(`#plugs .plug[data-box="${i}"]`);
const offAt = (await until('every box at the cabin is off', (x) => cabinBoxes.every((i) => x.boxes[i].power === 'off'), 30_000))?.now ?? 0;
await stand(CABIN);
v = await until('the cabin’s visitor is told it cannot be reached', (x) => !!said(x, /cannot be reached from the cabin/, offAt) && x.lastVisit?.site === CABIN && !ok(x.lastVisit), 90_000);
if (v) {
  await drawn();
  const text = await page.textContent('#page');
  check(/cannot be reached from the cabin/.test(text) && /home is not affected/i.test(text), 'the pane says the noticeboard cannot be reached from the cabin, and that home is not affected', `(${JSON.stringify(text)}; ${v.lastVisit.failed})`);
}
const back = await stand(HOME);
v = await until('home’s visitor is served', (x) => x.visits.some((q) => q.site === HOME && q.at > back && ok(q) && x.boards[HOME].at > back), 60_000);
if (v) check(all.every((id) => onBoard(v, HOME, id, false)), 'home is not affected: its board is served, with every note', `(${v.boards[HOME].notes.length} notes, by ${v.boxes[v.boards[HOME].by]?.name})`);
for (const i of cabinBoxes) await page.click(`#plugs .plug[data-box="${i}"]`);
await until('the cabin’s boxes are on again', (x) => cabinBoxes.every((i) => x.boxes[i].power === 'on'), 30_000);

// ---- 9. the story ----
v = await view();
check(v.story.length > 0 && v.story.every((s) => typeof s.cause === 'string' && s.cause.length > 0), 'every line of the story names the line of the run it came from', `(${v.story.length} lines)`);
console.log(`the story:\n${v.story.map((s) => `  ${String(Math.round(s.at)).padStart(7)} ${s.head} ${s.detail} [${s.cause}]`).join('\n')}`);
console.log(`incarnations raised in this run: ${JSON.stringify(v.incarnations)}`);
console.log(`the tail's last lines:\n${(await page.textContent('#pcap')).split('\n').slice(-6).join('\n')}`);
if (SHOT) await page.screenshot({ path: SHOT, fullPage: true });

// ---- 9, the same seed and the same actions ----
await page.evaluate(() => window.bramble.pause(true));
// A run that has failed gives no digest: wait at most a minute for it.
const d = await Promise.race([page.evaluate(() => window.bramble.digest()), new Promise((r) => setTimeout(() => r({ step: 0, digest: '', entries: 0, error: 'no digest in 60 s' }), 60_000))]);
if (d.error) check(false, 'the live run gives its digest', `(${d.error}; run errors: ${JSON.stringify((await view()).errors)})`);
const applied = (await view()).applied;
console.log(`the live run at step ${d.step} (virtual ${d.step * 50} ms): ${d.entries} journal entries, digest ${d.digest}; actions ${JSON.stringify(applied)}`);
await page.evaluate(() => window.bramble.pause(false));

// ---- at rest ----
if (REST_S > 0) {
  // A person's window, at the shelf: the tail below is off screen, so no capture is read.
  await page.setViewportSize({ width: 1360, height: 1000 });
  await page.evaluate(() => window.scrollTo(0, 0));
  // With the machine room open (decision 0038): on Wiring for the first half, on Packets (which
  // has the run read the captures every wall second) for the second.
  if (REST_DRAWER) {
    // The Terminal opened and used once, as a visitor would before leaving the tab alone: its
    // laptops run through the rest (decision 0041).
    await openDrawer('sh');
    const term = async (pred, ms) => {
      for (const end = performance.now() + ms; performance.now() < end; await new Promise((r) => setTimeout(r, 200))) {
        const x = await page.evaluate(() => window.bramble.terminal());
        if (pred(x)) return x;
      }
      return null;
    };
    const t = await term((x) => x.made && x.screens[0]?.reading, 180_000);
    await page.fill('#shIn', 'echo at rest; ping -c 1 10.0.0.1');
    await page.press('#shIn', 'Enter');
    const u = t && (await term((x) => x.screens[0].offset > t.screens[0].offset && x.screens[0].reading && /1 received/.test(x.screens[0].text), 60_000));
    check(!!u, 'the Terminal opened and used once before the rest', `(${u ? u.screens[0].text.trim().split('\n').slice(-3).join(' / ') : t ? 'no answer' : 'the laptops were not made'})`);
    terminalUsed = true;
    await openDrawer('map');
  }
  const before = await view();
  const m0 = before.memory;
  const p0 = await pageMemory();
  const w0 = await workerHeap();
  console.log(`\nat rest at ${PACE}x for ${REST_S} s: the boxes' clock ${(before.now / 1000).toFixed(0)} s; simulator ${(m0.simulator / 2 ** 20).toFixed(1)} MiB, devices ${(m0.devices / 2 ** 20).toFixed(1)} MiB; the run's Worker ${w0} MiB; the page ${JSON.stringify(p0)}; chromium ${JSON.stringify(chromiumRss())}`);
  const restStart = performance.now();
  const pages = [p0];
  /** The boxes' clock, the simulator's and the devices' memories, the run Worker's heap and the renderer at the start of the rest and each minute after. */
  const sims = [{ now: before.now, simulator: m0.simulator, devices: m0.devices, worker: w0, renderer: chromiumRss()?.rendererMb ?? null, lost: m0.journalLost }];
  let n = 0;
  // Which devices the simulator polled most in each minute: where the run's time goes.
  const polls = async () => Object.fromEntries((await page.evaluate(() => window.bramble.memoryLog().at(-1)?.memory.each ?? [])).map((d) => [d.name, d.polls]));
  let before0 = await polls();
  while (performance.now() - restStart < REST_S * 1000) {
    await new Promise((r) => setTimeout(r, 60_000));
    n += 1;
    if (REST_DRAWER && n === Math.floor(REST_S / 120)) await openDrawer('pk');
    const x = await view();
    const p = await pageMemory();
    pages.push(p);
    const rss = chromiumRss();
    const w = await workerHeap();
    sims.push({ now: x.now, simulator: x.memory.simulator, devices: x.memory.devices, worker: w, renderer: rss?.rendererMb ?? null, lost: x.memory.journalLost });
    const now0 = await polls();
    const busiest = Object.entries(now0).map(([d, k]) => [d, k - (before0[d] ?? 0)]).sort((a, b) => b[1] - a[1]).slice(0, 4);
    before0 = now0;
    console.log(`  +${n * 60} s, polls in the minute: ${busiest.map(([d, k]) => `${d} ${k}`).join(', ')}`);
    console.log(`  +${n * 60} s: clock ${(x.now / 1000).toFixed(0)} s, simulator ${(x.memory.simulator / 2 ** 20).toFixed(1)} MiB, devices ${(x.memory.devices / 2 ** 20).toFixed(1)} MiB, the run's Worker ${w} MiB after a collection; the page: heap ${p.heapMb} MiB, ${p.nodes} nodes, kept ${JSON.stringify(p.kept)}; chromium ${JSON.stringify(rss)}; answered ${x.visits.filter(ok).length} of the last ${x.visits.length}`);
  }
  const after = await view();
  const lastFew = after.visits.slice(-30);
  const moved = (after.now - before.now) / 1000;
  check(after.errors.length === 0 && !/paused/.test(await page.textContent('#runline')) && moved >= REST_S * PACE * 0.5, 'the boxes’ clock kept moving through the rest', `(${moved.toFixed(0)} s of the boxes’ time in ${REST_S} s; ${after.errors.join('; ') || 'no run errors'})`);
  check(lastFew.length > 0 && lastFew.every(ok) && lastFew.at(-1).at > after.now - 5_000, 'still answering at the end of the rest', `(${lastFew.filter(ok).length} of the last ${lastFew.length}, the last at ${(lastFew.at(-1)?.at / 1000).toFixed(0)} s)`);
  // Flat: after the first minute (the page's caches warm), the heap stays within 25% and 8 MiB
  // of where it was, the DOM within 300 nodes, and every kept history at or under its bound.
  const base = pages[Math.min(1, pages.length - 1)];
  const end = pages.at(-1);
  const maxHeap = Math.max(...pages.slice(1).map((p) => p.heapMb));
  check(maxHeap <= base.heapMb * 1.25 + 8 && end.nodes <= base.nodes + 300 && end.kept.story <= 200 && end.kept.tail <= 60 && end.kept.visits <= 60 && end.kept.lines <= 3000 && end.kept.sent <= 8 && end.kept.apart <= 16 && end.kept.room.said <= 400 * world.boxes.length && end.kept.room.packets <= 200 && end.kept.room.devices <= 64, `the page’s own memory stays flat${REST_DRAWER ? ', with the machine room open on Wiring, then on Packets' : ''}`, `(heap ${pages.map((p) => p.heapMb).join(', ')} MiB; nodes ${base.nodes} → ${end.nodes})`);
  check(await page.evaluate(() => { const t = performance.now(); return new Promise((r) => requestAnimationFrame(() => r(performance.now() - t < 1000))); }), 'the page still draws frames');
  console.log(`after the rest: the simulator ${(after.memory.simulator / 2 ** 20).toFixed(1)} MiB (from ${(m0.simulator / 2 ** 20).toFixed(1)}); the story's last line: ${after.story.at(-1)?.head} ${after.story.at(-1)?.detail}`);
  // Flat (decision 0041): every record the simulator keeps is bounded (captures and the
  // journal rings, the op history, a laptop's output; no frame log, no output for the boxes), and
  // the kit frees what the devices' streams left in the Worker. After the warm-up none of them
  // grows by more than its ceiling, however long the rest; the renderer's resident memory is
  // printed beside them.
  const warm = sims[Math.min(WARM_MIN, sims.length - 1)];
  const last = sims.at(-1);
  const hours = (last.now - warm.now) / 3_600_000;
  const mib = (b) => (b / 2 ** 20).toFixed(1);
  check(sims.length > WARM_MIN && last.simulator - warm.simulator <= REST_SIM_MIB * 2 ** 20, `the simulator’s memory stays flat after warm-up (within ${REST_SIM_MIB} MiB)`, `(${mib(last.simulator - warm.simulator)} MiB in ${hours.toFixed(2)} h of the boxes’ clock after minute ${WARM_MIN}; ${sims.map((s) => mib(s.simulator)).join(', ')} MiB)`);
  check(sims.length > WARM_MIN && last.devices - warm.devices <= REST_DEVICES_MIB * 2 ** 20, `the devices’ memories stay flat after warm-up (within ${REST_DEVICES_MIB} MiB)`, `(${sims.map((s) => mib(s.devices)).join(', ')} MiB)`);
  check(sims.length > WARM_MIN && warm.worker !== null && last.worker !== null && last.worker - warm.worker <= REST_WORKER_MIB, `the run’s Worker’s heap stays flat after warm-up (within ${REST_WORKER_MIB} MiB, after a collection)`, `(${sims.map((s) => s.worker).join(', ')} MiB; the renderer ${sims.map((s) => s.renderer).join(', ')} MB)`);
  check(sims.every((s) => s.lost === 0), 'the run read every journal entry: the ring dropped none it had not read', `(${sims.map((s) => s.lost).join(', ')})`);
  // The tail and a followed request still work at the end: the tail on screen again, new frames
  // in it, and a request begun after the rest followed to its journey.
  await closeDrawer();
  await page.setViewportSize({ width: 1360, height: 3200 });
  await page.evaluate(() => window.scrollTo(0, 0));
  const endAt = (await view()).now;
  const fresh = (t) => (t.frames[0]?.at ?? 0) > endAt && t.status === 200 && t.frames.some((f) => f.from === 'visitor' || f.to === 'visitor');
  const tv = await until('the tail shows new frames and a request after the rest', (x) => x.tail.some((f) => f.at > endAt) && x.trips.some(fresh), 90_000);
  const trip = tv?.trips.findLast(fresh);
  if (trip) {
    await drawn();
    await page.locator(`#trips button[data-r="${trip.id}"]`).click();
    await drawn();
    const pinned = await view();
    check(pinned.pinned === trip.id && trip.frames.length >= 4 && (await page.textContent('#pcap')).trim().split('\n').length >= 4, 'after the rest the tail shows new frames, and a request followed shows its journey', `(${trip.id}: ${trip.frames.length} frames over ${trip.cables.join(' ')}; ${await page.textContent('#trip')})`);
    await page.click('#pinbtn');
  } else check(false, 'after the rest the tail shows new frames, and a request followed shows its journey', `(${tv ? `${tv.tail.length} frames in the tail, ${tv.trips.length} journeys, none after the rest` : 'no view'})`);
}

// ---- 9, continued: the replays, last ----
// The live run is ended first, so that its Worker's memory is free for theirs: two runs at once
// in one renderer have failed to instantiate ("Cannot allocate Wasm memory for new instance").
await page.evaluate(() => window.bramble.stop());
const r0 = performance.now();
const re = await Promise.race([
  page.evaluate(([s, a, n, g]) => window.bramble.replay(s, a, n, 600_000, undefined, g), ['1', applied, d.step, '^members$|reason=members:|^objects$|^reply command=objects ']),
  new Promise((r) => setTimeout(() => r({ error: 'no answer in 300 s' }), 300_000)),
]);
check(re.digest === d.digest && re.entries === d.entries, 'a replay of the seed and the actions gives the same journal', `(${re.entries} entries, ${re.digest?.slice(0, 16)}…, replayed in ${Math.round(performance.now() - r0)} ms${re.error ? `; ${re.error}` : ''})`);
// The lines typed in the machine room are actions like any other: the replay types them at the
// same steps, and the node answers the same, at the same instants.
{
  const same = (x) => !!x && (re.said ?? []).some((s) => s.at === x.at && s.text === x.text);
  const pairs = [typed.members, typed.objects].filter(Boolean);
  check(pairs.length === 2 && pairs.every((p) => same(p.asked) && same(p.answer)), 'the replay types members and objects at the same steps, and the nodes answer the same', `(${pairs.map((p) => `${p.asked.text} at ${Math.round(p.asked.at)} ms: ${p.answer.text.slice(0, 40)}…`).join('; ')}; ${re.said?.length ?? 0} lines matched in the replay)`);
}
// Decisions 0037 and 0041: what the simulator keeps of the run's records changes nothing the boxes do, nor the journal as the run reads it.
const r3 = performance.now();
const whole = await Promise.race([
  page.evaluate(([s, a, n]) => window.bramble.replay(s, a, n, 600_000, { keep: 'all', frameLog: 'all', journal: 'all', opStates: 'all', output: 'all', laptop: 'all' }), ['1', applied, d.step]),
  new Promise((r) => setTimeout(() => r({ error: 'no answer in 300 s' }), 300_000)),
]);
check(whole.digest === d.digest && whole.entries === d.entries, 'a replay that keeps every record gives the same journal', `(${whole.entries} entries, ${whole.digest?.slice(0, 16)}…, replayed in ${Math.round(performance.now() - r3)} ms${whole.error ? `; ${whole.error}` : ''})`);
// Decision 0032, finding 8: a box started again 1 ms after a whole even second of the boxes'
// clock, the instant the owner asks every box for its map, faulted in that instant (`no bucket
// 0`) on wasmnet's page simulator. One replay starts a box again at every such instant seen: Attic
// at 12 s, Barn at 26 s, Attic at 66 s, the added Porch at 104 s, Attic at 140, 148, 150, 158,
// 160, 168 and 180 s (each + 1 ms; an action at step n is carried out at n x 50 ms + 1 ms).
const RESTARTS = [[2, 200, 240], [1, 300, 520], [2, 1_000, 1_320], [3, 2_000, 2_080], [2, 2_684, 2_800], [2, 2_900, 2_960], [2, 2_980, 3_000], [2, 3_100, 3_160], [2, 3_180, 3_200], [2, 3_300, 3_360], [2, 3_500, 3_600]];
const restarts = [
  // Box 0 entered by the live run's owner key, at the step the live run did it (decision 0064):
  // the same seed boots the same box 0, so its admission is the live run's.
  ...applied.filter((a) => a.action.kind === 'enter'),
  { step: 1_400, action: { kind: 'add', box: 3 } },
  { step: 1_401, action: { kind: 'invite', box: 3 } },
  ...RESTARTS.flatMap(([box, off, on]) => [{ step: off, action: { kind: 'unplug', box } }, { step: on, action: { kind: 'plug', box } }]),
  // A line typed to the first box in the step it is started again, before it can say booted
  // (the machine room's console, decision 0038): held, and typed when it does.
  { step: RESTARTS[0][2], action: { kind: 'type', box: RESTARTS[0][0], line: 'objects' } },
].sort((a, b) => a.step - b.step);
const RESTARTS_END = 3_620;
// In a page of its own, its live run stopped: the instances of this one's live run take no room
// from the replay's eleven starts.
const own = await browser.newPage();
await own.goto(url);
await own.waitForFunction(() => document.body.dataset.state !== 'loading', null, { timeout: 300_000 });
await own.evaluate(() => window.bramble.stop());
const r2 = performance.now();
const restarted = await Promise.race([
  own.evaluate(([s, a, n, g]) => window.bramble.replay(s, a, n, 600_000, undefined, g), ['1', restarts, RESTARTS_END, '^objects$|^reply command=objects |^booted ']),
  new Promise((r) => setTimeout(() => r({ error: 'no answer in 300 s' }), 300_000)),
]);
await own.close();
{
  const [box, , on] = RESTARTS[0];
  const s = (restarted.said ?? []).filter((x) => x.box === box && x.at >= on * 50);
  const held = s.find((x) => x.rec === 'in' && x.text === 'objects' && x.held);
  const boot = s.find((x) => x.rec === 'out' && x.text.startsWith('booted '));
  const sent = s.find((x) => x.rec === 'in' && x.text === 'objects' && !x.held);
  const answer = s.find((x) => x.rec === 'out' && x.text.startsWith('reply command=objects '));
  check(!!held && !!boot && !!sent && !!answer && held.at <= boot.at && sent.at >= boot.at && answer.at >= sent.at, 'a line typed to a box in the step it is started again is held until it says booted, then typed and answered', `(${held ? `held at ${held.at} ms` : 'not held'}; booted at ${boot?.at} ms; typed at ${sent?.at} ms; ${answer?.text ?? 'no answer'})`);
}
// Each start: when the box said `booted` after it (within 5 s); else the simulator's refusal of the
// start, in its words; else that it had not booted when the replay ended.
const bootedAfter = RESTARTS.map(([box, , on]) => {
  const at = restarted.booted?.find((b) => b.device === `n${box}` && b.at >= on * 50 && b.at < on * 50 + 5_000)?.at;
  const refused = restarted.refused?.find((r) => r.box === box && r.at >= on * 50 && r.at < on * 50 + 5_000);
  return at !== undefined ? at : refused ? `start refused: ${refused.why.split('\n')[0]}` : `not booted by step ${restarted.step}`;
});
check(
  restarted.step === RESTARTS_END && !restarted.error && bootedAfter.every((at) => typeof at === 'number'),
  'a box started again at a whole even second (+ 1 ms) boots: eleven instants, one replay',
  `(${restarted.error ? `${restarted.error} at step ${restarted.step}` : `step ${restarted.step}`} in ${Math.round(performance.now() - r2)} ms wall; booted at ${JSON.stringify(bootedAfter)} ms)`,
);
{
  // A start the simulator refuses: in a page of its own whose run's Worker has its next
  // instantiation fail when the check arms it, once the Worker has instantiated nothing for 3 s
  // (a replica started elsewhere would take it otherwise), just before the box is plugged in:
  // the first time as when the tab is out of memory, the second for another reason. The box shows
  // off, in words that say out of memory only for the first; the simulator's words go to the
  // console; plugged in again, it boots.
  const failing = await browser.newPage();
  const warned = [];
  failing.on('console', (m) => m.type() === 'warning' && warned.push(m.text()));
  await failing.route('**/run.js', async (route) => {
    const body = await (await route.fetch()).text();
    const arm = `{ const real = WebAssembly.instantiate; globalThis.checkInstances = 0; globalThis.checkArmed = null;
      WebAssembly.instantiate = function (...a) { globalThis.checkInstances++; const e = globalThis.checkArmed; if (!e) return real.apply(this, a); globalThis.checkArmed = null;
        return Promise.reject(e === 'memory' ? new RangeError('WebAssembly.instantiate(): Out of memory: made to fail by the check') : new Error('no instance: made to fail by the check')); }; }\n`;
    await route.fulfill({ body: arm + body, contentType: 'text/javascript' });
  });
  await failing.goto(url);
  await failing.waitForFunction(() => document.body.dataset.state !== 'loading', null, { timeout: 300_000 });
  const status = () => failing.evaluate(() => window.bramble.view().boxes[2].status);
  const waitStatus = async (pred, ms) => {
    for (const end = performance.now() + ms; performance.now() < end; await new Promise((r) => setTimeout(r, 200))) if (pred(await status())) return true;
    return false;
  };
  const up = (s) => !s.startsWith('off') && s !== 'starting up';
  const booted = await waitStatus(up, 120_000);
  const worker = () => failing.workers().find((w) => w.url().endsWith('/run.js'));
  const quiet = async () => {
    let last = -1;
    for (const end = performance.now() + 60_000; performance.now() < end; await new Promise((r) => setTimeout(r, 3_000))) {
      const n = await worker()?.evaluate(() => globalThis.checkInstances);
      if (n !== undefined && n === last) return true;
      last = n ?? -1;
    }
    return false;
  };
  const once = async (words, raw, why) => {
    await failing.evaluate(() => window.bramble.act({ kind: 'unplug', box: 2 }));
    const off = (await waitStatus((s) => s.startsWith('off'), 30_000)) && (await quiet());
    await worker()?.evaluate((e) => (globalThis.checkArmed = e), why);
    await failing.evaluate(() => window.bramble.act({ kind: 'plug', box: 2 }));
    const refused = await waitStatus((s) => s === `off · ${words}`, 30_000);
    const said = warned.some((w) => w.includes(`${words}: `) && w.includes(raw));
    await failing.evaluate(() => window.bramble.act({ kind: 'plug', box: 2 }));
    const again = await waitStatus(up, 60_000);
    return { off, refused, said, again, now: await status() };
  };
  const memory = await once('could not start: this tab is out of memory', 'Out of memory: made to fail by the check', 'memory');
  const other = await once('could not start', 'no instance: made to fail by the check', 'other');
  const ok = (r) => r.off && r.refused && r.said && r.again;
  check(booted && ok(memory), 'a start the simulator refuses for memory shows the box off, “this tab is out of memory”, the refusal in the console; plugged in again, it boots', `(booted ${booted}; ${JSON.stringify(memory)})`);
  check(ok(other), 'a start refused for another reason says “could not start” alone, the refusal in the console; plugged in again, it boots', `(${JSON.stringify(other)})`);
  await failing.close();
}
const LONG_STEP = 6_100;
const r1 = performance.now();
const long = await Promise.race([
  page.evaluate(([s, a, n]) => window.bramble.replay(s, a, n, 400_000), ['1', applied, LONG_STEP]),
  new Promise((r) => setTimeout(() => r({ error: 'no answer in 420 s' }), 420_000)),
]);
const slowest = (long.slow ?? []).at(-1);
check(long.step === LONG_STEP && !long.error, `the boxes’ clock still moves at ${(LONG_STEP * 50) / 1000} s`, `(${long.error ? `${long.error} at step ${long.step}` : `step ${long.step}`} in ${Math.round(performance.now() - r1)} ms wall; slow steps ${long.slow?.length ?? 0}${slowest ? `, the last at the simulator's ${slowest.virtualMs} ms` : ''})`);
console.log(`chromium RSS after the long replay: ${JSON.stringify(chromiumRss())}; its simulator ${long.memory ? `${(long.memory.simulator / 2 ** 20).toFixed(1)} MiB, devices ${(long.memory.devices / 2 ** 20).toFixed(1)} MiB` : '?'}`);

check(errors.length === 0, 'no page errors', errors.slice(0, 5).join(' | '));
{
  // The terminal is fetched only when its tab is opened (decision 0039): its glue, and the core
  // modules none of the components loaded at start shares.
  const assets = JSON.parse(fs.readFileSync(path.join(site, 'assets.json'), 'utf8'));
  const atStart = new Set(Object.values(assets.components).flatMap((c) => c.coreModules.map((m) => m.path)));
  const demand = Object.values(assets.onDemand ?? {}).flatMap((c) => [c.module, ...c.coreModules.map((m) => m.path).filter((p) => !atStart.has(p))]);
  const got = requested.filter((u) => demand.some((p) => u.endsWith(`/${p}`)));
  if (terminalUsed) console.log(`the Terminal was opened for the rest: ${got.length} requests for its ${demand.length} on-demand files then`);
  else check(demand.length > 0 && got.length === 0 && !(await page.evaluate(() => window.bramble.terminal().made)), 'a run that never opens the Terminal fetches nothing of it', `(${requested.length} requests; ${demand.length} on-demand files${got.length ? `; fetched ${got.join(', ')}` : ''})`);
}
console.log(`chromium RSS at the end: ${JSON.stringify(chromiumRss())}`);
await browser.close();
server.close();
console.log(failed === 0 ? 'all checks passed' : `${failed} check(s) failed`);
process.exit(failed === 0 ? 0 : 1);
