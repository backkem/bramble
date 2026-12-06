// The signaller's browser package, `@siggy/client` (decision 0060), as a tarball in vendor/:
//
//   node scripts/signaller.mjs           before `pnpm install`; needs git, Node 24 and pnpm 10
//   node scripts/signaller.mjs --relay   also its standalone relay, for `pnpm run test:signaller`
//                                        (needs cargo): vendor/siggy-target/release/siggy-relay
//
// The package is on no registry. Its README's way to depend on it is a tarball packed from a
// checkout at a fixed revision, and that is what this does: the revision, the repository and the
// tarball's SHA-256 are in signaller.json, and nowhere else. It fetches that one commit into
// vendor/siggy/ (ignored), installs the SDK's own dependencies from its lockfile, builds it and
// packs it into vendor/, then checks the tarball's SHA-256 (the pack is the same bytes every time:
// fixed file times, the SDK's pinned compiler). A tarball already there with that SHA-256 is kept.
// pnpm-lock.yaml holds the tarball's integrity as well, so `pnpm install --frozen-lockfile` takes
// exactly these bytes or fails. The relay the checks run against is built from the same checkout,
// with its own lockfile (`cargo build --locked`).
//
// Only Node's own modules here: it runs before anything is installed.

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const web = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const pin = JSON.parse(readFileSync(join(web, 'signaller.json'), 'utf8'));
const vendor = join(web, 'vendor');
const tarball = join(vendor, pin.tarball);
const src = join(vendor, 'siggy');
const wantRelay = process.argv.includes('--relay');
const sha256 = (path) => createHash('sha256').update(readFileSync(path)).digest('hex');
if (!/^[0-9a-f]{40}$/.test(pin.revision)) {
  console.error('signaller: signaller.json names no full commit');
  process.exit(2);
}
// Each command without pnpm's own variables: run from `pnpm run`, they would point the SDK's
// install at this package's settings.
const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^(npm|pnpm)_/i.test(k)));
const run = (cmd, args, cwd, extra = {}) => execFileSync(cmd, args, { cwd, env: { ...env, ...extra }, stdio: ['ignore', 'inherit', 'inherit'] });
const head = () => {
  try {
    return execFileSync('git', ['rev-parse', 'HEAD'], { cwd: src, env, encoding: 'utf8' }).trim();
  } catch {
    return '';
  }
};

/** The pinned commit in vendor/siggy/, fetched alone, unless it is there already. */
function checkout() {
  if (existsSync(join(src, '.git')) && head() === pin.revision) return;
  rmSync(src, { recursive: true, force: true });
  mkdirSync(src, { recursive: true });
  console.log(`signaller: ${pin.repository} at ${pin.revision}`);
  run('git', ['init', '-q'], src);
  run('git', ['fetch', '-q', '--depth', '1', pin.repository, pin.revision], src);
  run('git', ['-c', 'advice.detachedHead=false', 'checkout', '-q', 'FETCH_HEAD'], src);
  if (head() !== pin.revision) {
    console.error(`signaller: the checkout is at ${head()}, not ${pin.revision}`);
    process.exit(1);
  }
}

if (existsSync(tarball) && sha256(tarball) === pin.sha256) {
  console.log(`signaller: vendor/${pin.tarball} is ${pin.revision.slice(0, 12)}'s (sha256 ${pin.sha256.slice(0, 16)}…)`);
} else {
  checkout();
  const ts = join(src, 'ts');
  const pkg = JSON.parse(readFileSync(join(src, pin.package, 'package.json'), 'utf8'));
  // The pack's bytes are pinned for the pnpm the signaller's workspace names (`packageManager`,
  // which corepack follows); another pnpm may pack other bytes, so it stops here instead.
  const wanted = /^pnpm@(\S+)$/.exec(JSON.parse(readFileSync(join(ts, 'package.json'), 'utf8')).packageManager ?? '')?.[1];
  const have = execFileSync('pnpm', ['--version'], { cwd: ts, env, encoding: 'utf8' }).trim();
  if (wanted && have !== wanted) {
    console.error(`signaller: the signaller's workspace pins pnpm ${wanted} (its packageManager); this is pnpm ${have}. Run with that pnpm (corepack enable picks it), or the tarball's bytes may not be the ones signaller.json names.`);
    process.exit(1);
  }
  run('pnpm', ['install', '--frozen-lockfile', '--filter', `${pkg.name}...`], ts);
  run('pnpm', ['--filter', pkg.name, 'build'], ts);
  rmSync(tarball, { force: true });
  run('pnpm', ['pack', '--pack-destination', vendor], join(src, pin.package));
  if (!existsSync(tarball)) {
    console.error(`signaller: the pack wrote no vendor/${pin.tarball}: the package's name or version is not the one signaller.json names`);
    process.exit(1);
  }
  const got = sha256(tarball);
  if (got !== pin.sha256) {
    rmSync(tarball, { force: true });
    console.error(
      `signaller: the tarball packed from ${pin.revision} has sha256 ${got}, not the ${pin.sha256} signaller.json names; removed, and nothing installs without it. ` +
        `The same revision packs other bytes when its build or pack tools differ (pnpm ${have}, Node ${process.version}): if the sources are the revision's, check the difference and set the new SHA-256 in signaller.json with the pnpm-lock.yaml it gives.`,
    );
    process.exit(1);
  }
  console.log(`signaller: vendor/${pin.tarball}, sha256 ${got}`);
}

if (wantRelay) {
  checkout();
  const target = join(vendor, 'siggy-target');
  run('cargo', ['build', '--release', '--locked', '-p', 'siggy-host-standalone', '--target-dir', target], src);
  console.log(`signaller: the relay for the checks, ${join(target, 'release', 'siggy-relay')}`);
}
