// The playground's check, in headless Chromium (decisions 0027, 0029 and 0032): serve dist/, open
// the page and use it as a person would, reading only what the page shows and what it reports of
// the run. The world is two places: Shed and Barn at home, Attic at the cabin, a place for a
// fourth; the noticeboard on two replicas, and a front per place that a visitor reaches by the
// name `noticeboard.local`, with nothing configured but an address.
//
//   1. It loads and starts the boxes and the noticeboard live at the default pace (four to one):
//      every box a member, a replica at each place, each place's way in held by one box, and the
//      visitor at home served by name.
//   2. A note is written and added at home: the board shows it, copied, and the shelf shows it on
//      two boxes; a visitor at the cabin sees it too.
//   3. With the packet tail on screen, the plug of the box holding home's way in is pulled: the
//      way in moves to the other home box (the story says so, from its `front-take`), every look
//      begun 8 s after the pull is answered at the same address, the others suspect the box and
//      mark it down, every note has two copies on boxes that are on. The tail lists a request
//      that was retried or waited; following it shows the unanswered attempt, and "watch it on
//      the shelf" lights the cables it crossed.
//   4. It is plugged back in: it returns with its disk, every box reports one view; 30 s on, the
//      run keeps its pace and the requests are answered (but for one in flight when the way in
//      moved back: decision 0030, finding 1).
//   5. The cabin is cut off: home is served by home; a note added at home is on home's board;
//      the visitor moves to the cabin, whose board does not have it; a note added at the cabin is
//      shown not yet copied; the link is put back: every box reports one view, both boards list
//      every note, copied, and the story says the notes caught up.
//   6. A box's network cable is pulled (it keeps power): the others mark it down, home's way in
//      stays where it is; it is put back and every box reports one view.
//   7. A fourth box is added at the cabin and invited: it joins, and every box lists it.
//   8. Every box at the cabin is switched off: the cabin's visitor is told the noticeboard cannot
//      be reached there, and home's is not affected. They are switched back on.
//   9. The story said each of these, each line from a line of the run. No page errors; a replay
//      of the same seed and the same actions, in a Worker of its own, gives the same journal (its
//      digest at the same step); a box started again 1 ms after a whole even second boots, at
//      each instant one faulted at (decision 0032, finding 8); and replayed on to 305 s the
//      boxes' clock still moves. The replays run last, after the live run is ended.
//
// Before the replays, with REST_S set, the page is left alone that many wall seconds at the
// default pace with the shelf on screen, and its own memory (the main thread's heap after a
// collection, its DOM nodes, what it keeps of the run) and the simulator's are printed; the
// page's own must stay flat, and so must the simulator's after its first WARM_MIN minutes (it
// keeps rings of packets, decision 0037). At the end the tail is brought on screen again: it
// shows new frames, and a request begun after the rest is followed to its journey.
//
//   node test/run.mjs     CHROMIUM=<path>  SPEED (default: the page's, 4)  REST_S (default 0)  SHOT=<png path>

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

import { serve } from '../scripts/serve.mjs';

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const site = path.join(web, 'dist');
if (!fs.existsSync(path.join(site, 'main.js'))) {
  console.error('dist/ is not built: run `npm run build` first');
  process.exit(2);
}
const SPEED = process.env.SPEED ? Number(process.env.SPEED) : null;
const PACE = SPEED ?? 4;
const REST_S = Number(process.env.REST_S ?? 0);
/** The rest's warm-up, in minutes (the captures' rings fill), and what the simulator may grow by after it, per hour of the boxes' clock (decision 0037). */
const WARM_MIN = 5;
const REST_GROWTH_MIB = 64;
const SHOT = process.env.SHOT;
const server = await serve(site, { port: 0 });
const url = `http://127.0.0.1:${server.address().port}/bramble/${SPEED ? `?speed=${SPEED}` : ''}`;
const executablePath = process.env.CHROMIUM ?? (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : undefined);
const browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
// Tall enough that the shelf and the packet tail are both on screen: the run reads the cables'
// captures only while the tail is seen.
const page = await browser.newPage({ viewport: { width: 1360, height: 3200 } });
const cdp = await page.context().newCDPSession(page);
await cdp.send('Performance.enable');
const errors = [];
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

// ---- 2. a note at home, copied; seen at the cabin ----
const first = await addNote('Bring jars on Saturday');
v = await until('the note is on home’s board, copied', (x) => onBoard(x, HOME, first) && x.visitorAt === HOME && x.lastVisit?.site === HOME, 60_000);
if (v) {
  const li = (await paneLists((l) => l.some((n) => n.id === first && n.copied))).find((n) => n.id === first);
  check(!!li && li.copied && /Bring jars on Saturday/.test(li.text) && !/not yet copied/.test(li.text), 'the pane lists the note, copied, as the app served it', `(${JSON.stringify(li)}; ${await page.textContent('#sent')})`);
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
  if (victimRan) check(!!said(v, /starts running the noticeboard/, pullAt), 'a stand-in started', `(${said(v, /starts running/, pullAt)?.head})`);
  const copies = v.sent.map((s) => v.boxes.filter((b) => b.power === 'on' && b.notes.includes(s.id)).map((b) => b.name));
  check(copies.every((h) => h.length >= 2), 'every note has two copies on boxes that are on', `(${copies.map((h) => h.join('+')).join(', ')})`);
  console.log(`the browser’s wait: ${said(v, /browser waited/, pullAt)?.head ?? '(no request was in flight across the move)'}`);
  await drawn();
  const step3 = await page.textContent('#step3');
  const unanswered = v.visits.filter((q) => q.at > pullAt && !ok(q));
  check(/^(Still there|It was gone for a moment)/.test(step3), 'the steps at the top say it is still there', `(${step3}; requests not answered since the pull: ${unanswered.map((q) => `${q.id}: ${q.status || q.failed}`).join(', ') || 'none'})`);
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
}

// ---- 4. plug it back in ----
await page.click(`#plugs .plug[data-box="${victim}"]`);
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
  // The box whose cable was out took a way in of its own behind it; with the cable back, it lets
  // go once it hears the holder again, and until then its front may answer a request with its
  // router's 503 (decision 0035, finding 1: up to about 0.6 s). Any request at home not answered
  // from the cable pull on must be one of those: a 503 answered within a second of the cable's
  // return.
  const x = await view();
  const back = x.applied.findLast((p) => p.action.kind === 'cable' && p.action.box === cabled && p.action.up);
  const backMs = back ? back.step * 50 : Infinity;
  const missed = x.visits.filter((q) => q.site === HOME && sentAt(q) > cableAt && !ok(q));
  console.log(`requests at home from the cable pull on, not answered: ${missed.map((q) => `${q.id} sent ${Math.round(sentAt(q))} ms, answered ${Math.round(q.at)} ms: ${q.status || q.failed}`).join(', ') || 'none'} (the cable back at ${backMs} ms)`);
  check(missed.every((q) => q.status === 503 && q.at >= backMs && q.at <= backMs + 1_000), 'from the cable pull on, every request at home is answered, but for a 503 within a second of the cable’s return', `(${missed.length} such)`);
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
  const before = await view();
  const m0 = before.memory;
  const p0 = await pageMemory();
  console.log(`\nat rest at ${PACE}x for ${REST_S} s: the boxes' clock ${(before.now / 1000).toFixed(0)} s; simulator ${(m0.simulator / 2 ** 20).toFixed(1)} MiB, devices ${(m0.devices / 2 ** 20).toFixed(1)} MiB; the page ${JSON.stringify(p0)}; chromium ${JSON.stringify(chromiumRss())}`);
  const restStart = performance.now();
  const pages = [p0];
  /** The boxes' clock and the simulator's memory at the start of the rest and each minute after. */
  const sims = [{ now: before.now, simulator: m0.simulator }];
  let n = 0;
  // When the run reached its last-resort pause (the simulator's memory, decision 0027), if it did: the minute it was first seen.
  let pausedAt = null;
  // Which devices the simulator polled most in each minute: where the run's time goes.
  const polls = async () => Object.fromEntries((await page.evaluate(() => window.bramble.memoryLog().at(-1)?.memory.each ?? [])).map((d) => [d.name, d.polls]));
  let before0 = await polls();
  while (performance.now() - restStart < REST_S * 1000) {
    await new Promise((r) => setTimeout(r, 60_000));
    n += 1;
    const x = await view();
    const p = await pageMemory();
    pages.push(p);
    sims.push({ now: x.now, simulator: x.memory.simulator });
    const now0 = await polls();
    const busiest = Object.entries(now0).map(([d, k]) => [d, k - (before0[d] ?? 0)]).sort((a, b) => b[1] - a[1]).slice(0, 4);
    before0 = now0;
    console.log(`  +${n * 60} s, polls in the minute: ${busiest.map(([d, k]) => `${d} ${k}`).join(', ')}`);
    if (pausedAt === null && x.story.some((s) => s.cause === 'run memory')) pausedAt = { wallS: n * 60, clockS: Math.round(x.now / 1000), simMiB: Math.round(x.memory.simulator / 2 ** 20) };
    console.log(`  +${n * 60} s: clock ${(x.now / 1000).toFixed(0)} s, simulator ${(x.memory.simulator / 2 ** 20).toFixed(1)} MiB, devices ${(x.memory.devices / 2 ** 20).toFixed(1)} MiB; the page: heap ${p.heapMb} MiB, ${p.nodes} nodes, kept ${JSON.stringify(p.kept)}; chromium ${JSON.stringify(chromiumRss())}; answered ${x.visits.filter(ok).length} of the last ${x.visits.length}`);
  }
  const after = await view();
  const lastFew = after.visits.slice(-30);
  const moved = (after.now - before.now) / 1000;
  check(after.errors.length === 0 && !/paused/.test(await page.textContent('#runline')) && moved >= REST_S * PACE * 0.5, 'the boxes’ clock kept moving through the rest', `(${moved.toFixed(0)} s of the boxes’ time in ${REST_S} s; ${after.errors.join('; ') || 'no run errors'}${pausedAt ? `; the simulator reached the 2 GiB pause within ${pausedAt.wallS} s of the rest, the boxes' clock at ${pausedAt.clockS} s` : ''})`);
  check(lastFew.length > 0 && lastFew.every(ok) && lastFew.at(-1).at > after.now - 5_000, 'still answering at the end of the rest', `(${lastFew.filter(ok).length} of the last ${lastFew.length}, the last at ${(lastFew.at(-1)?.at / 1000).toFixed(0)} s)`);
  // Flat: after the first minute (the page's caches warm), the heap stays within 25% and 8 MiB
  // of where it was, the DOM within 300 nodes, and every kept history at or under its bound.
  const base = pages[Math.min(1, pages.length - 1)];
  const end = pages.at(-1);
  const maxHeap = Math.max(...pages.slice(1).map((p) => p.heapMb));
  check(maxHeap <= base.heapMb * 1.25 + 8 && end.nodes <= base.nodes + 300 && end.kept.story <= 200 && end.kept.tail <= 60 && end.kept.visits <= 60 && end.kept.lines <= 3000 && end.kept.sent <= 8 && end.kept.apart <= 16, 'the page’s own memory stays flat', `(heap ${pages.map((p) => p.heapMb).join(', ')} MiB; nodes ${base.nodes} → ${end.nodes})`);
  check(await page.evaluate(() => { const t = performance.now(); return new Promise((r) => requestAnimationFrame(() => r(performance.now() - t < 1000))); }), 'the page still draws frames');
  console.log(`after the rest: the simulator ${(after.memory.simulator / 2 ** 20).toFixed(1)} MiB (from ${(m0.simulator / 2 ** 20).toFixed(1)}); the story's last line: ${after.story.at(-1)?.head} ${after.story.at(-1)?.detail}`);
  // Flat (decision 0037): each capture is a ring of its newest packets and the frame log keeps
  // nothing, so after the rings fill the simulator grows only by the journal and the boxes'
  // output, REST_GROWTH_MIB per hour of the boxes' clock at most.
  const warm = sims[Math.min(WARM_MIN, sims.length - 1)];
  const hours = (after.now - warm.now) / 3_600_000;
  const grown = (after.memory.simulator - warm.simulator) / 2 ** 20;
  check(sims.length > WARM_MIN && grown <= REST_GROWTH_MIB * Math.max(hours, 0.25), 'the simulator’s memory stays flat after warm-up', `(${grown.toFixed(1)} MiB in ${hours.toFixed(2)} h of the boxes’ clock after minute ${WARM_MIN}; ${sims.map((s) => (s.simulator / 2 ** 20).toFixed(0)).join(', ')} MiB)`);
  // The tail and a followed request still work at the end: the tail on screen again, new frames
  // in it, and a request begun after the rest followed to its journey.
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
  page.evaluate(([s, a, n]) => window.bramble.replay(s, a, n), ['1', applied, d.step]),
  new Promise((r) => setTimeout(() => r({ error: 'no answer in 300 s' }), 300_000)),
]);
check(re.digest === d.digest && re.entries === d.entries, 'a replay of the seed and the actions gives the same journal', `(${re.entries} entries, ${re.digest?.slice(0, 16)}…, replayed in ${Math.round(performance.now() - r0)} ms${re.error ? `; ${re.error}` : ''})`);
// Decision 0037: what the simulator keeps of the frames changes nothing the boxes do.
const r3 = performance.now();
const whole = await Promise.race([
  page.evaluate(([s, a, n]) => window.bramble.replay(s, a, n, 600_000, { keep: null, frameLog: null }), ['1', applied, d.step]),
  new Promise((r) => setTimeout(() => r({ error: 'no answer in 300 s' }), 300_000)),
]);
check(whole.digest === d.digest && whole.entries === d.entries, 'a replay that keeps every frame’s record gives the same journal', `(${whole.entries} entries, ${whole.digest?.slice(0, 16)}…, replayed in ${Math.round(performance.now() - r3)} ms${whole.error ? `; ${whole.error}` : ''})`);
// Decision 0032, finding 8: a box started again 1 ms after a whole even second of the boxes'
// clock, the instant the owner asks every box for its map, faulted in that instant (`no bucket
// 0`) on wasmnet's page simulator. One replay starts a box again at every such instant seen: Attic
// at 12 s, Barn at 26 s, Attic at 66 s, the added Porch at 104 s, Attic at 140, 148, 150, 158,
// 160, 168 and 180 s (each + 1 ms; an action at step n is carried out at n x 50 ms + 1 ms).
const RESTARTS = [[2, 200, 240], [1, 300, 520], [2, 1_000, 1_320], [3, 2_000, 2_080], [2, 2_684, 2_800], [2, 2_900, 2_960], [2, 2_980, 3_000], [2, 3_100, 3_160], [2, 3_180, 3_200], [2, 3_300, 3_360], [2, 3_500, 3_600]];
const restarts = [
  { step: 1_400, action: { kind: 'add', box: 3 } },
  { step: 1_401, action: { kind: 'invite', box: 3 } },
  ...RESTARTS.flatMap(([box, off, on]) => [{ step: off, action: { kind: 'unplug', box } }, { step: on, action: { kind: 'plug', box } }]),
].sort((a, b) => a.step - b.step);
const RESTARTS_END = 3_620;
const r2 = performance.now();
const restarted = await Promise.race([
  page.evaluate(([s, a, n]) => window.bramble.replay(s, a, n), ['1', restarts, RESTARTS_END]),
  new Promise((r) => setTimeout(() => r({ error: 'no answer in 300 s' }), 300_000)),
]);
// Each start: when the box said `booted` after it (within 5 s), or null.
const bootedAfter = RESTARTS.map(([box, , on]) => restarted.booted?.find((b) => b.device === `n${box}` && b.at >= on * 50 && b.at < on * 50 + 5_000)?.at ?? null);
check(
  restarted.step === RESTARTS_END && !restarted.error && bootedAfter.every((at) => at !== null),
  'a box started again at a whole even second (+ 1 ms) boots: eleven instants, one replay',
  `(${restarted.error ? `${restarted.error} at step ${restarted.step}` : `step ${restarted.step}`} in ${Math.round(performance.now() - r2)} ms wall; booted at ${JSON.stringify(bootedAfter)} ms)`,
);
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
console.log(`chromium RSS at the end: ${JSON.stringify(chromiumRss())}`);
await browser.close();
server.close();
console.log(failed === 0 ? 'all checks passed' : `${failed} check(s) failed`);
process.exit(failed === 0 ? 0 : 1);
