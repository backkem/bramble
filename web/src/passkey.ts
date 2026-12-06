// The passkey as one source of the tab's key, and the door a key opens (decisions 0061 and 0064).
// Fetched when the tab expands: it shares its key, imports one, or logs in with a passkey
// (expand.ts); a page that never does fetches none of this, nor the signaller.
//
// - **The ceremony is the page's own** (decision 0064, section 1): registration is the signaller's
//   `registerPasskey` (discoverable, user verification required, PRF enabled checked); the
//   assertion evaluates Bramble's own PRF input, `bramble/v1/owner`, with the signaller's three
//   refusals (no UV flag, no result, not 32 bytes), and its output becomes the owner secret
//   through `Owner.fromPasskey` (HKDF). The signaller's own input, `siggy/v1/root`, is never
//   evaluated: its code never sees the passkey's output.
// - **The door's rooms come from the key, whatever its source**: the signaller root
//   (`Owner.signallerRoot`) handed to the signaller's `PasskeyRoot.fromBytes`, from which its
//   convention derives the door and the pair rooms as before (door.ts).
// - **What the tab shows** of the door is one line in the dialog, the relay's note under the (i),
//   and the replication mark beside the header's control (decision 0062).

import { PasskeyError, PasskeyRoot, registerPasskey } from '@siggy/client';

import { Door, type DoorHooks, type DoorState } from './door.js';
import { Owner, PRF_INPUT, UnreadableResult, resultBytes } from './owner.js';
import { signallerSettings } from './signaller.js';

/** The owner secret of a passkey: made first if `make`, then evaluated under Bramble's own PRF input. */
export async function passkeyOwner(make: boolean): Promise<Owner> {
  const host = location.hostname;
  const credentials = (globalThis.navigator as Navigator | undefined)?.credentials;
  if (!credentials) throw new PasskeyError('unavailable', 'WebAuthn is not available here');
  if (make) await registerPasskey({ rpId: host, rpName: 'Bramble', userName: 'Bramble tabs', timeout: 120_000 });
  const got = (await credentials.get({
    publicKey: {
      challenge: crypto.getRandomValues(new Uint8Array(32)),
      allowCredentials: [],
      userVerification: 'required',
      rpId: host,
      timeout: 120_000,
      extensions: { prf: { eval: { first: new TextEncoder().encode(PRF_INPUT) } } },
    } as PublicKeyCredentialRequestOptions,
  })) as PublicKeyCredential | null;
  // A credential may come from a password manager's extension, built in another realm and not by
  // the browser: nothing here takes its shape for granted (decision 0064, "As built").
  if (!got || typeof (got as Partial<PublicKeyCredential>).getClientExtensionResults !== 'function') throw new PasskeyError('no_credential', 'the browser returned no passkey');
  const ext = got.getClientExtensionResults() as { prf?: { results?: { first?: unknown } } } | undefined;
  // The names of the keys the extension results hold, for the console when something is refused.
  const names = (o: unknown) => {
    try {
      return o && typeof o === 'object' ? `{${Object.keys(o).join(', ')}}` : String(o === undefined ? 'none' : typeof o);
    } catch {
      return '?';
    }
  };
  const keys = `extension results ${names(ext)}, prf ${names(ext?.prf)}, prf.results ${names(ext?.prf?.results)}`;
  const read = (x: unknown, what: string, length?: number) => {
    try {
      return resultBytes(x, what, length);
    } catch (err) {
      if (err instanceof UnreadableResult) err.keys = keys;
      throw err;
    }
  };
  const data = read((got.response as Partial<AuthenticatorAssertionResponse> | undefined)?.authenticatorData, 'authenticator data');
  const flags = data.length >= 33 ? data[32]! : 0;
  if ((flags & 0x04) === 0) throw new PasskeyError('user_not_verified', 'the authenticator did not verify the user');
  const first = ext?.prf?.results?.first;
  if (first === undefined) throw new PasskeyError('no_result', `the passkey returned no PRF result (${keys})`);
  const bytes = read(first, 'secret', 32);
  try {
    return await Owner.fromPasskey(bytes);
  } finally {
    bytes.fill(0);
  }
}

/** Why a passkey gave no key, in words; whether to offer to make one. Each says the tab stays as it is. */
export function refusal(err: unknown, made: boolean): { text: string; why: 'prf' | 'uv' | 'none' | 'unreadable' | 'other'; offerMake: boolean } {
  const host = location.hostname;
  const stays = ' This tab stays as it is.';
  // Every refusal goes to the console, with its reason and what was got (forms, sizes and key
  // names only: never a character or a byte of a result), so that a person can copy it.
  if (err instanceof UnreadableResult) console.warn(`The passkey was refused (${err.reason}): its ${err.message.replace(/^the passkey's /, '')}; ${err.keys ?? 'no extension results read'}.`);
  else if (err instanceof PasskeyError) console.warn(`The passkey was refused (${err.reason}): ${err.message}.`);
  else console.warn('The passkey could not be used:', err);
  if (err instanceof PasskeyError && (err.reason === 'prf_unsupported' || err.reason === 'no_result'))
    return { text: `This passkey gives no secret to make a key from: its authenticator does not offer WebAuthn’s PRF extension.${made ? ' It was made all the same; your passkey manager can remove it.' : ''}${stays}`, why: 'prf', offerMake: false };
  if (err instanceof PasskeyError && err.reason === 'user_not_verified')
    return { text: `The authenticator did not verify you (a PIN, a fingerprint or a face), and without that the passkey’s secret would be another key.${stays}`, why: 'uv', offerMake: false };
  if (err instanceof PasskeyError && err.reason === 'unavailable') return { text: `This browser offers no passkeys here.${stays}`, why: 'other', offerMake: false };
  if (err instanceof DOMException && err.name === 'NotAllowedError')
    return { text: `${made ? 'No passkey was made: the prompt was closed, or the browser refused.' : `No passkey was given: none has been made for ${host} yet, or the prompt was closed. Make one, or log in again.`}${stays}`, why: 'none', offerMake: true };
  if (err instanceof UnreadableResult)
    return { text: `The passkey’s manager returned its ${err.message.includes('authenticator data') ? 'answer' : 'secret'} in a form this page cannot read (${err.form}). Chrome’s own passkeys, or a security key, work here.${stays}`, why: 'unreadable', offerMake: false };
  // Anything else: its own message, cut to a line (a message never holds a result's bytes: every
  // result is read by `resultBytes`, which names forms only); the whole error is in the console.
  const message = err instanceof Error ? `${err.name}: ${err.message}` : String(err);
  return { text: `The passkey could not be used: ${message.replace(/\s+/g, ' ').slice(0, 160)}.${stays}`, why: 'other', offerMake: true };
}

/** The door of a tab that expanded, as the page and the checks read it. */
export interface LoginState {
  /** The mesh mark (what T4 called the fingerprint): the same in every tab of the key. */
  fingerprint: string;
  source: Owner['source'];
  /** Wall ms of this page: the tab expanded. */
  started: number;
}

/** A tab's door, opened by its key (decision 0064). Draws the dialog's line and the replication mark. */
export class Login {
  readonly state: LoginState;
  readonly door: Door;
  private timer: ReturnType<typeof setInterval> | null = null;

  private constructor(
    owner: Owner,
    root: PasskeyRoot,
    private readonly view: { line: HTMLElement; note: HTMLElement; mark: HTMLElement },
    private readonly hooks: DoorHooks & { others(): string },
    started: number,
  ) {
    this.state = { fingerprint: owner.mark, source: owner.source, started };
    this.door = new Door(root, owner.mark, signallerSettings(), { ...hooks, changed: () => this.draw() }, started);
  }

  /** Opens the door of `owner`'s rooms and goes to it. */
  static async open(owner: Owner, view: { line: HTMLElement; note: HTMLElement; mark: HTMLElement }, hooks: DoorHooks & { others(): string }, started: number): Promise<Login> {
    const bytes = await owner.signallerRoot();
    const root = PasskeyRoot.fromBytes(bytes);
    bytes.fill(0);
    const login = new Login(owner, root, view, hooks, started);
    login.door.start();
    login.timer = setInterval(() => login.draw(), 1_000);
    login.draw();
    return login;
  }

  /** Leaves the door and its links (another key is taken). */
  close(): void {
    if (this.timer) clearInterval(this.timer);
    this.setGuard(false);
    this.door.close();
    this.view.mark.style.display = 'none';
  }

  /** Linked tabs open, and whether the door has a problem; for the header's control. */
  linked(): { open: number; problem: boolean; kept: boolean } {
    const d = this.door.state;
    return { open: d.links.filter((l) => l.state === 'open').length, problem: !!d.door?.problem, kept: d.phase === 'keeping' || d.phase === 'checking' };
  }

  /**
   * Whether the tab holds objects that are nowhere else open (decision 0062's `starved`); while
   * it does, closing the tab asks the browser to confirm (`beforeunload`, decision 0064). The
   * browser shows its own words, only after the person has used the page, and on most phones not
   * at all: the mark stays the signal, its title says what would be lost.
   */
  private starved(): number {
    const r = this.door.state.replication;
    return r?.state === 'starved' ? r.only : 0;
  }
  private readonly guard = (e: BeforeUnloadEvent): void => {
    e.preventDefault();
    e.returnValue = '';
  };
  private guarded = false;
  private setGuard(on: boolean): void {
    if (on === this.guarded) return;
    if (on) addEventListener('beforeunload', this.guard);
    else removeEventListener('beforeunload', this.guard);
    this.guarded = on;
  }

  /**
   * Where the page itself ends the tab's run (starting over, another key): its own confirmation,
   * in its own words, while objects are only here; true to go on. Going on, the browser's is not
   * asked again.
   */
  confirmEnd(what: string): boolean {
    this.door.weighReplication();
    const only = this.starved();
    if (only === 0) return true;
    const ok = confirm(`${starvedWords(only)}. ${what} ends this tab’s boxes as closing it would. Go on?`);
    if (ok) this.setGuard(false);
    return ok;
  }

  private draw(): void {
    this.door.weighReplication();
    const d = this.door.state;
    this.setGuard(this.starved() > 0);
    const w = replicationWords(d);
    const mark = this.view.mark;
    mark.style.display = w === null ? 'none' : 'inline-block';
    if (w) {
      mark.textContent = w.mark;
      mark.title = w.detail;
      mark.dataset.state = d.replication!.state;
      // A phone shows the short form (style.css); the words in full are the title's.
      mark.dataset.short = d.replication!.state === 'replicated' ? 'replicated' : `starved: ${d.replication!.only}`;
    }
    const open = d.links.filter((l) => l.state === 'open');
    const sent = open.reduce((n, l) => n + l.sent, 0);
    const received = open.reduce((n, l) => n + l.received, 0);
    const others = this.hooks.others();
    this.view.line.textContent = `This tab is ${d.tab} and ${doing(d)}; ${open.length} other ${open.length === 1 ? 'tab' : 'tabs'} linked${d.pairs.length ? `, meeting ${d.pairs.length} more` : ''}${d.mesh ? `; its boxes ${d.mesh === 'founder' ? 'were the first here' : 'joined the tabs here'}${d.demoted ? ' (another tab was found keeping the door: this one joined it)' : ''}` : ''}; frames out ${sent}, in ${received}${others ? `; ${others}` : ''}.${closing(d)}${d.door?.problem ? ` ${d.door.problem}` : ''}`;
    this.view.note.textContent = `The tabs meet through the relay at ${this.door.relay}, sealed end to end, and leave it once linked. Its operator sees the same door each time a tab of this key expands, from whichever address and on whichever day, so it can tell that those tabs belong together; each pair of tabs meets in a room new each time. It never learns the key or anything the tabs say.`;
  }
}

/** The replication indicator's words (decision 0062): its mark, and what it means in full. */
export function replicationWords(d: DoorState): { mark: string; detail: string } | null {
  const r = d.replication;
  if (!r) return null;
  const objects = (n: number) => `${n} ${n === 1 ? 'object' : 'objects'}`;
  if (r.state === 'replicated') return { mark: 'replicated', detail: `Every object this tab holds (${objects(r.mine)}) has a copy in another open tab: closing it takes nothing with it.` };
  const why =
    r.why === 'alone'
      ? 'no other tab of this key is open; once one is, copies usually follow within seconds of its link'
      : r.why === 'closed'
        ? 'a tab that held copies closed; its share moves to another tab within seconds if it said it was leaving, or about 15 s after it went silent'
        : 'the copies are on their way, usually within seconds';
  return { mark: `replication starved: ${objects(r.only)} only in this tab`, detail: `${starvedWords(r.only)} (${r.mine} held in all): ${why}.` };
}

/** What closing a starved tab loses, in the page's words (decision 0064). */
export function starvedWords(only: number): string {
  return `${only} ${only === 1 ? 'object is' : 'objects are'} only in this tab; closing now loses ${only === 1 ? 'it' : 'them'}`;
}

/** The indicator's detail, as a sentence of the line. */
function closing(d: DoorState): string {
  const w = replicationWords(d);
  return w ? ` ${w.detail}` : '';
}

function doing(d: DoorState): string {
  switch (d.phase) {
    case 'calling':
      return 'is calling at the door for a tab that keeps it';
    case 'checking':
      return 'keeps the door, and is checking that no other tab keeps one too';
    case 'keeping':
      return 'keeps the door for the next tab';
    default:
      return d.keeper ? `called in: tab ${d.keeper} keeps the door` : 'called in';
  }
}
