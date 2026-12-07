// The owner lines (decision 0067, `docs/protocol.md`, "Owner lines"): what two places of one key
// say over the owner channel of their link, one JSON object a message, each in exactly one text.
// A `brambled` box speaks them too (`bramble-door`); `test/door.mjs` holds this module to that
// crate's vectors.
//
// The text of a line is what `JSON.stringify` writes for it with its keys in the order below. A
// text is decoded only if it is exactly the text of a line within its bounds: any other spacing,
// key order, escape or number form is refused (`decodeLine` gives null), and the page ignores it.
// Strings hold printable ASCII without `"` and `\`, so none needs escaping.

/** One owner line, as the page holds it. */
export type Line =
  | { tab: { id: string; keeper: boolean } }
  | { roster: string[] }
  | { want: 'invites'; boxes: number }
  | { mesh: { contact: string; invites: string[] } }
  | { held: string[] };

/** The bounds of `docs/protocol.md`: names in a roster, invites, hashes in `held`, a contact's and an invite's characters, a whole line. */
export const MAX_ROSTER = 16;
export const MAX_INVITES = 8;
export const MAX_HELD = 1_000;
export const MAX_CONTACT = 256;
export const MAX_INVITE = 4_096;
export const MAX_LINE = 67_010;

const NAME = /^[0-9a-f]{8}$/;
const HASH = /^[0-9a-f]{64}$/;
/** Printable ASCII without `"` and `\`. */
const TEXT = /^[\x20\x21\x23-\x5b\x5d-\x7e]+$/;

const text = (t: unknown, max: number): t is string => typeof t === 'string' && t.length <= max && TEXT.test(t);
const distinct = (xs: string[]) => new Set(xs).size === xs.length;
const strings = (x: unknown): x is string[] => Array.isArray(x) && x.every((s) => typeof s === 'string');
const keys = (o: object, ...k: string[]) => Object.keys(o).length === k.length && k.every((x) => Object.hasOwn(o, x));
const isObject = (o: unknown): o is Record<string, unknown> => typeof o === 'object' && o !== null && !Array.isArray(o);

/** Whether `l` is within every bound and rule a line keeps. */
function valid(l: unknown): l is Line {
  if (!isObject(l)) return false;
  if (keys(l, 'tab')) {
    const t = l.tab;
    return isObject(t) && keys(t, 'id', 'keeper') && typeof t.id === 'string' && NAME.test(t.id) && typeof t.keeper === 'boolean';
  }
  if (keys(l, 'roster')) {
    const r = l.roster;
    return strings(r) && r.length >= 1 && r.length <= MAX_ROSTER && r.every((n) => NAME.test(n)) && distinct(r);
  }
  if (keys(l, 'want', 'boxes')) {
    return l.want === 'invites' && Number.isInteger(l.boxes) && (l.boxes as number) >= 0 && (l.boxes as number) <= MAX_INVITES;
  }
  if (keys(l, 'mesh')) {
    const m = l.mesh;
    return isObject(m) && keys(m, 'contact', 'invites') && text(m.contact, MAX_CONTACT) && strings(m.invites) && m.invites.length <= MAX_INVITES && m.invites.every((i) => text(i, MAX_INVITE)) && distinct(m.invites);
  }
  if (keys(l, 'held')) {
    const h = l.held;
    return strings(h) && h.length <= MAX_HELD && h.every((x) => HASH.test(x)) && h.every((x, k) => k === 0 || h[k - 1]! < x);
  }
  return false;
}

/** The text of `l`, or null when it has none (a value out of its bounds). */
export function encodeLine(l: Line): string | null {
  if (!valid(l)) return null;
  // Rebuilt with the keys in their order, whatever order the caller's object had them in.
  if ('tab' in l) return JSON.stringify({ tab: { id: l.tab.id, keeper: l.tab.keeper } });
  if ('roster' in l) return JSON.stringify({ roster: l.roster });
  if ('want' in l) return JSON.stringify({ want: l.want, boxes: l.boxes });
  if ('mesh' in l) return JSON.stringify({ mesh: { contact: l.mesh.contact, invites: l.mesh.invites } });
  return JSON.stringify({ held: l.held });
}

/** The line a text is, or null when it is none: only exactly what `encodeLine` writes. */
export function decodeLine(t: string): Line | null {
  if (t.length > MAX_LINE) return null;
  let v: unknown;
  try {
    v = JSON.parse(t);
  } catch {
    return null;
  }
  return valid(v) && encodeLine(v) === t ? v : null;
}
