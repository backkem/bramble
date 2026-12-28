// "Take it home" (decision 0066, "As built": the page's section; decision 0067, section 11.14), in
// headless Chromium: the section is below the playground, never above the title; with a Windows
// user agent the
// PowerShell line shows, with a macOS and a Linux one the `curl` line, on a phone both; the
// switch in the card's bar shows the other; each Copy puts exactly the README's line on the
// clipboard; its links name places the README has; and the page asks for nothing but its own
// files, nothing more for the section. Screenshots of the section at 390 by 844 and at 1360 wide.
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
const RELAY = /<meta name="bramble-relay" content="([^"]+)">/.exec(fs.readFileSync(path.join(site, 'index.html'), 'utf8'))?.[1] ?? null;
/** GitHub's anchor for a heading: lower case, punctuation but hyphens gone, spaces as hyphens. */
const slug = (h) => h.trim().toLowerCase().replace(/[^\p{L}\p{N}\s-]/gu, '').replace(/\s/g, '-');
const anchors = new Set(lines.filter((l) => /^#{1,6} /.test(l)).map((l) => slug(l.replace(/^#+ /, ''))));
const installers = {
  unix: fs.readFileSync(path.join(pub, 'install.sh'), 'utf8'),
  win: fs.readFileSync(path.join(pub, 'install.ps1'), 'utf8'),
};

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
    };
  });
/** Clicks the Copy of `os`'s line; answers the clipboard and what the button said. */
async function copy(page, os) {
  await page.evaluate(() => navigator.clipboard.writeText(''));
  await page.click(`#home .oscmd[data-os="${os}"] .copy`);
  await page.waitForFunction((o) => document.querySelector(`#home .oscmd[data-os="${o}"] .copy`).textContent !== 'Copy', os, { timeout: 5_000 }).catch(() => {});
  return page.evaluate((o) => navigator.clipboard.readText().then((clip) => ({ clip, said: document.querySelector(`#home .oscmd[data-os="${o}"] .copy`).textContent })), os);
}
const NAMES = { unix: 'the curl line', win: 'the PowerShell line' };
/** On a page built with a relay: waits until the key's lines name this tab's key file (it is made once the page has loaded). */
async function markFilled(page) {
  if (!RELAY) return;
  await page.waitForFunction(() => {
    const m = window.bramble?.mark?.();
    return !!m && [...document.querySelectorAll('#home .step[data-line="enter"] .ln')].every((e) => e.textContent.includes(`bramble-owner-${m}.key`));
  }, null, { timeout: 30_000 });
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
    await (await page.$('#home')).screenshot({ path: path.join(SHOTS, 'home-wide-1360.png') });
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
        down: document.querySelector('.down a')?.textContent,
        text: home.innerText,
        title: home.querySelector('h2')?.textContent,
        links: [...home.querySelectorAll('a')].map((a) => ({ text: a.textContent, href: a.href })),
        out: Object.fromEntries([...home.querySelectorAll('.oscmd')].map((b) => [b.dataset.os, b.querySelector('.termout').textContent])),
      };
    });
    check(where.homeTop >= where.stageBottom && where.homeTop > where.titleBottom && !where.inHeader && where.firstOfUnder, 'the section is below the playground, the first thing under it, not above the title and not in the header', `(section at ${Math.round(where.homeTop)} px, the playground ends at ${Math.round(where.stageBottom)}, the title at ${Math.round(where.titleBottom)})`);
    check(where.nav[0] === 'take it home=#home' && /take it home/.test(where.down ?? ''), 'at 1360 wide the header’s link row and the link below the stage name it', `(${where.nav.join(', ')}; “${where.down}”)`);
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
      { text: 'What this does, and the cautious way', href: `${gh}#brambled-on-your-machine` },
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
    await page.hover('#home a');
    await page.waitForTimeout(1_500);
    ctx.off('request', count);
    check(during === 0, 'using the section asks for nothing: the switch both ways, each Copy, a link hovered', `(${during} requests while it was used; ${before} distinct before)`);
  }
  await ctx.close();
}

// ======== 2. a phone, 390 by 844: both lines, a word that it runs on a computer ========
{
  const { ctx, page } = await open('phone', { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  const at = await shown(page);
  check(at.os === 'both' && at.lines.join() === 'unix,win' && at.pressed.length === 0 && at.where, 'on a phone both lines show, with the word that it runs on a computer', JSON.stringify(at));
  const c = await copy(page, 'win');
  check(c.clip === README.win && c.said === 'Copied', 'on a phone, each line still has its Copy', `(“${c.clip}”)`);
  const fit = await page.evaluate(() => {
    const row = document.querySelector('.brandrow').getBoundingClientRect();
    const home = document.getElementById('home').getBoundingClientRect();
    const bar = document.querySelector('#home .termbar').getBoundingClientRect();
    return { row: row.height, scroll: document.documentElement.scrollWidth, home: home.right, bar: bar.height, nav: [...document.querySelectorAll('header nav a')].filter((a) => a.getClientRects().length > 0).map((a) => a.textContent) };
  });
  check(fit.row < 48 && fit.scroll <= 390 && fit.home <= 390 && fit.bar < 40, 'at 390 wide the header’s row stays one line, the card’s bar one line, and nothing scrolls sideways', JSON.stringify(fit));
  // The whole page, cut to the section: a picture of the element alone, taller than the window, would
  // have the sticky bead bar drawn across it.
  await page.evaluate(() => window.scrollTo(0, 0));
  const clip = await page.evaluate(() => {
    const r = document.getElementById('home').getBoundingClientRect();
    return { x: r.x + window.scrollX, y: r.y + window.scrollY, width: r.width, height: r.height };
  });
  await markFilled(page);
  await page.screenshot({ path: path.join(SHOTS, 'home-phone-390.png'), fullPage: true, clip });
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
console.log(`  screenshots in ${SHOTS}: home-wide-1360.png, home-phone-390.png`);
await browser.close();
server.close();
console.log(failed ? `${failed} checks failed` : 'all checks passed');
process.exit(failed ? 1 : 0);
