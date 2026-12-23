// "Expand mesh" (decision 0064): one small control in the header and the dialog it opens. Every
// tab holds an owner key from the moment it loads (owner.ts), a random one by default; another
// tab, device or `brambled` box given the same key is in the same mesh by construction. The
// dialog offers where the key comes from (a passkey, an imported key) and to share this tab's
// key (Copy, Download); the explanation lives in it, behind an (i). Nothing of the signaller is
// fetched until the tab expands: it shares its key, imports one, or logs in with a passkey.
//
// The key is never shown whole: not as text, not in a field a person can read, not in a title,
// the console or `window.bramble`. What is shown is the mesh mark and, after a Copy or a
// Download, the key's tail (its prefix and last four characters, two bytes of its check). The
// import field is a password field, outside any form, cleared the moment the key is taken; a key
// that does not decode is refused in words that do not repeat it.
//
// Remembered in storage (the origin is every project page's on GitHub Pages): only that the
// passkey was chosen, `bramble.key-source=passkey`, so that the next load offers "Log in".

import { Owner, TEXT_ERRORS } from './owner.js';
import { type QrEncode, qrSvg } from './qr.js';

/** How long a room is kept, as the meeting device keeps it (decision 0090): for the time left. */
const ROOM_MS = 5 * 60_000;

/** What the storage remembers: the one key of this page, and its one value. */
const REMEMBER = 'bramble.key-source';

/** The dialog's state as the checks read it. Holds no secret. */
export interface ExpandState {
  /** Where this tab's key came from. */
  source: Owner['source'];
  /** The mesh mark: the same in every tab, device and box of the key. */
  mark: string;
  /** The tab went to the door: it shared its key, imported one, or logged in. */
  expanded: boolean;
  /** The passkey's ceremony, as T4's login had it: asking, making, refused, or done (`in`). */
  phase: 'idle' | 'asking' | 'making' | 'refused' | 'in';
  refused: string | null;
  why: 'prf' | 'uv' | 'none' | 'unreadable' | 'other' | null;
  /** What the last Copy, Download or Import said. */
  said: string | null;
  /** The last import refused, by reason (`owner.ts`'s), or null. */
  importError: string | null;
  /** Wall ms of this page: the tab expanded. */
  started: number;
  /** The join room (decision 0090), as its lines say: its phase, the short code once asked, the phone's name once added, the words it ended with. Not the code's text. */
  join: { phase: JoinPhase; sas: string | null; name: string | null; words: string | null };
  /** What the dialog shows: its sections, or "Add a phone" alone (its code, the question, the end). */
  view: 'home' | 'phone';
}

/** Where the join room is: none, showing its code, a phone called, the question, added, not added, or ended. */
export type JoinPhase = 'none' | 'code' | 'called' | 'asks' | 'added' | 'declined' | 'ended';

/** What the page gives the control: the tab's key now, and what to do when it changes or expands. */
export interface ExpandHooks {
  owner(): Owner;
  /** The tab expands with `owner` (its own, or a new one): to the door, its run started again by the door. */
  expand(owner: Owner): Promise<void>;
  /**
   * The tabs linked to this one, whether its door has a problem, whether it keeps the door, and
   * whether its run's boxes are all members; null before it expands.
   */
  linked(): { open: number; problem: boolean; kept: boolean; ready: boolean; atDoor?: boolean } | null;
  /** Whether ending this tab's run now is all right: asked in the page's words while objects are only here. */
  confirmEnd(what: string): boolean;
  /** Whether this tab can keep a join room now: it meets through its own node and has expanded. */
  canJoin(): boolean;
  /** Puts keys on the meeting device's disk (`join`, `join-answer`). */
  join(put: Record<string, string>): void;
  /** Whether this page offers "Add a phone" at all: built to meet through its own node. */
  offersJoin: boolean;
  /** The QR encoder, once its component is ready. */
  qr(): QrEncode | null;
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Record<string, unknown> = {}, ...kids: (Node | string)[]): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  Object.assign(e, props);
  e.append(...kids);
  return e;
}

const remembered = (): string | null => {
  try {
    return localStorage.getItem(REMEMBER);
  } catch {
    return null;
  }
};
const remember = (passkey: boolean) => {
  try {
    if (passkey) localStorage.setItem(REMEMBER, 'passkey');
    else localStorage.removeItem(REMEMBER);
  } catch {}
};

export class Expand {
  readonly state: ExpandState;
  /** The replication mark (decision 0062), beside the control; drawn by the door's line. */
  readonly mark: HTMLSpanElement;
  /** The linked tabs' line and the relay's note, in the dialog; drawn by the door's line. */
  readonly line: HTMLParagraphElement;
  /** The boxes of other devices and tabs, by what they call themselves (decision 0093, `name.ts`), under the line. */
  readonly boxes: HTMLUListElement;
  readonly note: HTMLParagraphElement;
  private readonly control: HTMLButtonElement;
  private readonly dialog: HTMLDialogElement;
  private readonly field: HTMLInputElement;
  private readonly file: HTMLInputElement;
  private readonly copy: HTMLButtonElement;
  private readonly download: HTMLButtonElement;
  private readonly loginButton: HTMLButtonElement;
  private readonly make: HTMLButtonElement;
  private readonly said: HTMLParagraphElement;
  private readonly passkeySaid: HTMLParagraphElement;
  private readonly importSaid: HTMLParagraphElement;
  private readonly meshLine: HTMLParagraphElement;
  private readonly shareNote: HTMLParagraphElement;
  private readonly joinMake: HTMLButtonElement;
  private readonly joinCopy: HTMLButtonElement;
  private readonly home: HTMLDivElement;
  private readonly joinView: HTMLElement;
  private readonly joinQr: HTMLDivElement;
  private readonly joinLeft: HTMLParagraphElement;
  private readonly joinBack: HTMLButtonElement;
  private readonly joinDone: HTMLButtonElement;
  private readonly joinNew: HTMLButtonElement;
  private readonly joinAsk: HTMLDivElement;
  private readonly joinSas: HTMLParagraphElement;
  private readonly joinNote: HTMLParagraphElement;
  private readonly joinSaidLine: HTMLParagraphElement;
  /** The code's text while its room is kept: on screen and for Copy, nowhere else. */
  private code: string | null = null;
  /** The node the question is about, for the admission: never shown. */
  private asked: string | null = null;
  /** The room was ended here (the dialog closed): a line the device wrote before it read the `end` does not open it again. */
  private closed = false;
  /** "Add a phone" was pressed: a code is made as soon as this tab can keep a room. */
  private wantCode = false;
  /** When the room's code came (page ms), for the time left; and the code the QR shows now. */
  private codeAt = 0;
  private drawn: string | null = null;
  /** This "Add a phone" expanded the tab: its boxes start again, said in one line until the code. */
  private starting = false;
  private busy = false;

  constructor(private readonly hooks: ExpandHooks) {
    const owner = hooks.owner();
    this.state = { source: owner.source, mark: owner.mark, expanded: false, phase: 'idle', refused: null, why: null, said: null, importError: null, started: 0, join: { phase: 'none', sas: null, name: null, words: null }, view: 'home' };

    // The control, at the right end of the header's top row, and the mark beside it.
    this.control = el('button', { type: 'button', id: 'expand', className: 'expand' });
    this.control.setAttribute('aria-haspopup', 'dialog');
    this.mark = el('span', { id: 'replication', className: 'repl' });
    this.mark.style.display = 'none';
    const holder = el('span', { className: 'expandrow' }, this.mark, this.control);
    const row = document.querySelector('header.top .brandrow');
    (row ?? document.querySelector('header.top') ?? document.body).append(holder);

    // The dialog.
    const host = location.hostname;
    const shared = host.endsWith('.github.io') ? ' Every project page of that GitHub account is served under the same name: any of them can ask this passkey for the same secret, read what this page keeps in the browser’s storage (which is why it keeps nothing secret there), and open this page in a frame and act in it as the page itself, the key in its memory included.' : '';
    this.meshLine = el('p', { id: 'mesh-mark', className: 'meshmark' });
    this.loginButton = el('button', { type: 'button', id: 'key-passkey', textContent: 'Log in with a passkey' });
    this.make = el('button', { type: 'button', id: 'key-make', textContent: 'Make a passkey', hidden: true });
    this.passkeySaid = el('p', { id: 'key-passkey-said', className: 'said' });
    // A password field, outside any form, `autocomplete=off`: masked, kept out of form history,
    // and taken by a phone's keyboard as one to learn nothing from. A browser's or an extension's
    // password manager may still offer to save what is pasted (decision 0064, section 4, says why
    // it stays a password field all the same).
    this.field = el('input', { type: 'password', id: 'key-import', autocomplete: 'off', spellcheck: false, placeholder: 'Paste a key', name: 'bramble-key' });
    this.field.setAttribute('autocapitalize', 'off');
    this.field.setAttribute('aria-label', 'A key to import');
    this.file = el('input', { type: 'file', id: 'key-file', accept: '.key,text/plain' });
    this.file.setAttribute('aria-label', 'Open a key file');
    const go = el('button', { type: 'button', id: 'key-import-go', textContent: 'Import' });
    this.importSaid = el('p', { id: 'key-error', className: 'said' });
    this.copy = el('button', { type: 'button', id: 'key-copy', textContent: 'Copy key' });
    this.download = el('button', { type: 'button', id: 'key-download', textContent: 'Download key' });
    this.shareNote = el('p', { id: 'key-share-note', className: 'fine' });
    this.said = el('p', { id: 'key-said', className: 'said' });
    // "Add a phone" (decision 0090): first in the dialog. Pressed, the dialog shows it alone: the
    // code as a QR code (its text only copied, never shown), then one question with the short code
    // alone in the code's place, then the name added. Nothing the phone chose is shown before the
    // Add: section 7 of the record says why.
    this.joinMake = el('button', { type: 'button', id: 'join-make', className: 'primary', textContent: 'Add a phone' });
    this.joinCopy = el('button', { type: 'button', id: 'join-copy', className: 'quiet', textContent: 'Copy code', hidden: true });
    this.joinQr = el('div', { id: 'join-qr', className: 'joinqr', hidden: true });
    this.joinLeft = el('p', { id: 'join-left', className: 'left' });
    this.joinSas = el('p', { id: 'join-sas', className: 'sas' });
    const joinAdd = el('button', { type: 'button', id: 'join-add', className: 'primary', textContent: 'Add' });
    const joinNo = el('button', { type: 'button', id: 'join-no', textContent: 'No' });
    this.joinAsk = el('div', { id: 'join-ask', className: 'joinask', hidden: true }, el('p', { className: 'ask', textContent: 'Add this phone?' }), this.joinSas, el('div', { className: 'btns' }, joinAdd, joinNo));
    this.joinNote = el('p', { id: 'join-note', className: 'fine' });
    this.joinSaidLine = el('p', { id: 'join-said', className: 'said' });
    this.joinBack = el('button', { type: 'button', id: 'join-back', textContent: 'Back' });
    this.joinDone = el('button', { type: 'button', id: 'join-done', className: 'primary', textContent: 'Done', hidden: true });
    this.joinNew = el('button', { type: 'button', id: 'join-new', textContent: 'New code', hidden: true });
    this.line = el('p', { id: 'mesh-linked', className: 'fine' });
    this.boxes = el('ul', { id: 'mesh-boxes', className: 'boxes', hidden: true });
    this.note = el('p', { id: 'mesh-relay', className: 'fine' });
    const close = el('button', { type: 'button', id: 'mesh-close', className: 'close', textContent: '×' });
    close.setAttribute('aria-label', 'Close');
    const info = el(
      'details',
      { id: 'mesh-info' },
      el('summary', {}, el('span', { className: 'info', textContent: 'i' }), ' What this is'),
      el('p', { className: 'fine', textContent: 'A mesh here belongs to a key, not to a tab or a box: the owner’s key. This tab made one when it opened. Every tab that holds the same key, in this browser or on another device, and every Bramble box given it, is in the same mesh by construction: none of them needs another to let it in, so the mesh lives on when the tab that started it closes.' }),
      el('p', { className: 'fine', textContent: 'Adding a phone the first time, like sharing the key the first time, starts this tab’s boxes again as the mesh’s first place, so that others can reach them. Its notes come along, put again: each shows the time it was put again, and this tab as its place. Importing a key starts this tab’s boxes again in that key’s mesh; what this tab holds now stays behind.' }),
      el('p', { className: 'fine', textContent: 'Whoever holds the key can bring in any box and act as the mesh’s owner. Keep it in a password manager; give it only to your own devices. Adding a phone gives it no key: the phone is let in once, by this tab, after you compare the short code on both screens.' }),
      // Where the app is to be had, in one line and without a link, until the owner says how it is given out.
      el('p', { className: 'fine', id: 'app-where', hidden: !hooks.offersJoin, textContent: 'The Bramble app for Android is not published yet.' }),
      el('p', { className: 'fine', textContent: `Where the key comes from is your choice. A passkey gives the same key wherever you log in with it (it belongs to ${host}, the name this page is served under).${shared} An imported key is a key another tab shared. This page stores nothing secret: the key is in this tab’s memory while it is open, and a reload makes a new random key (a new mesh), forgets an imported one (import it again), and asks the passkey again (one tap). One should not lose the passkey: its mesh is found only through it.` }),
      this.note,
    );
    this.dialog = el(
      'dialog',
      { id: 'mesh-dialog', className: 'meshdlg' },
      el('div', { className: 'dlghead' }, el('h2', { textContent: 'Expand this mesh' }), close),
      (this.home = el(
        'div',
        { id: 'mesh-home' },
        this.meshLine,
        el('section', { id: 'join', hidden: !hooks.offersJoin }, el('h3', { textContent: 'Add a phone' }), el('div', { className: 'btns' }, this.joinMake)),
        el('section', {}, el('h3', { textContent: 'Use a passkey' }), el('div', { className: 'btns' }, this.loginButton, this.make), this.passkeySaid),
        el('section', {}, el('h3', { textContent: 'Bring in a key' }), el('div', { className: 'btns' }, this.field, go), el('div', { className: 'btns' }, this.file), this.importSaid),
        el('section', {}, el('h3', { textContent: 'Share this key' }), el('p', { className: 'fine', id: 'key-warning', textContent: 'Whoever holds this key owns this mesh.' }), el('div', { className: 'btns' }, this.copy, this.download), this.shareNote, this.said),
        this.line,
        this.boxes,
        info,
      )),
      (this.joinView = el(
        'section',
        { id: 'join-view', className: 'joinview', hidden: true },
        el('h3', { textContent: 'Add a phone' }),
        this.joinQr,
        this.joinAsk,
        this.joinSaidLine,
        this.joinLeft,
        el('div', { className: 'btns' }, this.joinDone, this.joinNew, this.joinCopy, this.joinBack),
        this.joinNote,
      )),
    );
    document.body.append(this.dialog);

    this.control.addEventListener('click', () => {
      if (!this.state.expanded && this.state.source !== 'passkey' && remembered() === 'passkey') return void this.passkey(false);
      this.open();
    });
    close.addEventListener('click', () => this.dialog.close());
    // Closing the dialog is a No: the room ends, whatever it was at (decision 0090, section 5).
    this.dialog.addEventListener('close', () => {
      this.endJoin();
      this.toHome();
    });
    this.joinMake.addEventListener('click', () => void this.addPhone());
    this.joinNew.addEventListener('click', () => void this.addPhone());
    // Back is a No as well, before a phone joined or after: the mesh stays, nothing said of a key.
    this.joinBack.addEventListener('click', () => {
      this.endJoin();
      this.toHome();
    });
    this.joinDone.addEventListener('click', () => this.toHome());
    this.joinCopy.addEventListener('click', () => {
      if (this.code) void navigator.clipboard.writeText(this.code).then(() => this.copied('Copied. On the phone, choose Enter from clipboard.'), () => this.copied('The browser did not let the page copy it: scan the code instead.'));
    });
    joinAdd.addEventListener('click', () => void this.answer(true));
    joinNo.addEventListener('click', () => void this.answer(false));
    this.loginButton.addEventListener('click', () => void this.passkey(false));
    this.make.addEventListener('click', () => void this.passkey(true));
    go.addEventListener('click', () => this.take(this.field.value));
    this.field.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') this.take(this.field.value);
    });
    // A paste is taken as it comes: it never lands in the field.
    this.field.addEventListener('paste', (e) => {
      e.preventDefault();
      this.take(e.clipboardData?.getData('text') ?? '');
    });
    this.file.addEventListener('change', () => {
      const f = this.file.files?.[0];
      this.file.value = '';
      if (!f) return;
      if (f.size > 4096) return this.refuseImport('That file is far longer than a key.');
      void f.text().then((t) => this.take(t));
    });
    this.copy.addEventListener('click', () => void this.share('copy'));
    this.download.addEventListener('click', () => void this.share('download'));
    setInterval(() => this.draw(), 1_000);
    this.draw();
  }

  open(): void {
    if (!this.dialog.open) this.dialog.showModal();
    this.draw();
  }

  /** The key changed (an import, a passkey): the control and the dialog say so. */
  private changedOwner(o: Owner): void {
    this.state.source = o.source;
    this.state.mark = o.mark;
  }

  private async expandWith(o: Owner): Promise<void> {
    this.changedOwner(o);
    this.state.expanded = true;
    this.state.started = Math.round(performance.now());
    this.draw();
    await this.hooks.expand(o);
    this.draw();
  }

  /** Copy or Download of this tab's key; the tab expands with it. */
  private async share(how: 'copy' | 'download'): Promise<void> {
    const o = this.hooks.owner();
    if (o.source === 'passkey' || this.busy) return;
    this.busy = true;
    try {
      const text = await o.exportText();
      if (how === 'copy') {
        try {
          await navigator.clipboard.writeText(text);
          this.state.said = `Copied: ${Owner.tail(text)}. A copy of the key is now on your clipboard.`;
        } catch {
          this.state.said = 'The browser did not let the page copy it. Use Download instead.';
          return;
        }
      } else {
        const url = URL.createObjectURL(new Blob([`${text}\n`], { type: 'text/plain' }));
        const a = el('a', { href: url, download: `bramble-owner-${o.mark}.key` });
        document.body.append(a);
        a.click();
        a.remove();
        setTimeout(() => URL.revokeObjectURL(url), 0);
        this.state.said = `Downloaded: bramble-owner-${o.mark}.key, ${Owner.tail(text)}. A copy of the key is now in your downloads folder.`;
      }
      if (!this.state.expanded) await this.expandWith(o);
    } finally {
      this.busy = false;
      this.draw();
    }
  }

  private refuseImport(why: string): void {
    this.state.importError = why;
    this.state.said = null;
    this.draw();
  }

  /** A key pasted or opened: taken at once, the field cleared, decoded; a new key expands the tab with it. */
  private take(raw: string): void {
    this.field.value = '';
    const text = raw.replace(/^\s+|\s+$/g, '');
    raw = '';
    if (!text) return;
    void Owner.fromText(text).then(async (o) => {
      if (typeof o === 'string') return this.refuseImport(TEXT_ERRORS[o]);
      this.state.importError = null;
      const now = this.hooks.owner();
      if (o.meshHex === now.meshHex) {
        o.destroy();
        this.state.said = 'This tab already holds that key.';
        if (!this.state.expanded) await this.expandWith(now);
        return this.draw();
      }
      if (!this.hooks.confirmEnd('Importing another key')) {
        o.destroy();
        return;
      }
      remember(false);
      this.state.said = `Imported: this tab’s boxes start again in mesh ${o.mark}.`;
      await this.expandWith(o);
    });
  }

  /** The passkey: made first if asked, then evaluated for the owner secret; the tab expands with it. */
  private async passkey(make: boolean): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    Object.assign(this.state, { phase: make ? 'making' : 'asking', refused: null, why: null });
    this.draw();
    const mod = await import('./passkey.js');
    try {
      const o = await mod.passkeyOwner(make);
      Object.assign(this.state, { phase: 'in' });
      remember(true);
      if (o.meshHex === this.hooks.owner().meshHex && this.state.expanded) o.destroy();
      else if (o.meshHex !== this.hooks.owner().meshHex && !this.hooks.confirmEnd('Logging in with another key')) o.destroy();
      else await this.expandWith(o);
    } catch (err) {
      const r = mod.refusal(err, make);
      Object.assign(this.state, { phase: 'refused', refused: r.text, why: r.why });
      this.make.hidden = !r.offerMake;
      // A tab that was offered "Log in" from storage: the dialog says why it did not.
      this.open();
    } finally {
      this.busy = false;
      this.draw();
    }
  }

  /** "Make a code": the meeting device draws the room's secret and says the code (decision 0090). */
  private makeCode(): void {
    if (!this.hooks.canJoin() || ['code', 'called', 'asks'].includes(this.state.join.phase)) return;
    const key = Array.from(this.hooks.owner().ownerKey, (b) => b.toString(16).padStart(2, '0')).join('');
    this.closed = false;
    this.code = null;
    this.asked = null;
    this.state.join = { phase: 'code', sas: null, name: null, words: null };
    this.joinNote.textContent = '';
    this.hooks.join({ join: `keep ${key}` });
    this.draw();
  }

  /**
   * "Add a phone" (and "New code"): the dialog shows the phone's part alone, and a code is made as
   * soon as the tab can keep a room. A tab that has not expanded yet expands with its own key
   * first, as sharing the key the first time does (decision 0064): its boxes start again as the
   * mesh's first place, its notes coming along. The key is neither shown nor copied by this.
   */
  private async addPhone(): Promise<void> {
    if (!this.hooks.offersJoin) return;
    this.state.view = 'phone';
    this.wantCode = true;
    this.joinNote.textContent = '';
    this.draw();
    if (!this.state.expanded && !this.busy) {
      this.busy = true;
      this.starting = true;
      try {
        await this.expandWith(this.hooks.owner());
      } finally {
        this.busy = false;
        this.draw();
      }
    }
  }

  /** What Copy said, under the code: cleared when the code goes. */
  private copied(words: string): void {
    this.joinNote.textContent = words;
    this.joinNote.dataset.copied = '1';
  }

  /** Back to the dialog's sections. */
  private toHome(): void {
    this.wantCode = false;
    this.state.view = 'home';
    this.draw();
  }

  /** The dialog closed: a room still open ends, which is a No. */
  private endJoin(): void {
    if (!['code', 'called', 'asks'].includes(this.state.join.phase)) return;
    this.hooks.join({ join: 'end' });
    this.closed = true;
    this.code = null;
    this.asked = null;
    this.state.join = { ...this.state.join, phase: 'ended', words: 'the room was closed: nothing was sent' };
  }

  /** Add or No: the admission of the node asked about, made here by the owner key, or a no. */
  private async answer(yes: boolean): Promise<void> {
    const node = this.asked;
    if (this.state.join.phase !== 'asks' || node === null) return;
    this.asked = null;
    this.joinAsk.hidden = true;
    if (!yes) return this.hooks.join({ 'join-answer': 'no' });
    try {
      const admission = await this.hooks.owner().admission(node);
      this.hooks.join({ 'join-answer': `yes ${admission}` });
    } catch (err) {
      this.hooks.join({ 'join-answer': 'no' });
      delete this.joinNote.dataset.copied;
      this.joinNote.textContent = `The admission could not be made (${err instanceof Error ? err.message : String(err)}): the phone was told no.`;
    }
  }

  /** The join room's lines, as the meeting device wrote them: what the section shows. */
  joinSaid(text: string): void {
    const lines = text.split('\n').filter((l) => l !== '');
    if (lines.length === 0) return;
    const j = { ...this.state.join };
    let answered: 'added' | 'declined' | null = null;
    for (const line of lines) {
      const [word] = line.split(' ', 1);
      const rest = line.slice(word!.length + 1);
      if (word === 'code') {
        if (this.code !== rest) this.codeAt = performance.now();
        this.code = rest;
      } else if (word === 'keeping') j.phase = 'code';
      else if (word === 'answered') j.phase = 'called';
      else if (word === 'asks') {
        const at = rest.lastIndexOf(' node=');
        j.sas = rest.slice(0, at);
        if (j.phase !== 'asks') this.asked = rest.slice(at + 6);
        j.phase = 'asks';
      } else if (word === 'added') {
        j.name = rest;
        answered = 'added';
        j.phase = 'added';
      } else if (word === 'declined') {
        answered = 'declined';
        j.phase = 'declined';
      } else if (word === 'ended') {
        j.words = rest;
        if (!answered) j.phase = 'ended';
      }
    }
    if (this.closed && (j.phase === 'code' || j.phase === 'called' || j.phase === 'asks')) {
      j.phase = 'ended';
      j.words = this.state.join.words;
    }
    if (j.phase === 'added' || j.phase === 'declined' || j.phase === 'ended') {
      // The code is spent: off the screen.
      this.code = null;
      this.asked = null;
    }
    this.state.join = j;
    this.draw();
  }

  /** Draws "Add a phone": the button among the sections, and the phone's part alone once pressed. */
  private drawJoin(): void {
    const j = this.state.join;
    const open = j.phase === 'code' || j.phase === 'called' || j.phase === 'asks';
    const can = this.hooks.canJoin();
    // A code asked for is made as soon as the tab can keep a room.
    if (this.wantCode && can && !open) {
      this.wantCode = false;
      this.starting = false;
      return this.makeCode();
    }
    const phone = this.state.view === 'phone';
    this.home.hidden = phone;
    this.joinView.hidden = !phone;
    this.joinMake.disabled = this.busy && !this.state.expanded;
    if (!phone) return;
    const asking = j.phase === 'asks' && this.asked !== null;
    const showing = j.phase === 'code' && this.code !== null;
    // The QR code while the room waits for a phone; the question in its place once one asks.
    if (!showing) {
      this.drawn = null;
      // What Copy said belongs to the code: gone with it.
      if (this.joinNote.dataset.copied) {
        this.joinNote.textContent = '';
        delete this.joinNote.dataset.copied;
      }
    } else if (this.drawn !== this.code) {
      this.drawn = this.code;
      const qr = this.hooks.qr();
      let svg: SVGSVGElement | null = null;
      try {
        if (qr && this.code) svg = qrSvg(qr(this.code), 'A QR code to scan with the Bramble app');
      } catch (err) {
        delete this.joinNote.dataset.copied;
        this.joinNote.textContent = `The code could not be drawn (${err instanceof Error ? err.message : String(err)}): copy it instead.`;
      }
      this.joinQr.replaceChildren(...(svg ? [svg] : []));
    }
    this.joinQr.hidden = !showing || this.joinQr.childElementCount === 0;
    this.joinCopy.hidden = !showing;
    this.joinAsk.hidden = !asking;
    this.joinSas.textContent = j.sas ?? '';
    const over = j.phase === 'added' || j.phase === 'declined' || j.phase === 'ended';
    this.joinDone.hidden = j.phase !== 'added';
    this.joinNew.hidden = !(j.phase === 'declined' || j.phase === 'ended');
    this.joinBack.hidden = j.phase === 'added';
    const left = showing ? Math.max(0, ROOM_MS - (performance.now() - this.codeAt)) : 0;
    const s = Math.ceil(left / 1000);
    this.joinLeft.textContent = showing ? `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')} left` : '';
    let said: string;
    if (this.wantCode || (!open && !over)) said = this.starting ? 'Starting this tab’s boxes again as the mesh’s first place, its notes coming along…' : 'Getting this tab ready for a phone…';
    else if (j.phase === 'code') said = this.code ? (this.joinQr.hidden ? 'Copy the code into the Bramble app.' : 'Scan it with the Bramble app.') : 'Making a code…';
    else if (j.phase === 'called') said = 'A phone answered. Linking…';
    else if (j.phase === 'asks') said = asking ? 'Check that the phone shows the same code.' : 'Answering…';
    else if (j.phase === 'added') said = `“${j.name ?? ''}” added.`;
    else if (j.phase === 'declined') said = 'Not added.';
    else said = j.words ? j.words.charAt(0).toUpperCase() + j.words.slice(1) + '.' : '';
    this.joinSaidLine.textContent = said;
  }

  /** Draws the control and the dialog from the state now (each second, and when the page has news). */
  draw(): void {
    const s = this.state;
    const linked = this.hooks.linked();
    const rememberedPasskey = remembered() === 'passkey';
    let label: string;
    let dot: string;
    if (!s.expanded) {
      label = s.source !== 'passkey' && rememberedPasskey ? 'Log in' : 'Expand mesh';
      dot = 'idle';
    } else if (linked && linked.open === 0 && (linked.kept || linked.atDoor === true) && linked.ready) {
      // Alone at its door with its boxes in: a mesh of one tab, waiting for the next; the mark
      // beside it says what being alone means. A tab that meets through its own node is that once
      // its meeting device is at the door, whether it keeps it yet or still calls for a keeper.
      label = 'Mesh · 1 tab';
      dot = linked.problem ? 'lost' : 'on';
    } else if (!linked || linked.open === 0) {
      // Only while the run starts again or a link is being made.
      label = 'Expanding…';
      dot = linked?.problem ? 'lost' : 'busy';
    } else {
      label = `Mesh · ${linked.open + 1} tabs`;
      dot = linked.problem ? 'lost' : 'on';
    }
    if (this.control.dataset.label !== label) {
      this.control.dataset.label = label;
      this.control.replaceChildren(el('span', { className: 'dot' }), label);
    }
    this.control.dataset.dot = dot;
    this.control.title = `mesh ${s.mark}`;
    const where = s.source === 'passkey' ? 'your passkey' : s.source === 'imported' ? 'a key you imported' : 'a random key made when this tab opened';
    this.meshLine.textContent = `mesh ${s.mark}, from ${where}`;
    const passkeyKey = s.source === 'passkey';
    this.copy.disabled = passkeyKey;
    this.download.disabled = passkeyKey;
    this.shareNote.textContent = passkeyKey ? 'This tab’s key comes from a passkey: log in with the same passkey on the other device.' : '';
    this.loginButton.textContent = passkeyKey ? 'Logged in with your passkey' : s.phase === 'refused' ? 'Log in with a passkey again' : 'Log in with a passkey';
    this.loginButton.disabled = passkeyKey || s.phase === 'asking' || s.phase === 'making';
    this.make.disabled = s.phase === 'asking' || s.phase === 'making';
    this.passkeySaid.textContent = s.phase === 'asking' ? 'Asking the browser for the passkey…' : s.phase === 'making' ? 'Making a passkey, then asking for it…' : s.phase === 'refused' ? (s.refused ?? '') : '';
    this.importSaid.textContent = s.importError ?? '';
    this.said.textContent = s.said ?? '';
    this.drawJoin();
  }
}
