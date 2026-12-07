// What a check starts beside its pages (the loopback relay) is stopped on every way the check
// ends: its own end, a thrown error, or a signal (a timeout's or a person's). The browser is
// Playwright's, which stops it on the same ways.

const children = new Set();
const stopAll = () => {
  for (const c of children) {
    try {
      c.kill('SIGTERM');
    } catch {
      // Gone already.
    }
  }
};
process.on('exit', stopAll);
for (const [signal, n] of [
  ['SIGINT', 2],
  ['SIGTERM', 15],
  ['SIGHUP', 1],
]) {
  process.on(signal, () => {
    stopAll();
    process.exit(128 + n);
  });
}

/** Keeps `child` to be stopped when the check ends; answers it. */
export function keep(child) {
  children.add(child);
  child.on('exit', () => children.delete(child));
  return child;
}
