// The banner, whose button opens the playground in its place, and "Take it home" (decision 0066, "As built": the page's section; decision 0067, section 11.14), in
// headless Chromium: the section is below the playground, never above the title; with a Windows
// user agent the
// PowerShell line shows, with a macOS and a Linux one the `curl` line, on an iPhone and a tablet both; the
// switch in the card's bar shows the other; on a page built with the phone's app (BRAMBLE_APK) an Android
// phone is shown that file alone, and one built without has no word of Android; each Copy puts exactly the README's line on the
// clipboard; its links name places the README has; and the page asks for nothing but its own
// files, nothing more for the section. Screenshots of the section at 390 by 844 and at 1360 wide, light
// and dark.
//
// The lines are read out of the public README, so the page and the README cannot drift: its copy
// in inputs/public/README.md, which `cargo run -p xtask -- web` stages from public/README.md (the
// public tree's own README.md at its root), with the two installers beside it. dist/ must be
// built (`pnpm run build`).
//
//   node test/home.mjs   CHROMIUM=<path>  SHOTS (default: shots/)

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

import { apkSettings, withApk } from '../scripts/apk.mjs';
import { serve } from '../scripts/serve.mjs';
import { site } from '../scripts/site.mjs';

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const pub = path.join(web, 'inputs', 'public');
for (const [f, how] of [
  [path.join(pub, 'README.md'), 'stage it with `cargo run -p xtask -- web`'],
  [path.join(pub, 'install.sh'), 'stage it with `cargo run -p xtask -- web`'],
  [path.join(pub, 'install.ps1'), 'stage it with `cargo run -p xtask -- web`'],
  [path.join(site, 'index.html'), 'build the page with `pnpm run build`'],
]) {
  if (!fs.existsSync(f)) {
    console.error(`${path.relative(web, f)} is missing: ${how}`);
    process.exit(2);
  }
}
const SHOTS = process.env.SHOTS ?? path.join(web, 'shots');
fs.mkdirSync(SHOTS, { recursive: true });

let failed = 0;
const check = (ok, what, detail = '') => {
  console.log(`[${ok ? 'pass' : 'FAIL'}] ${what}${detail ? ` ${detail}` : ''}`);
  if (!ok) failed += 1;
};

// ---- what the README says ----
const readme = fs.readFileSync(path.join(pub, 'README.md'), 'utf8').replace(/\r\n/g, '\n');
const lines = readme.split('\n');
/** The one line of the README that matches: the install line is given once, as a line of its own. */
const only = (re) => {
  const found = lines.filter((l) => re.test(l));
  return found.length === 1 ? found[0] : null;
};
const README = {
  unix: only(/^curl -fsSL https:\/\/\S+\/install\.sh \| sh$/),
  win: only(/^irm https:\/\/\S+\/install\.ps1 \| iex$/),
};
check(README.unix !== null && README.win !== null, 'the README gives each install line once, as a line of its own', `(${README.unix} | ${README.win})`);
// A box and a tab, one mesh (decision 0067, section 11.13): the line that starts a box meeting at
// the published page's relay (the same on every system), and the line that enters it with the
// tab's key file (on macOS and Linux after a `chmod 600`, which brambled asks of a key file).
const meetLines = [...new Set(lines.filter((l) => /^brambled --dir box --box 1 --meet https:\/\/\S+ --way-out 'any,loopback'$/.test(l)))];
const MEET = {
  meet: meetLines.length === 1 ? meetLines[0] : null,
  unix: only(/^chmod 600 bramble-owner-<mark>\.key && brambled ctl box enter bramble-owner-<mark>\.key$/),
  win: only(/^brambled ctl box enter bramble-owner-<mark>\.key$/),
};
check(MEET.meet !== null && MEET.unix !== null && MEET.win !== null, 'the README gives the box’s line, and the key’s line for each system once, as lines of their own', JSON.stringify(MEET));
/** The relay this page was built for (its `bramble-relay` meta), or null. */
const built = fs.readFileSync(path.join(site, 'index.html'), 'utf8');
const RELAY = /<meta name="bramble-relay" content="([^"]+)">/.exec(built)?.[1] ?? null;
/** The phone's app this page was built with: its address, or null. */
const APK = /href="([^"]+\.apk)"/.exec(built)?.[1] ?? null;
/** GitHub's anchor for a heading: lower case, punctuation but hyphens gone, spaces as hyphens. */
const slug = (h) => h.trim().toLowerCase().replace(/[^\p{L}\p{N}\s-]/gu, '').replace(/\s/g, '-');
const anchors = new Set(lines.filter((l) => /^#{1,6} /.test(l)).map((l) => slug(l.replace(/^#+ /, ''))));
const installers = {
  unix: fs.readFileSync(path.join(pub, 'install.sh'), 'utf8'),
  win: fs.readFileSync(path.join(pub, 'install.ps1'), 'utf8'),
};

// ---- the phone's app, as the build takes it ----
{
  const page = fs.readFileSync(path.join(web, 'page', 'index.html'), 'utf8');
  const url = 'https://github.com/backkem/bramble/releases/download/v0.1.0-preview.6/bramble-v0.1.0-preview.6-android.apk';
  const apk = apkSettings({ BRAMBLE_APK: url, BRAMBLE_APK_BYTES: '31400000' });
  check(apk?.url === url && apk.version === 'v0.1.0-preview.6' && apk.size === '31 MB' && apkSettings({}) === null, 'the build takes the app’s file by its release’s address, its version from there', JSON.stringify(apk));
  const taken = [
    { BRAMBLE_APK: url },
    { BRAMBLE_APK: url, BRAMBLE_APK_BYTES: '0' },
    { BRAMBLE_APK: url.replace('bramble-v0.1.0-preview.6', 'bramble-v0.1.0-preview.5'), BRAMBLE_APK_BYTES: '1' },
    { BRAMBLE_APK: url.replace('github.com', 'example.com'), BRAMBLE_APK_BYTES: '1' },
    { BRAMBLE_APK: `${url}"><script>`, BRAMBLE_APK_BYTES: '1' },
  ].filter((env) => {
    try {
      return apkSettings(env);
    } catch {
      return false;
    }
  });
  check(taken.length === 0, 'and refuses one without a size, of two versions, from elsewhere, or with more behind it', JSON.stringify(taken));
  check(!/android|\{\{apk/i.test(withApk(page, null)) && !/\{\{apk/.test(withApk(page, apk)), 'without a file the page has no word of Android');
  check(APK ? !/\{\{/.test(built) : !/android|\{\{/i.test(built), `this page is built ${APK ? 'with' : 'without'} one`, APK ?? '');
}

// ---- the browser ----
const server = await serve(site, { port: 0 });
const origin = `http://127.0.0.1:${server.address().port}`;
const base = `${origin}/bramble/`;
const executablePath = process.env.CHROMIUM ?? (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : undefined);
const browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });

const CHROME = 'AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0';
const AGENTS = {
  windows: `Mozilla/5.0 (Windows NT 10.0; Win64; x64) ${CHROME} Safari/537.36`,
  macos: `Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ${CHROME} Safari/537.36`,
  linux: `Mozilla/5.0 (X11; Linux x86_64) ${CHROME} Safari/537.36`,
  phone: `Mozilla/5.0 (Linux; Android 10; K) ${CHROME} Mobile Safari/537.36`,
  tablet: `Mozilla/5.0 (Linux; Android 10; K) ${CHROME} Safari/537.36`,
  iphone: 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Mobile/15E148 Safari/604.1',
};
const errors = [];
/** Every request any page made, by URL: each must be one of the page's own files. */
const asked = new Set();

async function open(agent, view) {
  const ctx = await browser.newContext({ userAgent: AGENTS[agent], ...view });
  await ctx.grantPermissions(['clipboard-read', 'clipboard-write'], { origin });
  const page = await ctx.newPage();
  page.on('pageerror', (e) => errors.push(`${agent}: ${e.message}`));
  ctx.on('request', (r) => asked.add(r.url()));
  await page.goto(base);
  // The mark is drawn in the same turn, just before the section is wired (src/main.ts).
  await page.waitForFunction(() => (document.getElementById('mark')?.childElementCount ?? 0) > 0, null, { timeout: 30_000 });
  return { ctx, page };
}
/** What the section shows: the system chosen, which lines are on screen, the pressed tab. */
const shown = (page) =>
  page.evaluate(() => {
    const home = document.getElementById('home');
    const on = (e) => !!e && getComputedStyle(e).display !== 'none' && e.getClientRects().length > 0;
    return {
      os: home.dataset.os,
      lines: [...home.querySelectorAll('.oscmd')].filter(on).map((b) => b.dataset.os),
      pressed: [...home.querySelectorAll('.ostabs button[aria-pressed="true"]')].map((b) => b.dataset.os),
      where: on(document.getElementById('installWhere')),
      app: [...home.querySelectorAll('.apk a')].filter(on).map((a) => a.href).join(),
    };
  });
/** Clicks the Copy of `os`'s line; answers the clipboard and what the button said. */
async function copy(page, os) {
  await page.evaluate(() => navigator.clipboard.writeText(''));
  await page.click(`#home .oscmd[data-os="${os}"] .copy`);
  await page.waitForFunction((o) => document.querySelector(`#home .oscmd[data-os="${o}"] .copy`).textContent !== 'Copy', os, { timeout: 5_000 }).catch(() => {});
  return page.evaluate((o) => navigator.clipboard.readText().then((clip) => ({ clip, said: document.querySelector(`#home .oscmd[data-os="${o}"] .copy`).textContent })), os);
}
/** Pictures of the section, light and dark: cut from the whole page, since the sticky bead bar would be drawn across the element alone. */
async function picture(page, name) {
  for (const colorScheme of ['light', 'dark']) {
    await page.emulateMedia({ colorScheme });
    await page.evaluate(() => window.scrollTo(0, 0));
    const clip = await page.evaluate(() => {
      const r = document.getElementById('home').getBoundingClientRect();
      return { x: r.x + window.scrollX, y: r.y + window.scrollY, width: r.width, height: r.height };
    });
    await page.screenshot({ path: path.join(SHOTS, `home-${name}${colorScheme === 'dark' ? '-dark' : ''}.png`), fullPage: true, clip });
  }
  await page.emulateMedia({ colorScheme: 'light' });
}
/** Whether the header's row, the card's bar and the width of the page hold at a phone's width; the bar at a narrow phone's too. */
const fits = async (page) => {
  await page.setViewportSize({ width: 360, height: 800 });
  const narrow = await page.evaluate(() => {
    const tabs = Math.max(...[...document.querySelectorAll('#home .ostabs button')].map((b) => b.getBoundingClientRect().right));
    return { tabs, card: document.getElementById('install').getBoundingClientRect().right };
  });
  await page.setViewportSize({ width: 390, height: 844 });
  const fit = await page.evaluate(() => {
    const row = document.querySelector('.brandrow').getBoundingClientRect();
    const home = document.getElementById('home').getBoundingClientRect();
    const card = document.getElementById('install').getBoundingClientRect();
    const bar = document.querySelector('#home .termbar').getBoundingClientRect();
    const tabs = Math.max(...[...document.querySelectorAll('#home .ostabs button')].map((b) => b.getBoundingClientRect().right));
    return { row: row.height, scroll: document.documentElement.scrollWidth, home: home.right, bar: bar.height, tabs, card: card.right };
  });
  fit.narrow = narrow;
  return { ok: fit.row < 48 && fit.scroll <= 390 && fit.home <= 390 && fit.bar < 40 && fit.tabs <= fit.card && narrow.tabs <= narrow.card, fit: JSON.stringify(fit) };
};
const NAMES = { unix: 'the curl line', win: 'the PowerShell line' };
/** On a page built with a relay: waits until the key's lines name this tab's key file (it is made once the page has loaded). */
async function markFilled(page) {
  if (!RELAY) return;
  await page.waitForFunction(() => {
    const m = window.bramble?.mark?.();
    return !!m && [...document.querySelectorAll('#home .step[data-line="enter"] .ln')].every((e) => e.textContent.includes(`bramble-owner-${m}.key`));
  }, null, { timeout: 30_000 });
}

// ======== 0. the banner: two buttons, the playground in its place, and Back ========
for (const [agent, view] of [['linux', { viewport: { width: 1360, height: 900 } }], ['phone', { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true }]]) {
  const { ctx, page } = await open(agent, view);
  const now = () =>
    page.evaluate(() => {
      const on = (s) => [...document.querySelectorAll(s)].filter((e) => e.getClientRects().length > 0);
      return { pressable: on('#hero a, #hero button').map((e) => e.textContent), playground: on('#mesh, #steps').length, title: document.querySelector('h1').innerText.replace(/\s+/g, ' '), fits: document.documentElement.scrollWidth <= innerWidth, order: [...document.querySelectorAll('#hero, #mesh, #fireflies, #home, .doors, #trail')].map((e) => e.id || 'doors').join() };
    });
  const at = await now();
  check(at.pressable.join() === 'Try it yourself,Watch the film' && at.playground === 0 && at.fits, `${agent}: the banner has two buttons and no playground yet`, JSON.stringify(at));
  check(at.order === 'hero,mesh,fireflies,home,doors,trail', `${agent}: the packets come last`, at.order);
  await page.click('#hero .watch');
  const film = await page.evaluate(() => ({ open: document.getElementById('filmDialog').open, src: document.querySelector('#filmDialog video').getAttribute('src') }));
  check(film.open && film.src === 'film/pull-the-plug.mp4', `${agent}: “Watch the film” opens its film`, JSON.stringify(film));
  await page.keyboard.press('Escape');
  await page.click('#play');
  await page.waitForSelector('#mesh', { state: 'visible', timeout: 10_000 });
  const opened = await now();
  check(opened.playground === 2 && opened.pressable.length === 0 && opened.title === at.title && opened.fits, `${agent}: “Try it yourself” opens the playground in the banner’s place, under the same title`, JSON.stringify(opened));
  await page.waitForFunction(() => document.body.dataset.state === 'running', null, { timeout: 300_000 });
  await page.reload();
  await page.waitForSelector('#mesh', { state: 'visible', timeout: 30_000 });
  await page.goBack();
  await page.waitForSelector('#mesh', { state: 'hidden', timeout: 10_000 });
  check((await now()).pressable.length === 2, `${agent}: loaded again it stays open, and Back leads to the banner`);
  await ctx.close();
}

// ======== 1. Windows, macOS, Linux at 1360 wide: their line, the other a tap away ========
for (const [agent, mine, other] of [
  ['windows', 'win', 'unix'],
  ['macos', 'unix', 'win'],
  ['linux', 'unix', 'win'],
]) {
  const { ctx, page } = await open(agent, { viewport: { width: 1360, height: 900 } });
  const at = await shown(page);
  check(at.os === mine && at.lines.join() === mine && at.pressed.join() === mine && !at.where, `with a ${agent} user agent, ${NAMES[mine]} alone shows, its tab pressed`, JSON.stringify(at));
  const c1 = await copy(page, mine);
  check(c1.clip === README[mine] && c1.said === 'Copied', `${agent}: Copy puts exactly the README’s line on the clipboard and says it copied`, `(“${c1.clip}”, the button “${c1.said}”)`);
  await page.click(`#home .ostabs button[data-os="${other}"]`);
  const sw = await shown(page);
  check(sw.lines.join() === other && sw.pressed.join() === other, `${agent}: the switch shows ${NAMES[other]} instead`, JSON.stringify(sw));
  const c2 = await copy(page, other);
  check(c2.clip === README[other] && c2.said === 'Copied', `${agent}: and its Copy puts exactly the README’s line`, `(“${c2.clip}”)`);
  if (agent === 'macos') {
    await page.click('#home .ostabs button[data-os="unix"]');
    await markFilled(page);
    await picture(page, 'wide-1360');
    if (APK) {
      await page.click('#home .ostabs button[data-os="android"]');
      const on = await shown(page);
      check(on.lines.length === 0 && on.app === APK && on.pressed.join() === 'android', 'at a computer the switch shows the phone’s app', JSON.stringify(on));
      await picture(page, 'android-1360');
    }
  }
  if (agent === 'linux') {
    // Where it sits, what it says, where it leads, and that it asks for nothing.
    const where = await page.evaluate(() => {
      const r = (e) => e.getBoundingClientRect();
      const home = document.getElementById('home');
      const y = window.scrollY;
      const firstOfUnder = document.querySelector('#under > .wrap')?.firstElementChild === home;
      return {
        homeTop: r(home).top + y,
        stageBottom: r(document.querySelector('main.stage')).bottom + y,
        titleBottom: r(document.querySelector('h1')).bottom + y,
        inHeader: !!home.closest('header'),
        firstOfUnder,
        nav: [...document.querySelectorAll('header nav a')].filter((a) => a.getClientRects().length > 0).map((a) => `${a.textContent}=${a.getAttribute('href')}`),
        text: home.innerText,
        title: home.querySelector('h2')?.textContent,
        links: [...home.querySelectorAll('a')].filter((a) => a.getClientRects().length > 0).map((a) => ({ text: a.textContent, href: a.href })),
        out: Object.fromEntries([...home.querySelectorAll('.oscmd')].map((b) => [b.dataset.os, b.querySelector('.termout').textContent])),
      };
    });
    check(where.homeTop >= where.stageBottom && where.homeTop > where.titleBottom && !where.inHeader && where.firstOfUnder, 'the section is below the playground, the first thing under it, not above the title and not in the header', `(section at ${Math.round(where.homeTop)} px, the playground ends at ${Math.round(where.stageBottom)}, the title at ${Math.round(where.titleBottom)})`);
    check(where.nav[0] === 'Take it home=#home', 'at 1360 wide the header’s link row names it first', `(${where.nav.join(', ')})`);
    check(where.title === 'Take it home' && !/preview|loopback address only|not encrypted|cannot reach each other/.test(where.text), 'straight to the point: no preview, loopback-only or encryption caveats, no “cannot reach each other yet”', JSON.stringify(where.text.split('\n').slice(0, 4)));
    // The box's line and the key's line: on a page built with a relay, the README's lines with
    // this page's relay and this tab's key mark, each copied whole; without a relay, neither shows.
    // This agent is Linux's; the switch above left Windows' lines showing.
    await page.click('#home .ostabs button[data-os="unix"]');
    const stepsNow = () =>
      page.evaluate(() => {
        const on = (e) => !!e && getComputedStyle(e).display !== 'none' && e.getClientRects().length > 0;
        const shownOf = (k) => [...document.querySelectorAll(`#home .step[data-line="${k}"]`)].filter(on).map((e) => e.querySelector('.ln').textContent);
        return { meet: shownOf('meet'), enter: shownOf('enter'), mark: window.bramble?.mark?.() ?? null };
      });
    // The tab's key is made once its page has loaded; the line names it within a second.
    const end = performance.now() + 30_000;
    let steps = await stepsNow();
    while (RELAY && performance.now() < end && !(steps.mark && steps.enter.join().includes(steps.mark))) {
      await new Promise((r) => setTimeout(r, 250));
      steps = await stepsNow();
    }
    if (RELAY) {
      // This agent is Linux's: its key line is the chmod one.
      const wantMeet = MEET.meet?.replace(/--meet https:\/\/\S+/, `--meet ${RELAY}`);
      const wantEnter = MEET.unix?.replaceAll('<mark>', steps.mark ?? '<mark>');
      check(steps.meet.join() === wantMeet && steps.enter.join() === wantEnter && !!steps.mark, 'built with a relay: the box’s line meets at this page’s relay, the key’s line names this tab’s key file, both the README’s', JSON.stringify(steps));
      for (const [k, sel, want] of [
        ['meet', '[data-line="meet"]', wantMeet],
        ['enter', '[data-line="enter"][data-os="unix"]', wantEnter],
      ]) {
        await page.evaluate(() => navigator.clipboard.writeText(''));
        await page.click(`#home .step${sel} .copy`);
        await page.waitForFunction((x) => document.querySelector(`#home .step${x} .copy`).textContent !== 'Copy', sel, { timeout: 5_000 }).catch(() => {});
        const clip = await page.evaluate(() => navigator.clipboard.readText());
        check(clip === want, `its Copy puts exactly the ${k === 'meet' ? 'box’s' : 'key’s'} line on the clipboard`, `(“${clip}”)`);
      }
      await page.click('#home .ostabs button[data-os="win"]');
      const win = await page.evaluate(() => [...document.querySelectorAll('#home .step[data-line="enter"]')].filter((e) => getComputedStyle(e).display !== 'none').map((e) => e.querySelector('.ln').textContent));
      check(win.join() === MEET.win?.replaceAll('<mark>', steps.mark ?? '<mark>'), 'switched to Windows, the key’s line has no chmod', JSON.stringify(win));
      const prompts = await page.evaluate(() => [...document.querySelectorAll('#home .oscmd, #home .step')].filter((e) => getComputedStyle(e).display !== 'none').map((e) => getComputedStyle(e.querySelector('.ln'), '::before').content));
      check(prompts.length === 3 && prompts.every((p) => p === '"PS> "'), 'on Windows every shown step has PowerShell’s prompt', JSON.stringify(prompts));
      await page.evaluate(() => navigator.clipboard.writeText(''));
      await page.click('#home .step[data-line="meet"] .copy');
      await page.waitForFunction(() => document.querySelector('#home .step[data-line="meet"] .copy').textContent !== 'Copy', null, { timeout: 5_000 }).catch(() => {});
      const winMeet = await page.evaluate(() => navigator.clipboard.readText());
      check(winMeet === wantMeet && winMeet.includes("'any,loopback'"), 'on Windows the box’s line is copied with its way out quoted, as PowerShell needs', `(“${winMeet}”)`);
      await page.click('#home .ostabs button[data-os="unix"]');
    } else check(steps.meet.length === 0 && steps.enter.length === 0, 'built without a relay: the box’s line and the key’s line do not show', JSON.stringify(steps));
    // Legible: the line light on the card's dark ground, no other rule's box laid over it.
    const ink = await page.evaluate(() => {
      const line = document.querySelector('#home .oscmd[data-os="unix"] .iline');
      const lum = (c) => {
        const [r, g, b] = (c.match(/[\d.]+/g) ?? []).map(Number);
        return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
      };
      return { text: lum(getComputedStyle(line).color), ground: getComputedStyle(line).backgroundColor, card: lum(getComputedStyle(document.getElementById('install')).backgroundColor) };
    });
    check(ink.ground === 'rgba(0, 0, 0, 0)' && ink.card < 0.15 && ink.text > 0.7, 'the line is light on the card’s dark ground', JSON.stringify(ink));
    const gh = 'https://github.com/backkem/bramble';
    const want = [
      { text: 'What the installer does', href: `${gh}#brambled-on-your-machine` },
      { text: 'Releases', href: `${gh}/releases` },
      { text: 'The first five minutes', href: `${gh}#try-it:~:text=The%20first%20five%20minutes` },
    ];
    check(JSON.stringify(where.links) === JSON.stringify(want), 'three links, no more: the README’s section, the releases, the first five minutes', JSON.stringify(where.links.map((l) => l.text)));
    const fragmentText = decodeURIComponent(want[2].href.split(':~:text=')[1]);
    check(anchors.has('brambled-on-your-machine') && anchors.has('try-it') && readme.split(fragmentText).length === 2, 'each link’s place is in the README: the two headings, and the first five minutes’ words once', `(${[...anchors].filter((a) => /brambled|try/.test(a)).join(', ')})`);
    // What follows each line is the installer's own: each whole line of it (none cut by "…") is a line that installer prints.
    const said = (os) => where.out[os].split('\n').filter((l) => l.startsWith('bramble: ') && !l.includes('…')).map((l) => l.slice('bramble: '.length));
    // install.sh's `say "…"` adds the prefix; install.ps1's `Write-Host "bramble: …"` has it in the string.
    const printed = (os, l) => installers[os].includes(`"${l}"`) || installers[os].includes(`"bramble: ${l}"`);
    check(['unix', 'win'].every((os) => said(os).length > 0 && said(os).every((l) => printed(os, l))), 'what each card shows after its line is what that installer prints', JSON.stringify({ unix: said('unix'), win: said('win') }));
    // Settled, then the section used: the switch both ways and each Copy. Not a request more.
    await page.waitForFunction(() => document.body.dataset.state === 'running', null, { timeout: 300_000 });
    // The page's last own file may come a while after it says it runs, on a busy machine: 2 s with none.
    for (let n = -1; n !== asked.size; ) {
      n = asked.size;
      await page.waitForTimeout(2_000);
    }
    const before = asked.size;
    let during = 0;
    const count = () => (during += 1);
    ctx.on('request', count);
    await page.click('#home .ostabs button[data-os="win"]');
    await copy(page, 'win');
    await page.click('#home .ostabs button[data-os="unix"]');
    await copy(page, 'unix');
    await page.hover('#home a:visible');
    await page.waitForTimeout(1_500);
    ctx.off('request', count);
    check(during === 0, 'using the section asks for nothing: the switch both ways, each Copy, a link hovered', `(${during} requests while it was used; ${before} distinct before)`);
  }
  await ctx.close();
}

// ======== 2. a phone, 390 by 844 ========
const PHONE = { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true };
// An Android phone, on a page built with the app: its file alone, and the README's section on it.
if (APK) {
  const { ctx, page } = await open('phone', PHONE);
  const at = await shown(page);
  check(at.os === 'android' && at.lines.length === 0 && at.pressed.join() === 'android' && !at.where && at.app === APK, 'on an Android phone the app alone shows, its tab pressed', JSON.stringify(at));
  const said = await page.evaluate(() => ({
    text: document.getElementById('install').innerText,
    links: [...document.querySelectorAll('#home a')].filter((a) => a.getClientRects().length > 0).map((a) => a.href),
    steps: [...document.querySelectorAll('#home .step, #home .copy')].filter((e) => e.getClientRects().length > 0).length,
    high: document.querySelector('#home .apk a').getBoundingClientRect().height,
  }));
  const version = /\/download\/([^/]+)\//.exec(APK)[1];
  check(said.text.includes(`${version} · `) && / MB/.test(said.text) && said.steps === 0 && said.high >= 40, 'with its version and size, no line for a terminal, and a link a finger finds', JSON.stringify(said));
  check(said.links.length === 3 && said.links[0].endsWith('#on-your-phone') && anchors.has('on-your-phone'), 'and it leads to the README’s section on it, which is there', JSON.stringify(said.links));
  const fit = await fits(page);
  check(fit.ok, 'at 390 wide its header and bar stay one line each, and nothing scrolls sideways', fit.fit);
  await picture(page, 'android-390');
  await page.click('#home .ostabs button[data-os="unix"]');
  const line = await shown(page);
  check(line.lines.join() === 'unix' && line.app === '', 'a tab shows a computer’s line there too', JSON.stringify(line));
  await ctx.close();
}
// One the page has nothing for: both lines, and a word that it runs on a computer.
for (const agent of APK ? ['tablet'] : ['tablet', 'phone']) {
  const { ctx, page } = await open(agent, PHONE);
  const at = await shown(page);
  check(at.os === 'both' && at.lines.join() === 'unix,win' && at.app === '' && at.where, `on an Android ${agent}${APK ? '' : ', the page built without the app,'} both lines show`, JSON.stringify(at));
  await ctx.close();
}
{
  const { ctx, page } = await open('iphone', PHONE);
  const at = await shown(page);
  check(at.os === 'both' && at.lines.join() === 'unix,win' && at.pressed.length === 0 && at.where, 'on an iPhone both lines show, with the word that it runs on a computer', JSON.stringify(at));
  const c = await copy(page, 'win');
  check(c.clip === README.win && c.said === 'Copied', 'on a phone, each line still has its Copy', `(“${c.clip}”)`);
  const fit = await fits(page);
  check(fit.ok, 'at 390 wide the header’s row stays one line, the card’s bar one line, and nothing scrolls sideways', fit.fit);
  await markFilled(page);
  await picture(page, 'phone-390');
  await page.click('#home .ostabs button[data-os="unix"]');
  const one = await shown(page);
  check(one.lines.join() === 'unix' && !one.where, 'on a phone a tab narrows it to one line', JSON.stringify(one));
  await ctx.close();
}

// ======== 3. what every page asked for ========
const foreign = [...asked].filter((u) => {
  if (u.startsWith('data:') || u.startsWith('blob:')) return false;
  const url = new URL(u);
  if (url.origin !== origin || !url.pathname.startsWith('/bramble/')) return true;
  const rel = decodeURIComponent(url.pathname.slice('/bramble/'.length)) || 'index.html';
  return !fs.existsSync(path.join(site, rel));
});
check(asked.size > 0 && foreign.length === 0, 'every page asked for its own files alone: nothing of GitHub, no API, nothing the build did not make', `(${asked.size} distinct requests; ${foreign.slice(0, 5).join(' ')})`);
check(errors.length === 0, 'no page errors', errors.slice(0, 5).join(' | '));
console.log(`  screenshots in ${SHOTS}: home-*.png`);
await browser.close();
server.close();
console.log(failed ? `${failed} checks failed` : 'all checks passed');
process.exit(failed ? 1 : 0);
