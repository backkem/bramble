// Where the built page is: `dist/`, or, with `BRAMBLE_SITE=<name>`, `dist-<name>/`, so that builds
// of different settings stand side by side and their checks run at the same time. The build
// (scripts/build.mjs) writes it anew and the checks (test/) read it.

import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const name = process.env.BRAMBLE_SITE ?? '';
// The build removes the directory first: a name, never a path.
if (!/^[a-z0-9-]*$/.test(name)) throw new Error(`BRAMBLE_SITE takes a name of a-z, 0-9 and -: ${name}`);

export const site = join(resolve(dirname(fileURLToPath(import.meta.url)), '..'), name ? `dist-${name}` : 'dist');
