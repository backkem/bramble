// One box of the page stopped and started fifty times (the plug, `window.bramble.act`): the
// WebAssembly memories alive in the run's Worker after a collection do not grow. A stopped device's
// were kept (wasmnet's page binding held its suspended tasks until 2026-12-23), and a tab that
// restarted boxes ran out of address space at about 120 of them: "Out of memory", with RAM to spare.
// Counted with the box off, after each stop and a collection by the DevTools protocol: the other
// boxes run on, and a replica that moves between them makes a few more or fewer. Each start must
// boot. Half a minute.
//
//   node test/restarts.mjs     CHROMIUM=<path>  TIMES (default 50)

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

import { serve } from '../scripts/serve.mjs';

const site = path.join(path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..'), 'dist');
if (!fs.existsSync(path.join(site, 'main.js'))) {
  console.error('dist/ is not built: run `pnpm run build` first');
  process.exit(2);
}
const TIMES = Number(process.env.TIMES ?? 50);
/** The box stopped and started: not box 0, the tab's first. */
const BOX = 1;
const server = await serve(site, { port: 0 });
const executablePath = process.env.CHROMIUM ?? (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : undefined);
const browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
const page = await browser.newPage();
const said = [];
page.on('pageerror', (e) => said.push(e.message));
page.on('console', (m) => ['error', 'warning'].includes(m.type()) && said.push(m.text()));

// The run's Worker, through the page's DevTools session.
const cdp = await page.context().newCDPSession(page);
const replies = new Map();
let worker = null;
let nextId = 1;
cdp.on('Target.attachedToTarget', (e) => e.targetInfo.type === 'worker' && (worker = e.sessionId));
cdp.on('Target.receivedMessageFromTarget', (e) => {
  const m = JSON.parse(e.message);
  replies.get(m.id)?.(m);
  replies.delete(m.id);
});
await cdp.send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: false });
async function inWorker(method, params = {}) {
  const id = nextId++;
  const reply = new Promise((resolve, reject) => {
    replies.set(id, resolve);
    setTimeout(() => reject(new Error(`${method}: no answer from the Worker in 60 s`)), 60_000).unref();
  });
  await cdp.send('Target.sendMessageToTarget', { sessionId: worker, message: JSON.stringify({ id, method, params }) });
  const m = await reply;
  if (m.error) throw new Error(`${method}: ${m.error.message}`);
  return m.result;
}
// Its core modules' memories, held weakly, from its first line on.
await page.route('**/run.js', async (route) => {
  const body = await (await route.fetch()).text();
  const watch = `globalThis.checkMemories = []; { const real = WebAssembly.instantiate; WebAssembly.instantiate = async function (...a) { const r = await real.apply(this, a);
    for (const e of Object.values((r.instance ?? r).exports)) if (e instanceof WebAssembly.Memory) globalThis.checkMemories.push(new WeakRef(e)); return r; }; }\n`;
  await route.fulfill({ body: watch + body, contentType: 'text/javascript' });
});
const evaluate = async (expression) => (await inWorker('Runtime.evaluate', { expression, returnByValue: true })).result.value;
/** The WebAssembly memories alive in the run's Worker after a collection. */
async function memoriesAlive() {
  // Several, a moment apart: what a finished promise held goes with the next.
  for (let i = 0; i < 3; i += 1) {
    await inWorker('HeapProfiler.collectGarbage');
    await new Promise((r) => setTimeout(r, 50));
  }
  return evaluate('new Set(checkMemories.map((r) => r.deref()).filter(Boolean)).size');
}

let failed = 0;
const check = (ok, what, detail = '') => {
  console.log(`[${ok ? 'pass' : 'FAIL'}] ${what}${detail ? ` ${detail}` : ''}`);
  if (!ok) failed += 1;
};
const box = () => page.evaluate((b) => window.bramble.view().boxes[b], BOX);
async function until(pred, ms) {
  for (const end = performance.now() + ms; performance.now() < end; await new Promise((r) => setTimeout(r, 100))) {
    const b = await box();
    if (pred(b)) return b;
  }
  return null;
}
const act = (kind) => page.evaluate(([k, b]) => window.bramble.act({ kind: k, box: b }), [kind, BOX]);

const t0 = performance.now();
await page.goto(`http://127.0.0.1:${server.address().port}/bramble/?speed=8`);
await page.waitForFunction(() => document.body.dataset.state !== 'loading', null, { timeout: 300_000 });
const first = await until((b) => b.power === 'on' && b.member, 120_000);
check(!!first, 'the box is on and a member', `(${first?.name})`);
const boots = first?.boots ?? 0;
const off = [];
let started = 0;
for (let i = 1; first && i <= TIMES; i++) {
  await act('unplug');
  if (!(await until((b) => b.power === 'off', 30_000))) break;
  off.push(await memoriesAlive());
  await act('plug');
  if (!(await until((b) => b.power === 'on' && b.boots === boots + i && b.member, 60_000))) break;
  started = i;
}
check(started === TIMES, `stopped and started ${TIMES} times, booted and a member each time`, `(${started}; ${Math.round((performance.now() - t0) / 1000)} s)`);
// Flat: the last third of the counts is where the first third was, but for a replica that moved.
const third = Math.max(1, Math.floor(TIMES / 3));
const most = (a) => Math.max(...a);
const made = worker ? await evaluate('checkMemories.length') : 0;
check(off.length === TIMES && most(off.slice(-third)) <= most(off.slice(0, third)) + 2, 'the memories alive with it off do not grow', `(${off.join(', ')}; ${made} made)`);
check(!said.some((s) => /memory/i.test(s)), 'nothing ran out of memory', said.slice(0, 3).join('; '));
await browser.close();
server.close();
console.log(failed ? `${failed} check(s) failed` : 'all checks passed');
process.exit(failed ? 1 : 0);
