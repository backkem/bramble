// The game's tab and the host of its view (decision 0098), in headless Chromium
// with a WebGPU device in software. dist/ must be built with the game staged.
//
//   1. A page as it loads: the noticeboard is in front, and nothing of the game is asked for.
//   2. The game in the page, twice: at a phone's width by a finger, in the dark, and at a desktop's by
//      the keys. Its tab opened, a round from the sprout to the edge as the game's own rules say
//      (inputs/vectors/thicket/rounds.json), in time that the check lets pass. Then by the clock: a sprout
//      that stands and a game out of sight cost no frame; the whole screen, the round going on there,
//      and back by the page's button and by Escape; a note added on the noticeboard meanwhile.
//   3. The smallest view, `bramble-screen-probe`, served in the game's place: what a host owes a view
//      (its pixels, keys, a mouse, fingers, hidden and back, another device for a lost one), the way
//      out that asks nobody, and a view that hangs: left, ended, and started again, the boxes running
//      on. Two of them side by side, each hearing its own input alone and keeping its own (decision 0107),
//      found again after the page is loaded anew; and none kept where the page names no place.
//   4. The same view as one that takes text, sounds and hears (decision 0112): typed, composed, put right,
//      pasted and a password; its samples whole and in their order, a gap and no crackle, still while nobody
//      sees it; a No and a Yes to the microphone, and a made-up sound heard whole. No real device is opened.
//   5. A browser without WebGPU and a page at a plain http address: one line that says so.
//   6. The browser's half of `wasi:webgpu` (src/view-gpu.ts): the ranges of a mapped buffer, pipelines
//      made without waiting for them, and that the package as published still needs that put right.
//
// Pictures at both widths, light and dark, go to shots/.
//
//   node test/game.mjs [phone | desktop | host | senses | without | gpu ...]   all by default, side by side
//                      CHROMIUM=<path>  SHOTS (default: shots/)
//                      SLOW=<n>: each page's own thread n times slower, as on a busy machine; nothing here counts on speed

import { createHash } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

import { serve } from '../scripts/serve.mjs';
import { site } from '../scripts/site.mjs';
import { packView } from '../scripts/view.mjs';

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const PROBE = path.join(web, 'inputs', 'test', 'bramble-screen-probe.wasm');
const ROUNDS = path.join(web, 'inputs', 'vectors', 'thicket', 'rounds.json');
for (const [f, how] of [
  [PROBE, 'stage it with `cargo run -p xtask -- web`'],
  [ROUNDS, 'stage it with `cargo run -p xtask -- web`'],
  [path.join(site, 'components', 'thicket', 'thicket.js'), 'build the page with `pnpm run build`'],
]) {
  if (!fs.existsSync(f)) {
    console.error(`${path.relative(web, f)} is missing: ${how}`);
    process.exit(2);
  }
}
const SHOTS = process.env.SHOTS ?? path.join(web, 'shots');
fs.mkdirSync(SHOTS, { recursive: true });
const { seed, rounds } = JSON.parse(fs.readFileSync(ROUNDS, 'utf8'));
const FRAME = 1000 / 60;
/** How long, in milliseconds, what is waited for may take on the slowest machine: nothing waits it out when all is well. */
const LONG = 30_000;

let failed = 0;
const check = (ok, what, detail = '') => {
  console.log(`[${ok ? 'pass' : 'FAIL'}] ${what}${detail === '' ? '' : ` (${detail})`}`);
  if (!ok) failed += 1;
};
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

/**
 * Chromium's own GPU in software (SwiftShader), for a machine without a card. The compositor must be on
 * the same software device as WebGPU, or a canvas drawn by it stays blank.
 */
const SOFTWARE_GPU = ['--enable-unsafe-webgpu', '--use-angle=swiftshader', '--enable-features=Vulkan', '--use-vulkan=swiftshader'];
const launch = (more = []) => chromium.launch({ headless: true, executablePath: process.env.CHROMIUM ?? '/usr/bin/chromium', args: [...SOFTWARE_GPU, ...more] });
const server = await serve(site, { port: 0 });
const url = `http://127.0.0.1:${server.address().port}/bramble/#playground`;
// A browser for each part of the check: of three pages of one browser that ask for a device at the same
// instant, some never get one from this GPU in software, with bare WebGPU as well as with the game. One
// after another all do.
const browsers = [];
const launched = async (more) => {
  const browser = await launch(more);
  browsers.push(browser);
  return browser;
};

/** What belongs to the game and its host: asked for when the tab is opened, never before. */
const OF_THE_GAME = /\/(view-host|view-gpu|view-keep|view-sound|view-text|view-audio|view-worklet|view-words|view)\.js$|\/gfx-shim\/|\/components\/(thicket|fireflies)\//;
const PHONE = { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true };
const DESK = { viewport: { width: 1360, height: 900 } };

/** The page with its boxes running, and what a check does with it. */
async function open(options, { before, chromium: from, at = url } = {}) {
  const context = await (from ?? (await launched())).newContext(options);
  const page = await context.newPage();
  const errors = [];
  const requested = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  page.on('request', (r) => requested.push(new URL(r.url()).pathname));
  await before?.(context);
  const cdp = await context.newCDPSession(page);
  if (process.env.SLOW) await cdp.send('Emulation.setCPUThrottlingRate', { rate: Number(process.env.SLOW) });
  await page.goto(at);
  const canvas = page.locator('#gamePicture canvas');
  return {
    page,
    errors,
    requested,
    canvas,
    running: () => page.waitForFunction(() => document.body.dataset.state === 'running' && window.bramble.view().boxes.some((b) => b.member), null, { timeout: 60_000 }),
    /** Opens the tab and waits until its view has started, or says why not. */
    game: async (trial = {}) => {
      await page.evaluate(({ seed, stepped }) => void (window.bramble.game.trial = { ...(seed ? { seed: BigInt(seed) } : {}), stepped }), trial);
      await page.getByRole('tab', { name: 'Thicket' }).click();
      await page.waitForSelector('#gameBox:is([data-state="on"],[data-state="failed"])', { timeout: LONG });
      return page.getAttribute('#gameBox', 'data-state');
    },
    /** Leaves for the noticeboard. What is asked of the view from then on, it answers knowing that it is not shown. */
    board: async () => {
      await page.getByRole('tab', { name: 'Noticeboard' }).click();
      await page.waitForFunction(() => window.bramble.game.host?.setting.shown !== true, null, { timeout: LONG });
    },
    /**
     * The time given, and then for as long as it takes, on a busy machine: what the page observes has been
     * seen, the view has heard of it, and a picture it wanted for that is drawn.
     */
    settle: async (ms = 120) => {
      await page.waitForTimeout(ms);
      await page.evaluate(async () => {
        for (let i = 0; i < 2; i += 1) {
          for (let j = 0; j < 2; j += 1) await new Promise((r) => requestAnimationFrame(r));
          await window.bramble.game.host.ask({ kind: 'look' });
        }
      });
    },
    line: () => page.textContent('#gameLine'),
    state: () => page.getAttribute('#gameBox', 'data-state'),
    whole: () => page.evaluate(() => document.getElementById('gameBox').classList.contains('whole')),
    setting: () => page.evaluate(() => window.bramble.game.host.setting),
    look: () => page.evaluate(() => window.bramble.game.host.ask({ kind: 'look' })),
    tick: (count) =>
      page.evaluate(
        async ([count, ms]) => {
          let more;
          for (let i = 0; i < count; i += 1) ({ more } = await window.bramble.game.host.ask({ kind: 'tick', ms }));
          return more;
        },
        [count, FRAME],
      ),
    touch: async (type, touchPoints) => {
      await cdp.send('Input.dispatchTouchEvent', { type, touchPoints });
      // The browser tells the page of a move with its next frame.
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    },
    shot: (name) => page.screenshot({ path: path.join(SHOTS, `game-${name}.png`) }),
    close: () => context.close(),
  };
}
/** A number once it stays the same for this long, or nothing if it never does. */
async function rests(read, ms) {
  for (let tries = 0; tries < 12; tries += 1) {
    const now = await read();
    await new Promise((r) => setTimeout(r, ms));
    if ((await read()) === now) return now;
  }
  return undefined;
}
/** The boxes' clock, and how many visits of the noticeboard were answered. */
const world = (page) => page.evaluate(() => (({ now, visits }) => ({ now, answered: visits.filter((v) => v.status === 200).length, last: visits.at(-1)?.at }))(window.bramble.view()));

/** The pixels of a screenshot, `at(x, y)` its `[r, g, b]`. Decoded by the browser itself. */
async function pixels(page, png) {
  const { width, height, data } = await page.evaluate(async (base64) => {
    const bitmap = await createImageBitmap(new Blob([Uint8Array.from(atob(base64), (c) => c.charCodeAt(0))]));
    const g = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d');
    g.drawImage(bitmap, 0, 0);
    const { data } = g.getImageData(0, 0, bitmap.width, bitmap.height);
    let s = '';
    for (let i = 0; i < data.length; i += 0x8000) s += String.fromCharCode(...data.subarray(i, i + 0x8000));
    return { width: bitmap.width, height: bitmap.height, data: btoa(s) };
  }, png.toString('base64'));
  const raw = Buffer.from(data, 'base64');
  return { width, height, raw, at: (x, y) => [...raw.subarray((y * width + x) * 4, (y * width + x) * 4 + 3)] };
}
/** How many of a picture's pixels are near a colour. */
const near = ({ raw }, [r, g, b], by = 40) => {
  let count = 0;
  for (let i = 0; i < raw.length; i += 4) count += Math.abs(raw[i] - r) + Math.abs(raw[i + 1] - g) + Math.abs(raw[i + 2] - b) < by;
  return count;
};

/** The game's own checks, at one width: a round by the script, then the page's parts by the clock. */
async function played(name, options, by, vine) {
  const finger = by === 'phone';
  const v = await open(options);
  const { page } = v;
  await v.running();
  await page.waitForFunction(() => window.bramble.view().visits.some((x) => x.status === 200), null, { timeout: 60_000 });
  check((await page.isVisible('#note-text')) && (await page.getAttribute('#tabBoard', 'aria-selected')) === 'true', `${name}: the noticeboard is in front`);
  check(!v.requested.some((r) => OF_THE_GAME.test(r)), `${name}: nothing of the game was asked for`, `${v.requested.length} requests`);
  await v.shot(`${name}-board`);

  const { width, height, frames: last, words: said, acts } = rounds.find((r) => r.by === by);
  // The script's own size, whatever the card's is.
  await page.evaluate(([w, h]) => Object.assign(document.getElementById('gamePicture').style, { width: `${w}px`, height: `${h}px`, aspectRatio: 'auto' }), [width, height]);
  check((await v.game({ seed: String(seed), stepped: true })) === 'on', `${name}: the game starts`, await v.line());
  check((await v.line()).startsWith('Steer with'), `${name}: a sprout, and what to do`, await v.line());
  await v.canvas.scrollIntoViewIfNeeded();
  const box = await v.canvas.boundingBox();
  const { scale, width: drawn } = await v.setting();
  check(box.width === width && drawn === width * scale, `${name}: drawn at the screen's own pixels`, `${box.width} by ${box.height}, ${drawn} wide`);
  let at = 0;
  let middle = 0;
  let put = [];
  for (const [frame, what, ...where] of acts) {
    await v.tick(frame - 1 - at);
    at = frame - 1;
    if (!middle && frame > last / 2) middle = near(await pixels(page, await v.canvas.screenshot()), vine);
    if (what === 'down') await page.keyboard.down(where[0]);
    else if (what === 'up') await page.keyboard.up(where[0]);
    else {
      const there = [{ x: box.x + where[0], y: box.y + where[1] }];
      if (what === 'touch') put = there;
      // A drag is a stroke of its own, from where the finger was first put.
      else await v.touch('touchEnd', []);
      await v.touch('touchStart', put);
      if (what !== 'touch') await v.touch('touchMove', there);
    }
  }
  await v.tick(last - at);
  if (finger) await v.touch('touchEnd', []);
  check(middle > 600, `${name}: the vine is there, in the page's colour`, `${middle} pixels`);
  check((await v.line()) === said, `${name}: eaten and ended as the rules say`, await v.line());

  // The same tab by the clock, in the size the page gives it.
  await page.evaluate(() => {
    document.getElementById('gamePicture').removeAttribute('style');
    window.bramble.game.trial = {};
    return window.bramble.game.host.close();
  });
  await page.evaluate(() => document.getElementById('gameAgain').click());
  await page.waitForFunction(() => document.getElementById('gameLine').textContent.startsWith('Steer'), null, { timeout: LONG });
  const fits = await page.evaluate(() => {
    const [box, card] = [document.getElementById('gameBox'), document.querySelector('.win')].map((e) => e.getBoundingClientRect());
    return { inside: box.left >= card.left && box.right <= card.right, wide: document.documentElement.scrollWidth <= innerWidth, height: Math.round(box.height), shown: innerHeight };
  });
  check(fits.inside && fits.wide && fits.height < fits.shown, `${name}: the game is within its card, the card within the page`, JSON.stringify(fits));
  // From the top of the page, as somebody comes to it: the tab opened again.
  await v.board();
  await page.evaluate(() => scrollTo(0, 0));
  await page.getByRole('tab', { name: 'Thicket' }).click();
  const [button, tab] = [await page.locator('#gameWhole').boundingBox(), await page.locator('#tabBoard').boundingBox()];
  check(button.y + button.height <= fits.shown && tab.y >= 0, `${name}: opened, all of it is in view, and the way to the noticeboard`, `from ${Math.round(tab.y)} to ${Math.round(button.y + button.height)} of ${fits.shown}`);
  await page.waitForTimeout(1800);
  const still = await rests(async () => (await v.look()).frames, 600);
  check(still !== undefined, `${name}: a sprout that stands costs nothing`, `${still} frames, then none in 0.6 s`);

  if (finger) {
    const at = await v.canvas.boundingBox();
    await page.touchscreen.tap(at.x + at.width / 2, at.y + at.height / 4);
  } else await page.keyboard.press('ArrowUp');
  const from = Date.now();
  let grown = 0;
  while ((grown = (await v.look()).frames - still) <= 3 && Date.now() - from < 10_000) await page.waitForTimeout(50);
  check(grown > 3, `${name}: growing, frames by themselves`, `${grown} in ${Date.now() - from} ms`);
  await v.shot(`${name}-game`);
  const scheme = options.colorScheme === 'dark' ? 'light' : 'dark';
  await page.emulateMedia({ colorScheme: scheme });
  await page.waitForTimeout(200);
  await v.shot(`${name}-game-${scheme}`);
  await page.emulateMedia({ colorScheme: options.colorScheme });

  // The whole screen and back.
  const card = (await v.setting()).width;
  const wide = () => page.waitForFunction(() => window.bramble.game.host.setting.width === Math.round(innerWidth * devicePixelRatio), null, { timeout: LONG }).then(() => true, () => false);
  const back = () => page.waitForFunction((w) => window.bramble.game.host.setting.width === w, card, { timeout: LONG }).then(() => true, () => false);
  const full = page.getByRole('button', { name: 'Full screen', exact: true });
  const leave = page.getByRole('button', { name: 'Leave Thicket' });
  await full.click();
  check((await wide()) && (await v.setting()).height > (await page.evaluate(() => innerHeight * devicePixelRatio * 0.85)), `${name}: the whole screen`);
  await page.waitForTimeout(150);
  check(/^\d+ berr/.test(await v.line()) && (await leave.isVisible()), `${name}: the round goes on there, the way out above it`, await v.line());
  const reached = await page.evaluate(() => ['note-text', 'tabBoard', 'pause'].filter((id) => !document.getElementById(id).closest('[inert]')));
  check(reached.length === 0, `${name}: what lies behind is out of reach`, reached.join());
  await v.shot(`${name}-whole`);
  await leave.click();
  check((await back()) && !(await page.evaluate(() => document.querySelector('[inert]'))), `${name}: left by the page's button`, await v.line());
  for (const [where, focus] of [['the game', '#gamePicture canvas'], ['the button', '#gameLeave']]) {
    await full.click();
    await wide();
    await page.locator(focus).focus();
    await page.keyboard.press('Escape');
    check(await back(), `${name}: left by Escape, the focus on ${where}`);
  }

  // Out of sight, while the noticeboard is used.
  await v.board();
  await page.waitForTimeout(150);
  const [frames, before] = [(await v.look()).frames, await world(page)];
  await page.fill('#note-text', `from the ${name}`);
  await page.click('#add');
  const noted = await page.waitForFunction((t) => [...document.querySelectorAll('#page .nt')].some((n) => n.textContent.includes(t)), `from the ${name}`, { timeout: LONG }).then(() => true, () => false);
  const after = await world(page);
  check(noted && after.now > before.now, `${name}: the noticeboard took a note meanwhile`, `the boxes' clock ${Math.round(after.now - before.now)} ms on`);
  check((await v.look()).frames === frames, `${name}: the game out of sight is asked for nothing`);
  await page.getByRole('tab', { name: 'Thicket' }).click();
  await page.waitForFunction(() => window.bramble.game.host.setting.shown);
  check(/berr/.test(await v.line()), `${name}: and is as it was left`, await v.line());
  await waits(v, name, finger);
  check(v.errors.length === 0, `${name}: no errors`, v.errors.slice(0, 3).join(' | '));
  await v.close();
}

/** A round left in the middle for the noticeboard stands on the return, and goes on when it is steered. */
async function waits(v, name, finger) {
  const { page } = v;
  const steer = async () => {
    const at = await v.canvas.boundingBox();
    if (finger) await page.touchscreen.tap(at.x + at.width / 2, at.y + at.height / 4);
    else {
      await v.canvas.focus();
      await page.keyboard.press('ArrowUp');
    }
  };
  const line = (ends) => page.waitForFunction((e) => new RegExp(`^\\d+ berr(y|ies)${e}$`).test(document.getElementById('gameLine').textContent), ends, { timeout: LONG }).then(() => true, () => false);
  // A press may first plant the next sprout. The round is left by the page itself as soon as it goes on: by the clock
  // it would be over when a slow machine comes to it.
  let growing = false;
  for (let tries = 0; tries < 8 && !growing; tries += 1) {
    const goes = page.evaluate(() => new Promise((done) => {
      const line = document.getElementById('gameLine');
      const over = (goes) => (seen.disconnect(), clearTimeout(none), done(goes));
      const seen = new MutationObserver(() => {
        const goes = /^\d+ berr(y|ies)$/.test(line.textContent);
        if (goes) document.getElementById('tabBoard').click();
        over(goes);
      });
      const none = setTimeout(() => over(false), 5000);
      seen.observe(line, { childList: true });
    }));
    await steer();
    growing = await goes;
  }
  await v.board();
  await page.waitForTimeout(400);
  await page.getByRole('tab', { name: 'Thicket' }).click();
  const stands = await line('\\. Steer to go on\\.');
  await v.settle();
  const { frames } = await v.look();
  await page.waitForTimeout(400);
  const later = (await v.look()).frames;
  check(growing && stands && later === frames, `${name}: a round left in the middle stands on the return`, `${await v.line()}, ${later - frames} frames in 0.4 s`);
  await steer();
  const goes = await line('');
  const from = Date.now();
  while ((await v.look()).frames <= later && Date.now() - from < LONG) await page.waitForTimeout(50);
  check(goes && (await v.look()).frames > later, `${name}: and goes on when it is steered`, await v.line());
}

/** Has the probe served in the game's place. */
const probe = fs.mkdtempSync(path.join(os.tmpdir(), 'bramble-probe-'));
await packView('thicket', PROBE, probe);
const inPlace = (context) => context.route('**/components/thicket/*', (route) => route.fulfill({ path: path.join(probe, 'thicket', path.basename(new URL(route.request().url()).pathname)) }));

async function host() {
  const v = await open({ ...DESK, hasTouch: true }, { before: inPlace });
  const { page } = v;
  const { settle } = v;
  await v.running();
  await page.evaluate(() => {
    // All that the view says, for the check: the line shows the last alone.
    window.said = [];
    new MutationObserver(() => window.said.push(document.getElementById('gameLine').textContent)).observe(document.getElementById('gameLine'), { childList: true });
  });
  check((await v.game()) === 'on', 'the probe starts in the place of the game', await v.line());
  const said = () => page.evaluate(() => window.said.splice(0));
  const focus = () => v.canvas.focus();
  const triangle = async () => {
    const shot = await pixels(page, await v.canvas.screenshot());
    const [w, h] = [shot.width, shot.height];
    const all = (at, want) => at.every(([x, y]) => shot.at(Math.round(x), Math.round(y)).every((c, i) => Math.abs(c - want[i]) <= 2));
    return all([[w / 2, h / 2], [w / 2, 12], [14, h - 5], [w - 14, h - 5]], [255, 102, 51]) && all([[w / 5, h / 2], [w * 0.8, h / 2], [5, 5]], [51, 51, 102]);
  };
  await page.evaluate(() => document.activeElement.blur());
  await settle(300);
  check(await triangle(), 'its triangle, pixel by pixel');
  const drawn = (await v.look()).frames;
  await settle(400);
  check((await v.look()).frames === drawn, 'a view that asks for no frame costs none', `${drawn} frames`);

  await said();
  await focus();
  await settle();
  check((await said()).at(-1)?.includes('focused: true'), 'the focus is told');
  await page.keyboard.press('Shift+KeyA');
  await settle();
  let heard = await said();
  check(heard.some((s) => s.includes('Press::Down') && s.includes('"KeyA"') && s.includes('Some("A")')) && heard.some((s) => s.includes('Press::Up') && s.includes('"KeyA"')), 'a key by its place and what it types');
  await page.keyboard.down('KeyB');
  await page.focus('#speed');
  await page.keyboard.up('KeyB');
  await settle();
  heard = await said();
  check(heard.at(-1)?.includes('focused: false') && !heard.some((s) => s.includes('Press::Up')), 'the focus goes with a key held: let go by that alone');

  await v.canvas.scrollIntoViewIfNeeded(); // the focus went to a part further down
  const box = await v.canvas.boundingBox();
  await page.mouse.move(box.x + 30, box.y + 40);
  await page.mouse.down({ button: 'right' });
  await page.mouse.up({ button: 'right' });
  await page.mouse.wheel(0, 50);
  await settle();
  await page.mouse.move(box.x - 40, box.y + 40);
  await settle();
  heard = (await said()).filter((s) => !s.startsWith('Setting'));
  check(['Deed::Move', 'Deed::Down(Button::Second)', 'Deed::Up(Button::Second)', 'Scroll', 'Deed::Gone'].every((word, i) => heard[i]?.includes(word)), 'a mouse: over it, its second button, a scroll, gone', heard.length);
  await v.touch('touchStart', [{ x: box.x + 10, y: box.y + 10, id: 1 }]);
  await v.touch('touchStart', [{ x: box.x + 10, y: box.y + 10, id: 1 }, { x: box.x + 60, y: box.y + 60, id: 2 }]);
  await v.touch('touchCancel', []);
  await settle();
  heard = (await said()).filter((s) => !s.startsWith('Setting'));
  check(['Deed::Down', 'Deed::Down', 'Deed::Gone', 'Deed::Gone'].every((word, i) => heard[i]?.includes(word)) && heard.length === 4, 'two fingers, taken away: gone, not up');

  await v.board();
  await settle();
  const count = (await v.look()).frames;
  await settle(300);
  check((await said()).at(-1)?.includes('shown: false') && (await v.look()).frames === count, 'its tab left, it is told so and draws nothing', `${count} frames`);
  await page.getByRole('tab', { name: 'Thicket' }).click();
  await settle(300);
  const again = (await v.look()).frames;
  check(again > count, 'and back it draws again', `${again} frames`);

  // The way back, on the whole screen.
  const full = () => page.getByRole('button', { name: 'Full screen', exact: true }).click();
  await full();
  await page.keyboard.press('KeyM');
  await page.keyboard.press('Escape');
  await settle();
  check(await v.whole(), 'back is offered: a view with a menu open stays');
  await page.keyboard.press('Escape');
  await settle();
  check(!(await v.whole()), 'and one with nothing open is left');
  await full();
  await page.keyboard.press('KeyM');
  const since = Date.now();
  await page.keyboard.down('Escape');
  const out = await page.waitForFunction(() => !document.getElementById('gameBox').classList.contains('whole'), null, { timeout: LONG }).then(() => true, () => false);
  const held = Date.now() - since;
  await page.keyboard.up('Escape');
  check(out && held >= 800, 'held, Escape leads out whatever the view said', `after ${held} ms`);
  check(!(await said()).some((s) => s.includes('Escape')), 'Escape is no key');

  await focus();
  await page.keyboard.press('KeyL');
  await page.waitForFunction(() => document.getElementById('gameLine').textContent === 'another device', null, { timeout: LONG }).catch(() => {});
  await page.evaluate(() => document.activeElement.blur());
  await settle(250);
  check((await v.state()) === 'on' && (await triangle()), 'a view that lost its device draws with another');
  check(v.errors.length === 0, 'no errors until here', v.errors.join(' | '));

  // Two side by side, by the host class alone: each hears its own.
  const own = await page.evaluate(async () => {
    const { ViewHost } = await import('./view-host.js');
    const two = [0, 1].map((i) => {
      const canvas = Object.assign(document.createElement('canvas'), { tabIndex: 0, id: `two${i}` });
      Object.assign(canvas.style, { position: 'fixed', top: '0', left: `${i * 150}px`, width: '140px', height: '90px', zIndex: '99' });
      document.body.append(canvas);
      const said = [];
      return new Promise((on) => {
        const host = new ViewHost(canvas, 'thicket', { say: (l) => said.push(l), state: () => on({ canvas, host, said }), hears: () => {}, out: () => {} });
      });
    });
    window.two = await Promise.all(two);
    window.two[0].canvas.focus();
    window.heard = async () => { // the page has seen it, and both views have
      for (let j = 0; j < 2; j += 1) await new Promise((r) => requestAnimationFrame(r));
      await Promise.all(window.two.map(({ host }) => host.ask({ kind: 'look' })));
    };
    await window.heard();
    for (const { said } of window.two) said.splice(0);
    return window.two.map(({ host }) => [host.setting.width, host.setting.focused]);
  });
  await page.keyboard.press('KeyC');
  await page.mouse.move(150 + 20, 20);
  await settle();
  const each = await page.evaluate(async () => (await window.heard(), window.two.map(({ said }) => said)));
  check(same(own, [[140, true], [140, false]]) && each[0].length === 2 && each[0].every((s) => s.includes('KeyC')) && each[1].length === 1 && each[1][0].includes('Deed::Move'), 'two views: one hears the key, the other the mouse', JSON.stringify(own));
  const words = await page.evaluate(() => Promise.all(window.two.map(async ({ host, said, canvas }) => (await host.close(), canvas.remove(), said.at(-1)))));
  check(same(words, ['closed', 'closed']), 'asked to close, a view says its last word');

  // What a view keeps (decision 0107): the last count of each, over closings and a page loaded anew.
  const counts = (on, places) =>
    on.evaluate(async (places) => {
      const { ViewHost } = await import('./view-host.js');
      const all = [];
      for (const [place, presses] of places) {
        const canvas = document.createElement('canvas');
        document.body.append(canvas);
        const said = [];
        const host = await new Promise((on) => {
          const host = new ViewHost(canvas, 'thicket', { say: (l) => said.push(l), state: () => on(host), hears: () => {}, out: () => {} }, {}, place ?? undefined);
        });
        for (const key of presses) host.tell({ kind: 'input', input: { tag: 'key', val: { press: 'down', place: key } } });
        await host.ask({ kind: 'look' });
        await host.close();
        canvas.remove();
        all.push(said.filter((s) => /^(kept|too much|another store): /.test(s)).at(-1));
      }
      return all;
    }, places);
  const first = await counts(page, [['one', ['KeyK', 'KeyK']], ['two', ['KeyK']], ['one', ['KeyK']], [null, ['KeyK']], ['two', ['KeyO']]]);
  check(same(first.slice(0, 3), ['kept: Ok(2)', 'kept: Ok(1)', 'kept: Ok(3)']), 'a view finds what it kept, and none another\'s', first.join(', '));
  check(first[3] === 'kept: Err(Error::AccessDenied)', 'and has no store where the page names no place', first[3]);
  check(first[4]?.startsWith('too much: Err(Error::Other('), 'more than a view may keep is refused', first[4]);
  await page.evaluate(() => new Promise((yes) => {
    const opening = indexedDB.open('bramble-views');
    opening.onsuccess = () => {
      const step = opening.result.transaction('kept', 'readwrite');
      step.objectStore('kept').put('not a store', 'three');
      step.oncomplete = () => (opening.result.close(), yes());
    };
  }));
  const loaded = await page.context().newPage();
  await loaded.goto(url);
  const anew = await counts(loaded, ['one', 'two', 'three'].map((place) => [place, ['KeyK']]));
  await loaded.close();
  check(same(anew, ['kept: Ok(4)', 'kept: Ok(2)', 'kept: Ok(1)']), 'after the page is loaded anew it is all there, and what is no store is an empty one', anew.join(', '));

  // Views gone wrong.
  await full();
  await page.keyboard.press('KeyH');
  const before = await world(page);
  let t0 = Date.now();
  await page.keyboard.down('Escape');
  await page.waitForFunction(() => !document.getElementById('gameBox').classList.contains('whole'), null, { timeout: LONG }).catch(() => {});
  await page.keyboard.up('Escape');
  check(!(await v.whole()), 'a view in an endless loop is left by Escape', `after ${Date.now() - t0} ms`);
  await page.waitForSelector('#gameBox[data-state="failed"]', { timeout: LONG }).catch(() => {});
  check((await v.line()) === 'It hung, and was ended.', 'and it is ended', `${await v.line()} After ${Date.now() - t0} ms`);
  const after = await world(page);
  check(after.now > before.now + 1000 && after.last > before.last, 'the boxes and the noticeboard ran on', `${Math.round(after.now - before.now)} ms of their clock, ${after.answered - before.answered} more answers`);
  await v.shot('ended');
  await page.getByRole('button', { name: 'Start again' }).click();
  await page.waitForSelector('#gameBox[data-state="on"]', { timeout: LONG }).catch(() => {});
  check((await v.state()) === 'on', 'started again');
  await full();
  await page.keyboard.press('KeyH');
  t0 = Date.now();
  await page.getByRole('button', { name: 'Leave Thicket' }).click();
  check(!(await v.whole()), 'a view in an endless loop is left by the button', `after ${Date.now() - t0} ms`);
  await page.waitForSelector('#gameBox[data-state="failed"]', { timeout: LONG }).catch(() => {});
  await page.getByRole('button', { name: 'Start again' }).click();
  await page.waitForSelector('#gameBox[data-state="on"]', { timeout: LONG }).catch(() => {});
  await focus();
  await page.keyboard.press('KeyH');
  await v.board();
  await page.waitForSelector('#gameBox[data-state="failed"]', { state: 'attached', timeout: LONG }).catch(() => {});
  check((await v.state()) === 'failed', 'and one whose tab is left is ended too');
  await page.getByRole('tab', { name: 'Thicket' }).click();
  await page.getByRole('button', { name: 'Start again' }).click();
  await page.waitForSelector('#gameBox[data-state="on"]', { timeout: LONG }).catch(() => {});
  await focus();
  await page.keyboard.press('KeyX');
  await page.waitForSelector('#gameBox[data-state="failed"]', { timeout: LONG }).catch(() => {});
  check((await v.line()).startsWith('It stopped'), 'a view that stops is said to have', await v.line());
  await v.close();
}

/** A sound for the browser's made-up microphone: a tone of 1,000 Hz, half as loud as can be, 16 bits at 48 kHz. */
function tone(file) {
  const [rate, count] = [48_000, 48_000 * 4];
  const wav = Buffer.alloc(44 + count * 2);
  wav.write('RIFF', 0);
  wav.writeUInt32LE(36 + count * 2, 4);
  wav.write('WAVEfmt ', 8);
  wav.writeUInt32LE(16, 16);
  wav.writeUInt16LE(1, 20);
  wav.writeUInt16LE(1, 22);
  wav.writeUInt32LE(rate, 24);
  wav.writeUInt32LE(rate * 2, 28);
  wav.writeUInt16LE(2, 32);
  wav.writeUInt16LE(16, 34);
  wav.write('data', 36);
  wav.writeUInt32LE(count * 2, 40);
  for (let i = 0; i < count; i += 1) wav.writeInt16LE(Math.round(Math.sin((i / rate) * 2 * Math.PI * 1000) * 16_384), 44 + i * 2);
  fs.writeFileSync(file, wav);
  return file;
}

/** In the page: all that goes to its speaker is kept too, with the moment it was played. */
function tape() {
  window.taped = [];
  const recorder = `registerProcessor('tape', class extends AudioWorkletProcessor {
    process([[sound]]) { if (sound) this.port.postMessage(sound.slice()); return true; }
  });`;
  const add = AudioWorklet.prototype.addModule;
  AudioWorklet.prototype.addModule = async function (url) {
    await add.call(this, URL.createObjectURL(new Blob([recorder], { type: 'text/javascript' })));
    return add.call(this, url);
  };
  const connect = AudioNode.prototype.connect;
  AudioNode.prototype.connect = function (to, ...more) {
    if (to instanceof AudioDestinationNode) {
      const tape = new AudioWorkletNode(this.context, 'tape', { numberOfOutputs: 0 });
      tape.port.onmessage = ({ data }) => window.taped.push({ at: performance.now() + this.context.outputLatency * 1000, data });
      connect.call(this, tape);
    }
    return connect.call(this, to, ...more);
  };
  window.addEventListener('keydown', () => (window.pressed = performance.now()), true);
}

async function senses() {
  const file = tone(path.join(probe, 'tone.wav'));
  const chromium = await launched(['--use-fake-device-for-media-stream', `--use-file-for-fake-audio-capture=${file}`]);
  const v = await open(DESK, { before: async (context) => (await inPlace(context), await context.addInitScript(tape)), chromium });
  const { page } = v;
  await v.running();
  await page.evaluate(() => {
    window.said = [];
    new MutationObserver(() => window.said.push(document.getElementById('gameLine').textContent)).observe(document.getElementById('gameLine'), { childList: true });
  });
  check((await v.game()) === 'on' && !v.requested.some((r) => /view-(text|audio|worklet)\.js/.test(r)), 'a view that takes text, sounds and hears: nothing for that is fetched before it asks');
  /** Until the view has said such a thing, and each of the others, in whatever order; all it said since the last time. */
  const until = async (...what) => {
    const came = await page.waitForFunction((all) => all.every((w) => window.said.some((s) => s.includes(w))), what, { timeout: LONG }).then(() => true, () => false);
    const said = await page.evaluate(() => window.said.splice(0));
    if (!came) console.log(`  waited for ${what.join(' and ')}, heard ${JSON.stringify(said.slice(-6))}`);
    return said;
  };
  /** A key of the probe's, past the box that the person writes in. */
  const press = (place) => page.evaluate((place) => window.bramble.game.host.tell({ kind: 'input', input: { tag: 'key', val: { press: 'down', place } } }), place);
  const box = page.locator('.viewtext');
  const stands = async (text) => (await until(`stands: ${JSON.stringify(text)}`)).some((s) => s === `stands: ${JSON.stringify(text)}`) && (await box.inputValue()) === text;
  const cdp = await page.context().newCDPSession(page);

  // Text.
  await v.canvas.focus();
  await page.keyboard.press('KeyT');
  await box.waitFor({ state: 'attached', timeout: LONG }).catch(() => {});
  check((await page.evaluate(() => document.activeElement.className)) === 'viewtext' && (await v.setting()).focused, 'a field: the keyboard writes in it, and the view still has the focus');
  await until('KeyT');
  await page.keyboard.type('two');
  check(await stands('one two'), 'a word typed');
  await cdp.send('Input.imeSetComposition', { text: 'ni', selectionStart: 2, selectionEnd: 2 });
  const composing = (await until('stands: "one twoni"')).find((s) => s.startsWith('Word::Edit') && s.includes('composing: Some'));
  check(/composing: Some\(Range \{ start: 7, end: 9 \}\)/.test(composing ?? ''), 'one composed: what may still change is said', composing);
  await cdp.send('Input.insertText', { text: '\u4f60' });
  check(await stands('one two\u4f60'), 'and done');
  await cdp.send('Input.imeSetComposition', { text: 'too', selectionStart: 3, selectionEnd: 3, replacementStart: 4, replacementEnd: 7 });
  await cdp.send('Input.insertText', { text: 'too' });
  check(await stands('one too\u4f60'), 'a word put right by the keyboard');
  await page.keyboard.press('End');
  await cdp.send('Input.insertText', { text: '\u{1f600}' });
  check(await stands('one too\u4f60\u{1f600}'), 'a picture among the letters');
  await page.keyboard.press('Backspace');
  check(await stands('one too\u4f60'), 'and gone, whole');
  // The view changes the text while the person writes on: both have the same in the end.
  await Promise.all([page.keyboard.type(' and more', { delay: 4 }), press('KeyU'), page.waitForTimeout(12).then(() => press('KeyU'))]);
  await press('KeyU');
  await page.waitForFunction((text) => document.querySelector('.viewtext')?.value === text, 'ONE TOO\u4f60 AND MORE', { timeout: LONG }).catch(() => {});
  await v.settle(0);
  const both = [(await until('stands')).filter((s) => s.startsWith('stands')).at(-1), await box.inputValue()];
  check(both[1] === 'ONE TOO\u4f60 AND MORE' && both[0].toUpperCase() === `STANDS: "${both[1]}"`, 'the view changes the text while it is written: both have the same', both.join(' | '));
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
  await page.keyboard.press('End');
  await press('KeyY');
  await page.waitForFunction(async (text) => (await navigator.clipboard.readText()) === text, both[1], { timeout: LONG }).catch(() => {});
  await press('KeyV');
  check(await stands(both[1] + both[1]), 'copied and pasted, at the view\'s word');
  // What can be done with the text, by a finger that is held on it.
  const over = await v.canvas.boundingBox();
  const buttons = page.locator('[role=toolbar] button');
  const down = { type: 'touchStart', touchPoints: [{ x: over.x + 30, y: over.y + 50, id: 1 }] };
  const tapped = async () => { // up at once: nothing is waited for between, or a slow machine makes it a long press
    await Promise.all([down, { type: 'touchEnd', touchPoints: [] }].map((touch) => cdp.send('Input.dispatchTouchEvent', touch)));
    await v.settle();
    return (await buttons.allTextContents()).join();
  };
  const held = async () => { // for as long as it takes
    await v.touch(down.type, down.touchPoints);
    await buttons.first().waitFor({ timeout: LONG }).catch(() => {});
    await v.touch('touchEnd', []);
    return (await buttons.allTextContents()).join();
  };
  const offer = (what) => page.getByRole('button', { name: what, exact: true }).click();
  const offered = [await tapped(), await held()];
  await offer('Select all');
  offered.push((await buttons.allTextContents()).join());
  check(offered.join('|') === '|Paste,Select all|Cut,Copy,Paste', 'a finger held on the text: what can be done with it is offered', offered.join('|'));
  await offer('Cut');
  const gone = await stands('');
  await held();
  await offer('Paste');
  check(gone && (await stands(both[1] + both[1])), 'cut, and pasted again');
  await page.keyboard.press('ArrowUp');
  await page.keyboard.press('Enter');
  const entered = await until('Entered');
  check(entered.some((s) => s.includes('ArrowUp')) && !entered.some((s) => s.includes('"Enter"')), 'Enter is a word of its own, and a key that writes nothing is a key');
  await page.keyboard.press('Escape');
  await until('Word::Left');
  check((await box.count()) === 0 && (await page.evaluate(() => document.activeElement.tagName)) === 'CANVAS' && (await v.setting()).focused, 'the text left by Escape, the view not');
  await page.keyboard.press('KeyG');
  await box.waitFor({ state: 'attached', timeout: LONG }).catch(() => {});
  await page.keyboard.type('a');
  await page.keyboard.press('Enter');
  await page.keyboard.type('b');
  check(await stands('a\nb'), 'several lines');
  await press('KeyJ');
  await page.waitForSelector('.viewtext[type="password"]', { state: 'attached', timeout: LONG }).catch(() => {});
  await page.keyboard.type('pw');
  check((await stands('pw')) && (await box.getAttribute('autocorrect')) === 'off', 'a password is a password to the browser');
  await press('KeyE');
  await page.waitForFunction(() => !document.querySelector('.viewtext'), null, { timeout: LONG }).catch(() => {});
  check((await v.setting()).focused && !(await until('KeyE')).some((s) => s.includes('Word::Left')), 'left by the view itself');

  // Sound.
  const taped = () => page.evaluate(() => {
    const all = window.taped.flatMap(({ data }) => [...data]);
    const from = all.findIndex((s) => s !== 0);
    // The first of the last sound: the probe's first sample.
    const began = window.taped.findLast(({ data }) => data.includes(1 / 65_536))?.at;
    return { all: all.slice(Math.max(0, from)), after: began - window.pressed };
  });
  const run = (all, from, count) => { // how many from there on are the next of what the probe counts
    const first = Math.round(all[from] * 65_536);
    let n = 0;
    while (n < count && all[from + n] === (first + n) / 65_536) n += 1;
    return n;
  };
  await v.canvas.focus();
  await page.keyboard.press('KeyS');
  await until('a tenth is written');
  // The whole of it was played, and a tenth of a second of the silence after it.
  await page.waitForFunction(() => {
    const all = window.taped.flatMap(({ data }) => [...data]);
    const from = all.findIndex((s) => s !== 0);
    return from >= 0 && all.length - from >= 9600;
  }, null, { timeout: LONG }).catch(() => {});
  let { all, after } = await taped();
  check(run(all, 0, 4800) === 4800 && all[0] === 1 / 65_536, 'a sound, every sample of it in its place', `the first ${Math.round(after)} ms after the key`);
  await v.board();
  check((await rests(() => page.evaluate(() => window.taped.length), 300)) !== undefined, 'out of sight it stands still');
  await page.getByRole('tab', { name: 'Thicket' }).click();
  await page.waitForFunction(() => window.bramble.game.host.setting.shown);
  await v.canvas.focus();
  await page.keyboard.press('KeyZ');
  const ended = await until('sounded');
  await page.waitForFunction(() => window.taped.some(({ data }) => data.includes(9600 / 65_536)), null, { timeout: LONG }).catch(() => {});
  ({ all } = await taped());
  const second = all.findIndex((s, i) => i > 4800 && run(all, i, 1000) === 1000 && Math.round(s * 65_536) > 4800);
  const step = all.reduce((most, s, i) => (i ? Math.max(most, Math.abs(s - all[i - 1])) : 0), 0);
  check(ended.some((s) => s === 'sounded: Ok(())') && second > 4800 && second + 9600 - Math.round(all[second] * 65_536) + 1 <= all.length && run(all, second, 1e9) === 9601 - Math.round(all[second] * 65_536), 'late, it is a gap, and then goes on to its end', `${second - Math.round(all[second] * 65_536) + 1} samples of it`);
  check(step < 0.01, 'and no crackle', `the greatest step ${step.toFixed(4)}`);
  await page.keyboard.press('KeyS');
  await until('a tenth is written');
  await page.keyboard.press('KeyS');
  const first = (await until('sounded', 'a tenth is written')).filter((s) => s.startsWith('sounded'));
  ({ after } = await taped());
  check(first.length === 1 && first[0].includes('name: "aborted"'), 'another sound takes its place', `its first ${Math.round(after)} ms after the key`);
  await page.keyboard.press('KeyZ');

  // The microphone.
  const mark = page.locator('#gameBox .gamehears');
  await page.keyboard.press('KeyR');
  const no = (await until('heard: ')).filter((s) => s.startsWith('heard: '));
  check(no.length === 1 && no[0].includes('name: "not-allowed"') && !(await mark.isVisible()), 'a No to the microphone is an answer', no.join());
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write', 'microphone']);
  await page.keyboard.press('KeyR');
  const heard = (await until('heard: ')).find((s) => s.startsWith('heard: '));
  const [, samples, ups, loud, lost] = /"(\d+) samples, (\d+) times up through nought, at most ([\d.]+), (\d+) lost"/.exec(heard ?? '')?.map(Number) ?? [];
  check(samples >= 24_000 && Math.abs(ups / (samples / 48) - 1) < 0.1 && Math.abs(loud - 0.5) < 0.03 && lost === 0, 'a made-up tone is heard', heard);
  await mark.waitFor({ state: 'hidden', timeout: LONG }).catch(() => {});
  const quiet = !(await mark.isVisible());
  // One that hears until it is closed: there is time to look at it.
  await page.keyboard.press('KeyQ');
  await until('it hears');
  const [shown, words] = [await mark.isVisible(), await mark.textContent()];
  await v.shot('hears');
  check(quiet && shown && words === 'Thicket hears you', 'and while it is open the page says so', words);
  await v.board();
  const cut = (await until('heard: ')).find((s) => s.startsWith('heard: '));
  check(/ended after \d+ samples/.test(cut ?? '') && (await mark.evaluate((e) => e.hidden)), 'out of sight it is closed', cut);
  // Chromium's made-up device has holes of its own: that ours has none is seen without it, a second and a half
  // late, which is half a second too much.
  const late = await page.evaluate(async () => {
    const context = new AudioContext({ sampleRate: 48_000 });
    await context.audioWorklet.addModule('view-worklet.js');
    const ear = new AudioWorkletNode(context, 'ear', { numberOfOutputs: 0 });
    const sound = new AudioBuffer({ length: 72_000, sampleRate: 48_000 });
    sound.getChannelData(0).set(Float32Array.from({ length: 72_000 }, (_, i) => (i + 1) / 131_072));
    const source = new AudioBufferSourceNode(context, { buffer: sound });
    source.connect(ear);
    const over = new Promise((r) => (source.onended = r));
    source.start();
    await over;
    await context.suspend();
    const got = [];
    let lost;
    ear.port.onmessage = ({ data }) => (got.push(...data.samples), (lost = data.lost), ear.port.postMessage(9600));
    ear.port.postMessage(9600);
    await context.resume();
    while (got.length < 48_000) await new Promise((r) => setTimeout(r, 20));
    await context.close();
    const from = Math.round(got[0] * 131_072);
    const heard = got.findIndex((s) => s === 72_000 / 131_072) + 1;
    return { from, heard, lost, whole: got.slice(0, heard).every((s, i) => s === (from + i) / 131_072) };
  });
  check(late.whole && late.from + late.heard === 72_001 && late.lost > 23_000 && late.lost < 26_000, 'read too late, the oldest is lost and counted, the rest is whole', JSON.stringify(late));
  await page.getByRole('tab', { name: 'Thicket' }).click();
  await page.waitForFunction(() => window.bramble.game.host.setting.shown);
  await v.canvas.focus();
  await page.keyboard.press('KeyQ');
  await until('it hears');
  // How the view was at the moment its microphone was closed: by the page while it still hung, not by its end.
  const closed = page.evaluate(() => new Promise((done) => {
    new MutationObserver(() => done(document.getElementById('gameBox').dataset.state)).observe(document.querySelector('#gameBox .gamehears'), { attributes: true });
  }));
  await page.keyboard.press('KeyH');
  await v.board();
  const was = await Promise.race([closed, new Promise((r) => setTimeout(() => r('open'), LONG).unref())]);
  check(was === 'on', 'also from a view that hangs', was);
  // On a slow machine it has been ended by now, which is told as an error.
  const errors = v.errors.filter((e) => e !== 'the view gave no sign of life');
  check(errors.length === 0, 'no errors', errors.slice(0, 3).join(' | '));
  await v.close();
}

/**
 * The browser's half of `wasi:webgpu` with what `src/view-gpu.ts` puts right, called as a view's glue
 * calls it, in a Worker of its own; and the package as published, which must still go wrong where it is
 * put right, or that part of ours has had its time.
 */
async function gpu() {
  const v = await open(DESK);
  const { page } = v;
  const by = (module) =>
    page.evaluate(async (module) => {
      const source = `
        import webgpu from ${JSON.stringify(new URL(module, document.baseURI).href)};
        const word = (err) => err.payload ? err.payload.kind.tag + (err.payload.kind.val ? ' ' + err.payload.kind.val : '') : 'no word: ' + err.message;
        const said = async (call) => { try { return await call(); } catch (err) { return word(err); } };
        const adapter = await webgpu.getGpu().requestAdapter(undefined);
        const device = await adapter.requestDevice(undefined);
        const whole = 64n;
        const from = device.createBuffer({ size: whole, usage: { mapWrite: true, copySrc: true }, mappedAtCreation: true });
        const to = device.createBuffer({ size: whole, usage: { mapRead: true, copyDst: true } });
        const out = {};
        // Two ranges, neither at the start; one again, and one across both.
        from.getMappedRangeSetWithCopy(new Uint8Array([1, 2, 3, 4, 0, 0, 0, 0]), 8n, 8n);
        await said(() => from.getMappedRangeSetWithCopy(new Uint8Array([5, 6, 7, 8, 9, 10, 11, 12]), 40n, 8n));
        await said(() => from.getMappedRangeSetWithCopy(new Uint8Array([13, 14, 15, 16]), 40n, 4n));
        out.across = await said(() => [...from.getMappedRangeGetWithCopy(8n, 40n)]);
        out.wrong = [
          await said(() => [...from.getMappedRangeGetWithCopy(4n, 4n)]),
          await said(() => [...from.getMappedRangeGetWithCopy(56n, 16n)]),
          await said(() => from.getMappedRangeSetWithCopy(new Uint8Array(12), 16n, 8n)),
        ];
        from.unmap();
        out.wrong.push(await said(() => [...from.getMappedRangeGetWithCopy(0n, 8n)]));
        const encoder = device.createCommandEncoder(undefined);
        encoder.copyBufferToBuffer(from, 0n, to, 0n, whole);
        device.queue().submit([encoder.finish(undefined)]);
        // A part of the other is mapped, and two ranges of that part read.
        await to.mapAsync({ read: true }, 8n, 48n);
        out.read = [[...to.getMappedRangeGetWithCopy(8n, 8n)], [...to.getMappedRangeGetWithCopy(40n, 8n)]];
        out.outside = await said(() => [...to.getMappedRangeGetWithCopy(0n, 8n)]);
        const module = (code) => device.createShaderModule({ code });
        const compute = (entryPoint) => said(async () => (await device.createComputePipelineAsync({ layout: { tag: 'auto' }, compute: { module: module('@compute @workgroup_size(1) fn main() {}'), entryPoint } })).constructor.name);
        const render = () => said(async () => (await device.createRenderPipelineAsync({
          layout: { tag: 'auto' },
          vertex: { module: module('@vertex fn main() -> @builtin(position) vec4f { return vec4f(0); }') },
          fragment: { module: module('@fragment fn main() -> @location(0) vec4f { return vec4f(1); }'), targets: [{ format: 'rgba8unorm', writeMask: { red: true } }] },
        })).constructor.name);
        out.pipelines = [await compute('main'), await render(), await compute('nobody')];
        out.feature = await said(() => adapter.features().has('texture-compression-astc-sliced3d'));
        self.postMessage(out);
      `;
      const worker = new Worker(URL.createObjectURL(new Blob([source], { type: 'text/javascript' })), { type: 'module' });
      try {
        return await new Promise((done, fail) => {
          worker.onmessage = ({ data }) => done(data);
          worker.onerror = (e) => fail(new Error(e.message));
        });
      } finally {
        worker.terminate();
      }
    }, module);
  const ours = await by('view-gpu.js');
  const across = [1, 2, 3, 4, ...Array(28).fill(0), 13, 14, 15, 16, 9, 10, 11, 12];
  check(same(ours.across, across) && same(ours.read, [[1, 2, 3, 4, 0, 0, 0, 0], [13, 14, 15, 16, 9, 10, 11, 12]]), 'a mapped buffer: each range is itself, written and read, again and across', JSON.stringify(ours.read));
  check(same(ours.wrong, ['operation-error', 'operation-error', 'range-error', 'operation-error']) && ours.outside === 'operation-error', 'a wrong range is answered in the word for it', [...ours.wrong, ours.outside].join(', '));
  check(same(ours.pipelines, ['GpuComputePipeline', 'GpuRenderPipeline', 'gpu-pipeline-error validation']), 'pipelines without waiting for them, and the refusal of one', ours.pipelines.join(', '));
  check(ours.feature === false, 'a feature that cannot be passed on is said not to be there');
  const theirs = await by('gfx-shim/webgpu.js');
  // The second range is the first again, without a word: what was written there last, read twice.
  check(same(theirs.read[0], theirs.read[1]), 'the package as published still gives the first range for every other', JSON.stringify(theirs.read));
  check(theirs.pipelines.every((p) => /not yet implemented/i.test(p)), 'and still has no such pipelines', theirs.pipelines[0]);
  await v.close();
}

/** Where a browser gives no WebGPU, the tab says so in one line and shows no picture. */
async function without() {
  const at = url.replace('127.0.0.1', 'plain.test');
  const insecure = await launched(['--host-resolver-rules=MAP plain.test 127.0.0.1']);
  for (const [name, options, want, how] of [
    ['no WebGPU', PHONE, 'The game cannot start in this browser: it has no WebGPU here.', { chromium: insecure, before: (c) => c.addInitScript(() => delete Navigator.prototype.gpu) }],
    // Not secure, a page is given no WebGPU by any browser: said as that, not as a browser too old.
    ['plain http', DESK, 'The game cannot start at this address: browsers give WebGPU only to secure pages, https or localhost.', { chromium: insecure, at }],
  ]) {
    const v = await open(options, how);
    await v.page.getByRole('tab', { name: 'Thicket' }).click();
    await v.page.waitForSelector('#gameBox[data-state="missing"]', { timeout: LONG });
    const buttons = await v.page.locator('#gameBox button:visible').count();
    check((await v.line()) === want && buttons === 0 && (await v.canvas.count()) === 0, `${name}: said in one line`, await v.line());
    check(!v.requested.some((r) => /\/view\.js$|gfx-shim|components\/thicket/.test(r)), `${name}: and nothing of the game is fetched`);
    // Fireflies' place keeps its picture and its words, says why, and its film plays all the same.
    await v.page.click('#playFireflies');
    await v.page.waitForSelector('#fliesBox[data-state="missing"]', { timeout: LONG });
    const flies = await v.page.evaluate(() => {
      const seen = (e) => e.checkVisibility({ visibilityProperty: true, opacityProperty: true }) && e.getBoundingClientRect().height > 0;
      const night = document.querySelector('.night');
      return { high: night.getBoundingClientRect().height, line: document.getElementById('fliesLine').textContent, seen: ['#fliesLine', '#fliesTitle', '.watch'].every((s) => seen(night.querySelector(s))) };
    });
    check(flies.high > 400 && flies.seen && /^Fireflies cannot start /.test(flies.line), `${name}: Fireflies says it too, its picture, words and film still there`, JSON.stringify(flies));
    await v.page.locator('#fireflies').screenshot({ path: path.join(SHOTS, `fireflies-${name.replace(' ', '-')}.png`) });
    await v.page.click('#fireflies .watch');
    check(await v.page.locator('video').first().isVisible(), `${name}: and the film opens`);
    await v.shot(name.replace(' ', '-'));
    await v.close();
  }
}

// One file on every host (decision 0098, "One file"): the page serves the component itself, says its
// SHA-256, and runs a translation of it: each of its core modules is in the file, byte for byte. What else
// is there is the translator's own (`thicket.conditional-suspending-…`).
{
  const { views } = JSON.parse(fs.readFileSync(path.join(site, 'assets.json'), 'utf8'));
  const game = views.find((v) => v.name === 'thicket');
  const file = fs.readFileSync(path.join(site, game.path));
  const is = createHash('sha256').update(file).digest('hex');
  const dir = path.join(site, 'components', 'thicket');
  const modules = fs.readdirSync(dir).filter((f) => /\.core\d*\.wasm$/.test(f)).map((f) => fs.readFileSync(path.join(dir, f)));
  check(is === game.sha256 && modules.length > 0 && modules.every((m) => file.includes(m)), 'the page runs the file it serves', `${game.path}, sha256:${is}, ${modules.length} modules`);
}

// Side by side: each has a page of its own, and most of the time each waits.
// ======== Fireflies, in its place on the page ========
async function fireflies() {
  for (const [name, options] of Object.entries({ phone: { ...PHONE, colorScheme: 'light' }, desktop: { ...DESK, colorScheme: 'dark' } })) {
    const v = await open(options);
    const { page } = v;
    await v.running();
    check(!v.requested.some((r) => OF_THE_GAME.test(r) || /\.mp4$/.test(r)), `Fireflies, ${name}: nothing of it, and no film, is asked for before it is wanted`);
    await page.locator('#playFireflies').scrollIntoViewIfNeeded();
    await page.click('#playFireflies');
    await page.waitForSelector('#fliesBox:is([data-state="on"],[data-state="failed"])', { timeout: LONG });
    const canvas = page.locator('#fliesBox canvas');
    const frames = () => page.evaluate(async () => (await window.bramble.fireflies.host.ask({ kind: 'look' })).frames);
    const more = async (than) => {
      for (let i = 0; i < 100 && (await frames()) <= than; i += 1) await page.waitForTimeout(100);
      return (await frames()) > than;
    };
    const began = await frames();
    check((await page.getAttribute('#fliesBox', 'data-state')) === 'on' && (await more(began)), 'pressed, it runs and draws');
    check(await page.evaluate(() => getComputedStyle(document.querySelector('.night .say')).visibility === 'hidden'), 'and the words over it are gone');
    const box = await canvas.boundingBox();
    if (name === 'phone') await v.touch('touchStart', [{ x: box.x + box.width / 2, y: box.y + 200, id: 1 }]);
    else await page.mouse.move(box.x + box.width / 2, box.y + 200);
    await more((await frames()) + 20);
    const seen = await pixels(page, await canvas.screenshot());
    const colours = new Set();
    for (let y = 5; y < seen.height; y += 23) for (let x = 5; x < seen.width; x += 23) colours.add(seen.at(x, y).map((c) => c >> 4).join());
    check(colours.size > 20, 'a lake at night is in its place', `${colours.size} colours`);
    await page.screenshot({ path: path.join(SHOTS, `fireflies-${name}.png`) });
    if (name === 'phone') await v.touch('touchEnd', []);
    // Out of sight it rests, and back in sight it goes on.
    await page.evaluate(() => scrollTo(0, 0));
    await page.waitForFunction(() => window.bramble.fireflies.host.setting.shown === false, null, { timeout: LONG });
    const rest = await rests(frames, 400);
    check(rest !== undefined, 'scrolled away, it draws nothing', `${rest} frames`);
    await canvas.scrollIntoViewIfNeeded();
    check(await more(rest), 'and back it draws again');
    check(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'nothing scrolls sideways');
    // The whole screen, and out of it by the page's own button.
    const whole = () => page.evaluate(() => document.getElementById('fliesBox').classList.contains('whole'));
    await page.click('#fliesBox .gamewhole');
    check(await whole(), 'it takes the whole screen');
    await page.waitForTimeout(300);
    await page.screenshot({ path: path.join(SHOTS, `fireflies-${name}-whole.png`) });
    await page.click('#fliesBox .gameleave');
    check(!(await whole()) && (await world(page)).answered > 0, 'and is left by the page’s button, the boxes running on');
    check(v.errors.length === 0, `Fireflies, ${name}: no errors`, v.errors.join(' | '));
    await v.close();
  }
}

const PARTS = {
  fireflies,
  phone: () => played('phone', { ...PHONE, colorScheme: 'dark' }, 'phone', [0x5b, 0x93, 0x7a]),
  desktop: () => played('desktop', { ...DESK, colorScheme: 'light' }, 'keys', [0x4c, 0x74, 0x60]),
  host,
  senses,
  without,
  gpu,
};
const only = process.argv.slice(2);
const parts = await Promise.allSettled(Object.entries(PARTS).map(([name, part]) => (only.length === 0 || only.includes(name) ? part() : undefined)));
for (const { reason } of parts) if (reason) check(false, 'a part of the check broke off', String(reason?.stack ?? reason).split('\n').slice(0, 4).join(' / '));
for (const browser of browsers) await browser.close();
server.close();
fs.rmSync(probe, { recursive: true, force: true });
console.log(failed ? `${failed} failed` : 'all checks passed');
process.exit(failed ? 1 : 0);
