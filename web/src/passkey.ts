// The login (decision 0061): optional, by a passkey only. Fetched when the person asks to log in,
// on a page built with a relay; a page not logged in is the page as it was.
//
// - **The ceremony is the signaller's** (siggy's `registerPasskey` and `passkeyRoot`,
//   specs/passkey-keys.md §1): a discoverable passkey with the PRF extension and user
//   verification, for the page's own host name as its relying party; evaluated with the PRF input
//   `siggy/v1/root`, which gives the root. Nothing is stored: no credential id (the passkey is
//   discoverable, so the browser offers it), no root, no derived key. The root lives in this page's
//   memory while the tab is open; a reload logs the tab out.
// - **Refused, the tab stays as it is**: a passkey without PRF, an authenticator that did not
//   verify the person, a prompt closed. Each says so on the line, and the run goes on untouched.
// - **Logged in**, the tab goes to the door (`door.ts`), and its run starts again as a linked tab
//   once the door decides whether it runs the mesh or joins another tab's.

import { PasskeyError, passkeyRoot, registerPasskey, type PasskeyRoot } from '@siggy/client';

import { APP, Door, type DoorHooks, type DoorState } from './door.js';
import { signallerSettings } from './signaller.js';

/** The login as the page and the checks read it. */
export interface LoginState {
  phase: 'asking' | 'making' | 'refused' | 'in';
  /** Why the login did not happen, in words; null otherwise. */
  refused: string | null;
  /** The reason in short, for the checks: `prf`, `uv`, `none` (no passkey given), `other`. */
  why: 'prf' | 'uv' | 'none' | 'other' | null;
  fingerprint: string | null;
  /** Wall ms of this page: the login asked for. */
  started: number;
}

export class Login {
  readonly state: LoginState;
  door: Door | null = null;
  private readonly line: HTMLParagraphElement;
  private readonly note: HTMLParagraphElement;
  private readonly make: HTMLButtonElement;
  private readonly ask: HTMLButtonElement;

  constructor(
    el: HTMLElement,
    private readonly hooks: DoorHooks & { others(): string },
  ) {
    this.state = { phase: 'asking', refused: null, why: null, fingerprint: null, started: Math.round(performance.now()) };
    this.ask = el.querySelector<HTMLButtonElement>('#passkey-login')!;
    this.line = document.createElement('p');
    this.line.id = 'passkey-line';
    this.line.style.margin = '4px 0 0';
    this.make = document.createElement('button');
    this.make.type = 'button';
    this.make.id = 'passkey-make';
    this.make.textContent = 'Make a passkey';
    this.make.hidden = true;
    this.make.addEventListener('click', () => void this.begin(true));
    this.note = document.createElement('p');
    this.note.id = 'passkey-relay';
    this.note.style.cssText = 'margin: 4px 0 0; font-size: 12px; opacity: .8;';
    el.append(this.make, this.line, this.note);
    setInterval(() => this.draw(), 1_000);
  }

  /** The ceremony: a passkey made first if asked (`make`), then evaluated for the root. */
  async begin(make = false): Promise<void> {
    if (this.door) return;
    const host = location.hostname;
    Object.assign(this.state, { phase: make ? 'making' : 'asking', refused: null, why: null });
    this.ask.disabled = true;
    this.make.disabled = true;
    this.draw();
    let root: PasskeyRoot;
    try {
      if (make) await registerPasskey({ rpId: host, rpName: 'Bramble', userName: 'Bramble tabs', timeout: 120_000 });
      root = await passkeyRoot({ rpId: host, timeout: 120_000 });
    } catch (err) {
      this.refuse(err, make);
      return;
    }
    const settings = signallerSettings();
    const fingerprint = root.fingerprint(APP).text;
    Object.assign(this.state, { phase: 'in', fingerprint });
    this.ask.hidden = true;
    this.make.hidden = true;
    this.door = new Door(root, fingerprint, settings, { ...this.hooks, changed: () => this.draw() }, this.state.started);
    this.door.start();
    this.draw();
  }

  private refuse(err: unknown, made: boolean): void {
    const host = location.hostname;
    const stays = ' This tab stays as it is.';
    let why: LoginState['why'] = 'other';
    let text: string;
    if (err instanceof PasskeyError && (err.reason === 'prf_unsupported' || err.reason === 'no_result')) {
      why = 'prf';
      text = `This passkey gives no secret to derive rooms from: its authenticator does not offer WebAuthn’s PRF extension, so it cannot find your other tabs.${made ? ' It was made all the same; your passkey manager can remove it.' : ''}`;
    } else if (err instanceof PasskeyError && err.reason === 'user_not_verified') {
      why = 'uv';
      text = 'The authenticator did not verify you (a PIN, a fingerprint or a face), and without that the passkey’s secret would name other rooms.';
    } else if (err instanceof PasskeyError && err.reason === 'unavailable') {
      text = 'This browser offers no passkeys here.';
    } else if (err instanceof DOMException && err.name === 'NotAllowedError') {
      why = 'none';
      text = made ? 'No passkey was made: the prompt was closed, or the browser refused.' : `No passkey was given: none has been made for ${host} yet, or the prompt was closed. Make one, or log in again.`;
      this.make.hidden = false;
    } else {
      text = `The passkey could not be used: ${err instanceof Error ? err.message : String(err)}.`;
      this.make.hidden = false;
    }
    Object.assign(this.state, { phase: 'refused', refused: text + stays, why });
    this.ask.disabled = false;
    this.make.disabled = false;
    this.ask.textContent = 'Log in with a passkey again';
    this.draw();
  }

  private draw(): void {
    const s = this.state;
    if (s.phase !== 'in' || !this.door) {
      this.line.textContent = s.phase === 'asking' ? 'Asking the browser for the passkey…' : s.phase === 'making' ? 'Making a passkey, then asking for it…' : (s.refused ?? '');
      return;
    }
    const d = this.door.state;
    const open = d.links.filter((l) => l.state === 'open');
    const sent = open.reduce((n, l) => n + l.sent, 0);
    const received = open.reduce((n, l) => n + l.received, 0);
    const others = this.hooks.others();
    this.line.textContent = `Logged in with a passkey: fingerprint ${s.fingerprint} (the same in every tab of this passkey); this tab is ${d.tab} and ${doing(d)}; ${open.length} other ${open.length === 1 ? 'tab' : 'tabs'} linked${d.pairs.length ? `, meeting ${d.pairs.length} more` : ''}${d.mesh ? `; its boxes ${d.mesh === 'founder' ? 'run the mesh' : 'joined the mesh'}${d.demoted ? ' (another tab was found keeping the door: this one joined it)' : ''}` : ''}; frames out ${sent}, in ${received}${others ? `; ${others}` : ''}.${d.entry === 'none' ? ' This tab’s boxes cannot join: the tab that ran the mesh has closed, and its first box was the one box another place could reach, so no box of the mesh can take a newcomer now.' : ''}${d.door?.problem ? ` ${d.door.problem}` : ''} Start over logs this tab out.`;
    this.note.textContent = `The tabs meet through the relay at ${this.door.relay}, sealed end to end, and leave it once linked. Its operator sees the same door each time a tab of this passkey logs in, from whichever address and on whichever day, so it can tell that those tabs belong together, and when and from where they log in; each pair of tabs meets in a room new at each login. It never learns the passkey, its secret or anything the tabs say.`;
  }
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
