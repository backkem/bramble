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
//      on. Two of them side by side, each hearing its own input alone.
//   4. A browser without WebGPU and a page at a plain http address: one line that says so.
//   5. The browser's half of `wasi:webgpu` (src/view-gpu.ts): the ranges of a mapped buffer, pipelines
//      made without waiting for them, and that the package as published still needs that put right.
//
// Pictures at both widths, light and dark, go to shots/.
//
//   node test/game.mjs [phone | desktop | host | without | gpu ...]   all by default, side by side
//                      CHROMIUM=<path>  SHOTS (default: shots/)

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
const url = `http://127.0.0.1:${server.address().port}/bramble/`;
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
const OF_THE_GAME = /\/(view-host|view-gpu|view-words|view)\.js$|\/gfx-shim\/|\/components\/thicket\//;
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
  await page.goto(at);
  const cdp = await context.newCDPSession(page);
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
      await page.waitForSelector('#gameBox:is([data-state="on"],[data-state="failed"])', { timeout: 30_000 });
      return page.getAttribute('#gameBox', 'data-state');
    },
    /** Leaves for the noticeboard. What is asked of the view from then on, it answers knowing that it is not shown. */
    board: async () => {
      await page.getByRole('tab', { name: 'Noticeboard' }).click();
      await page.waitForFunction(() => window.bramble.game.host?.setting.shown !== true, null, { timeout: 10_000 });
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
  for (const [frame, what, ...where] of acts) {
    await v.tick(frame - 1 - at);
    at = frame - 1;
    if (!middle && frame > last / 2) middle = near(await pixels(page, await v.canvas.screenshot()), vine);
    if (what === 'down') await page.keyboard.down(where[0]);
    else if (what === 'up') await page.keyboard.up(where[0]);
    else await v.touch(what === 'touch' ? 'touchStart' : 'touchMove', [{ x: box.x + where[0], y: box.y + where[1] }]);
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
  await page.waitForFunction(() => document.getElementById('gameLine').textContent.startsWith('Steer'), null, { timeout: 30_000 });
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
  const still = (await v.look()).frames;
  await page.waitForTimeout(600);
  check((await v.look()).frames === still, `${name}: a sprout that stands costs nothing`, `${still} frames, then none in 0.6 s`);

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
  const wide = () => page.waitForFunction(() => window.bramble.game.host.setting.width === Math.round(innerWidth * devicePixelRatio), null, { timeout: 5000 }).then(() => true, () => false);
  const back = () => page.waitForFunction((w) => window.bramble.game.host.setting.width === w, card, { timeout: 5000 }).then(() => true, () => false);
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
  const noted = await page.waitForFunction((t) => [...document.querySelectorAll('#page .nt')].some((n) => n.textContent.includes(t)), `from the ${name}`, { timeout: 20_000 }).then(() => true, () => false);
  const after = await world(page);
  check(noted && after.now > before.now, `${name}: the noticeboard took a note meanwhile`, `the boxes' clock ${Math.round(after.now - before.now)} ms on`);
  check((await v.look()).frames === frames, `${name}: the game out of sight is asked for nothing`);
  await page.getByRole('tab', { name: 'Thicket' }).click();
  await page.waitForFunction(() => window.bramble.game.host.setting.shown);
  check(/berr/.test(await v.line()), `${name}: and is as it was left`, await v.line());
  check(v.errors.length === 0, `${name}: no errors`, v.errors.slice(0, 3).join(' | '));
  await v.close();
}

/** Has the probe served in the game's place. */
const probe = fs.mkdtempSync(path.join(os.tmpdir(), 'bramble-probe-'));
await packView('thicket', PROBE, probe);
const inPlace = (context) => context.route('**/components/thicket/*', (route) => route.fulfill({ path: path.join(probe, 'thicket', path.basename(new URL(route.request().url()).pathname)) }));

async function host() {
  const v = await open({ ...DESK, hasTouch: true }, { before: inPlace });
  const { page } = v;
  // The time given, and then for as long as it takes, on a busy machine: what the page observes has been
  // seen, the view has heard of it, and a picture it wanted for that is drawn.
  const settle = async (ms = 120) => {
    await page.waitForTimeout(ms);
    await page.evaluate(async () => {
      for (let i = 0; i < 2; i += 1) {
        for (let j = 0; j < 2; j += 1) await new Promise((r) => requestAnimationFrame(r));
        await window.bramble.game.host.ask({ kind: 'look' });
      }
    });
  };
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
  const out = await page.waitForFunction(() => !document.getElementById('gameBox').classList.contains('whole'), null, { timeout: 10_000 }).then(() => true, () => false);
  const held = Date.now() - since;
  await page.keyboard.up('Escape');
  check(out && held >= 800, 'held, Escape leads out whatever the view said', `after ${held} ms`);
  check(!(await said()).some((s) => s.includes('Escape')), 'Escape is no key');

  await focus();
  await page.keyboard.press('KeyL');
  await page.waitForFunction(() => document.getElementById('gameLine').textContent === 'another device', null, { timeout: 5000 }).catch(() => {});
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
        const host = new ViewHost(canvas, 'thicket', { say: (l) => said.push(l), state: () => on({ canvas, host, said }), out: () => {} });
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

  // Views gone wrong.
  await full();
  await page.keyboard.press('KeyH');
  const before = await world(page);
  let t0 = Date.now();
  await page.keyboard.down('Escape');
  await page.waitForFunction(() => !document.getElementById('gameBox').classList.contains('whole'), null, { timeout: 3000 }).catch(() => {});
  await page.keyboard.up('Escape');
  check(!(await v.whole()), 'a view in an endless loop is left by Escape', `after ${Date.now() - t0} ms`);
  await page.waitForSelector('#gameBox[data-state="failed"]', { timeout: 6000 }).catch(() => {});
  check((await v.line()) === 'It hung, and was ended.', 'and it is ended', `${await v.line()} After ${Date.now() - t0} ms`);
  const after = await world(page);
  check(after.now > before.now + 1000 && after.last > before.last, 'the boxes and the noticeboard ran on', `${Math.round(after.now - before.now)} ms of their clock, ${after.answered - before.answered} more answers`);
  await v.shot('ended');
  await page.getByRole('button', { name: 'Start again' }).click();
  await page.waitForSelector('#gameBox[data-state="on"]', { timeout: 30_000 }).catch(() => {});
  check((await v.state()) === 'on', 'started again');
  await full();
  await page.keyboard.press('KeyH');
  t0 = Date.now();
  await page.getByRole('button', { name: 'Leave Thicket' }).click();
  check(!(await v.whole()), 'a view in an endless loop is left by the button', `after ${Date.now() - t0} ms`);
  await page.waitForSelector('#gameBox[data-state="failed"]', { timeout: 6000 }).catch(() => {});
  await page.getByRole('button', { name: 'Start again' }).click();
  await page.waitForSelector('#gameBox[data-state="on"]', { timeout: 30_000 }).catch(() => {});
  await focus();
  await page.keyboard.press('KeyH');
  await v.board();
  await page.waitForSelector('#gameBox[data-state="failed"]', { state: 'attached', timeout: 6000 }).catch(() => {});
  check((await v.state()) === 'failed', 'and one whose tab is left is ended too');
  await page.getByRole('tab', { name: 'Thicket' }).click();
  await page.getByRole('button', { name: 'Start again' }).click();
  await page.waitForSelector('#gameBox[data-state="on"]', { timeout: 30_000 }).catch(() => {});
  await focus();
  await page.keyboard.press('KeyX');
  await page.waitForSelector('#gameBox[data-state="failed"]', { timeout: 10_000 }).catch(() => {});
  check((await v.line()).startsWith('It stopped'), 'a view that stops is said to have', await v.line());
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
    await v.page.waitForSelector('#gameBox[data-state="missing"]', { timeout: 10_000 });
    const buttons = await v.page.locator('#gameBox button:visible').count();
    check((await v.line()) === want && buttons === 0 && (await v.canvas.count()) === 0, `${name}: said in one line`, await v.line());
    check(!v.requested.some((r) => /\/view\.js$|gfx-shim|components\/thicket/.test(r)), `${name}: and nothing of the game is fetched`);
    await v.shot(name.replace(' ', '-'));
    await v.close();
  }
}

// Side by side: each has a page of its own, and most of the time each waits.
const PARTS = {
  phone: () => played('phone', { ...PHONE, colorScheme: 'dark' }, 'phone', [0x5b, 0x93, 0x7a]),
  desktop: () => played('desktop', { ...DESK, colorScheme: 'light' }, 'keys', [0x4c, 0x74, 0x60]),
  host,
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
