// The tab's owner key (decision 0064): every tab holds an owner secret from the moment it loads,
// and its boxes enter the mesh that secret roots by admissions the page makes (decision 0059, "What
// the page hands the node"). Where the secret came from is the tab's key source: random bytes (the
// default), an owner secret text a person imported, or a passkey's PRF output. From the secret on,
// all three are the same, byte for byte as `bramble-owner` has it (its vectors, test/owner.mjs).
//
// What the secret never reaches: the run (the page types `enter BRAMBLE-ADMISSION:…`, which is no
// secret), the page's DOM, its console, `window.bramble`, or storage. Its text leaves the tab only
// by a person's own act: Copy (the clipboard) or Download (a file), never on screen (`tail`).
//
// WebCrypto does it all: SHA-256, HKDF, Ed25519 (RFC 8032, deterministic, so the page's
// signatures are `bramble-owner`'s). The secret is held as a non-extractable signing key and, for
// the derivations and the export, as bytes in this module's closure only.

/** Where a tab's owner secret came from. */
export type KeySource = 'random' | 'imported' | 'passkey';

/** What every owner secret text starts with. */
export const PREFIX = 'BRAMBLE-OWNER-SECRET:';
/** What a text locked by a passphrase starts with (specified in decision 0064, not opened here). */
export const LOCKED_PREFIX = 'BRAMBLE-OWNER-SECRET-LOCKED:';
/** The PRF input a passkey is evaluated with for the owner secret. */
export const PRF_INPUT = 'bramble/v1/owner';
/** The length of every text of version 1. */
export const TEXT_LEN = 81;
const MAX_TEXT = 1024;
const VERSION = 1;

const utf8 = (s: string) => new TextEncoder().encode(s);
const cat = (...parts: Uint8Array[]) => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
};
const hex = (b: Uint8Array) => [...b].map((x) => x.toString(16).padStart(2, '0')).join('');
const unhex = (s: string) => Uint8Array.from(s.match(/../g) ?? [], (h) => parseInt(h, 16));
const u32 = (n: number) => Uint8Array.of(n >>> 24, (n >>> 16) & 255, (n >>> 8) & 255, n & 255);
const buf = (b: Uint8Array) => b as Uint8Array<ArrayBuffer>;

async function sha256(...parts: Uint8Array[]): Promise<Uint8Array> {
  return new Uint8Array(await crypto.subtle.digest('SHA-256', buf(cat(...parts))));
}

/** HKDF with SHA-256 (RFC 5869) to 32 bytes. */
async function hkdf32(salt: Uint8Array, ikm: Uint8Array, info: string): Promise<Uint8Array> {
  const key = await crypto.subtle.importKey('raw', buf(ikm), 'HKDF', false, ['deriveBits']);
  return new Uint8Array(await crypto.subtle.deriveBits({ name: 'HKDF', hash: 'SHA-256', salt: buf(salt), info: buf(utf8(info)) }, key, 256));
}

// ---- base32, RFC 4648, upper case, no padding, canonical ----
const ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
export function base32(bytes: Uint8Array): string {
  let out = '';
  let acc = 0;
  let bits = 0;
  for (const b of bytes) {
    acc = ((acc << 8) | b) & 0xffff;
    bits += 8;
    while (bits >= 5) {
      bits -= 5;
      out += ALPHABET[(acc >> bits) & 31];
    }
    acc &= (1 << bits) - 1;
  }
  if (bits > 0) out += ALPHABET[(acc << (5 - bits)) & 31];
  return out;
}
function unbase32(text: string): Uint8Array | null {
  const out: number[] = [];
  let acc = 0;
  let bits = 0;
  for (const c of text) {
    const v = ALPHABET.indexOf(c);
    if (v < 0) return null;
    acc = ((acc << 5) | v) & 0xffff;
    bits += 5;
    if (bits >= 8) {
      bits -= 8;
      out.push((acc >> bits) & 0xff);
      acc &= (1 << bits) - 1;
    }
  }
  return bits < 5 && acc === 0 ? Uint8Array.from(out) : null;
}

/** Why a text is not an owner secret: `bramble-owner`'s `TextError`, in the same order. Never repeats the text. */
export type TextError = 'too-long' | 'locked' | 'not-a-secret' | 'bad-characters' | 'unknown-version' | 'length' | 'bad-check';
/** What each reason says to a person. */
export const TEXT_ERRORS: Record<TextError, string> = {
  'too-long': 'That is far longer than a key.',
  locked: 'That key is locked with a passphrase, which this page cannot open yet.',
  'not-a-secret': 'That is not a Bramble key: it does not start with BRAMBLE-OWNER-SECRET:',
  'bad-characters': 'That is not a Bramble key: it holds characters a key does not.',
  'unknown-version': 'That key is of a later format than this page knows.',
  length: 'That is not a whole key: it is not as long as one.',
  'bad-check': 'That key is damaged: its check does not match.',
};

const CHECK = utf8('bramble-owner secret text\0');
async function check(secret: Uint8Array): Promise<Uint8Array> {
  return (await sha256(CHECK, Uint8Array.of(VERSION), secret)).slice(0, 4);
}

/** The 32 bytes a text names, or why not; exactly what `bramble_owner::decode` takes. */
export async function decodeText(text: string): Promise<{ secret: Uint8Array } | { error: TextError }> {
  if (text.length > MAX_TEXT) return { error: 'too-long' };
  if (text.startsWith(LOCKED_PREFIX)) return { error: 'locked' };
  if (!text.startsWith(PREFIX)) return { error: 'not-a-secret' };
  const bytes = unbase32(text.slice(PREFIX.length));
  if (!bytes) return { error: 'bad-characters' };
  try {
    if (bytes.length === 0) return { error: 'length' };
    if (bytes[0] !== VERSION) return { error: 'unknown-version' };
    if (bytes.length !== 37) return { error: 'length' };
    const secret = bytes.slice(1, 33);
    const given = bytes.slice(33);
    const want = await check(secret);
    if (!want.every((b, k) => b === given[k])) {
      secret.fill(0);
      return { error: 'bad-check' };
    }
    return { secret };
  } finally {
    bytes.fill(0);
  }
}

/** A signaller root's text, as `bramble_owner::encode_root` writes it: what the meeting device reads from its disk (decision 0067). */
export async function rootText(root: Uint8Array): Promise<string> {
  const sum = (await sha256(utf8('bramble-owner signaller root text\0'), Uint8Array.of(VERSION), root)).slice(0, 4);
  const body = cat(Uint8Array.of(VERSION), root, sum);
  const text = 'BRAMBLE-SIGNALLER-ROOT:' + base32(body);
  body.fill(0);
  return text;
}

async function encodeText(secret: Uint8Array): Promise<string> {
  const body = cat(Uint8Array.of(VERSION), secret, await check(secret));
  const text = PREFIX + base32(body);
  body.fill(0);
  return text;
}

// ---- Ed25519 through WebCrypto ----
/** PKCS #8 for an Ed25519 private key: this prefix, then the 32 secret bytes (RFC 8410). */
const PKCS8 = unhex('302e020100300506032b657004220420');
const b64url = (s: string) => Uint8Array.from(atob(s.replace(/-/g, '+').replace(/_/g, '/')), (c) => c.charCodeAt(0));

/** The signing key and the owner key (the public half) of `secret`. */
async function keyPair(secret: Uint8Array): Promise<{ sign: CryptoKey; owner: Uint8Array }> {
  const pkcs8 = cat(PKCS8, secret);
  try {
    // Extractable once, for its public half, which WebCrypto gives only through an export.
    const open = await crypto.subtle.importKey('pkcs8', buf(pkcs8), { name: 'Ed25519' }, true, ['sign']);
    const jwk = await crypto.subtle.exportKey('jwk', open);
    const owner = b64url(jwk.x ?? '');
    jwk.d = '';
    const sign = await crypto.subtle.importKey('pkcs8', buf(pkcs8), { name: 'Ed25519' }, false, ['sign']);
    return { sign, owner };
  } finally {
    pkcs8.fill(0);
  }
}

const GRANT_SIGNATURE = utf8('bramble-membership grant signature\0');
const GRANT_ID = utf8('bramble-membership grant id\0');
const NONCE = utf8('bramble-owner mesh nonce\0');
const SALT = utf8('bramble-owner-v1');

/** An owner secret, as a tab holds it. Its bytes are reachable only through `exportText`. */
/**
 * A credential's result its bytes are in a form this page cannot read: neither an `ArrayBuffer`
 * nor a view of one, of any realm (decision 0064, "As built": met with a password manager's
 * browser extension). Says what it was given by its type only, never its contents.
 */
export class UnreadableResult extends Error {
  readonly reason = 'unreadable_result';
  /** What was got, safe to show and to copy: its form and size, never a character or a byte of it. */
  readonly form: string;
  /** Names of the keys the credential's extension results held (set by the caller), for the console. */
  keys: string | null = null;
  constructor(what: string, given: unknown, why = '') {
    const form = describe(given) + why;
    super(`the passkey's ${what} came as ${form}`);
    this.form = form;
    this.name = 'UnreadableResult';
  }
}

/**
 * A value described by its form and size only, never its contents: a string by its length, an
 * array by its length, an object by its tag, its constructor's name and its count of own keys
 * (and whether they are all array indexes).
 */
export function describe(x: unknown): string {
  if (x === null) return 'null';
  if (x === undefined) return 'nothing (undefined)';
  if (typeof x === 'string') return `a string of ${x.length} characters`;
  if (typeof x !== 'object' && typeof x !== 'function') return `a ${typeof x}`;
  const tag = Object.prototype.toString.call(x);
  let made = '';
  try {
    const c = (x as { constructor?: { name?: unknown } }).constructor;
    made = typeof c?.name === 'string' && c.name ? ` (${c.name.slice(0, 40)})` : '';
  } catch {}
  if (Array.isArray(x)) return `an array of ${x.length} items${made}`;
  let keys: string[] = [];
  try {
    keys = Object.keys(x);
  } catch {}
  const indexes = keys.length > 0 && keys.every((k) => /^(0|[1-9]\d*)$/.test(k));
  return `${tag}${made} with ${keys.length} own ${keys.length === 1 ? 'key' : 'keys'}${keys.length ? (indexes ? ', all array indexes' : ', not all array indexes') : ''}`;
}

const B64URL = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_';
/** RFC 4648 base64url, unpadded. */
function base64url(bytes: Uint8Array): string {
  let out = '';
  for (let i = 0; i < bytes.length; i += 3) {
    const n = ((bytes[i] ?? 0) << 16) | ((bytes[i + 1] ?? 0) << 8) | (bytes[i + 2] ?? 0);
    const chars = Math.min(4, Math.ceil(((bytes.length - i) * 8) / 6));
    for (let k = 0; k < chars; k++) out += B64URL[(n >> (18 - 6 * k)) & 63];
  }
  return out;
}
/** The bytes of a canonical base64url text (unpadded, or padded correctly), or null. */
function unbase64url(text: string): Uint8Array | null {
  const m = /^([A-Za-z0-9_-]*)(={0,2})$/.exec(text);
  if (!m) return null;
  const body = m[1]!;
  const pad = m[2]!.length;
  if (body.length % 4 === 1) return null;
  if (pad > 0 && (body.length + pad) % 4 !== 0) return null;
  const out = new Uint8Array(Math.floor((body.length * 6) / 8));
  let acc = 0;
  let bits = 0;
  let at = 0;
  for (const c of body) {
    acc = ((acc << 6) | B64URL.indexOf(c)) & 0xffffff;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      out[at++] = (acc >> bits) & 255;
    }
  }
  // Canonical: the spare bits are zero, so the text is the one its bytes encode to.
  if (base64url(out) !== body) {
    out.fill(0);
    return null;
  }
  return out;
}

/** Integers 0 to 255 at the indexes `0..n-1` of an array, or of an object with exactly those keys; or null. */
function byteList(x: object): Uint8Array | null {
  let values: unknown[];
  if (Array.isArray(x)) values = x;
  else {
    const keys = Object.keys(x);
    if (keys.length === 0 || !keys.every((k, i) => k === String(i))) return null;
    values = keys.map((k) => (x as Record<string, unknown>)[k]);
  }
  if (!values.every((v) => Number.isInteger(v) && (v as number) >= 0 && (v as number) <= 255)) return null;
  return Uint8Array.from(values as number[]);
}

/**
 * The bytes a credential handed back (a PRF result, authenticator data) as a fresh `Uint8Array`
 * the caller may wipe, `length` bytes if given. Read:
 *
 * - an `ArrayBuffer` (of any realm: by its tag, where `instanceof` would fail for one made in an
 *   extension's world or a frame) or any view of one: what a browser's own credential gives;
 * - a base64url string, unpadded or correctly padded, canonical: the form WebAuthn's JSON
 *   serialisation gives a binary value (`PublicKeyCredential.toJSON()`, and the PRF extension's
 *   `results.first` in it), which a password manager that passes credentials through JSON hands
 *   back as it is;
 * - an array, or an object with exactly the keys `0..n-1`, of integers 0 to 255: what a
 *   `Uint8Array` becomes through `JSON.stringify` (an object of index keys) or `Array.from`.
 *
 * No other text form (hex, standard base64 with `+` and `/`): none is met in WebAuthn, and each
 * would let a typo or another field pass for bytes. Anything else is refused (`UnreadableResult`),
 * with its form and size only.
 */
export function resultBytes(x: unknown, what: string, length?: number): Uint8Array {
  let bytes: Uint8Array | null = null;
  let form = '';
  if (ArrayBuffer.isView(x)) bytes = new Uint8Array(x.buffer, x.byteOffset, x.byteLength).slice();
  else if (typeof x === 'string') {
    bytes = unbase64url(x);
    form = ' (not canonical base64url)';
  } else if (x !== null && typeof x === 'object') {
    const tag = Object.prototype.toString.call(x);
    if (tag === '[object ArrayBuffer]' || tag === '[object SharedArrayBuffer]') bytes = new Uint8Array(x as ArrayBuffer).slice();
    else {
      bytes = byteList(x);
      form = ' (not a list of bytes)';
    }
  }
  if (bytes === null) throw new UnreadableResult(what, x, form);
  if (length !== undefined && bytes.length !== length) {
    const n = bytes.length;
    bytes.fill(0);
    throw new UnreadableResult(what, x, ` (${n} bytes, not ${length})`);
  }
  return bytes;
}

export class Owner {
  private constructor(
    readonly source: KeySource,
    private readonly secret: Uint8Array,
    private readonly sign: CryptoKey,
    /** The owner key, 32 bytes. */
    readonly ownerKey: Uint8Array,
    /** The rooted seed's body (68 bytes) and its signature. */
    private readonly seed: { body: Uint8Array; signature: Uint8Array },
    /** The mesh id, 32 bytes. */
    readonly mesh: Uint8Array,
  ) {}

  /** The mesh mark: the mesh id's first 8 hex digits, the same in every tab, device and box of the key. */
  get mark(): string {
    return hex(this.mesh.slice(0, 4));
  }
  /** The mesh id as hex, as a box's `reply command=enter mesh=…` says it. */
  get meshHex(): string {
    return hex(this.mesh);
  }

  /** An owner from 32 secret bytes (copied; the caller wipes its own). */
  static async of(source: KeySource, bytes: Uint8Array): Promise<Owner> {
    if (bytes.length !== 32) throw new RangeError('an owner secret is 32 bytes');
    const secret = bytes.slice();
    const { sign, owner } = await keyPair(secret);
    const nonce = await sha256(NONCE, owner);
    const body = cat(Uint8Array.of(1, 4), owner, Uint8Array.of(0, 0), nonce);
    const signature = new Uint8Array(await crypto.subtle.sign('Ed25519', sign, buf(cat(GRANT_SIGNATURE, body))));
    const mesh = await sha256(GRANT_ID, body);
    return new Owner(source, secret, sign, owner, { body, signature }, mesh);
  }
  /** A random owner secret, the tab's default. */
  static random(): Promise<Owner> {
    const bytes = crypto.getRandomValues(new Uint8Array(32));
    return Owner.of('random', bytes).finally(() => bytes.fill(0));
  }
  /** The owner secret a text names, or why not. */
  static async fromText(text: string): Promise<Owner | TextError> {
    const d = await decodeText(text);
    if ('error' in d) return d.error;
    try {
      return await Owner.of('imported', d.secret);
    } finally {
      d.secret.fill(0);
    }
  }
  /** The owner secret of a passkey's PRF output (evaluated with `PRF_INPUT`). */
  static async fromPasskey(prf: Uint8Array): Promise<Owner> {
    const bytes = await hkdf32(SALT, prf, 'owner secret');
    try {
      return await Owner.of('passkey', bytes);
    } finally {
      bytes.fill(0);
    }
  }

  /** The signaller root: what the signaller's convention derives the tabs' rooms from. Treat as secret. */
  signallerRoot(): Promise<Uint8Array> {
    return hkdf32(SALT, this.secret, 'signaller root');
  }

  /**
   * The admission of the node `nodeHex` (64 hex digits) as its `enter` line takes it: the rooted
   * seed and one owner add whose one parent is the seed, as a grant set's text. Not a secret.
   */
  async admission(nodeHex: string): Promise<string> {
    if (!/^[0-9a-f]{64}$/.test(nodeHex)) throw new Error('not a node id');
    const node = unhex(nodeHex);
    const add = cat(Uint8Array.of(1, 5), this.mesh, this.ownerKey, Uint8Array.of(0, 1), this.mesh, node);
    const addSig = new Uint8Array(await crypto.subtle.sign('Ed25519', this.sign, buf(cat(GRANT_SIGNATURE, add))));
    const seed = cat(this.seed.body, this.seed.signature);
    const set = cat(Uint8Array.of(1), u32(2), u32(seed.length), seed, u32(add.length + 64), add, addSig);
    return `BRAMBLE-ADMISSION:${base32(set)}`;
  }

  /** The owner secret's text: for Copy and Download only, never for the screen. */
  exportText(): Promise<string> {
    return encodeText(this.secret);
  }

  /** What may be shown of a text: the prefix, then a mask, then its last four characters (two bytes of its check). */
  static tail(text: string): string {
    return `${PREFIX}••••…••••${text.slice(-4)}`;
  }

  /** Overwrites the secret's bytes (best effort: the signing key is the browser's). */
  destroy(): void {
    this.secret.fill(0);
  }
  toString(): string {
    return `Owner(${this.mark})`;
  }
  toJSON(): string {
    return this.toString();
  }
}
