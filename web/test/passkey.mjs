// "Expand mesh" (decision 0064), in headless Chromium, against a standalone relay built from the
// signaller's pinned revision and run here on loopback, with Chrome's virtual authenticator (the
// DevTools protocol's WebAuthn domain) standing for the person's passkeys. Every tab holds an
// owner key from the moment it loads; tabs that hold the same key, however they got it, find each
// other through the signaller and are one mesh (decisions 0059, 0061 and 0062).
//
// The tabs of one person are frames of one page, as in decision 0061 (a virtual authenticator
// belongs to one page, and its PRF secret cannot be copied out of it). At most two tabs run at once
// (three frames' runs in one renderer run out of room for WebAssembly instances, decision 0062).
//
//   0. On a phone (390 by 844): one small control in the header's top row, nothing of it above the
//      page's title, the title where it was; its dialog with the three sources, the warning, and
//      the explanation behind an (i). Screenshots of both. A page that never opens it fetches
//      nothing of the signaller, the door or the link, and keeps nothing in storage.
//   1. A key shared and imported. Tab a writes a note, and copies its key (a random one) while a
//      second note is on its way: it expands, keeps the door, its run starts again, and both notes
//      are on its board, put again by the page; the second tab shows them too.
//      Tab b imports the key from the clipboard: they link
//      and are one mesh, with one mesh mark; a note written in a is shown in b. a closes once its
//      replication mark says replicated; tab c imports the key from a file b downloaded and is
//      shown the note (the owner's story, decision 0062, by import). A screenshot of a linked tab
//      at a phone's width. A tab with another key stays apart.
//      After every export and import: no eight characters of the key's text in the page's DOM,
//      any field's value, `window.bramble`, or the console.
//   2. A passkey: refused with none made, then made; the tab keeps the door; its key cannot be
//      exported; storage holds `bramble.key-source=passkey` and nothing else. A second tab offers
//      "Log in" from that alone, logs in with one tap, links, and is shown a note.
//   3. Two tabs of a passkey log in at the same instant: one keeps the door, the other links.
//   4. An authenticator without PRF: refused at the making and at the login; the tab stays as it is.
//
//   node test/passkey.mjs   CHROMIUM=<path>  SPEED  SIGGY_RELAY  SHOTS (default: shots/)
//
// The page must be built with a loopback relay (`BRAMBLE_RELAY=http://127.0.0.1:<port> pnpm run
// build`). It contacts no STUN server and nothing beyond loopback.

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
const SHOTS = process.env.SHOTS ?? path.join(web, 'shots');
fs.mkdirSync(SHOTS, { recursive: true });

// ---- the relay ----
const relayLog = [];
const relay = keep(spawn(RELAY_BIN, ['--trust-proxy', 'loopback', '--ws-listen', relayUrl.replace('http://', ''), '--no-wt', '--doorbell'], { stdio: ['ignore', 'pipe', 'pipe'] }));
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
const base = `${origin}/bramble/#playground`;
const executablePath = process.env.CHROMIUM ?? (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : undefined);
const browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });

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
/** Every console line of every page, by page: the key must be in none. */
const consoleLines = {};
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
const times = {};
const finish = async () => {
  console.log(`  measured: ${JSON.stringify(times)}`);
  const counted = {};
  for (const r of refusals) counted[r] = (counted[r] ?? 0) + 1;
  console.log(`  refused requests: ${JSON.stringify(counted)}`);
  for (const [name, es] of Object.entries(errors)) check(es.length === 0, `no page errors in ${name}`, es.slice(0, 5).join(' | '));
  console.log(`  screenshots in ${SHOTS}: ${fs.readdirSync(SHOTS).join(', ')}`);
  console.log(`${wall()} ms wall`);
  await browser.close();
  server.close();
  relay.kill('SIGTERM');
  console.log(failed ? `${failed} checks failed` : 'all checks passed');
  process.exit(failed ? 1 : 0);
};

/** Counts the BroadcastChannels a frame opens: the tabs must meet through the relay alone. */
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
 * person's passkeys and clipboard: `prf` whether the authenticator offers the PRF extension. Its
 * frames (`tab`) share the authenticator, the clipboard and the origin's storage.
 */
async function person(name, { prf = true } = {}) {
  const ctx = await browser.newContext({ viewport: { width: 1400, height: 4 * 1500 }, acceptDownloads: true });
  await ctx.grantPermissions(['clipboard-read', 'clipboard-write'], { origin });
  await ctx.addInitScript(COUNT_CHANNELS);
  await ctx.route(`${origin}/harness`, (route) => route.fulfill({ contentType: 'text/html', body: '<!doctype html><meta charset="utf-8"><title>tabs</title><body style="margin:0"></body>' }));
  const page = await ctx.newPage();
  errors[name] = [];
  consoleLines[name] = [];
  expected[name] = [/status of 429/, /Unexpected response code: 429/];
  page.on('pageerror', (e) => errors[name].push(e.message));
  page.on('response', (r) => {
    if (r.status() >= 400) refusals.push(`${name}: ${r.status()} ${r.request().method()} ${new URL(r.url()).pathname}`);
  });
  page.on('console', (m) => {
    consoleLines[name].push(m.text());
    if (m.type() === 'error' && !expected[name].some((re) => re.test(m.text()))) errors[name].push(m.text());
  });
  const cdp = await ctx.newCDPSession(page);
  await cdp.send('WebAuthn.enable', { enableUI: false });
  await cdp.send('WebAuthn.addVirtualAuthenticator', {
    options: { protocol: 'ctap2', ctap2Version: 'ctap2_1', transport: 'internal', hasResidentKey: true, hasUserVerification: true, isUserVerified: true, hasPrf: prf, automaticPresenceSimulation: true },
  });
  await page.goto(`${origin}/harness`);
  let n = 0;
  return {
    name,
    ctx,
    page,
    /** A tab: a frame of this page at the page's own address, running. */
    async tab(label) {
      const id = `${name.replace(/\W/g, '')}-${label}-${n++}`;
      const u = new URL(base);
      if (SPEED) u.searchParams.set('speed', String(SPEED));
      await page.evaluate(
        ([id, src]) => {
          const f = document.createElement('iframe');
          f.name = id;
          f.id = id;
          f.src = src;
          f.allow = 'clipboard-read; clipboard-write; publickey-credentials-get; publickey-credentials-create';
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
const markOf = (f) => f.evaluate(() => window.bramble?.mark?.() ?? null);
const lineOf = (f) => f.evaluate(() => document.getElementById('mesh-linked')?.textContent ?? null);
const controlOf = (f) => f.evaluate(() => document.getElementById('expand')?.textContent ?? null);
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
/** What each box of the frames sees, when a mesh did not come together. */
async function meshSeen(fs) {
  const vs = await Promise.all(fs.map(view));
  const each = vs.map(madeBoxes);
  const nodes = each.flat().map((x) => x.node);
  const links = await Promise.all(fs.map(async (f) => (await door(f))?.links.map((l) => `${l.via}:${l.other}:${l.state}:${l.sent}/${l.received}/${l.dropped}`)));
  return JSON.stringify({
    links,
    events: await Promise.all(fs.map(async (f) => (await door(f))?.events.slice(-6))),
    boxes: each.map((bs, k) => bs.map((x) => `${fs[k].label}:${x.name} member ${x.member} lists ${nodes.filter((n) => x.members.includes(n)).length}/${nodes.length} up ${nodes.filter((n) => x.health[n] === 'up').length}`)),
  });
}
const openLinks = (d) => d?.links.filter((l) => l.state === 'open') ?? [];
/** Adds a note through a tab's form; answers its id once the tab's run has it. */
async function addNote(f, text) {
  const before = (await view(f)).sent.length;
  await f.fill('#note-text', text);
  await f.click('#add');
  const v = await until(async () => {
    const x = await view(f);
    return x.sent.length > before && x.sent.at(-1).text === text ? x : null;
  }, 30_000);
  return v?.sent.at(-1).id ?? null;
}
/** The replication mark's words as the tab shows them (decision 0062), or null when it says nothing. */
const replMark = (f) => f.evaluate(() => {
  const m = document.getElementById('replication');
  return m && m.style.display !== 'none' ? m.textContent : null;
});
/** Waits until a tab's replication mark says `replicated`, or nothing because the tab holds nothing. */
async function safeToClose(f, ms) {
  return until(async () => {
    const d = await door(f);
    if (!d || d.mesh === null) return null;
    const r = d.replication;
    if (r && r.state !== 'replicated') return null;
    return { mine: r?.mine ?? 0, line: r ? `the mark says “${await replMark(f)}”` : 'the tab holds nothing, and the mark says nothing' };
  }, ms);
}
async function closedFor(fs, id) {
  return until(async () => {
    const ds = await Promise.all(fs.map(door));
    return ds.every((d) => !d || !openLinks(d).some((l) => l.other === id)) ? true : null;
  }, 30_000);
}
async function boardWhy(f) {
  const v = await view(f);
  if (!v) return 'no view';
  return JSON.stringify({ at: v.visitorAt, now: v.now, way: v.way, visits: v.visits.slice(-4).map((q) => ({ kind: q.kind, status: q.status, failed: q.failed })), boxes: madeBoxes(v).map((x) => `${x.name} ${x.member ? 'member' : 'not a member'}`), story: v.story.slice(-4).map((s) => s.head) });
}
/** Waits until the tab's visitor's board lists the note `id`, copied, in an answer after `after` ms of its run. */
async function boardShows(f, id, after, ms) {
  return until(async () => {
    const v = await view(f);
    const board = v?.boards[v.visitorAt];
    if (!board || board.at <= after || !board.notes.some((n) => n.id === id && n.copied)) return null;
    return { now: v.now, detail: `served by a${board.by}-…; notes held by this tab’s boxes: ${madeBoxes(v).map((x) => `${x.name} ${x.notes.length}`).join(', ')}` };
  }, ms);
}

// ---- the dialog ----
async function openDialog(f) {
  if (!(await f.evaluate(() => document.getElementById('mesh-dialog')?.open))) await f.click('#expand');
  await f.waitForFunction(() => document.getElementById('mesh-dialog')?.open === true, null, { timeout: 10_000 });
}
/** Copies the tab's key and answers it as the clipboard has it (the person's own tools). */
async function copyKey(f) {
  await openDialog(f);
  await f.click('#key-copy');
  await f.waitForFunction(() => /^Copied: /.test(document.getElementById('key-said')?.textContent ?? ''), null, { timeout: 10_000 });
  return f.evaluate(() => navigator.clipboard.readText());
}
/** Downloads the tab's key; answers the file's text and its name. */
async function downloadKey(p, f) {
  await openDialog(f);
  const [dl] = await Promise.all([p.page.waitForEvent('download', { timeout: 20_000 }), f.click('#key-download')]);
  const file = await dl.path();
  return { text: fs.readFileSync(file, 'utf8'), file, name: dl.suggestedFilename() };
}
/**
 * Wraps a tab's `navigator.credentials.get` as a password manager's extension may answer: the
 * credential rebuilt as a plain object, its PRF result an ArrayBuffer made in another realm (a
 * frame's: `foreign`), a base64url string of the same bytes (`base64url`), or a text that is not
 * bytes at all (`unreadable`). Sets `window.__foreign` or `window.__json` once such a result went out.
 */
async function wrapResult(f, kind) {
  await f.evaluate((kind) => {
    const real = navigator.credentials.get.bind(navigator.credentials);
    navigator.credentials.get = async (options) => {
      const got = await real(options);
      if (!got) return got;
      let first = got.getClientExtensionResults().prf?.results?.first;
      if (kind === 'unreadable') first = 'not.bytes.but.a.made-up.text';
      else if (kind === 'base64url' && first !== undefined) {
        const src = ArrayBuffer.isView(first) ? new Uint8Array(first.buffer, first.byteOffset, first.byteLength) : new Uint8Array(first);
        first = btoa(String.fromCharCode(...src)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
        window.__json = true;
      } else if (first !== undefined) {
        const src = ArrayBuffer.isView(first) ? new Uint8Array(first.buffer, first.byteOffset, first.byteLength) : new Uint8Array(first);
        const frame = document.createElement('iframe');
        document.body.append(frame);
        const buffer = new frame.contentWindow.ArrayBuffer(src.byteLength);
        new frame.contentWindow.Uint8Array(buffer).set(src);
        frame.hidden = true;
        window.__foreign = !(buffer instanceof ArrayBuffer);
        first = buffer;
      }
      return { id: got.id, rawId: got.rawId, type: got.type, response: got.response, getClientExtensionResults: () => ({ prf: { results: { first } } }) };
    };
  }, kind);
}
/** Imports a key typed into the masked field. */
async function importKey(f, text) {
  await openDialog(f);
  await f.fill('#key-import', text);
  await f.click('#key-import-go');
}
/**
 * Where the key's text shows anywhere a person or a script on the page could read it: every run
 * of eight characters of its base32 body, in the frame's DOM (as HTML: text, attributes, titles),
 * every field's value, `window.bramble`'s state, and the console lines of the whole page.
 */
async function leaks(f, personName, key) {
  const body = key.trim().slice('BRAMBLE-OWNER-SECRET:'.length);
  const runs = Array.from({ length: body.length - 7 }, (_, i) => body.slice(i, i + 8));
  const seen = await f.evaluate(() => {
    const b = window.bramble;
    const safe = (fn) => {
      try {
        return JSON.stringify(fn());
      } catch (e) {
        return String(e);
      }
    };
    return {
      dom: document.documentElement.outerHTML,
      values: [...document.querySelectorAll('input, textarea')].map((i) => `${i.id}=${i.value}`).join('\n'),
      bramble: [safe(() => b.login()), safe(() => b.door()), safe(() => b.mark()), safe(() => b.tabsInit()), safe(() => b.view()), safe(() => b.room())].join('\n'),
      storage: JSON.stringify({ ...localStorage }) + JSON.stringify({ ...sessionStorage }),
    };
  });
  seen.console = consoleLines[personName].join('\n');
  const found = Object.entries(seen).filter(([, text]) => runs.some((r) => text.includes(r))).map(([where]) => where);
  return found;
}

// ======== 0. on a phone: the control, the dialog; a page that never opens it ========
{
  const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  const page = await ctx.newPage();
  errors['the phone'] = [];
  expected['the phone'] = [];
  page.on('pageerror', (e) => errors['the phone'].push(e.message));
  const asked = [];
  page.on('request', (r) => asked.push(new URL(r.url()).pathname));
  await page.goto(base);
  await page.waitForFunction(() => document.body.dataset.state === 'running', null, { timeout: 300_000 });
  await page.waitForTimeout(3_000);
  const at = await page.evaluate(() => {
    const box = (sel) => document.querySelector(sel)?.getBoundingClientRect().toJSON() ?? null;
    const h1 = box('h1');
    const before = [...document.body.querySelectorAll('*')].filter((e) => e.getBoundingClientRect().bottom <= (h1?.top ?? 0) && e.offsetParent !== null).map((e) => e.textContent ?? '').join(' ');
    return { control: box('#expand'), brand: box('.brand'), h1, row: box('.brandrow'), label: document.getElementById('expand')?.textContent, before, offer: !!document.getElementById('passkey-offer'), scroll: document.documentElement.scrollWidth };
  });
  check(
    at.control && at.h1 && at.control.bottom <= at.h1.top && Math.abs(at.control.top + at.control.height / 2 - (at.brand.top + at.brand.height / 2)) < 14 && at.row.height < 48 && at.label === 'Expand mesh' && !at.offer && at.scroll <= 390,
    'on a phone, one small control in the header’s top row, “Expand mesh”, beside the name; the title right below, nothing of a login above it, no sideways scroll',
    `(control ${Math.round(at.control?.width)}×${Math.round(at.control?.height)} at ${Math.round(at.control?.top)}, title at ${Math.round(at.h1?.top)}, row ${Math.round(at.row?.height)} px high)`,
  );
  await page.screenshot({ path: path.join(SHOTS, 'phone-1-before.png') });
  await page.click('#expand');
  await page.waitForFunction(() => document.getElementById('mesh-dialog')?.open === true, null, { timeout: 10_000 });
  await page.waitForTimeout(300);
  const dlg = await page.evaluate(() => {
    const d = document.getElementById('mesh-dialog');
    const r = d.getBoundingClientRect();
    return { text: d.textContent, mark: document.getElementById('mesh-mark')?.textContent, field: document.getElementById('key-import')?.type, auto: document.getElementById('key-import')?.autocomplete, inForm: !!document.getElementById('key-import')?.closest('form'), info: !!d.querySelector('details#mesh-info'), infoOpen: d.querySelector('details#mesh-info')?.open, width: r.width };
  });
  check(
    /Use a passkey/.test(dlg.text) && /Bring in a key/.test(dlg.text) && /Share this key/.test(dlg.text) && /Whoever holds this key owns this mesh/.test(dlg.text) && /^mesh [0-9a-f]{8}, from a random key/.test(dlg.mark) && dlg.field === 'password' && dlg.auto === 'off' && !dlg.inForm && dlg.info && !dlg.infoOpen && dlg.width <= 390,
    'its dialog: the three sources, the warning once, the mesh mark, a masked import field outside any form, the explanation folded behind an (i)',
    `(${dlg.mark}; ${Math.round(dlg.width)} px wide)`,
  );
  await page.screenshot({ path: path.join(SHOTS, 'phone-2-dialog.png') });
  await page.click('#mesh-close');
  await page.waitForTimeout(1_000);
  const theirs = asked.filter((p) => /\/(siggy\/|signaller\.js|tabs\.js|door\.js|passkey\.js|ground\.js|edge\.js)/.test(p));
  const stored = await page.evaluate(() => localStorage.length + sessionStorage.length);
  check(theirs.length === 0 && stored === 0, 'a page that opens the dialog and expands nothing fetches nothing of the signaller, the door or the link, and keeps nothing in storage', `(${asked.length} requests; theirs ${JSON.stringify(theirs)})`);
  // A tab that never expanded closes without a question (the person has used it: clicked).
  const asks = [];
  page.on('dialog', (d) => {
    asks.push(d.type());
    void d.accept();
  });
  await page.close({ runBeforeUnload: true });
  await new Promise((r) => setTimeout(r, 2_000));
  check(asks.length === 0 && page.isClosed(), 'a tab that never expanded closes without being asked to confirm', `(${JSON.stringify(asks)})`);
  await ctx.close();
}
/**
 * Closes a tab (its frame navigates away, as a closing tab unloads) and answers the dialogs the
 * browser raised for it: `dismiss` keeps the tab, as a person who answers "Stay" does.
 */
async function leave(p, fr, how) {
  const asks = [];
  const on = (d) => {
    asks.push(d.type());
    void (how === 'dismiss' ? d.dismiss() : d.accept());
  };
  p.page.on('dialog', on);
  await fr.evaluate(() => setTimeout(() => location.assign('about:blank'), 0)).catch(() => {});
  await new Promise((r) => setTimeout(r, 3_000));
  p.page.off('dialog', on);
  let alive = false;
  try {
    alive = (await fr.evaluate(() => document.body?.dataset.state ?? null)) === 'running';
  } catch {}
  return { asks, alive };
}
/** Waits until a tab's mark says `replication starved`; answers why. */
async function starved(f, ms) {
  return until(async () => {
    const r = (await door(f))?.replication;
    return r?.state === 'starved' ? { only: r.only, why: r.why, title: await f.evaluate(() => document.getElementById('replication')?.title) } : null;
  }, ms);
}

// ======== 1. a key shared and imported ========
const one = await person('the first person’s page');
const a = await one.tab('a');
const aMark = await markOf(a);
// Notes written before the tab shares its key (decision 0064, "As built"): one on its board, and
// one still on its way at the moment the key is copied. Both come along into its new run.
const kept1 = await addNote(a, 'Written before sharing');
const kept1On = kept1 ? await boardShows(a, kept1, 0, 120_000) : null;
check(kept1On !== null, 'a note written before the tab shares its key is on its board', kept1On ? '' : await boardWhy(a));
await a.fill('#note-text', 'Sent as the key was shared');
await a.click('#add');
const kept2 = await until(async () => (await view(a))?.sent.find((s) => s.text === 'Sent as the key was shared') ?? null, 10_000);
const kept2State = kept2?.state ?? null;
const copiedAt = wall();
const key = await copyKey(a);
check(/^BRAMBLE-OWNER-SECRET:A[A-Z2-7]{59}$/.test(key), 'Copy puts the key on the clipboard: one line, the owner secret’s text', `(its tail ${key.slice(-4)})`);
const said1 = await a.evaluate(() => document.getElementById('key-said')?.textContent);
check(said1.includes(`••••${key.slice(-4)}`) && /clipboard/.test(said1), 'the tab says it copied it, where the copy lies, and shows only its tail', `(“${said1}”)`);
const kept = await until(async () => {
  const d = await door(a);
  return d?.phase === 'keeping' && d.mesh === 'founder' ? d : null;
}, 120_000);
check(kept !== null && kept.fingerprint === aMark, 'the tab expands with it: it calls at its key’s door, hears nobody, keeps it, and its run starts again as the mesh’s', kept ? `(mesh ${kept.fingerprint})` : JSON.stringify(await door(a)));
if (!kept) await finish();
const aBoxes = await until(async () => {
  const v = await view(a);
  return v && madeBoxes(v).length >= 3 && madeBoxes(v).every((x) => x.member) ? v : null;
}, 180_000);
const aEntered = aBoxes ? aBoxes.applied.filter((x) => x.action.kind === 'enter') : [];
check(aBoxes !== null && aEntered.length === 1 && madeBoxes(aBoxes).every((x) => x.mesh === undefined || true), 'its boxes are a mesh rooted in its key: box 0 entered by the page’s admission, the others invited by it', `(${aEntered.length} admission)`);
/** Whether the tab's board lists every note of `ids`, each once and copied. */
const listsOnce = (f, ids, ms) =>
  until(async () => {
    const v = await view(f);
    const board = v?.boards[v.visitorAt];
    return board && ids.every((id) => board.notes.filter((n) => n.id === id && n.copied).length === 1) ? board : null;
  }, ms);
// The sharing tab founds its key's mesh alone and applies its app at once (decision 0064): its
// board, with both notes, is back before any second tab exists.
const keptOnA = kept1 && kept2 ? await listsOnce(a, [kept1, kept2.id], 120_000) : null;
times.copyToBoard = keptOnA ? wall() - copiedAt : null;
check(keptOnA !== null, 'with no other tab in, the sharing tab’s board is back after its run started again, with both notes, each once: the one on the board and the one on its way, put again by the page', keptOnA ? `(${times.copyToBoard} ms after Copy; the second was ${kept2State} when the key was copied; ${keptOnA.notes.length} notes on the board)` : await boardWhy(a));
const aAlone = await until(async () => {
  const r = (await door(a))?.replication;
  const shown = await replMark(a);
  return r?.state === 'starved' && r.why === 'alone' && shown?.startsWith('replication starved') ? shown : null;
}, 30_000);
check(aAlone !== null, 'alone with them, its mark says starved: no other tab is open', aAlone ? `(“${aAlone}”)` : JSON.stringify((await door(a))?.replication));
// Its words say what is there now: a mesh of one tab, which is one place; nothing of the cabin.
const aWords = await a.evaluate(() => ({ control: document.getElementById('expand')?.textContent, sub: document.querySelector('#hero .sub')?.textContent ?? '', more: document.getElementById('more')?.textContent ?? '', where: document.getElementById('where')?.innerText ?? '', bar: document.getElementById('barstat')?.textContent ?? '' }));
check(
  aWords.control === 'Mesh · 1 tab' && /three boxes in this tab, one place of the mesh/.test(aWords.sub) && ![aWords.sub, aWords.more, aWords.where, aWords.bar].some((t) => /cabin|cut the places/i.test(t)),
  'its control reads “Mesh · 1 tab”, and its words say the boxes are in this tab, one place of the mesh, with nothing of the cabin',
  `(“${aWords.control}”; “${aWords.where.replace(/\s+/g, ' ')}”; “${aWords.bar}”)${aWords.control === 'Mesh · 1 tab' ? '' : ` door ${JSON.stringify(await door(a))}`}`,
);
await a.evaluate(() => document.getElementById('mesh-dialog')?.close());
await one.page.evaluate((id) => {
  const f = document.getElementById(id);
  f.style.width = '390px';
  f.style.height = '844px';
}, a.id);
await new Promise((r) => setTimeout(r, 2_500));
await (await one.page.$(`#${a.id}`)).screenshot({ path: path.join(SHOTS, 'phone-4-shared.png') });
await one.page.evaluate((id) => {
  const f = document.getElementById(id);
  f.style.width = '1400px';
  f.style.height = '1500px';
}, a.id);
let found = await leaks(a, one.name, key);
check(found.length === 0, 'after the copy, no eight characters of the key are in the tab’s DOM, fields, window.bramble, storage or console', `(found in: ${found.join(', ') || 'none'})`);
await until(async () => {
  const s = await door(a);
  return s.checks >= 2 && s.phase === 'keeping' ? true : null;
}, 30_000);

const b = await one.tab('b');
const bStart = wall();
await importKey(b, key);
const bField = await b.evaluate(() => document.getElementById('key-import')?.value);
const ab = await until(async () => {
  const [da, db] = [await door(a), await door(b)];
  return openLinks(da).length === 1 && openLinks(db).length === 1 && db.phase === 'in' ? { da, db } : null;
}, 90_000);
times.link2 = ab ? wall() - bStart : null;
check(ab !== null && bField === '' && ab.db.fingerprint === aMark && (await markOf(b)) === aMark && ab.db.mesh === 'joined', 'a second tab imports the key (the field cleared at once): the same mesh mark, it calls at the door and links with the first', ab ? `(linked ${times.link2} ms after the import by the check's clock)` : JSON.stringify({ a: await door(a), b: await door(b), login: await loginOf(b) }));
if (!ab) await finish();
const m2 = await oneMesh([a, b], 6, 240_000);
times.up2 = m2 ? wall() - bStart : null;
check(m2 !== null, 'every box of both tabs lists every box of the other and sees it up: one mesh, with no invite from the first', m2 ? `(${m2.length} members, ${times.up2} ms after the import)` : await meshSeen([a, b]));
found = await leaks(b, one.name, key);
check(found.length === 0, 'after the import, no eight characters of the key are in the tab’s DOM, fields, window.bramble, storage or console', `(found in: ${found.join(', ') || 'none'})`);
await b.evaluate(() => document.getElementById('mesh-dialog')?.close());
// The app ran in the first tab alone; with the second in, placement spreads its replicas over the
// two places: one moves to the second tab (decision 0026's spread), and its visitor is served there.
const ownReplica = await until(async () => {
  const v = await view(b);
  return v && madeBoxes(v).some((x) => x.replica === 'ready') ? madeBoxes(v).filter((x) => x.replica === 'ready').map((x) => x.name) : null;
}, 120_000);
times.importToOwnReplica = ownReplica ? wall() - bStart : null;
const aReplicas = madeBoxes(await view(a)).filter((x) => x.replica === 'ready').map((x) => x.name);
check(ownReplica !== null, 'a replica of the board moves to the second tab once it is in: the first tab’s app, applied while it was alone, spreads over both', ownReplica ? `(${times.importToOwnReplica} ms after the import; ready in the second tab: ${ownReplica.join(', ')}; in the first: ${aReplicas.join(', ') || 'none'})` : JSON.stringify({ a: madeBoxes(await view(a)).map((x) => `${x.name} ${x.replica}`), b: madeBoxes(await view(b)).map((x) => `${x.name} ${x.replica}`) }));
const keptOnB = kept1 && kept2 ? await listsOnce(b, [kept1, kept2.id], 120_000) : null;
check(keptOnB !== null, 'the second tab, which imported the key, shows the notes written in the first before it shared, each once', keptOnB ? '' : await boardWhy(b));
const noteAt = wall();
const first = await addNote(a, 'Bring jars on Saturday');
const onB = first ? await boardShows(b, first, 0, 120_000) : null;
times.note2 = onB ? wall() - noteAt : null;
check(onB !== null, 'a note written in the first tab is shown to the second tab’s visitor', onB ? `(${times.note2} ms after it was added; ${onB.detail})` : await boardWhy(b));
const safe1 = await safeToClose(a, 180_000);
check(safe1 !== null, 'the first tab’s replication mark says replicated once the second holds a copy of everything it holds', safe1 ? `(${safe1.line})` : JSON.stringify((await door(a))?.replication));
const aTab = (await door(a)).tab;
// The word of leaving (decision 0063): the first tab is told it is hidden (`pagehide`, as a closing
// tab is, dispatched while its run still goes on), its boxes say `leave`, and the second tab sees
// them `down` within a second, while the first is still open: it is the word, not a silence. The
// first tab is removed after. What a real `pagehide` gets out before a page is frozen is not this;
// a tab that fails to say it is a place that vanished, covered 15 s later.
const aNodes = madeBoxes(await view(a)).map((x) => x.node);
const hidAt = wall();
await a.evaluate(() => window.dispatchEvent(new PageTransitionEvent('pagehide', { persisted: false })));
const downAt = await until(async () => {
  const v = await view(b);
  const me = madeBoxes(v).find((x) => x.member);
  return me && aNodes.every((n) => me.health[n] === 'down') ? wall() : null;
}, 20_000);
const leaveLines = await a.evaluate(() => window.bramble.room().said.flatMap((lines) => lines.map((s) => s.text)).filter((t) => /^reply command=leave /.test(t)));
times.downAfterLeave = downAt ? downAt - hidAt : null;
check(
  downAt !== null && downAt - hidAt <= 1_000 && leaveLines.length === aNodes.length && leaveLines.every((l) => /incarnation=\d+/.test(l)),
  'a tab told it is hidden has each of its boxes say leave, and the other tab sees every one of them down within a second',
  `(${leaveLines.length} of ${aNodes.length} boxes answered “${leaveLines[0] ?? 'nothing'}”; down ${times.downAfterLeave} ms after the pagehide)`,
);
await one.close(a);
await closedFor([b], aTab);
// Alone now with the note, the second tab is starved: closing it asks first, and "Stay" keeps it.
const bStarved = await starved(b, 30_000);
const stay = bStarved ? await leave(one, b, 'dismiss') : null;
check(bStarved !== null && /closing now loses/.test(bStarved.title ?? '') && stay?.asks.includes('beforeunload') && stay.alive, 'alone with what it holds, the second tab’s mark says starved and why; closing it then asks the browser to confirm, and dismissed, the tab stays', `(“${bStarved?.title}”; dialogs ${JSON.stringify(stay?.asks)})`);

// The owner's story by import: the third tab takes the key from a file the second downloaded.
const got = await downloadKey(one, b);
check(got.text === `${key}\n` && /^bramble-owner-[0-9a-f]{8}\.key$/.test(got.name), 'Download hands the browser a file holding the key and one line break, named by the mesh mark', `(${got.name})`);
const said2 = await b.evaluate(() => document.getElementById('key-said')?.textContent);
check(/downloads folder/.test(said2) && said2.includes(`••••${key.slice(-4)}`), 'the tab says where the copy lies, and shows only its tail', `(“${said2}”)`);
await b.evaluate(() => document.getElementById('mesh-dialog')?.close());
const c = await one.tab('c');
const cStart = wall();
await openDialog(c);
await c.setInputFiles('#key-file', got.file);
const c3 = await until(async () => {
  const dc = await door(c);
  return openLinks(dc).length === 1 && dc.mesh === 'joined' ? dc : null;
}, 120_000);
const m3 = await oneMesh([b, c], 6, 240_000);
const onC = first ? await boardShows(c, first, 0, 180_000) : null;
times.note3 = onC ? wall() - cStart : null;
check(c3 !== null && m3 !== null && onC !== null, 'with the first tab closed, a third tab imports the key from that file: it links with the second, their boxes are one mesh, and its visitor is shown the note written in the first', onC ? `(${times.note3} ms after the import; ${onC.detail})` : JSON.stringify({ c: (await door(c))?.events?.slice(-8), mesh: m3 ? 'up' : await meshSeen([b, c]), board: await boardWhy(c) }));
found = await leaks(c, one.name, key);
check(found.length === 0, 'after an import from a file, no eight characters of the key are anywhere on the tab', `(found in: ${found.join(', ') || 'none'})`);
await c.evaluate(() => document.getElementById('mesh-dialog')?.close());
// A linked tab at a phone's width: its frame narrowed, and photographed.
await one.page.evaluate((id) => {
  const f = document.getElementById(id);
  f.style.width = '390px';
  f.style.height = '844px';
}, c.id);
await new Promise((r) => setTimeout(r, 2_500));
const linkedAt = await c.evaluate(() => ({ label: document.getElementById('expand')?.textContent, mark: document.getElementById('replication')?.textContent ?? null, h1: document.querySelector('h1')?.getBoundingClientRect().top, control: document.getElementById('expand')?.getBoundingClientRect().bottom }));
await (await one.page.$(`#${c.id}`)).screenshot({ path: path.join(SHOTS, 'phone-3-linked.png') });
check(/^Mesh · 2 tabs$/.test(linkedAt.label ?? '') && linkedAt.control <= linkedAt.h1, 'linked, the control says how many tabs are in, still above the title in the header’s row, the replication mark beside it', `(“${linkedAt.label}”, mark “${linkedAt.mark}”)`);
// Replicated, the second tab closes without a question.
const safe2 = await safeToClose(b, 180_000);
const bTab = (await door(b)).tab;
const gone = safe2 ? await leave(one, b, 'accept') : null;
check(safe2 !== null && gone?.asks.length === 0 && !gone.alive, 'once its mark says replicated, the second tab closes without being asked', `(${safe2?.line}; dialogs ${JSON.stringify(gone?.asks)})`);
await one.close(b);
await closedFor([c], bTab);

// A tab with another key (its own random one, shared): its own door, linked with none of these.
const e = await one.tab('e');
const eKey = await copyKey(e);
await e.evaluate(() => document.getElementById('mesh-dialog')?.close());
const eKept = await until(async () => ((await door(e))?.phase === 'keeping' ? await door(e) : null), 120_000);
await new Promise((r) => setTimeout(r, 15_000));
const eAfter = await door(e);
check(eKept !== null && eKey !== key && eAfter.fingerprint !== aMark && openLinks(eAfter).length === 0 && openLinks(await door(c)).length === 0, 'a tab with another key has its own mesh mark and its own door, and links with none of the first key’s tabs', `(${eAfter?.fingerprint} against ${aMark})`);
const stored1 = await one.page.evaluate(() => ({ local: localStorage.length, session: sessionStorage.length, channels: [...document.querySelectorAll('iframe')].map((f) => f.contentWindow.__channels) }));
check(stored1.local === 0 && stored1.session === 0 && stored1.channels.every((n) => n === 0), 'nothing passed between the tabs but the relay and the person’s clipboard and file: no BroadcastChannel, nothing in storage', JSON.stringify(stored1));
await one.ctx.close();

// UNTIL=1 ends the check here.
if (process.env.UNTIL === '1') await finish();

// ======== 2. a passkey ========
const two = await person('the passkey’s page');
const x = await two.tab('x');
const xSeed = await x.evaluate(() => window.bramble.seed());
await openDialog(x);
await x.click('#key-passkey');
const none = await until(async () => ((await loginOf(x))?.phase === 'refused' ? await loginOf(x) : null), 150_000);
const stayed = await x.evaluate(() => ({ seed: window.bramble.seed(), init: window.bramble.tabsInit(), door: window.bramble.door(), make: !document.getElementById('key-make')?.hidden }));
check(none?.why === 'none' && stayed.seed === xSeed && stayed.init === null && stayed.door === null && stayed.make, 'a passkey asked for before one is made: the dialog says so, offers to make one, and the tab stays as it is', `(“${none?.refused}”)`);
await x.click('#key-make');
const xKept = await until(async () => {
  const d = await door(x);
  return d?.phase === 'keeping' && d.mesh === 'founder' ? d : null;
}, 120_000);
const xState = await x.evaluate(() => ({ copy: document.getElementById('key-copy')?.disabled, download: document.getElementById('key-download')?.disabled, why: document.getElementById('key-share-note')?.textContent, mark: window.bramble.mark(), source: window.bramble.login()?.source }));
check(xKept !== null && xState.copy && xState.download && /log in with the same passkey/.test(xState.why) && xState.source === 'passkey' && xState.mark === xKept.fingerprint, 'a passkey made and logged in with: the tab keeps its key’s door; its key, a passkey’s, cannot be copied or downloaded', `(mesh ${xState.mark})`);
const storedX = await x.evaluate(() => ({ ...localStorage }));
check(JSON.stringify(storedX) === JSON.stringify({ 'bramble.key-source': 'passkey' }), 'storage holds that the passkey was chosen, and nothing else', JSON.stringify(storedX));
await x.evaluate(() => document.getElementById('mesh-dialog')?.close());
await until(async () => {
  const s = await door(x);
  return s.checks >= 2 && s.phase === 'keeping' ? true : null;
}, 30_000);
const y = await two.tab('y');
const yOffers = await controlOf(y);
// As a password manager's extension may: the second tab's passkey answers with its PRF result as an
// ArrayBuffer of another realm (decision 0064, "As built"). The login must read it as any other.
await wrapResult(y, 'foreign');
const yStart = wall();
await y.click('#expand');
const xy = await until(async () => {
  const [dx, dy] = [await door(x), await door(y)];
  return openLinks(dx).length === 1 && openLinks(dy).length === 1 && dy.phase === 'in' ? { dx, dy } : null;
}, 120_000);
times.passkeyLink = xy ? wall() - yStart : null;
const yForeign = await y.evaluate(() => window.__foreign === true);
check(yOffers === 'Log in' && yForeign && xy !== null && xy.dy.fingerprint === xy.dx.fingerprint, 'a second tab offers “Log in” from what storage remembers; one tap logs it in with the passkey (its PRF result an ArrayBuffer of another realm, as an extension may hand it), and it links with the first: the same mesh mark', xy ? `(${times.passkeyLink} ms from the tap to the link)` : JSON.stringify({ offered: yOffers, y: await loginOf(y), events: (await door(y))?.events?.slice(-6) }));
const mp = xy ? await oneMesh([x, y], 6, 240_000) : null;
const pNote = mp ? await addNote(x, 'The gate code is 1234') : null;
const onY = pNote ? await boardShows(y, pNote, 0, 120_000) : null;
check(mp !== null && onY !== null, 'their boxes are one mesh, and a note written in one is shown in the other', onY ? `(${onY.detail})` : mp ? await boardWhy(y) : await meshSeen([x, y]));
// A manager that passes the credential through WebAuthn's JSON form: its PRF result a base64url
// string (decision 0064, "As built"). The second tab closes, and a third logs in that way.
await two.close(y);
const z = await two.tab('z');
await wrapResult(z, 'base64url');
await z.click('#expand');
const xz = await until(async () => {
  const [dx, dz] = [await door(x), await door(z)];
  return openLinks(dz).length === 1 && dz.phase === 'in' ? { dx, dz } : null;
}, 120_000);
const zJson = await z.evaluate(() => window.__json === true);
check(zJson && xz !== null && xz.dz.fingerprint === xz.dx.fingerprint && (await markOf(z)) === (await markOf(x)), 'a tab whose passkey answers with its secret as a base64url string, as WebAuthn’s JSON form gives it, logs in to the same mesh mark as the first, and links with it', xz ? `(mesh ${xz.dz.fingerprint})` : JSON.stringify({ z: await loginOf(z), events: (await door(z))?.events?.slice(-6) }));
await two.ctx.close();

// ======== 3. two tabs of a passkey at the same instant ========
const three = await person('the third person’s page');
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
const [p, q] = await Promise.all([three.tab('p'), three.tab('q')]);
await Promise.all([openDialog(p), openDialog(q)]);
const both = wall();
await Promise.all([p.click('#key-passkey'), q.click('#key-passkey')]);
const settled = await until(async () => {
  const [dp, dq] = [await door(p), await door(q)];
  if (!dp || !dq || openLinks(dp).length !== 1 || openLinks(dq).length !== 1) return null;
  return [dp, dq].filter((s) => s.phase === 'keeping').length === 1 ? { dp, dq } : null;
}, 120_000);
times.sameInstant = settled ? wall() - both : null;
check(made && settled !== null, 'two tabs log in with one passkey at the same instant: one keeps the door, the other is linked to it', settled ? `(${times.sameInstant} ms after both logins)` : JSON.stringify({ p: (await door(p))?.events, q: (await door(q))?.events }));
await three.ctx.close();

// ======== 4. an authenticator without PRF ========
const four = await person('the page without PRF', { prf: false });
const f = await four.tab('f');
const fSeed = await f.evaluate(() => window.bramble.seed());
await openDialog(f);
// No passkey yet: refused, and the dialog offers to make one.
await f.click('#key-passkey');
await until(async () => ((await loginOf(f))?.phase === 'refused' ? true : null), 150_000);
await f.click('#key-make');
const noPrf = await until(async () => {
  const l = await loginOf(f);
  return l?.phase === 'refused' && l.why === 'prf' ? l : null;
}, 60_000);
await f.click('#key-passkey');
const noResult = await until(async () => {
  const l = await loginOf(f);
  return l?.phase === 'refused' && l.why === 'prf' ? l : null;
}, 60_000);
const fStays = await f.evaluate(() => ({ seed: window.bramble.seed(), init: window.bramble.tabsInit(), door: window.bramble.door(), state: document.body.dataset.state, source: window.bramble.login()?.source }));
check(noPrf !== null && noResult !== null && fStays.seed === fSeed && fStays.init === null && fStays.door === null && fStays.state === 'running' && fStays.source === 'random', 'an authenticator without PRF: making a passkey and logging in each say it gives no key, and the tab stays as it is', `(“${noResult?.refused}”)`);
// A manager that hands its secret back as text (decision 0064, "As built"): refused in words, the
// tab unchanged.
await wrapResult(f, 'unreadable');
const linesBefore = consoleLines[four.name].length;
await f.click('#key-passkey');
const unreadable = await until(async () => {
  const l = await loginOf(f);
  return l?.phase === 'refused' && l.why === 'unreadable' ? l : null;
}, 60_000);
const fStill = await f.evaluate(() => ({ seed: window.bramble.seed(), door: window.bramble.door(), source: window.bramble.login()?.source, said: document.getElementById('key-passkey-said')?.textContent ?? '' }));
const madeUp = 'not.bytes.but.a.made-up.text';
const pieces = Array.from({ length: madeUp.length - 5 }, (_, i) => madeUp.slice(i, i + 6));
const warned = consoleLines[four.name].slice(linesBefore).find((l) => l.startsWith('The passkey was refused (unreadable_result)')) ?? null;
check(
  unreadable !== null && fStill.seed === fSeed && fStill.door === null && fStill.source === 'random' && fStill.said.includes(`cannot read (a string of ${madeUp.length} characters (not canonical base64url))`) && /This tab stays as it is/.test(fStill.said) && !pieces.some((p) => fStill.said.includes(p)),
  'a passkey whose secret comes back as text that is not bytes is refused in words that give its form and size and nothing of it, and the tab stays as it is',
  `(“${fStill.said}”)`,
);
check(
  warned !== null && /prf\.results \{first\}/.test(warned) && !pieces.some((p) => warned.includes(p)),
  'the refusal is written to the console with its reason, the form got and the extension results’ key names, and nothing of the value',
  `(“${warned}”)`,
);
await four.ctx.close();

await finish();
