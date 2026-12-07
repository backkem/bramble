// The page's owner key against `bramble-owner`'s golden vectors (decision 0064): the page makes
// its owner secret's text, the mesh it roots, the signaller root, the owner secret of a passkey and
// each box's admission itself (src/owner.ts), with WebCrypto; this check holds every one of them
// to the bytes the crate gives, and every text the crate refuses to the same reason.
// `cargo run -p xtask -- web` stages the vectors in inputs/vectors/owner/; dist/ must be built.
//
//   node test/owner.mjs

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const vectors = path.join(web, 'inputs', 'vectors', 'owner');
const ownerFile = path.join(web, 'dist', 'owner.js');
for (const [f, how] of [
  [path.join(vectors, 'derived.txt'), 'stage it with `cargo run -p xtask -- web`'],
  [ownerFile, 'build the page with `pnpm run build`'],
]) {
  if (!fs.existsSync(f)) {
    console.error(`${path.relative(web, f)} is missing: ${how}`);
    process.exit(2);
  }
}
const { Owner, decodeText, rootText, TEXT_ERRORS, TEXT_LEN } = await import(pathToFileURL(ownerFile).href);

/** A vector file's `name value` lines. */
const read = (file) =>
  Object.fromEntries(
    fs
      .readFileSync(path.join(vectors, file), 'utf8')
      .split('\n')
      .filter(Boolean)
      .map((l) => [l.slice(0, l.indexOf(' ')), l.slice(l.indexOf(' ') + 1)]),
  );
const unhex = (s) => Uint8Array.from(s.match(/../g), (h) => parseInt(h, 16));
const hex = (b) => [...b].map((x) => x.toString(16).padStart(2, '0')).join('');

let failed = 0;
const check = (ok, what, detail = '') => {
  console.log(`[${ok ? 'pass' : 'fail'}] ${what}${ok || !detail ? '' : ` ${detail}`}`);
  if (!ok) failed += 1;
};

const secret = read('secret.txt');
const derived = read('derived.txt');
const passkey = read('passkey.txt');

const owner = await Owner.of('imported', unhex(secret.secret));
const text = await owner.exportText();
check(text === secret.text && text.length === TEXT_LEN, 'the page writes the secret 0e×32 as bramble-owner does');
check(hex(owner.ownerKey) === derived['owner-key'], 'its owner key');
check(owner.meshHex === derived.mesh && owner.mark === derived.mark, 'its mesh and mesh mark (so its nonce)', `${owner.meshHex} against ${derived.mesh}`);
check(hex(await owner.signallerRoot()) === derived['signaller-root'], 'its signaller root');
// The root's text, which the meeting device reads from its disk (decision 0067).
const root = read('root.txt');
check((await rootText(unhex(root.root))) === root.text, 'the text of its signaller root, as bramble-owner writes it');
const admission = await owner.admission(derived.node);
check(admission === derived['admission-text'], 'the admission of the node of 02×32, byte for byte (Ed25519 is deterministic)');
const back = await Owner.fromText(secret.text);
check(typeof back !== 'string' && back.meshHex === derived.mesh, 'the text decodes back to the same mesh');
const fromPasskey = await Owner.fromPasskey(unhex(passkey.prf));
check((await fromPasskey.exportText()) === passkey.text && fromPasskey.source === 'passkey', 'the owner secret of the PRF output 50×32, as bramble-owner derives it');

// Every text bramble-owner refuses, refused for the same reason.
const REASON = { 'too-long': 'too-long', locked: 'locked', 'not-a-secret': 'not-a-secret', 'bad-characters': 'bad-characters', 'unknown-version': 'unknown-version', length: 'length', 'bad-check': 'bad-check' };
const refused = fs
  .readFileSync(path.join(vectors, 'refused.txt'), 'utf8')
  .split('\n')
  .filter((l) => l.length > 0)
  .map((l) => [l.slice(0, l.indexOf(' ')), l.slice(l.indexOf(' ') + 1)]);
let same = 0;
for (const [why, t] of refused) {
  const d = await decodeText(t);
  const run = t.slice(21, 29);
  if ('error' in d && d.error === REASON[why] && (run.length < 8 || !TEXT_ERRORS[d.error].includes(run))) same += 1;
  else check(false, `a refused text: ${why}`, `the page said ${JSON.stringify('error' in d ? d.error : 'a key')}`);
}
check(same === refused.length && refused.length >= 10, `every text bramble-owner refuses, refused by the page for the same reason (${same} of ${refused.length}), in words that do not repeat it`);

// Random keys: each its own mesh; each text round-trips.
const a = await Owner.random();
const b = await Owner.random();
const aText = await a.exportText();
const aBack = await Owner.fromText(aText);
check(a.meshHex !== b.meshHex && typeof aBack !== 'string' && aBack.meshHex === a.meshHex, 'two random keys are two meshes, and a random key’s text imports to its own mesh');
check(!JSON.stringify(a).includes(aText.slice(30, 40)) && String(a) === `Owner(${a.mark})`, 'an owner prints as its mesh mark only');

// What a credential hands back, in every form a browser or a password manager's extension may give
// it (decision 0064, "As built"): bytes of any realm are read, anything else is refused by reason,
// with words that name its type only.
{
  const { resultBytes, UnreadableResult } = await import(pathToFileURL(ownerFile).href);
  const vm = await import('node:vm');
  const want = Uint8Array.from({ length: 32 }, (_, i) => (i * 7 + 1) & 255);
  const other = vm.createContext({});
  const foreignBuffer = vm.runInContext(`(() => { const b = new ArrayBuffer(32); new Uint8Array(b).set([${[...want]}]); return b; })()`, other);
  const foreignView = vm.runInContext(`Uint8Array.from([${[...want]}])`, other);
  const sameBuffer = want.slice().buffer;
  const view = new DataView(new Uint8Array([9, ...want, 9]).buffer, 1, 32);
  const read = [sameBuffer, foreignBuffer, foreignView, view].map((x) => resultBytes(x, 'secret'));
  check(
    !(foreignBuffer instanceof ArrayBuffer) && read.every((r) => r.length === 32 && hex(r) === hex(want)),
    'a credential’s bytes are read whatever their form: an ArrayBuffer of this realm or another, a Uint8Array of another realm, a DataView over part of a buffer',
  );
  // The two forms WebAuthn's JSON serialisation gives (decision 0064, "As built"): base64url, with
  // and without padding, and a list of bytes, as an array or as an object of index keys.
  const b64 = Buffer.from(want).toString('base64url');
  const padded = Buffer.from(want).toString('base64').replace(/\+/g, '-').replace(/\//g, '_');
  const jsonForms = [b64, padded, [...want], JSON.parse(JSON.stringify(want))];
  const readJson = jsonForms.map((x) => resultBytes(x, 'secret', 32));
  check(
    b64.length === 43 && padded.endsWith('=') && !Array.isArray(jsonForms[3]) && readJson.every((r) => hex(r) === hex(want)),
    'the forms of WebAuthn’s JSON serialisation are read to the same 32 bytes: base64url without and with padding, an array of bytes, an object of index keys',
  );
  // Refused, each with a description of its form and size that holds nothing of the value.
  // The last character of 32 bytes in base64url carries two spare bits: flipping its lowest sets one.
  const URL64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_';
  const strayBit = (s) => s.slice(0, -1) + URL64[URL64.indexOf(s.at(-1)) ^ 1];
  const cases = [
    ['base64url with a stray bit', strayBit(b64)],
    ['standard base64, with + and /', Buffer.from([0xfb, 0xff, ...want.slice(2)]).toString('base64')],
    ['base64url of 31 bytes', Buffer.from(want.slice(0, 31)).toString('base64url')],
    ['base64url of 33 bytes', Buffer.from([...want, 1]).toString('base64url')],
    ['hex', Buffer.from(want).toString('hex')],
    ['an array with 256 in it', [...want.slice(0, 31), 256]],
    ['an object with a gap', Object.fromEntries([...want].map((v, i) => [String(i === 5 ? 40 : i), v]))],
    ['an object with an extra key', { ...JSON.parse(JSON.stringify(want)), length: 32 }],
    ['null', null],
    ['undefined', undefined],
    ['a number', 7],
  ];
  const results = cases.map(([name, x]) => {
    try {
      resultBytes(x, 'secret', 32);
      return `${name}: read`;
    } catch (e) {
      const value = typeof x === 'string' ? x : JSON.stringify(x ?? null);
      const leaks = typeof x === 'string' ? [...Array(Math.max(0, x.length - 5))].some((_, i) => e.message.includes(x.slice(i, i + 6))) : value.length > 8 && e.message.includes(value.slice(1, 9));
      return e instanceof UnreadableResult && e.reason === 'unreadable_result' && !leaks ? null : `${name}: ${e.message}`;
    }
  });
  const forms = cases.map(([, x]) => {
    try {
      resultBytes(x, 'secret', 32);
      return '';
    } catch (e) {
      return e.form;
    }
  });
  check(results.every((r) => r === null), 'not canonical base64url, standard base64, 31 or 33 bytes, hex, a byte of 256, an object with a gap or an extra key, null, undefined, a number: each refused, its description naming form and size only', JSON.stringify(results.filter(Boolean)));
  console.log(`  descriptions: ${forms.join(' | ')}`);
}

process.exit(failed ? 1 : 0);
