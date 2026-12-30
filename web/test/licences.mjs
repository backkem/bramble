// The licences of what others wrote and the page serves (decision 0066, "The licences of others"): what
// scripts/licences.mjs makes of made-up packages, and refuses; the built page's own file; and the footer's word that leads to
// it, in headless Chromium: not asked for before it is pressed, and then all of it, as text. A picture of the footer at 390 wide, light and
// dark.
//
// Usage: node test/licences.mjs   (CHROMIUM=<path>, SHOTS=<dir>, as test/home.mjs)

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { chromium } from 'playwright-core';

import { fits, licences } from '../scripts/licences.mjs';
import { serve } from '../scripts/serve.mjs';
import { site } from '../scripts/site.mjs';

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const SHOTS = process.env.SHOTS ?? path.join(web, 'shots');
fs.mkdirSync(SHOTS, { recursive: true });
let failed = 0;
const check = (ok, what, more = '') => {
  if (!ok) failed += 1;
  console.log(`[${ok ? 'pass' : 'FAIL'}] ${what} ${more}`);
};

// ---- made-up packages ----
{
  const allowed = ['MIT', 'ISC'];
  const right = ['MIT', '(MIT OR GPL-2.0-only)', 'GPL-2.0-only OR ISC', '(MIT AND ISC)', 'GPL-2.0-only OR (MIT AND ISC)'].filter((l) => !fits(l, allowed));
  const wrong = [undefined, '', 'GPL-2.0-only', 'MIT AND GPL-2.0-only', 'SEE LICENSE IN x', 'MIT AND (ISC OR GPL-2.0-only)'].filter((l) => fits(l, allowed));
  check(right.length === 0 && wrong.length === 0, 'a licence is taken by what is on the list', JSON.stringify({ right, wrong }));

  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'bramble-licences-'));
  const write = (file, text) => {
    fs.mkdirSync(path.dirname(path.join(dir, file)), { recursive: true });
    fs.writeFileSync(path.join(dir, file), text);
  };
  const made = (at, name, license, more = {}) => {
    write(`${at}/package.json`, JSON.stringify({ name, version: '1.0.0', license }));
    for (const [file, text] of Object.entries(more)) write(`${at}/${file}`, text);
    return path.join(dir, at);
  };
  write('hand/bare.txt', 'Bare’s text');
  write('hand/of-core-1.0.0.txt', 'What it was made of');
  const good = [
    made('a', 'a', 'MIT', { LICENSE: 'One\ntext\n' }),
    made('b', '@of/b', 'ISC', { 'LICENSE.md': 'One text', NOTICE: 'B says' }),
    made('bare', 'bare', 'MIT'),
    made('core', '@of/core', 'MIT', { LICENSE: 'Core’s', 'vendor/x.wasm': '' }),
  ];
  const text = licences('The first.\n', allowed, [...good, good[0]], path.join(dir, 'hand'));
  const has = ['a 1.0.0 (MIT)\n@of/b 1.0.0 (ISC)\n', 'B says', 'Bare’s text', 'Core’s', 'What it was made of'];
  check(text.startsWith('The first.\n') && has.every((t) => text.includes(t)) && text.match(/One\s+text/g).length === 1, 'each package’s text is there once, under all its names', JSON.stringify(has.filter((t) => !text.includes(t))));
  let why = '';
  try {
    licences('', allowed, [...good, made('gpl', 'gpl', 'GPL-2.0-only', { LICENSE: 'x' }), made('none', 'none', 'MIT'), made('new', 'new', 'MIT', { LICENSE: 'x', 'deep/er/y.wasm': '' })], path.join(dir, 'hand'));
  } catch (err) {
    why = err.message;
  }
  check(why.split('\n').length === 4 && /gpl 1.0.0 .*no list of ours/.test(why) && /none 1.0.0 .*carries no text/.test(why) && /new 1.0.0 .*new-1\.0\.0\.txt/.test(why), 'one under another licence, one without a text and one whose WebAssembly nobody knows stop the build, in words', JSON.stringify(why));
  fs.rmSync(dir, { recursive: true });
}

// ---- the page's own ----
const text = fs.readFileSync(path.join(site, 'licences.txt'), 'utf8');
const holds = ['This product includes software developed by the OpenSSL Project', 'toybox 0.8.15 (0BSD)', 'curl 8.11.0 (curl)', 'wit-bindgen', '@noble/hashes ', '@siggy/client ', 'codelib-web ', '@bytecodealliance/jco-transpile ', '@wasi-gfx/wasi-gfx-shim ', "Rust's library"];
check(text.startsWith(holds[0]) && holds.every((t) => text.includes(t)), 'the page’s file has all it is made of, and OpenSSL’s words first', JSON.stringify(holds.filter((t) => !text.includes(t))));

const server = await serve(site, { port: 0 });
const base = `http://127.0.0.1:${server.address().port}/bramble/`;
const executablePath = process.env.CHROMIUM ?? (fs.existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : undefined);
const browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
const page = await browser.newPage({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2 });
let asked = 0;
page.on('request', (r) => {
  if (r.url().endsWith('/licences.txt')) asked += 1;
});
await page.goto(base);
await page.waitForFunction(() => (document.getElementById('mark')?.childElementCount ?? 0) > 0, null, { timeout: 30_000 });
const link = page.locator('footer.foot a[href="licences.txt"]');
const title = await link.getAttribute('title');
check((await link.count()) === 1 && (await link.textContent()) === 'licences' && title.includes(`${Math.ceil(Buffer.byteLength(text) / 1e3)} kB`), 'one word in the footer leads to it, and says its size', `(“${title}”)`);
for (const colorScheme of ['light', 'dark']) {
  await page.emulateMedia({ colorScheme });
  await page.locator('footer.foot').screenshot({ path: path.join(SHOTS, `foot-390${colorScheme === 'dark' ? '-dark' : ''}.png`) });
}
const before = asked;
const [opened] = await Promise.all([page.waitForEvent('popup'), link.click()]);
await opened.waitForURL(`${base}licences.txt`);
const seen = await opened.evaluate(() => document.body.textContent);
check(before === 0 && seen.trim() === text.trim() && page.url() === base, 'nothing asks for it before it is pressed; then all of it is there to read, in a tab of its own, and the boxes stay', `(${before} before; ${seen.length} characters of ${text.length})`);

await browser.close();
server.close();
console.log(failed === 0 ? 'all checks passed' : `${failed} checks failed`);
process.exit(failed === 0 ? 0 : 1);
