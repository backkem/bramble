// The terminal of a view asks its program whether that can hear (decision 0116, `src/view-tty.ts`), with no browser: a box that
// is busy answers 502 in its place, or nothing answers at all, and either is asked again; what the program says itself counts.
//
//   node test/hears.mjs        (Node 24 reads the TypeScript as it is)

import assert from 'node:assert';

import { program } from '../src/view-tty.ts';

for (const says of [200, 404]) {
  const answers = [502, undefined, says];
  globalThis.fetch = async (where) => {
    if (where === '/hears') {
      const status = answers.shift();
      if (status === undefined) throw new TypeError('nobody there');
      return new Response('', { status });
    }
    return new Response(where === '/screen' ? 'a screen' : '');
  };
  const { program: terminal, hearing } = program(() => '/', () => {}, () => {});
  await terminal.join({ columns: 80, rows: 24 }, { read: async () => ({ done: true }) });
  assert.equal(await hearing.offered(), says === 200);
  assert.equal(answers.length, 0);
}
console.log('hears: ok');
