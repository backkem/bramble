// "Add an app" (decision 0108), at a phone's width: a file added by the page's dialog, its app opened in its
// tab, its button pressed, its page loaded again, replaced and removed, and added again where it finds what
// it had kept; a view opened in a tab of its own, the page's own game under another name; what is neither
// said in words. The last part of test/images.mjs, or alone:
//
//   node test/added.mjs   CHROMIUM=<path>  BRAMBLE_ADDED  SHOTS (default: shots/)
//
// The app is BRAMBLE_ADDED, `marks.wasm`, a small app as a file made in the development tree; skipped, and said, without it.

import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { chromium } from 'playwright-core';

import { serve } from '../scripts/serve.mjs';
import { site } from '../scripts/site.mjs';

/** A GPU in software, for the view (test/game.mjs says why so). */
const GPU = ['--enable-unsafe-webgpu', '--use-angle=swiftshader', '--enable-features=Vulkan', '--use-vulkan=swiftshader'];

export async function added(url, check) {
  const file = process.env.BRAMBLE_ADDED;
  if (!file) return console.log('[skip] an app added from a file: BRAMBLE_ADDED names none (marks.wasm)');
  const shots = process.env.SHOTS ?? path.join(site, '..', 'shots');
  fs.mkdirSync(shots, { recursive: true });
  const browser = await chromium.launch({ headless: true, executablePath: process.env.CHROMIUM ?? '/usr/bin/chromium', args: GPU });
  const page = await browser.newPage({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  /** The step's outcome; one that fails ends the part, with a picture. */
  const step = async (what, of) => {
    const from = performance.now();
    try {
      const said = await of();
      check(true, what, `(${Math.round(performance.now() - from)} ms${said ? `; ${said}` : ''})`);
    } catch (err) {
      await page.screenshot({ path: path.join(shots, 'added-failed.png') });
      throw Object.assign(new Error(what), { cause: err });
    }
  };
  const said = page.locator('#addSaid');
  const go = page.locator('#addGo');
  const dialog = page.locator('#addDialog');
  const bytes = fs.readFileSync(file);
  /** Chooses a file in the dialog, by a name of its own. */
  const choose = async (name, buffer) => {
    if (!(await dialog.isVisible())) await page.click('#addApp');
    await page.setInputFiles('#addFile', { name, mimeType: 'application/wasm', buffer });
  };
  const expect = async (locator, words) => {
    await locator.filter({ hasText: words }).first().waitFor({ timeout: 90_000 });
  };
  const shoot = async (name) => {
    for (const colorScheme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme });
      await page.waitForTimeout(150);
      await page.screenshot({ path: path.join(shots, `added-${name}-${colorScheme}.png`) });
    }
  };
  const frame = page.frameLocator('iframe[title="marks"]');
  const heading = frame.locator('h1');
  const tab = page.getByRole('tab', { name: 'marks', exact: true });
  const boxes = (kind, app) => page.evaluate(([k, a]) => window.bramble.lines().filter((l) => l.rec === 'out' && l.kind === k && l.f.app === a).length, [kind, app]);
  page.on('dialog', (d) => d.accept());
  try {
    await page.goto(url);
    await page.waitForFunction(() => window.bramble?.view()?.boxes.some((b) => b.replica === 'ready'), null, { timeout: 180_000 });
    await step('what is no app is said in words', async () => {
      await choose('notes.wasm', Buffer.from([0, 97, 115, 109, 1, 0, 0, 0]));
      await expect(said, 'a plain module');
      await choose('notes.wasm', Buffer.from('not wasm at all'));
      await expect(said, 'not a WebAssembly component');
      if (await go.isEnabled()) throw new Error('it could be added');
      await page.fill('#addName', 'board');
      await choose('board.wasm', bytes);
      await expect(said, 'noticeboard');
    });
    await step('a file is added, and its app opens in its tab', async () => {
      await choose('Marks.wasm', bytes);
      await page.waitForFunction(() => document.getElementById('addName').value === 'marks');
      await shoot('dialog');
      await go.click();
      await dialog.waitFor({ state: 'hidden', timeout: 90_000 });
      await expect(heading, /^Marks: $/);
      return `replicas ready: ${await boxes('replica-ready', 'marks')}`;
    });
    await step('its button counts, its link leads on, and its page loaded again says the same', async () => {
      await frame.getByRole('button').click();
      await expect(heading, /^Marks: I$/);
      await frame.getByRole('button').click();
      await expect(heading, /^Marks: II$/);
      await frame.getByRole('link').click();
      await page.locator('.addr', { hasText: 'http://marks/again' }).waitFor({ timeout: 30_000 });
      await page.getByRole('button', { name: 'Reload marks' }).click();
      await expect(heading, /^Marks: II$/);
      await shoot('app');
      const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      if (wide > 0) throw new Error(`the page is ${wide} pixels too wide`);
    });
    await step('a name that is taken is replaced, and said so before', async () => {
      const images = () => page.evaluate(() => window.bramble.lines().filter((l) => l.kind === 'reply' && l.f.command === 'object-delete' && l.f.deleted === 'yes').length);
      const before = await images();
      // The same program with a section more: other bytes.
      await choose('marks.wasm', Buffer.concat([bytes, Buffer.from([0, 5, 3, 110, 101, 119, 49])]));
      await expect(go, /^Replace$/);
      await go.click();
      await dialog.waitFor({ state: 'hidden', timeout: 90_000 });
      for (const end = performance.now() + 90_000; (await images()) === before; await page.waitForTimeout(300)) if (performance.now() > end) throw new Error('the image before was not taken away');
      await expect(heading, /^Marks: II$/);
    });
    await step('removed, it is gone from the mesh', async () => {
      const stopped = await boxes('replica-stop', 'marks');
      await page.getByRole('tabpanel', { name: 'marks' }).getByRole('button', { name: 'Remove' }).click();
      await tab.waitFor({ state: 'detached', timeout: 60_000 });
      for (const end = performance.now() + 60_000; (await boxes('replica-stop', 'marks')) === stopped; await page.waitForTimeout(300)) if (performance.now() > end) throw new Error('no replica of it stopped');
      if ((await page.getAttribute('#tabBoard', 'aria-selected')) !== 'true') throw new Error('the noticeboard is not in front');
    });
    await step('added again, it finds what it had kept', async () => {
      await choose('marks.wasm', bytes);
      await expect(go, /^Add$/);
      await go.click();
      await dialog.waitFor({ state: 'hidden', timeout: 90_000 });
      await expect(heading, /^Marks: II$/);
    });
    await step('a view opens in a tab of its own, and is closed', async () => {
      await choose('vine.wasm', fs.readFileSync(path.join(site, 'files', 'thicket.wasm')));
      await expect(said, 'this tab alone');
      await shoot('view-dialog');
      await go.click();
      await dialog.waitFor({ state: 'hidden', timeout: 60_000 });
      const panel = page.getByRole('tabpanel', { name: 'vine' });
      await panel.locator('.gamebox[data-state="on"]').waitFor({ timeout: 60_000 });
      await expect(panel.locator('.gameline'), 'Steer');
      await shoot('view');
      await panel.getByRole('button', { name: 'Remove' }).click();
      await page.getByRole('tab', { name: 'vine' }).waitFor({ state: 'detached', timeout: 10_000 });
    });
    check(errors.length === 0, 'an app added: no page errors', errors.length ? `(${errors.slice(0, 4).join(' | ')})` : '');
  } catch (err) {
    check(false, `an app added: ${err.message}`, `(${String(err.cause?.message ?? err).split('\n')[0]}; the dialog says "${await said.textContent().catch(() => '')}"; errors: ${errors.slice(0, 4).join(' | ') || 'none'})`);
  }
  await browser.close();
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  let failed = 0;
  const server = await serve(site, { port: 0 });
  await added(`http://127.0.0.1:${server.address().port}/bramble/?speed=${process.env.SPEED ?? 4}`, (ok, what, detail = '') => {
    console.log(`[${ok ? 'pass' : 'FAIL'}] ${what} ${detail}`);
    if (!ok) failed += 1;
  });
  server.close();
  process.exit(failed ? 1 : 0);
}
